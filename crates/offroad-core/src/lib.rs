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
//! ## Measured suspension and tyre law
//!
//! `tests/java-oracles/offroad_runtime.json` (Offroad 1.3.0, Java lab CT 154,
//! 2026-11-19) measured the real hardware. The numbers below are that law, not
//! the synthetic constants [`Vehicle::step`] uses:
//!
//! ```text
//! k       = 400 · ScrollValue N/m per wheel      4 000 at the default 10
//! d       = 0.0265 · k N·s/m per wheel           106 at the default (ζ 0.33)
//! travel  = 0.9687 m                             1.4662 extended, 0.4975 retracted
//! ride    = 1.4662 m axle above contact          standard tyre, radius 1.0 m
//! drag    = 0.880 s⁻¹ rolling, 7.624 s⁻¹ lateral  viscous; no Coulomb μ exists
//! ```
//!
//! [`Wheel::from_scroll_value`] builds a wheel from that law and
//! [`TyreModel::Viscous`] reproduces the measured drag. [`TyreModel::Coulomb`]
//! — and therefore [`Vehicle::step`] — keeps the synthetic Coulomb model and is
//! the default.
//!
//! The ride height is `radius + suspension_rest` at full extension. Suspension
//! travel is 0.9687 m, but the Java wheel retracts *below* the tyre radius
//! (axle at 0.4975 m with a 1.0 m tyre, chassis resting on the mount blocks),
//! which a raycast wheel bottoming out at `radius` cannot represent: the
//! measured **extension** length `ride_height − radius` (0.4662 m standard,
//! 0.4975 m for the other tyres, a 3.1 cm model artefact) is what
//! `suspension_rest` carries.
//!
//! ## Tyre models
//!
//! [`Vehicle::step_with_tyre_model`] selects the tyre law. In
//! [`TyreModel::Viscous`] the Coulomb block above is replaced by a linear drag
//! on each **contacting** wheel, each carrying `m / n_contact` of the body:
//!
//! ```text
//! F_long = drive + brake + handbrake - λ_roll · share · (v · heading)
//! F_lat  = -λ_lat · grip · share · (v · wheel_right)
//! ```
//!
//! The velocity is the body's linear velocity, so the sum over the contacting
//! wheels is exactly the measured deceleration `-λ·v` (rolling) and
//! `-λ_lat·v` (lateral). There is no friction circle, no Coulomb clamp, no `μ`,
//! and `Vehicle::rolling_resistance` is not applied — λ_roll replaces it.
//! `slip_ratio` stays 0 because no slip limit exists. The suspension normal
//! force, the engine torque, the service/handbrake demands and every finite
//! guard are unchanged. The Java lab published no brake law, so the viscous
//! service brake is a **1 g demand per wheel** (`brake_bias` scales it) and the
//! handbrake halves the lateral drag of the rear wheels, which preserves the
//! documented oversteer.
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

/// Suspension strength `ScrollValue` the Java block entity ships with.
pub const DEFAULT_SCROLL_VALUE: i32 = 10;

/// Measured spring law: `k = 400 · ScrollValue` N/m **per wheel**.
pub const SUSPENSION_K_PER_SCROLL: f64 = 400.0;

/// Measured damper ratio: `d = 0.0265 · k`, in seconds
/// (10.8 N·s/m at S=1, 21.7 at S=2, ≈106 at the default S=10).
pub const SUSPENSION_DAMPING_PER_K: f64 = 0.0265;

/// Measured suspension travel, from the fully retracted mount to full
/// extension, in metres (1.4662 − 0.4975).
///
/// A raycast wheel bottoms out at its tyre radius and cannot use all of it; see
/// the crate-level "Measured suspension and tyre law" section.
pub const SUSPENSION_TRAVEL_M: f64 = 0.9687;

/// Axle height above the contact with a small tyre at full extension, in
/// metres.
pub const TYRE_RIDE_HEIGHT_SMALL_M: f64 = 1.2475;

/// Axle height above the contact with the standard tyre at full extension, in
/// metres. This is the measured 1.4662 m the Java lab reported.
pub const TYRE_RIDE_HEIGHT_STANDARD_M: f64 = 1.4662;

/// Axle height above the contact with a large tyre at full extension, in
/// metres.
pub const TYRE_RIDE_HEIGHT_LARGE_M: f64 = 1.7475;

/// Axle height above the contact with a monstrous tyre at full extension, in
/// metres.
pub const TYRE_RIDE_HEIGHT_MONSTROUS_M: f64 = 2.4975;

/// Small tyre radius from the mod model (1.5 blocks diameter), in metres.
pub const TYRE_RADIUS_SMALL_M: f64 = 0.75;

