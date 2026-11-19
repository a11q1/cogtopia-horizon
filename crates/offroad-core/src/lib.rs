//! Offroad 1.3.0 engine core.
//!
//! Deterministic wheel, suspension, engine and braking model for the Horizon
//! port of Offroad's vehicle layer. This is an **engine core**, not a playable
//! mod: it registers no block, item, entity, sound or network channel, and it
//! knows nothing about Minecraft, Rapier or rendering. Forces leave only
//! through [`ForceSink`]; ground contact enters only through
//! [`PhysicsWorld::raycast`].
//!
//! # Model
//!
//! A [`Vehicle`] is an immutable description of one rigid body plus a list of
//! wheels. [`Vehicle::step`] is stateless: it reads the body state, casts one
//! ray per wheel, applies forces and returns [`VehicleTelemetry`]. The caller
//! advances the backend with its own fixed step.
//!
//! ## Frames and axes
//!
//! Body-local space follows the shared contract: `+X` forward, `+Y` up, `+Z`
//! starboard/right ([`BODY_FORWARD`], [`BODY_UP`], [`BODY_RIGHT`], right-handed,
//! `BODY_FORWARD × BODY_UP = BODY_RIGHT`). The body rotation given by
//! [`BodyState::rotation`] maps local axes to world axes; an identity rotation
//! is a vehicle whose nose points to world `+X`. Suspension rays follow the
//! body's world down axis (`rotation * -Y`).
//!
//! Positive [`DriveInput::steer`] turns **right** (starboard). In this frame a
//! starboard turn is a **negative** rotation about the body up axis, so a
//! right turn produces a negative yaw torque about `+Y`. Positive
//! [`DriveInput::throttle`] drives along the wheel heading; a negative
//! [`DriveInput::gear`] reverses the tractive force.
//!
//! Units follow `cogtopia-physics-api`: metres, seconds, newtons, kg. One block
//! is one metre and gravity is 32 m/s².
//!
//! ## Suspension
//!
//! The ray starts at the world-space wheel mount and runs down the body axis for
//! at most `suspension_rest + radius`. With a hit at distance `d`:
//!
//! ```text
//! x        = clamp((rest + radius) - d, 0, rest)      compression, m
//! v_comp   = (v + ω × (mount - com)) · down           m/s, positive compressing
//! Fz       = max(0, k·x + c·v_comp)                   N
//! ```
//!
//! `x` saturates at `rest`: the wheel is treated as bottomed out on a rigid
//! bump stop past that point. The normal force is applied at the ray hit point
//! along the contact normal (body up on flat ground).
//!
//! **Damper velocity.** `v_comp` is the instantaneous closing speed of the
//! mount towards the contact, which is the continuous form of `-Δd/Δt`. The
//! vehicle is immutable during [`Vehicle::step`], so no previous-compression
//! buffer is kept. A caller that wants the discrete backward difference can
//! read `VehicleTelemetry::wheel_contacts[i].compression` from the previous
//! step; the force is identical for a static plane and has no one-step lag.
//!
//! ## Tyres
//!
//! Each contacting wheel has a heading rotated by its steering angle and a
//! lateral axis perpendicular to it. With the contact-point velocity `v_c`:
//!
//! ```text
//! v_long = v_c · heading           v_lat = v_c · right_wheel
//! Fx     = drive + brake + handbrake + rolling resistance
//! Fy     = -μ·Fz·grip·clamp(v_lat / 1 m/s, -1, 1)
//! |(Fx, Fy)| <= μ·Fz                friction circle, both components scaled
//! ```
//!
//! `Fx` is a force demand, not a solved slip: the wheel has no spin degree of
//! freedom. The longitudinal **slip proxy** reported in telemetry is
//! `clamp(Fx / (μ·Fz), -1, 1)`, where ±1 means the wheel is at or past the
//! friction limit (locked under braking or spinning under power).
//!
//! Service braking uses `brake · brake_bias · μ·Fz` per wheel, blended by
//! `clamp(v_long / 0.5 m/s, -1, 1)` so a stopped wheel cannot be driven
//! backwards. `brake_bias` is a per-wheel gain in `[0, 1]`: `1.0` at every
//! wheel means full-μ braking everywhere, i.e. about `μ·g` deceleration.
//!
//! Handbrake force applies to the rear axle, defined as wheels with
//! `local_mount.x < 0` (if no wheel sits behind the origin, every wheel counts
//! as rear). A handbraked wheel loses half of its lateral grip, which is what
//! produces the documented oversteer. When the handbrake demand exceeds the
//! remaining longitudinal demand on a moving rear wheel, that wheel is treated
//! as **locked**: engine torque is discarded, the brake acts at `μ·Fz` and the
//! slip proxy reports `±1`.
//!
//! Rolling resistance is `rolling_resistance · Fz`, blended by
//! `clamp(v_long / 0.2 m/s, -1, 1)`, so it vanishes at standstill instead of
//! jittering around zero.
//!
//! ## Engine and drive
//!
//! `torque(rpm) = max_torque · max(0, 1 - ((x - 0.6)/0.9)²)` with
//! `x = clamp((rpm - idle_rpm)/(max_rpm - idle_rpm), 0, 1)`, so the peak sits at
//! 60 % of the usable RPM band, 55.6 % of peak torque at idle and 80.2 % at the
//! limiter. The total tractive force is
//! `T · ratio · final_drive / wheel_radius`, split equally over driven wheels
//! and then limited per wheel by the friction circle.
//!
//! Gears are 1-based for forward (`gear = 2` is `gear_ratios[1]`), 0 is neutral
//! and negative selects reverse with `gear_ratios[0]` and a reversed force
//! direction. Out-of-range forward gears clamp to the last ratio.
//!
//! Engine RPM is derived from the signed forward body speed through the selected
//! ratio and the final drive, clamped to `[idle_rpm, max_rpm]`. There is no
//! clutch, converter or wheel-spin model, so RPM never drops below idle and
//! never exceeds the limiter.
//!
//! ## Steering
//!
//! Ackermann geometry is implemented. `max_angle` fades with speed:
//!
//! ```text
//! max_angle(speed) = 0.60 rad · (1 - 0.6 · clamp(|speed| / 30 m/s, 0, 1))
//! turn radius R    = wheelbase / tan(|angle|)        wheelbase along +X
//! inner wheel      = side of the turn, angle = atan(wheelbase / (R - |z|))
//! outer wheel      = other side,       angle = atan(wheelbase / (R + |z|))
//! ```
//!
//! `|z|` is the lateral (starboard) offset of the wheel. Parallel steering is
//! used when the wheelbase is below 0.1 m or the turn is so tight that the
//! inner radius falls below 0.5 m. A positive angle points the wheel toward
//! `+Z`, i.e. a starboard turn, which yaws negatively about `+Y`.
//!
//! ## Missing or invalid input
//!
//! [`Vehicle::step`] returns a zeroed telemetry (correct `wheel_contacts`
//! length, every contact at zero, `engine_rpm = idle_rpm`, `gear` from the
//! sanitised input) when the body is not in the world, when `mass` is not
//! finite and positive, when `dt` is not finite and positive, or when the body
//! state contains non-finite values. Every `f64` input is clamped and NaN-safe;
//! no path panics and no telemetry field is ever NaN.

#![forbid(unsafe_code)]

use std::f64::consts::TAU;

use cogtopia_physics_api::{
    BODY_FORWARD, BODY_RIGHT, BODY_UP, BodyId, MC_GRAVITY, PhysicsWorld, RayFilter,
};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

/// Full steering lock at standstill, in radians.
pub const MAX_STEER_ANGLE: f64 = 0.60;

/// Speed at which the steering fade is fully applied, in m/s.
pub const STEER_FADE_SPEED: f64 = 30.0;

/// Fraction of the steering lock removed at [`STEER_FADE_SPEED`].
pub const STEER_FADE: f64 = 0.6;

/// Lateral slip speed at which a tyre reaches its friction limit, in m/s.
pub const LATERAL_SLIP_REFERENCE: f64 = 1.0;

/// Longitudinal speed below which braking and rolling resistance blend in, m/s.
pub const BRAKE_SLIP_REFERENCE: f64 = 0.5;

/// Longitudinal speed below which rolling resistance blends in, m/s.
pub const ROLLING_SLIP_REFERENCE: f64 = 0.2;

/// Lateral grip retained by a fully handbraked wheel.
pub const HANDBRAKE_LATERAL_GRIP: f64 = 0.5;

/// Largest accepted absolute gear number.
pub const MAX_GEAR: i32 = 8;