/// Standard tyre radius: the model bounding box is 2.00 blocks across, and the
/// measured ride-height differences between the four tyres confirm it.
pub const STANDARD_TYRE_RADIUS_M: f64 = 1.0;

/// Large tyre radius from the mod model (2.5 blocks diameter), in metres.
pub const TYRE_RADIUS_LARGE_M: f64 = 1.25;

/// Monstrous tyre radius from the mod model (4.0 blocks diameter), in metres.
pub const TYRE_RADIUS_MONSTROUS_M: f64 = 2.0;

/// Measured rolling drag, per second: `F = -λ_roll · m · v_long`.
pub const ROLLING_DRAG_PER_S: f64 = 0.880;

/// Measured lateral drag, per second: `F = -λ_lat · m · v_lat`.
pub const LATERAL_DRAG_PER_S: f64 = 7.624;

/// The four tyres Offroad 1.3.0 ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tyre {
    /// `offroad:small_tire`, 1.5 blocks across.
    Small,
    /// `offroad:tire`, 2.0 blocks across. The measured reference tyre.
    Standard,
    /// `offroad:large_tire`, 2.5 blocks across.
    Large,
    /// `offroad:monstrous_tire`, 4.0 blocks across.
    Monstrous,
}

impl Tyre {
    /// Tyre radius in metres.
    ///
    /// Only the standard value is measured (model bbox + ride-height
    /// differences); the other three come from the mod models.
    pub const fn radius_m(self) -> f64 {
        match self {
            Self::Small => TYRE_RADIUS_SMALL_M,
            Self::Standard => STANDARD_TYRE_RADIUS_M,
            Self::Large => TYRE_RADIUS_LARGE_M,
            Self::Monstrous => TYRE_RADIUS_MONSTROUS_M,
        }
    }

    /// Measured axle height above the contact at full extension, in metres.
    pub const fn ride_height_m(self) -> f64 {
        match self {
            Self::Small => TYRE_RIDE_HEIGHT_SMALL_M,
            Self::Standard => TYRE_RIDE_HEIGHT_STANDARD_M,
            Self::Large => TYRE_RIDE_HEIGHT_LARGE_M,
            Self::Monstrous => TYRE_RIDE_HEIGHT_MONSTROUS_M,
        }
    }

    /// Free length of the strut above the tyre bottom at full extension, in
    /// metres (`ride_height − radius`).
    ///
    /// 0.4662 m for the standard tyre and 0.4975 m for the other three: the
    /// standard tyre sits 3.1 cm lower than the same law, a model artefact the
    /// Java lab measured.
    pub const fn extension_m(self) -> f64 {
        self.ride_height_m() - self.radius_m()
    }
}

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

impl Wheel {
    /// Wheel built from the measured Offroad 1.3.0 suspension law.
    ///
    /// `stiffness = 400 · scroll_value` N/m per wheel and
    /// `damping = 0.0265 · stiffness`, both from the Java lab. `radius` comes
    /// from `tyre` and `suspension_rest` is the measured strut extension
    /// `ride_height − radius`, so [`Self::ride_height`] is the measured axle
    /// height: 1.4662 m for the standard tyre, 1.2475 / 1.7475 / 2.4975 m for
    /// the small, large and monstrous ones.
    ///
    /// `scroll_value` is the block entity's `ScrollValue` (Suspension
    /// Strength): negative values clamp to `0`, which is the fully retracted
    /// wheel. The default is [`DEFAULT_SCROLL_VALUE`] = 10, giving
    /// k = 4 000 N/m and d = 106 N·s/m per wheel (the measured 4 007 and
    /// extrapolated 106).
    ///
    /// `friction` is left at `0.0`: the Java tyre has **no** Coulomb
    /// coefficient (`mu = null`), only the viscous drag of
    /// [`TyreModel::Viscous`]. `steerable` and `driven` default to `false`;
    /// set them on the returned value.
    ///
    /// The Java travel is [`SUSPENSION_TRAVEL_M`] (0.9687 m), but the wheel
    /// retracts below the tyre radius there, which a raycast wheel cannot do;
    /// `suspension_rest` therefore carries the extension length above the tyre
    /// bottom, and the usable compression is bounded by `rest`.
    #[must_use]
    pub fn from_scroll_value(local_mount: DVec3, scroll_value: i32, tyre: Tyre) -> Self {
        let scroll = scroll_value.max(0) as f64;
        let stiffness = SUSPENSION_K_PER_SCROLL * scroll;
        Self {
            local_mount,
            radius: tyre.radius_m(),
            suspension_rest: tyre.extension_m().max(0.0),
            stiffness,
            damping: SUSPENSION_DAMPING_PER_K * stiffness,
            friction: 0.0,
            steerable: false,
            driven: false,
            brake_bias: 1.0,
        }
    }