/// Engine curve, gearing and wheel radius.
///
/// The torque curve is documented on the crate root: peak torque at 60 % of the
/// `idle_rpm..max_rpm` band, falling quadratically on both sides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineSpec {
    /// Peak torque in newton-metres.
    pub max_torque: f64,
    /// Idle speed in RPM. Also the floor reported by telemetry.
    pub idle_rpm: f64,
    /// Rev limiter in RPM. Torque is evaluated at the clamped value.
    pub max_rpm: f64,
    /// Differential ratio.
    pub final_drive: f64,
    /// Forward gear ratios, 1st first. Reverse reuses the first entry.
    pub gear_ratios: Vec<f64>,
    /// Driven wheel radius in metres.
    pub wheel_radius: f64,
}

impl EngineSpec {
    /// Fraction of `max_torque` available at `rpm`, in `[0, 1]`.
    ///
    /// Zero for non-finite input. Peak `1.0` at 60 % of the band.
    pub fn torque_factor(&self, rpm: f64) -> f64 {
        if !rpm.is_finite() || !self.idle_rpm.is_finite() || !self.max_rpm.is_finite() {
            return 0.0;
        }
        let span = self.max_rpm - self.idle_rpm;
        let x = if span > 1.0 {
            ((rpm - self.idle_rpm) / span).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let fall = (x - 0.6) / 0.9;
        (1.0 - fall * fall).max(0.0)
    }

    /// Torque in newton-metres at `rpm`.
    pub fn torque_at(&self, rpm: f64) -> f64 {
        if !self.max_torque.is_finite() || self.max_torque <= 0.0 {
            return 0.0;
        }
        self.max_torque * self.torque_factor(rpm)
    }

    /// Positive gear ratio for `gear`, or `None` for neutral or an unusable
    /// spec. Negative gears select reverse (first ratio); forward gears clamp to
    /// the last entry.
    pub fn gear_ratio(&self, gear: i32) -> Option<f64> {
        if gear == 0 || self.gear_ratios.is_empty() {
            return None;
        }
        let index = (gear.unsigned_abs() as usize).saturating_sub(1);
        let ratio = match self.gear_ratios.get(index) {
            Some(value) => *value,
            None => *self.gear_ratios.last()?,
        };
        if ratio.is_finite() && ratio > 0.0 {
            Some(ratio)
        } else {
            None
        }
    }

    /// Whether `gear` drives backwards.
    pub fn is_reverse(&self, gear: i32) -> bool {
        gear < 0
    }
}

/// One wheel: mount point, suspension, tyre and brake.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wheel {
    /// Spring mount in body-local space (`+X` forward, `+Y` up, `+Z` right), at
    /// the top of the suspension travel.
    pub local_mount: DVec3,
    /// Wheel radius in metres.
    pub radius: f64,
    /// Suspension travel at zero spring force, in metres.
    pub suspension_rest: f64,
    /// Spring rate in N/m.
    pub stiffness: f64,
    /// Damper rate in N·s/m.
    pub damping: f64,
    /// Coulomb friction coefficient.
    pub friction: f64,
    /// Whether [`Vehicle::steer_angle`] acts on this wheel.
    pub steerable: bool,
    /// Whether engine torque reaches this wheel.
    pub driven: bool,
    /// Service brake gain in `[0, 1]`; see the crate docs.
    pub brake_bias: f64,
}

/// One vehicle: body, wheels, mass, engine and rolling resistance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    /// Body moved by the forces.
    pub body: BodyId,
    /// Wheels in deterministic index order.
    pub wheels: Vec<Wheel>,
    /// Total vehicle mass in kg, used for the reported accelerations. The
    /// backend still owns the simulated mass.
    pub mass: f64,
    /// Engine curve and gearing.
    pub engine: EngineSpec,
    /// Rolling resistance coefficient, typically 0.01..0.02.
    pub rolling_resistance: f64,
}

/// Driver input. All values are clamped and NaN-safe by [`Self::sanitised`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct DriveInput {
    /// `0..=1` forward throttle.
    pub throttle: f64,
    /// `-1..=1` steering, positive turns right.
    pub steer: f64,
    /// `0..=1` service brake.
    pub brake: f64,
    /// `0..=1` handbrake on the rear axle.
    pub handbrake: f64,
    /// 0 neutral, `1..=n` forward gears, negative reverse.
    pub gear: i32,
}

impl DriveInput {
    /// Clamped, NaN-safe copy. Non-finite values become zero, `gear` is capped
    /// at [`MAX_GEAR`].
    pub fn sanitised(&self) -> Self {
        Self {
            throttle: unit_interval(self.throttle),
            steer: signed_unit(self.steer),
            brake: unit_interval(self.brake),
            handbrake: unit_interval(self.handbrake),
            gear: self.gear.clamp(-MAX_GEAR, MAX_GEAR),
        }
    }
}

/// Contact state of one wheel for the step that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WheelContact {
    /// Wheel index in [`Vehicle::wheels`].
    pub wheel: usize,
    /// Whether the suspension ray hit ground within range.
    pub contact: bool,
    /// Spring compression in metres, `0..=suspension_rest`.
    pub compression: f64,
    /// Normal force in newtons, never negative.
    pub normal_force: f64,
    /// Tangential tyre force in world space, newtons.
    pub friction_force: DVec3,
}

/// Everything [`Vehicle::step`] observed and applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleTelemetry {
    /// One entry per wheel, in index order.
    pub wheel_contacts: Vec<WheelContact>,
    /// Engine speed in RPM, clamped to `[idle_rpm, max_rpm]`.
    pub engine_rpm: f64,
    /// Gear the step used, after sanitising.
    pub gear: i32,
    /// Signed forward speed in m/s (`velocity · body forward`).
    pub speed: f64,
    /// Forward force from all wheels divided by `mass`, m/s².
    pub longitudinal_accel: f64,
    /// Rightward force from all wheels divided by `mass`, m/s².
    pub lateral_accel: f64,
    /// Largest absolute longitudinal slip proxy over contacting wheels,
    /// `0..=1`, where 1 means the friction limit was reached.
    pub slip_ratio: f64,
}

impl Default for VehicleTelemetry {
    /// Empty telemetry: no wheel contacts, zero speed and accelerations, no
    /// slip, neutral gear and zero RPM.
    ///
    /// This is the value a caller stores before the first [`Vehicle::step`],
    /// not the model's output for a missing body (that one keeps the idle RPM
    /// and the requested gear).
    fn default() -> Self {
        Self {
            wheel_contacts: Vec::new(),
            engine_rpm: 0.0,
            gear: 0,
            speed: 0.0,
            longitudinal_accel: 0.0,
            lateral_accel: 0.0,
            slip_ratio: 0.0,
        }
    }
}

/// Setup problems detected by [`Vehicle::validate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleError {
    /// `mass` is not finite and positive.
    ZeroMass,
    /// The vehicle has no wheels.
    NoWheels,
    /// The drivetrain cannot produce force (radius, final drive or ratios).
    InvalidEngine(&'static str),
}

impl std::fmt::Display for VehicleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroMass => write!(f, "vehicle mass must be finite and positive"),
            Self::NoWheels => write!(f, "vehicle has no wheels"),
            Self::InvalidEngine(reason) => write!(f, "invalid engine: {reason}"),
        }
    }
}

impl std::error::Error for VehicleError {}

impl Vehicle {
    /// Checks the description before it reaches a world.
    pub fn validate(&self) -> Result<(), VehicleError> {
        if !self.mass.is_finite() || self.mass <= 0.0 {
            return Err(VehicleError::ZeroMass);
        }
        if self.wheels.is_empty() {
            return Err(VehicleError::NoWheels);
        }
        if self.engine.gear_ratios.is_empty() {
            return Err(VehicleError::InvalidEngine("no gear ratios"));
        }
        if !self.engine.wheel_radius.is_finite() || self.engine.wheel_radius <= 0.0 {
            return Err(VehicleError::InvalidEngine("wheel radius must be positive"));
        }
        if !self.engine.final_drive.is_finite() || self.engine.final_drive <= 0.0 {
            return Err(VehicleError::InvalidEngine("final drive must be positive"));
        }
        if !self.engine.idle_rpm.is_finite() || !self.engine.max_rpm.is_finite() {
            return Err(VehicleError::InvalidEngine("RPM bounds must be finite"));
        }
        if self.engine.max_rpm <= self.engine.idle_rpm {
            return Err(VehicleError::InvalidEngine("max_rpm must exceed idle_rpm"));
        }
        Ok(())
    }