    /// Axle height above the contact when the spring is fully extended, in
    /// metres (`radius + suspension_rest`).
    ///
    /// With [`Self::from_scroll_value`] this is the measured ride height of the
    /// tyre. For an arbitrary wheel it is only the geometric full-extension
    /// height of the ray, which is what the crate's `Fz = k·x` law reaches at
    /// zero load.
    #[must_use]
    pub fn ride_height(&self) -> f64 {
        let radius = finite_or(self.radius, 0.0).max(0.0);
        let rest = finite_or(self.suspension_rest, 0.0).max(0.0);
        radius + rest
    }
}

/// Which tyre law [`Vehicle::step_with_tyre_model`] applies.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TyreModel {
    /// The synthetic model of [`Vehicle::step`]: Coulomb friction
    /// `|(Fx, Fy)| <= μ·Fz`, a friction circle, rolling resistance and a slip
    /// proxy. This is the default and has not changed.
    Coulomb,
    /// The **measured** Java model: a linear drag `-λ·v` on every contacting
    /// wheel, split evenly. There is no Coulomb clamp, no friction circle and
    /// no `μ`; the drag does not saturate, which is what the Java lab measured
    /// up to 20 m/s.
    Viscous {
        /// Rolling drag, per second (1/s). Measured 0.880.
        rolling_lambda: f64,
        /// Lateral drag, per second (1/s). Measured 7.624.
        lateral_lambda: f64,
    },
}

impl TyreModel {
    /// The measured Offroad 1.3.0 coefficients: [`ROLLING_DRAG_PER_S`] and
    /// [`LATERAL_DRAG_PER_S`].
    #[must_use]
    pub const fn measured() -> Self {
        Self::Viscous {
            rolling_lambda: ROLLING_DRAG_PER_S,
            lateral_lambda: LATERAL_DRAG_PER_S,
        }
    }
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

    /// Applies one step of wheel, suspension, engine and brake forces with the
    /// default [`TyreModel::Coulomb`] tyre.
    ///
    /// The body comes from `world.state(self.body)`; missing or non-finite state
    /// returns a zeroed telemetry instead of panicking. `dt` is only used to
    /// document the caller's step: the model is force-based and needs no
    /// integration of its own.
    ///
    /// This is exactly `step_with_tyre_model(input, world, dt, &TyreModel::Coulomb)`;
    /// the measured Java tyre is opt-in.
    #[must_use]
    pub fn step(
        &self,
        input: &DriveInput,
        world: &mut dyn PhysicsWorld,
        dt: f64,
    ) -> VehicleTelemetry {
        self.step_inner::<false>(input, world, dt, 0.0, 0.0)
    }

    /// Applies one step with an explicit tyre law.
    ///
    /// [`TyreModel::Coulomb`] is bit-identical to [`Self::step`].
    /// [`TyreModel::Viscous`] replaces the Coulomb demand with the measured
    /// linear drag: each contacting wheel carries `m / n_contact` of the body
    /// and pushes back `-λ_roll · share · v_long` along its heading and
    /// `-λ_lat · share · v_lat` along its lateral axis, with no friction clamp.
    /// Suspension, engine, brakes and the finite guards are shared.
    #[must_use]
    pub fn step_with_tyre_model(
        &self,
        input: &DriveInput,
        world: &mut dyn PhysicsWorld,
        dt: f64,
        model: &TyreModel,
    ) -> VehicleTelemetry {
        match *model {
            TyreModel::Coulomb => self.step_inner::<false>(input, world, dt, 0.0, 0.0),
            TyreModel::Viscous {
                rolling_lambda,
                lateral_lambda,
            } => self.step_inner::<true>(
                input,
                world,
                dt,
                finite_or(rolling_lambda, 0.0).max(0.0),
                finite_or(lateral_lambda, 0.0).max(0.0),
            ),
        }
    }