    /// Distance between the rearmost and frontmost wheel mount along `+X`, in
    /// metres.
    pub fn wheelbase(&self) -> f64 {
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        for wheel in &self.wheels {
            if wheel.local_mount.x.is_finite() {
                x_min = x_min.min(wheel.local_mount.x);
                x_max = x_max.max(wheel.local_mount.x);
            }
        }
        if x_min.is_finite() && x_max.is_finite() {
            (x_max - x_min).max(0.0)
        } else {
            0.0
        }
    }

    /// Documentary static load per wheel at the contract gravity
    /// (`mass · 32 / wheel count`), useful for sizing `stiffness`.
    pub fn static_load_per_wheel(&self) -> f64 {
        if self.wheels.is_empty() || !self.mass.is_finite() {
            return 0.0;
        }
        self.mass * MC_GRAVITY / self.wheels.len() as f64
    }

    /// Steering angle of one wheel in radians, including the speed-sensitive
    /// limit and Ackermann correction. Positive turns starboard (right).
    ///
    /// Returns `0` for a non-steerable or unknown wheel. Non-finite input
    /// becomes zero; `steer` is clamped to `-1..=1`.
    pub fn steer_angle(&self, wheel: usize, steer: f64, speed: f64) -> f64 {
        let Some(spec) = self.wheels.get(wheel) else {
            return 0.0;
        };
        if !spec.steerable {
            return 0.0;
        }
        let steer = signed_unit(steer);
        let speed = if speed.is_finite() { speed.abs() } else { 0.0 };
        let fade = (speed / STEER_FADE_SPEED).clamp(0.0, 1.0);
        let max_angle = MAX_STEER_ANGLE * (1.0 - STEER_FADE * fade);
        let angle = steer * max_angle;
        if angle.abs() < 1e-9 {
            return 0.0;
        }
        let wheelbase = self.wheelbase();
        if wheelbase <= 0.1 {
            return angle;
        }
        let radius = wheelbase / angle.abs().tan();
        let offset = spec.local_mount.z.abs();
        let inner = spec.local_mount.z.signum() == angle.signum();
        let arm = if inner {
            radius - offset
        } else {
            radius + offset
        };
        if arm.is_nan() || arm <= 0.5 {
            return angle;
        }
        angle.signum() * (wheelbase / arm).atan()
    }

    /// Whether a wheel is on the handbrake axle (behind the body origin along
    /// `-X`, or every wheel when none is).
    pub fn is_rear_wheel(&self, wheel: usize) -> bool {
        let Some(spec) = self.wheels.get(wheel) else {
            return false;
        };
        let has_rear = self.wheels.iter().any(|w| w.local_mount.x < 0.0);
        if has_rear {
            spec.local_mount.x < 0.0
        } else {
            true
        }
    }

    /// Applies one step of wheel, suspension, engine and brake forces.
    ///
    /// The body comes from `world.state(self.body)`; missing or non-finite state
    /// returns a zeroed telemetry instead of panicking. `dt` is only used to
    /// document the caller's step: the model is force-based and needs no
    /// integration of its own.
    #[must_use]
    pub fn step(
        &self,
        input: &DriveInput,
        world: &mut dyn PhysicsWorld,
        dt: f64,
    ) -> VehicleTelemetry {
        let input = input.sanitised();
        let idle = clamp_rpm(
            self.engine.idle_rpm,
            self.engine.idle_rpm,
            self.engine.max_rpm,
        );

        let Some(state) = world.state(self.body) else {
            return self.zero_telemetry(&input, idle);
        };
        let state_ok = state.translation.is_finite()
            && state.linear_velocity.is_finite()
            && state.angular_velocity.is_finite();
        if !self.mass.is_finite() || self.mass <= 0.0 || !dt.is_finite() || dt <= 0.0 || !state_ok {
            return self.zero_telemetry(&input, idle);
        }

        let rotation = sanitise_rotation(state.rotation);
        let up = unit_or(rotation * BODY_UP, BODY_UP);
        let forward = unit_or(rotation * BODY_FORWARD, BODY_FORWARD);
        let right = unit_or(rotation * BODY_RIGHT, BODY_RIGHT);
        let down = -up;

        let forward_speed = state.linear_velocity.dot(forward);
        let engine_radius = finite_or(self.engine.wheel_radius, 0.0);
        let final_drive = finite_or(self.engine.final_drive, 0.0);
        let drivetrain_ok = engine_radius > 0.0 && final_drive > 0.0;
        let ratio = if drivetrain_ok {
            self.engine.gear_ratio(input.gear)
        } else {
            None
        };

        let wheel_rpm = if engine_radius > 0.0 {
            forward_speed.abs() / (TAU * engine_radius) * 60.0
        } else {
            0.0
        };
        let raw_rpm = match ratio {
            Some(value) => wheel_rpm * final_drive * value,
            None => idle,
        };
        let rpm = clamp_rpm(raw_rpm, self.engine.idle_rpm, self.engine.max_rpm);

        let driven_count = self.wheels.iter().filter(|w| w.driven).count();
        let torque = if ratio.is_some() {
            input.throttle * self.engine.torque_at(rpm)
        } else {
            0.0
        };
        let gear_sign = if self.engine.is_reverse(input.gear) {
            -1.0
        } else {
            1.0
        };
        let total_tractive = match ratio {
            Some(value) if driven_count > 0 && engine_radius > 0.0 => {
                torque * value * final_drive / engine_radius * gear_sign
            }
            _ => 0.0,
        };
        let drive_per_wheel = if driven_count > 0 {
            total_tractive / driven_count as f64
        } else {
            0.0
        };
        let rolling_coefficient = finite_or(self.rolling_resistance, 0.0).max(0.0);

        let mut contacts = Vec::with_capacity(self.wheels.len());
        let mut total_force = DVec3::ZERO;
        let mut max_slip = 0.0_f64;

        for (index, spec) in self.wheels.iter().enumerate() {
            let radius = finite_or(spec.radius, 0.0).max(0.0);
            let rest = finite_or(spec.suspension_rest, 0.0).max(0.0);
            let stiffness = finite_or(spec.stiffness, 0.0).max(0.0);
            let damping = finite_or(spec.damping, 0.0).max(0.0);
            let mu = finite_or(spec.friction, 0.0).max(0.0);
            let brake_bias = finite_or(spec.brake_bias, 0.0).clamp(0.0, 1.0);
            let max_distance = rest + radius;
            let mount = state.translation + rotation * spec.local_mount;

            let mut contact = WheelContact {
                wheel: index,
                contact: false,
                compression: 0.0,
                normal_force: 0.0,
                friction_force: DVec3::ZERO,
            };

            if max_distance > 0.0 {
                let hit = world.raycast(mount, down, max_distance, RayFilter::excluding(self.body));
                if let Some(hit) = hit
                    && hit.distance.is_finite()
                    && hit.point.is_finite()
                {
                    let compression = (max_distance - hit.distance).clamp(0.0, rest);
                    let normal = unit_or(hit.normal, up);
                    let mount_arm = mount - state.translation;
                    let mount_velocity =
                        state.linear_velocity + state.angular_velocity.cross(mount_arm);
                    let compression_velocity = mount_velocity.dot(down);
                    let normal_force =
                        (stiffness * compression + damping * compression_velocity).max(0.0);

                    let angle = self.steer_angle(index, input.steer, forward_speed);
                    let (sin_a, cos_a) = angle.sin_cos();
                    let heading = forward * cos_a + right * sin_a;
                    let wheel_right = right * cos_a - forward * sin_a;

                    let contact_arm = hit.point - state.translation;
                    let contact_velocity =
                        state.linear_velocity + state.angular_velocity.cross(contact_arm);
                    let v_long = contact_velocity.dot(heading);
                    let v_lat = contact_velocity.dot(wheel_right);

                    let f_max = mu * normal_force;
                    let drive = if spec.driven { drive_per_wheel } else { 0.0 };
                    let service_brake = -input.brake
                        * brake_bias
                        * f_max
                        * smooth_sign(v_long, BRAKE_SLIP_REFERENCE);
                    let rear = self.is_rear_wheel(index);
                    let handbrake_demand = if rear { input.handbrake * f_max } else { 0.0 };
                    let rolling = -rolling_coefficient
                        * normal_force
                        * smooth_sign(v_long, ROLLING_SLIP_REFERENCE);
                    let lateral_grip = if rear {
                        1.0 - (1.0 - HANDBRAKE_LATERAL_GRIP) * input.handbrake
                    } else {
                        1.0
                    };
                    let fy =
                        -f_max * lateral_grip * (v_lat / LATERAL_SLIP_REFERENCE).clamp(-1.0, 1.0);

                    // A handbraked wheel that can overpower everything else
                    // is locked: it cannot transmit engine torque and slides
                    // at the friction limit.
                    let unbraked = drive + service_brake + rolling;
                    let locked = rear
                        && handbrake_demand > 0.0
                        && v_long.abs() > 0.05
                        && handbrake_demand >= unbraked.abs();
                    let fx_demand = if locked {
                        -handbrake_demand.min(f_max) * smooth_sign(v_long, BRAKE_SLIP_REFERENCE)
                    } else {
                        unbraked - handbrake_demand * smooth_sign(v_long, BRAKE_SLIP_REFERENCE)
                    };
                    let demand_magnitude = fx_demand.hypot(fy);
                    let (fx, fy) =
                        if f_max > 0.0 && demand_magnitude > f_max && demand_magnitude > 1e-12 {
                            (
                                fx_demand * f_max / demand_magnitude,
                                fy * f_max / demand_magnitude,
                            )
                        } else {
                            (fx_demand, fy)
                        };

                    if f_max > 0.0 {
                        max_slip = max_slip.max((fx_demand / f_max).clamp(-1.0, 1.0).abs());
                    }

                    let tangential = heading * fx + wheel_right * fy;
                    let force = tangential + normal * normal_force;
                    world.apply_force_at(self.body, force, hit.point);
                    total_force += force;

                    contact = WheelContact {
                        wheel: index,
                        contact: true,
                        compression,
                        normal_force,
                        friction_force: tangential,
                    };
                }
            }

            contacts.push(contact);
        }

        let mass = self.mass;
        VehicleTelemetry {
            wheel_contacts: contacts,
            engine_rpm: rpm,
            gear: input.gear,
            speed: forward_speed,
            longitudinal_accel: total_force.dot(forward) / mass,
            lateral_accel: total_force.dot(right) / mass,
            slip_ratio: max_slip,
        }
    }