    /// Shared body of [`Self::step`] and [`Self::step_with_tyre_model`].
    ///
    /// `VISCOUS` is a compile-time switch: the Coulomb instantiation removes
    /// every viscous statement, so its arithmetic is exactly the historical
    /// one (the measured step cost in the report covers the small codegen
    /// difference of the two monomorphisations).
    fn step_inner<const VISCOUS: bool>(
        &self,
        input: &DriveInput,
        world: &mut dyn PhysicsWorld,
        dt: f64,
        rolling_lambda: f64,
        lateral_lambda: f64,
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

        // Viscous coefficients, or (0, 0) in the Coulomb instantiation. The
        // drag is split over the *contacting* wheels, so their number is
        // resolved before any force is applied; only the count is kept.
        let contacting = if VISCOUS {
            contacting_wheels(self, &*world, state.translation, rotation, down)
        } else {
            0
        };
        let viscous_share = if contacting > 0 {
            self.mass / contacting as f64
        } else {
            0.0
        };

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
                    let rear = self.is_rear_wheel(index);

                    // `VISCOUS` is const, so exactly one arm survives.
                    let tangential = if VISCOUS {
                        // Measured Java tyre: linear drag on the body velocity,
                        // no Coulomb clamp and no friction circle. The drag is
                        // the whole tyre force, so `friction` (μ) is ignored.
                        {
                            let body_v_long = state.linear_velocity.dot(heading);
                            let body_v_lat = state.linear_velocity.dot(wheel_right);
                            let lateral_grip = if rear {
                                1.0 - (1.0 - HANDBRAKE_LATERAL_GRIP) * input.handbrake
                            } else {
                                1.0
                            };
                            let service_brake = -input.brake
                                * brake_bias
                                * viscous_share
                                * MC_GRAVITY
                                * smooth_sign(body_v_long, BRAKE_SLIP_REFERENCE);
                            let handbrake_demand = if rear {
                                -input.handbrake
                                    * viscous_share
                                    * MC_GRAVITY
                                    * smooth_sign(body_v_long, BRAKE_SLIP_REFERENCE)
                            } else {
                                0.0
                            };
                            let drag_long = -rolling_lambda * viscous_share * body_v_long;
                            let drag_lat =
                                -lateral_lambda * lateral_grip * viscous_share * body_v_lat;

                            heading * (drive + service_brake + handbrake_demand + drag_long)
                                + wheel_right * drag_lat
                        }
                    } else {
                        // Coulomb: unchanged arithmetic, identical statement
                        // order, so `TyreModel::Coulomb` stays bit-identical to
                        // the historical `step`.
                        {
                            let service_brake = -input.brake
                                * brake_bias
                                * f_max
                                * smooth_sign(v_long, BRAKE_SLIP_REFERENCE);
                            let handbrake_demand = if rear { input.handbrake * f_max } else { 0.0 };
                            let rolling = -rolling_coefficient
                                * normal_force
                                * smooth_sign(v_long, ROLLING_SLIP_REFERENCE);
                            let lateral_grip = if rear {
                                1.0 - (1.0 - HANDBRAKE_LATERAL_GRIP) * input.handbrake
                            } else {
                                1.0
                            };
                            let fy = -f_max
                                * lateral_grip
                                * (v_lat / LATERAL_SLIP_REFERENCE).clamp(-1.0, 1.0);

                            // A handbraked wheel that can overpower everything
                            // else is locked: it cannot transmit engine torque
                            // and slides at the friction limit.
                            let unbraked = drive + service_brake + rolling;
                            let locked = rear
                                && handbrake_demand > 0.0
                                && v_long.abs() > 0.05
                                && handbrake_demand >= unbraked.abs();
                            let fx_demand = if locked {
                                -handbrake_demand.min(f_max)
                                    * smooth_sign(v_long, BRAKE_SLIP_REFERENCE)
                            } else {
                                unbraked
                                    - handbrake_demand * smooth_sign(v_long, BRAKE_SLIP_REFERENCE)
                            };
                            let demand_magnitude = fx_demand.hypot(fy);
                            let (fx, fy) = if f_max > 0.0
                                && demand_magnitude > f_max
                                && demand_magnitude > 1e-12
                            {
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

                            heading * fx + wheel_right * fy
                        }
                    };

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

/// Number of wheels whose suspension ray hits ground within range.
///
/// The viscous drag is split over the contacting wheels, so their number has to
/// be known before the first force is applied. The world is not mutated between
/// this pass and the main loop, so the count matches the hits that follow. The
/// Coulomb instantiation never calls this, so its `m / n` share stays a
/// compile-time zero.
fn contacting_wheels(
    vehicle: &Vehicle,
    world: &dyn PhysicsWorld,
    translation: DVec3,
    rotation: DQuat,
    down: DVec3,
) -> usize {
    vehicle
        .wheels
        .iter()
        .filter(|spec| {
            let radius = finite_or(spec.radius, 0.0).max(0.0);
            let rest = finite_or(spec.suspension_rest, 0.0).max(0.0);
            let max_distance = rest + radius;
            if max_distance <= 0.0 {
                return false;
            }
            let mount = translation + rotation * spec.local_mount;
            world
                .raycast(
                    mount,
                    down,
                    max_distance,
                    RayFilter::excluding(vehicle.body),
                )
                .is_some_and(|hit| hit.distance.is_finite() && hit.point.is_finite())
        })
        .count()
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