    fn zero_telemetry(&self, input: &DriveInput, idle_rpm: f64) -> VehicleTelemetry {
        VehicleTelemetry {
            wheel_contacts: (0..self.wheels.len())
                .map(|index| WheelContact {
                    wheel: index,
                    contact: false,
                    compression: 0.0,
                    normal_force: 0.0,
                    friction_force: DVec3::ZERO,
                })
                .collect(),
            engine_rpm: idle_rpm,
            gear: input.gear,
            speed: 0.0,
            longitudinal_accel: 0.0,
            lateral_accel: 0.0,
            slip_ratio: 0.0,
        }
    }
}

/// Clamped, NaN-safe value in `[0, 1]`.
fn unit_interval(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Clamped, NaN-safe value in `[-1, 1]`.
fn signed_unit(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-1.0, 1.0)
    }
}

/// `value` when finite, `fallback` otherwise.
fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// Unit vector in the direction of `value`, or `fallback` for a degenerate one.
fn unit_or(value: DVec3, fallback: DVec3) -> DVec3 {
    let length = value.length();
    if value.is_finite() && length > 1e-9 {
        value / length
    } else {
        fallback
    }
}

/// Normalised rotation, or identity when the quaternion is unusable.
fn sanitise_rotation(rotation: DQuat) -> DQuat {
    let finite = rotation.x.is_finite()
        && rotation.y.is_finite()
        && rotation.z.is_finite()
        && rotation.w.is_finite();
    let length_squared = rotation.x * rotation.x
        + rotation.y * rotation.y
        + rotation.z * rotation.z
        + rotation.w * rotation.w;
    if finite && length_squared > 1e-12 {
        rotation.normalize()
    } else {
        DQuat::IDENTITY
    }
}

/// Linear ramp from `-1` to `1` over `±reference`, as a smooth sign.
fn smooth_sign(value: f64, reference: f64) -> f64 {
    if reference <= 0.0 || !reference.is_finite() {
        return value.signum();
    }
    (value / reference).clamp(-1.0, 1.0)
}

/// RPM clamped to the usable band, tolerant of an inverted or non-finite spec.
fn clamp_rpm(rpm: f64, idle: f64, max: f64) -> f64 {
    let idle = finite_or(idle, 0.0).max(0.0);
    let max = if max.is_finite() && max > idle {
        max
    } else {
        idle
    };
    if rpm.is_finite() {
        rpm.clamp(idle, max)
    } else {
        idle
    }
}

#[cfg(test)]
mod flat_world;
#[cfg(test)]
mod tests;
