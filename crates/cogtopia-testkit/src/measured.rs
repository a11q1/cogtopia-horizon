//! The two **measured** models on a real [`SableWorld`]: sail thrust and
//! viscous tyres.
//!
//! The shipped `hovercraft` and `rover` scenarios keep the synthetic constants
//! (32 m/s² gravity, 1 000 kg/m³ blocks). These two scenarios instead run the
//! measured Sable 2.0.3 profile:
//!
//! * **`sail_thrust`** — four [`SailPropeller`]s with 49 sails each and a
//!   64 RPM shaft speed lift a 100 kg body against the measured 10.951 m/s²
//!   gravity. The measured law `T = 3.409·|ω|^1.0598·sails^0.6745` is compared
//!   with the integrated acceleration.
//! * **`viscous_roll`** — a 7 × 7 × 1 stone platform (98 kg in the Sable
//!   numeric scale) on four measured [`Wheel::from_scroll_value`] wheels rolls
//!   at 10 m/s with
//!   [`TyreModel::Viscous`](offroad_core::TyreModel::Viscous). The rolling drag
//!   must reproduce `10·e^-0.88 = 4.1478 m/s` after one second, while the
//!   Coulomb control (`Vehicle::step`, the unchanged default) does not.
//!
//! Both scenarios use the same [`FIXED_DT`] and one `advance` per logical step
//! as the rest of the testkit. Samples are taken every five steps.
//!
//! # No bench: the measured springs carry the body
//!
//! The platform is 98 kg and four wheels at `ScrollValue = 10` give
//! `k = 4 000 N/m` each. The static compression is
//! `m·g/(4k) = 98 · 10.951 / 16 000 = 0.0671 m`, well inside the measured
//! 0.9687 m travel, so the suspension carries the body on its own. There is no
//! vertical bench force and no pitch gimbal: the drag acts at the contact
//! points, the body pitches by a fraction of a degree, and the springs and
//! dampers balance the couple. That is the real suspension behaviour the
//! earlier 2 000 kg scale (which no 4 × 4 kN/m spring could hold) could not
//! express.
//!
//! The horizontal equation of motion is still exactly the measured
//! `F = −λ·m·v`: the suspension only adds the vertical and pitch modes that a
//! real vehicle has.

use std::f64::consts::TAU;
use std::time::Instant;

use aeronautics_core::{SailPropeller, apply_sail_propellers};
use cogtopia_physics_api::{
    BODY_FORWARD, BODY_RIGHT, BlockCollider, BodyDesc, BodyId, BodyKind, Environment, FluidSample,
    ForceSink, PhysicsWorld, StepConfig,
};
use glam::{DQuat, DVec3, IVec3};
use offroad_core::{DriveInput, EngineSpec, Vehicle, VehicleTelemetry, Wheel};
pub use offroad_core::{Tyre, TyreModel};
use sable_core::{
    SABLE_GRAVITY_M_S2, SABLE_LINEAR_DAMPING_PER_S, SABLE_STONE_DENSITY_KG_M3, SableWorld,
};
use serde::{Deserialize, Serialize};

use crate::TestkitError;
use crate::report::{Check, CheckOp, DeterminismEntry, EnvironmentReport, SCHEMA_VERSION, Verdict};
use crate::{FIXED_DT, MAX_BODY_DISTANCE_M};

/// Air density reported by the Sable profile environment, in kg/m³.
///
/// The sail law does not use it to scale the force (its coefficient already
/// embeds the laboratory density); the environment only has to report air.
pub const SABLE_AIR_DENSITY_KG_M3: f64 = 1.225;

/// The single environment shared by both measured scenarios.
///
/// Gravity is the measured Sable 2.0.3 value, not the 32 m/s² contract value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SableProfileEnvironment;

impl Environment for SableProfileEnvironment {
    fn gravity(&self) -> DVec3 {
        DVec3::new(0.0, -SABLE_GRAVITY_M_S2, 0.0)
    }

    fn air_density(&self, _point: DVec3) -> f64 {
        SABLE_AIR_DENSITY_KG_M3
    }

    fn fluid(&self, _point: DVec3) -> Option<FluidSample> {
        None
    }
}

// ── Sail thrust ─────────────────────────────────────────────────────────

/// Body density of the sail test body, in kg/m³.
pub const SAIL_BODY_DENSITY_KG_M3: f64 = 100.0;

/// Body mass: one 1 m³ block at 100 kg/m³.
pub const SAIL_BODY_MASS_KG: f64 = 100.0;

/// Side of the cubic sail test body, in metres.
pub const SAIL_BODY_SIDE_M: f64 = 1.0;

/// Number of sail propellers.
pub const SAIL_PROPELLER_COUNT: usize = 4;

/// Sail blocks per propeller (a 7 × 7 symmetric-sail plane).
pub const SAIL_COUNT_PER_PROPELLER: u32 = 49;

/// Shaft speed measured by the Java lab, in RPM.
pub const SAIL_RPM: f64 = 64.0;

/// Air density multiplier handed to the measured law.
///
/// `1.0` is the laboratory air of `LAB_AIR_DENSITY` (0.723 kg/m³), which is the
/// density the coefficient was fitted at.
pub const SAIL_AIR_DENSITY_RATIO: f64 = 1.0;

/// Spawn altitude of the body origin, in metres.
pub const SAIL_START_ALTITUDE_M: f64 = 10.0;

/// Scenario length, in logical steps (1 s at 60 Hz).
pub const SAIL_SCENARIO_STEPS: usize = 60;

/// Sample interval, in steps.
pub const SAIL_SAMPLE_EVERY_STEPS: usize = 5;

/// Allowed relative error on the vertical acceleration (5 %).
pub const SAIL_ACCELERATION_TOLERANCE: f64 = 0.05;

/// Allowed relative error on the zero-RPM negative control (1 %).
pub const SAIL_CONTROL_TOLERANCE: f64 = 0.01;

/// Maximum horizontal excursion of the symmetric rig, in metres.
pub const SAIL_MAX_HORIZONTAL_OFFSET_M: f64 = 0.01;

/// Maximum tilt from world up, in degrees.
pub const SAIL_MAX_TILT_DEG: f64 = 0.01;

/// Body linear damping, in 1/s.
///
/// Zero on purpose: the sail law has no velocity term, so the scenario isolates
/// the measured thrust. Sable's measured 0.0896 s⁻¹ would add a −0.14 m/s²
/// average over the second, i.e. −4.4 % of the raw net acceleration.
pub const SAIL_LINEAR_DAMPING_1_S: f64 = 0.0;

/// Sail thrust axis, body-local. Positive ω pushes along `−axis` = `+Y`.
pub const SAIL_AXIS: DVec3 = DVec3::new(0.0, -1.0, 0.0);

/// The four hubs, symmetric about the centre of mass.
pub const SAIL_HUB_POSITIONS: [DVec3; SAIL_PROPELLER_COUNT] = [
    DVec3::new(-0.5, 0.0, -0.5),
    DVec3::new(0.5, 0.0, -0.5),
    DVec3::new(-0.5, 0.0, 0.5),
    DVec3::new(0.5, 0.0, 0.5),
];

/// Shaft speed in rad/s (`rpm · 2π / 60`).
pub fn sail_omega_rad_s() -> f64 {
    SAIL_RPM * TAU / 60.0
}

fn sail_world() -> SableWorld {
    SableWorld::new(StepConfig {
        dt: FIXED_DT,
        max_substeps: 1,
        gravity: DVec3::new(0.0, -SABLE_GRAVITY_M_S2, 0.0),
    })
}

fn sail_body_desc() -> BodyDesc {
    BodyDesc {
        kind: BodyKind::Dynamic,
        subworld: None,
        translation: DVec3::new(0.0, SAIL_START_ALTITUDE_M, 0.0),
        rotation: DQuat::IDENTITY,
        linear_velocity: DVec3::ZERO,
        angular_velocity: DVec3::ZERO,
        blocks: vec![BlockCollider {
            block: IVec3::ZERO,
            min: DVec3::splat(-SAIL_BODY_SIDE_M * 0.5),
            max: DVec3::splat(SAIL_BODY_SIDE_M * 0.5),
            friction: 0.6,
            restitution: 0.0,
            density: SAIL_BODY_DENSITY_KG_M3,
        }],
        mass_override: None,
        linear_damping: SAIL_LINEAR_DAMPING_1_S,
        angular_damping: 0.0,
        gravity_scale: 1.0,
        ccd: true,
    }
}

fn sail_propellers(rpm: f64) -> Vec<SailPropeller> {
    let omega = rpm * TAU / 60.0;
    SAIL_HUB_POSITIONS
        .iter()
        .map(|position| {
            let mut propeller =
                SailPropeller::new(*position, SAIL_AXIS, SAIL_COUNT_PER_PROPELLER, omega);
            propeller.air_density_ratio = SAIL_AIR_DENSITY_RATIO;
            propeller
        })
        .collect()
}

/// One sampled state of the sail scenario, every five steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SailThrustSample {
    /// Logical step.
    pub step: usize,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// Body origin x, in metres.
    pub x_m: f64,
    /// Body origin altitude, in metres.
    pub altitude_m: f64,
    /// Body origin z, in metres.
    pub z_m: f64,
    /// Vertical speed, in m/s.
    pub vertical_speed_m_s: f64,
    /// Total upward thrust submitted on this step, in newtons.
    pub upward_thrust_n: f64,
}

/// Measured summary of one sail run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SailThrustSummary {
    /// Steps actually executed.
    pub steps: usize,
    /// Vertical speed at spawn, in m/s.
    pub initial_vertical_speed_m_s: f64,
    /// Vertical speed after the last step, in m/s.
    pub final_vertical_speed_m_s: f64,
    /// `(v_final − v_initial) / (steps · dt)`, in m/s².
    pub measured_vertical_accel_m_s2: f64,
    /// Total upward thrust, in newtons.
    pub total_thrust_n: f64,
    /// Thrust divided by body mass, in m/s².
    pub thrust_accel_m_s2: f64,
    /// `thrust_accel − g`, in m/s².
    pub expected_vertical_accel_m_s2: f64,
    /// `|measured − expected| / |expected|`.
    pub relative_acceleration_error: f64,
    /// Largest `|x|` over the run, in metres.
    pub max_abs_x_m: f64,
    /// Largest `|z|` over the run, in metres.
    pub max_abs_z_m: f64,
    /// Largest tilt from world up, in degrees.
    pub max_tilt_deg: f64,
    /// Largest body distance from the world origin, in metres.
    pub max_body_distance_m: f64,
    /// Steps with a non-finite body state.
    pub non_finite_observations: usize,
    /// Compilation profile that produced the timings.
    pub build_profile: String,
    /// Wall-clock time of the run, in milliseconds.
    pub wall_time_ms: f64,
    /// Wall-clock time per logical step, in microseconds.
    pub step_cost_us: f64,
}

/// Result of [`SailThrustRun::run_profile`].
#[derive(Debug, Clone, PartialEq)]
pub struct SailThrustRunResult {
    /// Samples every five steps.
    pub samples: Vec<SailThrustSample>,
    /// Measured summary.
    pub summary: SailThrustSummary,
}

/// A live sail scenario: Sable world, one body and the four propellers.
pub struct SailThrustRun {
    /// World that owns the dynamics.
    pub world: SableWorld,
    /// Lifted body.
    pub body: BodyId,
    /// Sail propellers, in deterministic order.
    pub propellers: Vec<SailPropeller>,
    /// Logical step counter.
    pub step: usize,
}

impl SailThrustRun {
    /// Builds a fresh world with the body and four propellers at `rpm`.
    ///
    /// `rpm = 0` is the negative control: the propellers are present but submit
    /// no force, so the body must fall at the measured gravity.
    pub fn new(rpm: f64) -> Result<Self, TestkitError> {
        let mut world = sail_world();
        let body = world.spawn_body(sail_body_desc())?;
        Ok(Self {
            world,
            body,
            propellers: sail_propellers(rpm),
            step: 0,
        })
    }

    /// Applies the measured sail law, then runs exactly one fixed step.
    pub fn step(&mut self) -> u32 {
        let environment = SableProfileEnvironment;
        apply_sail_propellers(&self.propellers, self.body, &environment, &mut self.world);
        let advanced = self.world.advance(FIXED_DT);
        self.step += 1;
        advanced
    }

    /// Total upward force of the measured law, in newtons.
    ///
    /// The scenario fixes the axis to `−Y`, so `−thrust()` is the `+Y`
    /// component; a positive ω pushes up.
    pub fn total_upward_thrust_n(&self) -> f64 {
        let total: f64 = self
            .propellers
            .iter()
            .map(|propeller| -propeller.thrust())
            .sum();
        // A zero-RPM rig sums four `-0.0`; normalise it for the report.
        if total == 0.0 { 0.0 } else { total }
    }

    /// One sample of the current state.
    pub fn sample(&self) -> SailThrustSample {
        let state = self.world.state(self.body);
        SailThrustSample {
            step: self.step,
            t_s: self.world.time(),
            x_m: state.map_or(f64::NAN, |state| state.translation.x),
            altitude_m: state.map_or(f64::NAN, |state| state.translation.y),
            z_m: state.map_or(f64::NAN, |state| state.translation.z),
            vertical_speed_m_s: state.map_or(f64::NAN, |state| state.linear_velocity.y),
            upward_thrust_n: self.total_upward_thrust_n(),
        }
    }

    /// True when the body state is finite.
    pub fn state_finite(&self) -> bool {
        self.world.state(self.body).is_some_and(|state| {
            state.translation.is_finite()
                && state.rotation.is_finite()
                && state.linear_velocity.is_finite()
                && state.angular_velocity.is_finite()
        })
    }

    /// Tilt of the body's up axis from world up, in degrees.
    pub fn tilt_deg(&self) -> f64 {
        self.world.state(self.body).map_or(f64::NAN, |state| {
            (state.rotation * DVec3::Y)
                .dot(DVec3::Y)
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees()
        })
    }

    /// Runs the 60-step profile, sampling every five steps.
    pub fn run_profile(&mut self) -> SailThrustRunResult {
        let started = Instant::now();
        let initial_vertical_speed = self
            .world
            .state(self.body)
            .map_or(f64::NAN, |state| state.linear_velocity.y);
        let mut samples = Vec::with_capacity(SAIL_SCENARIO_STEPS / SAIL_SAMPLE_EVERY_STEPS + 1);
        samples.push(self.sample());
        let mut metrics = SailMetrics::new();
        metrics.observe(self);

        for _ in 0..SAIL_SCENARIO_STEPS {
            let advanced = self.step();
            debug_assert_eq!(advanced, 1, "advance must run exactly one fixed step");
            metrics.observe(self);
            if self.step.is_multiple_of(SAIL_SAMPLE_EVERY_STEPS) {
                samples.push(self.sample());
            }
        }

        let wall_time_ms = started.elapsed().as_secs_f64() * 1000.0;
        let duration_s = SAIL_SCENARIO_STEPS as f64 * FIXED_DT;
        let final_vertical_speed = self
            .world
            .state(self.body)
            .map_or(f64::NAN, |state| state.linear_velocity.y);
        let measured = (final_vertical_speed - initial_vertical_speed) / duration_s;
        let total_thrust_n = self.total_upward_thrust_n();
        let thrust_accel = total_thrust_n / SAIL_BODY_MASS_KG;
        let expected = thrust_accel - SABLE_GRAVITY_M_S2;
        let error = if expected.abs() > f64::EPSILON {
            (measured - expected).abs() / expected.abs()
        } else {
            f64::INFINITY
        };
        let summary = SailThrustSummary {
            steps: self.step,
            initial_vertical_speed_m_s: initial_vertical_speed,
            final_vertical_speed_m_s: final_vertical_speed,
            measured_vertical_accel_m_s2: measured,
            total_thrust_n,
            thrust_accel_m_s2: thrust_accel,
            expected_vertical_accel_m_s2: expected,
            relative_acceleration_error: error,
            max_abs_x_m: metrics.max_abs_x_m,
            max_abs_z_m: metrics.max_abs_z_m,
            max_tilt_deg: metrics.max_tilt_deg,
            max_body_distance_m: metrics.max_body_distance_m,
            non_finite_observations: metrics.non_finite_observations,
            build_profile: crate::build_profile().to_owned(),
            wall_time_ms,
            step_cost_us: wall_time_ms * 1000.0 / SAIL_SCENARIO_STEPS as f64,
        };
        SailThrustRunResult { samples, summary }
    }
}

struct SailMetrics {
    max_abs_x_m: f64,
    max_abs_z_m: f64,
    max_tilt_deg: f64,
    max_body_distance_m: f64,
    non_finite_observations: usize,
}

impl SailMetrics {
    fn new() -> Self {
        Self {
            max_abs_x_m: 0.0,
            max_abs_z_m: 0.0,
            max_tilt_deg: 0.0,
            max_body_distance_m: 0.0,
            non_finite_observations: 0,
        }
    }

    fn observe(&mut self, run: &SailThrustRun) {
        if !run.state_finite() {
            self.non_finite_observations += 1;
            return;
        }
        if let Some(state) = run.world.state(run.body) {
            self.max_abs_x_m = self.max_abs_x_m.max(state.translation.x.abs());
            self.max_abs_z_m = self.max_abs_z_m.max(state.translation.z.abs());
            self.max_tilt_deg = self.max_tilt_deg.max(run.tilt_deg());
            self.max_body_distance_m = self.max_body_distance_m.max(state.translation.length());
        }
    }
}

/// One sampled state of the viscous scenario, every five steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViscousSample {
    /// Logical step.
    pub step: usize,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// Body origin x, in metres.
    pub x_m: f64,
    /// Body origin altitude, in metres.
    pub y_m: f64,
    /// Body origin z, in metres.
    pub z_m: f64,
    /// Signed forward speed, in m/s.
    pub speed_m_s: f64,
    /// Lateral (body-right) speed, in m/s.
    pub lateral_speed_m_s: f64,
    /// Wheels with a suspension-ray hit.
    pub contacts: usize,
    /// Sum of the normal forces, in newtons.
    pub normal_force_n: f64,
    /// Largest suspension compression, in metres.
    pub max_compression_m: f64,
    /// Mean suspension compression over the contacting wheels, in metres.
    ///
    /// The drag load transfer makes front and rear compressions differ; their
    /// mean is the `m·g/(4k)` static sag.
    pub mean_compression_m: f64,
}

/// Measured summary of one viscous or Coulomb run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViscousRunSummary {
    /// Steps actually executed.
    pub steps: usize,
    /// Initial forward speed, in m/s.
    pub initial_speed_m_s: f64,
    /// Forward speed after the last step, in m/s.
    pub final_speed_m_s: f64,
    /// Lateral speed after the last step, in m/s.
    pub final_lateral_speed_m_s: f64,
    /// Largest `|v_lat|` seen, in m/s.
    pub max_abs_lateral_speed_m_s: f64,
    /// Fewest wheels in contact.
    pub min_contacts: usize,
    /// Most wheels in contact.
    pub max_contacts: usize,
    /// Largest `|y − spawn y|`, in metres.
    pub max_abs_ride_height_drift_m: f64,
    /// Mean suspension compression after the last step, in metres.
    ///
    /// The body is still settling at t = 1 s, so this instantaneous value can
    /// sit below the static sag; use [`Self::mean_compression_m`] for the load.
    pub final_mean_compression_m: f64,
    /// Run-average of the mean compression over contacting steps, in metres.
    ///
    /// Over the 1 s window this averages the vertical oscillation and recovers
    /// the static sag `m·g/(4k)`.
    pub mean_compression_m: f64,
    /// Largest tilt from world up, in degrees.
    pub max_tilt_deg: f64,
    /// Steps with a non-finite state or telemetry.
    pub non_finite_observations: usize,
    /// Compilation profile that produced the timings.
    pub build_profile: String,
    /// Wall-clock time of the run, in milliseconds.
    pub wall_time_ms: f64,
    /// Wall-clock time per logical step, in microseconds.
    pub step_cost_us: f64,
}

/// Result of [`ViscousRollRun::run_profile`].
#[derive(Debug, Clone, PartialEq)]
pub struct ViscousRunResult {
    /// Samples every five steps.
    pub samples: Vec<ViscousSample>,
    /// Measured summary.
    pub summary: ViscousRunSummary,
}

/// A live viscous-roll scenario.
pub struct ViscousRollRun {
    /// World that owns the dynamics.
    pub world: SableWorld,
    /// Rolling body.
    pub body: BodyId,
    /// Offroad descriptor with the measured wheels.
    pub vehicle: Vehicle,
    /// Logical step counter.
    pub step: usize,
    /// Last Offroad telemetry.
    pub last_telemetry: VehicleTelemetry,
    /// Body altitude at spawn, in metres.
    pub spawn_altitude_m: f64,
}

/// Terrain side, in blocks.
pub const VISCOUS_TERRAIN_SIDE_BLOCKS: i32 = 32;

/// Terrain layer, in blocks. The top face is at y = 0.
pub const VISCOUS_TERRAIN_BLOCK_Y: i32 = -1;

/// Number of static terrain blocks.
pub const VISCOUS_TERRAIN_BLOCK_COUNT: usize =
    (VISCOUS_TERRAIN_SIDE_BLOCKS as usize) * (VISCOUS_TERRAIN_SIDE_BLOCKS as usize);

/// Platform side, in blocks (7 × 7 × 1).
pub const VISCOUS_PLATFORM_SIDE_BLOCKS: i32 = 7;

/// Platform thickness, in blocks.
pub const VISCOUS_PLATFORM_THICKNESS_BLOCKS: i32 = 1;

/// Blocks in the 7 × 7 × 1 platform.
pub const VISCOUS_PLATFORM_BLOCK_COUNT: usize =
    (VISCOUS_PLATFORM_SIDE_BLOCKS as usize) * (VISCOUS_PLATFORM_SIDE_BLOCKS as usize);

/// Stone density in the Sable numeric scale, in kg/m³ (2.0 units per block).
pub const VISCOUS_BODY_DENSITY_KG_M3: f64 = SABLE_STONE_DENSITY_KG_M3;

/// Platform mass, in the profile's numeric kg: 49 blocks × 2.0 kg.
pub const VISCOUS_BODY_MASS_KG: f64 =
    VISCOUS_PLATFORM_BLOCK_COUNT as f64 * SABLE_STONE_DENSITY_KG_M3;

/// Suspension strength of each wheel.
pub const VISCOUS_SCROLL_VALUE: i32 = 10;

/// The four wheel mounts, body-local and symmetric about the platform COM.
///
/// The 2.5 m offsets give a 5 m wheelbase inside the 7 m platform footprint.
pub const VISCOUS_WHEEL_MOUNTS: [DVec3; 4] = [
    DVec3::new(-2.5, 0.0, -2.5),
    DVec3::new(-2.5, 0.0, 2.5),
    DVec3::new(2.5, 0.0, -2.5),
    DVec3::new(2.5, 0.0, 2.5),
];

/// Measured axle height of the standard tyre at full extension, in metres.
pub const VISCOUS_RIDE_HEIGHT_M: f64 = Tyre::Standard.ride_height_m();

/// Usable compression before the raycast wheel bottoms out, in metres.
///
/// The tyre extension `ride_height − radius` is 0.4662 m for the standard tyre.
pub const VISCOUS_MAX_COMPRESSION_M: f64 = Tyre::Standard.extension_m();

/// Downward offset from full extension used to guarantee a ray hit, in metres.
///
/// At exact f32 grazing the ray can miss by one ULP; 1 mm is a contact guard,
/// not a bench force and not a suspension preload.
pub const VISCOUS_CONTACT_PRELOAD_M: f64 = 0.001;

/// Spawn altitude of the body origin, in metres.
///
/// The body frame origin is the platform COM, which coincides with the wheel
/// axle height at full extension. The 1 mm guard keeps all four rays hitting
/// from the first step; the measured springs carry the rest of the load.
pub const VISCOUS_START_ALTITUDE_M: f64 = VISCOUS_RIDE_HEIGHT_M - VISCOUS_CONTACT_PRELOAD_M;

/// Longitudinal spawn position, in metres.
pub const VISCOUS_START_X_M: f64 = -8.0;

/// Initial forward speed, in m/s.
pub const VISCOUS_INITIAL_SPEED_M_S: f64 = 10.0;

/// Scenario length, in logical steps (1 s at 60 Hz).
pub const VISCOUS_SCENARIO_STEPS: usize = 60;

/// Sample interval, in steps.
pub const VISCOUS_SAMPLE_EVERY_STEPS: usize = 5;

/// Angular damping of the body, in 1/s.
///
/// Sable's measured global angular damping is 0.08962 s⁻¹; the scenario keeps
/// a slightly firmer 0.2 s⁻¹ so the pitch mode excited by the drag settles
/// inside the 1 s window. It never touches the horizontal equation.
pub const VISCOUS_ANGULAR_DAMPING_1_S: f64 = 0.2;

/// Allowed relative error against `10·e^-0.88` (2 %).
pub const VISCOUS_FINAL_SPEED_TOLERANCE: f64 = 0.02;

/// Maximum tolerated lateral speed, in m/s.
pub const VISCOUS_LATERAL_TOLERANCE_M_S: f64 = 1.0e-3;

/// Maximum tolerated ride-height drift, in metres.
///
/// The body starts at full extension and settles by the 0.0671 m static
/// compression; the measured transient reaches about 0.115 m. The limit stays
/// well below the measured 0.9687 m travel.
pub const VISCOUS_MAX_RIDE_DRIFT_M: f64 = 0.13;

/// Maximum tolerated tilt, in degrees.
///
/// The drag acts at the contact points, so the platform settles nose-down by a
/// fraction of a degree; 2° proves it does not tip while allowing the real
/// suspension pitch the bench used to cancel.
pub const VISCOUS_MAX_TILT_DEG: f64 = 2.0;

/// Relative tolerance on the static suspension compression (5 %).
pub const VISCOUS_COMPRESSION_TOLERANCE: f64 = 0.05;

/// Minimum final speed of the Coulomb control, in m/s.
pub const VISCOUS_COULOMB_MIN_FINAL_SPEED_M_S: f64 = 9.5;

/// Static compression of one wheel at equilibrium, in metres.
///
/// `m·g / (4k)` with `k = 400 · ScrollValue` per wheel: 98 × 10.951 / 16 000 =
/// 0.0671 m. This is what the run-average mean compression must reproduce.
pub fn viscous_static_compression_m() -> f64 {
    let k = 4.0 * offroad_core::SUSPENSION_K_PER_SCROLL * f64::from(VISCOUS_SCROLL_VALUE);
    VISCOUS_BODY_MASS_KG * SABLE_GRAVITY_M_S2 / k
}

/// Exact continuous prediction `v₀·e^(−λ_roll·t)`, in m/s.
pub fn viscous_exact_final_speed_m_s() -> f64 {
    VISCOUS_INITIAL_SPEED_M_S * (-offroad_core::ROLLING_DRAG_PER_S).exp()
}

/// Prediction of the 60 discrete steps, `v₀·(1 − λ·dt)^60`, in m/s.
pub fn viscous_discrete_final_speed_m_s() -> f64 {
    VISCOUS_INITIAL_SPEED_M_S
        * (1.0 - offroad_core::ROLLING_DRAG_PER_S * FIXED_DT).powi(VISCOUS_SCENARIO_STEPS as i32)
}

fn viscous_world() -> SableWorld {
    SableWorld::new(StepConfig {
        dt: FIXED_DT,
        max_substeps: 1,
        gravity: DVec3::new(0.0, -SABLE_GRAVITY_M_S2, 0.0),
    })
}

fn add_viscous_ground(world: &mut SableWorld) -> usize {
    let half = VISCOUS_TERRAIN_SIDE_BLOCKS / 2;
    world.add_static_blocks(
        (-half..half)
            .flat_map(|x| (-half..half).map(move |z| IVec3::new(x, VISCOUS_TERRAIN_BLOCK_Y, z))),
    )
}

/// The 7 × 7 × 1 platform, centred on the body frame origin.
///
/// Every block is a 1 m cube of the numeric stone density; the symmetric grid
/// puts the centre of mass exactly at the origin, so the body frame origin and
/// the COM coincide.
fn viscous_platform_blocks() -> Vec<BlockCollider> {
    let half = VISCOUS_PLATFORM_SIDE_BLOCKS / 2;
    let mut blocks = Vec::with_capacity(VISCOUS_PLATFORM_BLOCK_COUNT);
    for x in -half..=half {
        for z in -half..=half {
            let min = DVec3::new(f64::from(x) - 0.5, -0.5, f64::from(z) - 0.5);
            blocks.push(BlockCollider {
                block: IVec3::new(x, 0, z),
                min,
                max: min + DVec3::ONE,
                friction: 0.6,
                restitution: 0.0,
                density: VISCOUS_BODY_DENSITY_KG_M3,
            });
        }
    }
    blocks
}

fn viscous_body_desc() -> BodyDesc {
    BodyDesc {
        kind: BodyKind::Dynamic,
        subworld: None,
        translation: DVec3::new(VISCOUS_START_X_M, VISCOUS_START_ALTITUDE_M, 0.0),
        rotation: DQuat::IDENTITY,
        linear_velocity: DVec3::new(VISCOUS_INITIAL_SPEED_M_S, 0.0, 0.0),
        angular_velocity: DVec3::ZERO,
        blocks: viscous_platform_blocks(),
        mass_override: None,
        linear_damping: 0.0,
        angular_damping: VISCOUS_ANGULAR_DAMPING_1_S,
        gravity_scale: 1.0,
        ccd: true,
    }
}

fn viscous_vehicle(body: BodyId) -> Vehicle {
    let wheels = VISCOUS_WHEEL_MOUNTS
        .iter()
        .map(|mount| Wheel::from_scroll_value(*mount, VISCOUS_SCROLL_VALUE, Tyre::Standard))
        .collect();
    Vehicle {
        body,
        wheels,
        mass: VISCOUS_BODY_MASS_KG,
        engine: EngineSpec {
            max_torque: 0.0,
            idle_rpm: 800.0,
            max_rpm: 6_000.0,
            final_drive: 3.2,
            gear_ratios: vec![2.8],
            wheel_radius: Tyre::Standard.radius_m(),
        },
        rolling_resistance: 0.015,
    }
}

impl ViscousRollRun {
    /// Builds the 32 × 32 ground, spawns the 98 kg platform and its four wheels.
    pub fn new() -> Result<Self, TestkitError> {
        let mut world = viscous_world();
        if add_viscous_ground(&mut world) != VISCOUS_TERRAIN_BLOCK_COUNT {
            return Err(TestkitError::Invariant(
                "viscous terrain did not add every block",
            ));
        }
        let body = world.spawn_body(viscous_body_desc())?;
        let vehicle = viscous_vehicle(body);
        vehicle.validate()?;
        Ok(Self {
            world,
            body,
            vehicle,
            step: 0,
            last_telemetry: VehicleTelemetry::default(),
            spawn_altitude_m: VISCOUS_START_ALTITUDE_M,
        })
    }

    /// Applies the selected tyre law, then one fixed step.
    ///
    /// There is no bench: the wheel suspension carries the body. The only
    /// forces are the measured spring/damper normal forces and the tyre drag,
    /// both applied at the ray contact point.
    pub fn step_with(&mut self, model: &TyreModel) -> u32 {
        let telemetry = self.vehicle.step_with_tyre_model(
            &DriveInput::default(),
            &mut self.world,
            FIXED_DT,
            model,
        );
        let advanced = self.world.advance(FIXED_DT);
        self.last_telemetry = telemetry;
        self.step += 1;
        advanced
    }

    /// One sample of the current state.
    pub fn sample(&self) -> ViscousSample {
        let state = self.world.state(self.body);
        let contacts: Vec<_> = self
            .last_telemetry
            .wheel_contacts
            .iter()
            .filter(|contact| contact.contact)
            .collect();
        ViscousSample {
            step: self.step,
            t_s: self.world.time(),
            x_m: state.map_or(f64::NAN, |state| state.translation.x),
            y_m: state.map_or(f64::NAN, |state| state.translation.y),
            z_m: state.map_or(f64::NAN, |state| state.translation.z),
            speed_m_s: state.map_or(f64::NAN, |state| state.linear_velocity.dot(BODY_FORWARD)),
            lateral_speed_m_s: state
                .map_or(f64::NAN, |state| state.linear_velocity.dot(BODY_RIGHT)),
            contacts: contacts.len(),
            normal_force_n: if contacts.is_empty() {
                0.0
            } else {
                contacts.iter().map(|contact| contact.normal_force).sum()
            },
            max_compression_m: contacts
                .iter()
                .map(|contact| contact.compression)
                .fold(0.0_f64, f64::max),
            mean_compression_m: if contacts.is_empty() {
                0.0
            } else {
                contacts
                    .iter()
                    .map(|contact| contact.compression)
                    .sum::<f64>()
                    / contacts.len() as f64
            },
        }
    }

    /// True when the body state and the last telemetry are finite.
    pub fn finite(&self) -> bool {
        let state_ok = self.world.state(self.body).is_some_and(|state| {
            state.translation.is_finite()
                && state.rotation.is_finite()
                && state.linear_velocity.is_finite()
                && state.angular_velocity.is_finite()
        });
        state_ok && telemetry_finite(&self.last_telemetry)
    }

    /// Tilt of the body's up axis from world up, in degrees.
    pub fn tilt_deg(&self) -> f64 {
        self.world.state(self.body).map_or(f64::NAN, |state| {
            (state.rotation * DVec3::Y)
                .dot(DVec3::Y)
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees()
        })
    }

    /// Runs 60 steps with `model`, sampling every five steps.
    pub fn run_profile(&mut self, model: &TyreModel) -> ViscousRunResult {
        let started = Instant::now();
        let mut samples =
            Vec::with_capacity(VISCOUS_SCENARIO_STEPS / VISCOUS_SAMPLE_EVERY_STEPS + 1);
        samples.push(self.sample());
        let mut metrics = ViscousMetrics::new();
        metrics.observe(self);

        for _ in 0..VISCOUS_SCENARIO_STEPS {
            let advanced = self.step_with(model);
            debug_assert_eq!(advanced, 1, "advance must run exactly one fixed step");
            metrics.observe(self);
            if self.step.is_multiple_of(VISCOUS_SAMPLE_EVERY_STEPS) {
                samples.push(self.sample());
            }
        }

        let wall_time_ms = started.elapsed().as_secs_f64() * 1000.0;
        let final_mean_compression_m = self.sample().mean_compression_m;
        let summary = ViscousRunSummary {
            steps: self.step,
            initial_speed_m_s: VISCOUS_INITIAL_SPEED_M_S,
            final_speed_m_s: self
                .world
                .state(self.body)
                .map_or(f64::NAN, |state| state.linear_velocity.dot(BODY_FORWARD)),
            final_lateral_speed_m_s: self
                .world
                .state(self.body)
                .map_or(f64::NAN, |state| state.linear_velocity.dot(BODY_RIGHT)),
            max_abs_lateral_speed_m_s: metrics.max_abs_lateral_speed_m_s,
            min_contacts: if metrics.min_contacts == usize::MAX {
                0
            } else {
                metrics.min_contacts
            },
            max_contacts: metrics.max_contacts,
            max_abs_ride_height_drift_m: metrics.max_abs_ride_height_drift_m,
            final_mean_compression_m,
            mean_compression_m: if metrics.compression_observations == 0 {
                f64::NAN
            } else {
                metrics.compression_sum / metrics.compression_observations as f64
            },
            max_tilt_deg: metrics.max_tilt_deg,
            non_finite_observations: metrics.non_finite_observations,
            build_profile: crate::build_profile().to_owned(),
            wall_time_ms,
            step_cost_us: wall_time_ms * 1000.0 / VISCOUS_SCENARIO_STEPS as f64,
        };
        ViscousRunResult { samples, summary }
    }
}

fn telemetry_finite(telemetry: &VehicleTelemetry) -> bool {
    telemetry.engine_rpm.is_finite()
        && telemetry.speed.is_finite()
        && telemetry.longitudinal_accel.is_finite()
        && telemetry.lateral_accel.is_finite()
        && telemetry.slip_ratio.is_finite()
        && telemetry.wheel_contacts.iter().all(|contact| {
            contact.compression.is_finite()
                && contact.normal_force.is_finite()
                && contact.friction_force.is_finite()
        })
}

struct ViscousMetrics {
    max_abs_lateral_speed_m_s: f64,
    min_contacts: usize,
    max_contacts: usize,
    max_abs_ride_height_drift_m: f64,
    compression_sum: f64,
    compression_observations: usize,
    max_tilt_deg: f64,
    non_finite_observations: usize,
}

impl ViscousMetrics {
    fn new() -> Self {
        Self {
            max_abs_lateral_speed_m_s: 0.0,
            min_contacts: usize::MAX,
            max_contacts: 0,
            max_abs_ride_height_drift_m: 0.0,
            compression_sum: 0.0,
            compression_observations: 0,
            max_tilt_deg: 0.0,
            non_finite_observations: 0,
        }
    }

    fn observe(&mut self, run: &ViscousRollRun) {
        if !run.finite() {
            self.non_finite_observations += 1;
            return;
        }
        let Some(state) = run.world.state(run.body) else {
            self.non_finite_observations += 1;
            return;
        };
        let lateral = state.linear_velocity.dot(BODY_RIGHT);
        self.max_abs_lateral_speed_m_s = self.max_abs_lateral_speed_m_s.max(lateral.abs());
        // Step 0 has no telemetry yet; counting its empty contact list would
        // make the minimum spuriously zero.
        if run.step > 0 {
            let mut contacts = 0usize;
            let mut compression_sum = 0.0;
            for contact in &run.last_telemetry.wheel_contacts {
                if contact.contact {
                    contacts += 1;
                    compression_sum += contact.compression;
                }
            }
            self.min_contacts = self.min_contacts.min(contacts);
            self.max_contacts = self.max_contacts.max(contacts);
            if contacts > 0 {
                self.compression_sum += compression_sum / contacts as f64;
                self.compression_observations += 1;
            }
        }
        self.max_abs_ride_height_drift_m = self
            .max_abs_ride_height_drift_m
            .max((state.translation.y - run.spawn_altitude_m).abs());
        self.max_tilt_deg = self.max_tilt_deg.max(run.tilt_deg());
    }
}

/// Constant inputs of the sail report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SailThrustConstants {
    /// Fixed step, in seconds.
    pub dt_s: f64,
    /// Scenario length, in steps.
    pub scenario_steps: usize,
    /// Sample interval, in steps.
    pub sample_every_steps: usize,
    /// Gravity vector, in m/s².
    pub gravity_m_s2: [f64; 3],
    /// Air density, in kg/m³.
    pub air_density_kg_m3: f64,
    /// Body density, in kg/m³.
    pub body_density_kg_m3: f64,
    /// Body mass, in kg.
    pub body_mass_kg: f64,
    /// Body side, in metres.
    pub body_side_m: f64,
    /// Propeller count.
    pub propeller_count: usize,
    /// Hub positions, body-local, in metres.
    pub hub_positions_m: Vec<[f64; 3]>,
    /// Thrust axis, body-local.
    pub axis: [f64; 3],
    /// Sails per propeller.
    pub sails_per_propeller: u32,
    /// Shaft speed, in RPM.
    pub rpm: f64,
    /// Shaft speed, in rad/s.
    pub omega_rad_s: f64,
    /// Air density multiplier handed to the measured law.
    pub air_density_ratio: f64,
    /// Measured thrust coefficient.
    pub thrust_coeff: f64,
    /// Measured angular-velocity exponent.
    pub omega_exponent: f64,
    /// Measured sail-count exponent.
    pub sail_exponent: f64,
    /// Body linear damping, in 1/s.
    pub linear_damping_1_s: f64,
    /// Sable's measured linear damping, disabled in this scenario, in 1/s.
    pub sable_linear_damping_1_s: f64,
    /// Spawn altitude, in metres.
    pub start_altitude_m: f64,
    /// Relative acceleration tolerance.
    pub acceleration_tolerance: f64,
    /// Relative tolerance of the zero-RPM control.
    pub control_tolerance: f64,
    /// Maximum horizontal offset, in metres.
    pub max_horizontal_offset_m: f64,
    /// Maximum tilt, in degrees.
    pub max_tilt_deg: f64,
}

/// Full `sail_thrust.json` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SailThrustReport {
    /// Report schema version.
    pub schema: u32,
    /// Scenario name.
    pub scenario: String,
    /// Environment used.
    pub environment: EnvironmentReport,
    /// Constant inputs.
    pub constants: SailThrustConstants,
    /// Samples every five steps, plus t = 0.
    pub samples: Vec<SailThrustSample>,
    /// Measured summary.
    pub summary: SailThrustSummary,
    /// Zero-RPM negative control (same geometry, no thrust).
    pub control: SailThrustSummary,
    /// Two fresh worlds stepped identically.
    pub determinism: DeterminismEntry,
    /// Every check.
    pub checks: Vec<Check>,
    /// Aggregate verdict.
    pub verdict: Verdict,
}

/// Runs the sail scenario twice in fresh worlds and compares snapshots.
pub fn sail_determinism_entry() -> Result<DeterminismEntry, TestkitError> {
    let mut first = SailThrustRun::new(SAIL_RPM)?;
    let first_result = first.run_profile();
    let mut second = SailThrustRun::new(SAIL_RPM)?;
    let second_result = second.run_profile();
    let first_json = serde_json::to_string(&first.world.snapshot())?;
    let second_json = serde_json::to_string(&second.world.snapshot())?;
    Ok(DeterminismEntry::new(
        "sail_thrust",
        first_result.summary.steps,
        second_result.summary.steps,
        &first_json,
        &second_json,
    ))
}

/// Evaluates the sail checks against the measured run and its control.
pub fn evaluate_sail(
    summary: &SailThrustSummary,
    control: &SailThrustSummary,
    determinism: &DeterminismEntry,
) -> Vec<Check> {
    vec![
        Check::new(
            "sail_total_upward_thrust",
            summary.total_thrust_n,
            CheckOp::Gt,
            1_000.0,
        ),
        Check::new(
            "sail_vertical_acceleration_error",
            summary.relative_acceleration_error,
            CheckOp::Lt,
            SAIL_ACCELERATION_TOLERANCE,
        ),
        Check::new(
            "sail_net_vertical_acceleration",
            summary.measured_vertical_accel_m_s2,
            CheckOp::Gt,
            0.0,
        ),
        Check::new(
            "sail_horizontal_offset",
            summary.max_abs_x_m.max(summary.max_abs_z_m),
            CheckOp::Lt,
            SAIL_MAX_HORIZONTAL_OFFSET_M,
        ),
        Check::new(
            "sail_tilt",
            summary.max_tilt_deg,
            CheckOp::Lt,
            SAIL_MAX_TILT_DEG,
        ),
        Check::new(
            "sail_non_finite_observations",
            summary.non_finite_observations as f64,
            CheckOp::Le,
            0.0,
        ),
        Check::new(
            "sail_body_distance",
            summary.max_body_distance_m,
            CheckOp::Lt,
            MAX_BODY_DISTANCE_M,
        ),
        Check::new(
            "sail_deterministic",
            if determinism.byte_identical { 1.0 } else { 0.0 },
            CheckOp::Ge,
            1.0,
        ),
        Check::new(
            "control_fall_acceleration_error",
            control.relative_acceleration_error,
            CheckOp::Lt,
            SAIL_CONTROL_TOLERANCE,
        ),
        Check::new(
            "control_falls",
            control.measured_vertical_accel_m_s2,
            CheckOp::Lt,
            0.0,
        ),
    ]
}

/// Builds `sail_thrust.json`.
pub fn build_sail_thrust_report() -> Result<SailThrustReport, TestkitError> {
    let mut run = SailThrustRun::new(SAIL_RPM)?;
    let result = run.run_profile();
    let mut control = SailThrustRun::new(0.0)?;
    let control_result = control.run_profile();
    let determinism = sail_determinism_entry()?;
    let checks = evaluate_sail(&result.summary, &control_result.summary, &determinism);
    let verdict = Verdict::from_checks(&checks);

    Ok(SailThrustReport {
        schema: SCHEMA_VERSION,
        scenario: "sail_thrust".to_owned(),
        environment: EnvironmentReport {
            gravity_m_s2: [0.0, -SABLE_GRAVITY_M_S2, 0.0],
            air_density_kg_m3: SABLE_AIR_DENSITY_KG_M3,
            fluid: false,
        },
        constants: SailThrustConstants {
            dt_s: FIXED_DT,
            scenario_steps: SAIL_SCENARIO_STEPS,
            sample_every_steps: SAIL_SAMPLE_EVERY_STEPS,
            gravity_m_s2: [0.0, -SABLE_GRAVITY_M_S2, 0.0],
            air_density_kg_m3: SABLE_AIR_DENSITY_KG_M3,
            body_density_kg_m3: SAIL_BODY_DENSITY_KG_M3,
            body_mass_kg: SAIL_BODY_MASS_KG,
            body_side_m: SAIL_BODY_SIDE_M,
            propeller_count: SAIL_PROPELLER_COUNT,
            hub_positions_m: SAIL_HUB_POSITIONS
                .iter()
                .map(|hub| hub.to_array())
                .collect(),
            axis: SAIL_AXIS.to_array(),
            sails_per_propeller: SAIL_COUNT_PER_PROPELLER,
            rpm: SAIL_RPM,
            omega_rad_s: sail_omega_rad_s(),
            air_density_ratio: SAIL_AIR_DENSITY_RATIO,
            thrust_coeff: aeronautics_core::SAIL_THRUST_COEFF,
            omega_exponent: aeronautics_core::SAIL_OMEGA_EXPONENT,
            sail_exponent: aeronautics_core::SAIL_EXPONENT,
            linear_damping_1_s: SAIL_LINEAR_DAMPING_1_S,
            sable_linear_damping_1_s: SABLE_LINEAR_DAMPING_PER_S,
            start_altitude_m: SAIL_START_ALTITUDE_M,
            acceleration_tolerance: SAIL_ACCELERATION_TOLERANCE,
            control_tolerance: SAIL_CONTROL_TOLERANCE,
            max_horizontal_offset_m: SAIL_MAX_HORIZONTAL_OFFSET_M,
            max_tilt_deg: SAIL_MAX_TILT_DEG,
        },
        samples: result.samples,
        summary: result.summary,
        control: control_result.summary,
        determinism,
        checks,
        verdict,
    })
}

// ── Viscous roll ────────────────────────────────────────────────────────

/// Constant inputs of the viscous report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViscousConstants {
    /// Fixed step, in seconds.
    pub dt_s: f64,
    /// Scenario length, in steps.
    pub scenario_steps: usize,
    /// Sample interval, in steps.
    pub sample_every_steps: usize,
    /// Gravity vector, in m/s².
    pub gravity_m_s2: [f64; 3],
    /// Terrain side, in blocks.
    pub terrain_side_blocks: i32,
    /// Terrain block count.
    pub terrain_block_count: usize,
    /// Terrain layer, in blocks.
    pub terrain_block_y: i32,
    /// Stone density in the numeric Sable scale, in kg/m³.
    pub body_density_kg_m3: f64,
    /// Platform mass, in numeric kg.
    pub body_mass_kg: f64,
    /// Platform side, in blocks.
    pub platform_side_blocks: i32,
    /// Platform thickness, in blocks.
    pub platform_thickness_blocks: i32,
    /// Platform block count.
    pub platform_block_count: usize,
    /// Wheel mounts, body-local, in metres.
    pub wheel_mounts_m: Vec<[f64; 3]>,
    /// Wheel count.
    pub wheel_count: usize,
    /// Tyre name (`standard`).
    pub tyre: String,
    /// Tyre radius, in metres.
    pub tyre_radius_m: f64,
    /// Measured ride height at full extension, in metres.
    pub ride_height_m: f64,
    /// Suspension extension carried by the wheel, in metres.
    pub suspension_rest_m: f64,
    /// Suspension strength.
    pub scroll_value: i32,
    /// Spring rate per wheel, in N/m.
    pub suspension_stiffness_n_m: f64,
    /// Damper rate per wheel, in N·s/m.
    pub suspension_damping_n_s_m: f64,
    /// Wheel Coulomb coefficient (zero: the Java tyre has none).
    pub wheel_friction: f64,
    /// Measured rolling drag, in 1/s.
    pub rolling_lambda_1_s: f64,
    /// Measured lateral drag, in 1/s.
    pub lateral_lambda_1_s: f64,
    /// Initial forward speed, in m/s.
    pub initial_speed_m_s: f64,
    /// Spawn position, in metres.
    pub start_position_m: [f64; 3],
    /// Contact guard below full extension, in metres.
    pub contact_preload_m: f64,
    /// Angular damping of the body, in 1/s.
    pub angular_damping_1_s: f64,
    /// Static compression `m·g/(4k)`, in metres.
    pub static_compression_m: f64,
    /// Relative tolerance on the static compression.
    pub compression_tolerance: f64,
    /// Exact continuous prediction, in m/s.
    pub exact_final_speed_m_s: f64,
    /// Discrete 60-step prediction, in m/s.
    pub discrete_final_speed_m_s: f64,
    /// Relative tolerance against the exact prediction.
    pub final_speed_tolerance: f64,
    /// Lateral-speed tolerance, in m/s.
    pub lateral_tolerance_m_s: f64,
    /// Ride-height drift tolerance, in metres.
    pub max_ride_drift_m: f64,
    /// Tilt tolerance, in degrees.
    pub max_tilt_deg: f64,
    /// Minimum Coulomb-control final speed, in m/s.
    pub coulomb_min_final_speed_m_s: f64,
}

/// Combined summary of the viscous run and the Coulomb control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViscousRollSummary {
    /// `TyreModel::Viscous { λ_roll = 0.880, λ_lat = 7.624 }`.
    pub viscous: ViscousRunSummary,
    /// `Vehicle::step`, the unchanged Coulomb default.
    pub coulomb: ViscousRunSummary,
    /// `|v_measured − v_exact| / v_exact`.
    pub relative_final_speed_error: f64,
    /// `v_coulomb − v_viscous`, in m/s.
    pub speed_gap_m_s: f64,
}

/// Full `viscous_roll.json` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViscousRollReport {
    /// Report schema version.
    pub schema: u32,
    /// Scenario name.
    pub scenario: String,
    /// Environment used.
    pub environment: EnvironmentReport,
    /// Constant inputs.
    pub constants: ViscousConstants,
    /// Samples every five steps, plus t = 0.
    pub samples: Vec<ViscousSample>,
    /// Measured summary, viscous run and Coulomb control.
    pub summary: ViscousRollSummary,
    /// Every check.
    pub checks: Vec<Check>,
    /// Aggregate verdict.
    pub verdict: Verdict,
}

/// Evaluates the viscous checks.
pub fn evaluate_viscous(summary: &ViscousRollSummary) -> Vec<Check> {
    vec![
        Check::new(
            "viscous_final_speed_error",
            summary.relative_final_speed_error,
            CheckOp::Lt,
            VISCOUS_FINAL_SPEED_TOLERANCE,
        ),
        Check::new(
            "viscous_final_speed",
            summary.viscous.final_speed_m_s,
            CheckOp::Gt,
            0.0,
        ),
        Check::new(
            "viscous_speed_drop",
            summary.viscous.initial_speed_m_s - summary.viscous.final_speed_m_s,
            CheckOp::Gt,
            5.0,
        ),
        Check::new(
            "viscous_lateral_speed",
            summary.viscous.max_abs_lateral_speed_m_s,
            CheckOp::Lt,
            VISCOUS_LATERAL_TOLERANCE_M_S,
        ),
        Check::new(
            "viscous_contacts",
            summary.viscous.min_contacts as f64,
            CheckOp::Ge,
            4.0,
        ),
        Check::new(
            "viscous_static_compression_error",
            (summary.viscous.mean_compression_m - viscous_static_compression_m()).abs()
                / viscous_static_compression_m(),
            CheckOp::Lt,
            VISCOUS_COMPRESSION_TOLERANCE,
        ),
        Check::new(
            "viscous_ride_height_drift",
            summary.viscous.max_abs_ride_height_drift_m,
            CheckOp::Lt,
            VISCOUS_MAX_RIDE_DRIFT_M,
        ),
        Check::new(
            "viscous_tilt",
            summary.viscous.max_tilt_deg,
            CheckOp::Lt,
            VISCOUS_MAX_TILT_DEG,
        ),
        Check::new(
            "viscous_non_finite_observations",
            summary.viscous.non_finite_observations as f64,
            CheckOp::Le,
            0.0,
        ),
        Check::new(
            "coulomb_control_final_speed",
            summary.coulomb.final_speed_m_s,
            CheckOp::Gt,
            VISCOUS_COULOMB_MIN_FINAL_SPEED_M_S,
        ),
        Check::new(
            "coulomb_control_above_viscous",
            summary.speed_gap_m_s,
            CheckOp::Gt,
            5.0,
        ),
    ]
}

/// Builds `viscous_roll.json`, running the viscous model and the control.
pub fn build_viscous_roll_report() -> Result<ViscousRollReport, TestkitError> {
    let mut viscous_run = ViscousRollRun::new()?;
    let viscous_result = viscous_run.run_profile(&TyreModel::measured());
    let mut coulomb_run = ViscousRollRun::new()?;
    let coulomb_result = coulomb_run.run_profile(&TyreModel::Coulomb);

    let exact = viscous_exact_final_speed_m_s();
    let relative_final_speed_error = (viscous_result.summary.final_speed_m_s - exact).abs() / exact;
    let speed_gap = coulomb_result.summary.final_speed_m_s - viscous_result.summary.final_speed_m_s;
    let summary = ViscousRollSummary {
        viscous: viscous_result.summary,
        coulomb: coulomb_result.summary,
        relative_final_speed_error,
        speed_gap_m_s: speed_gap,
    };
    let checks = evaluate_viscous(&summary);
    let verdict = Verdict::from_checks(&checks);

    let wheel = Wheel::from_scroll_value(
        VISCOUS_WHEEL_MOUNTS[0],
        VISCOUS_SCROLL_VALUE,
        Tyre::Standard,
    );
    Ok(ViscousRollReport {
        schema: SCHEMA_VERSION,
        scenario: "viscous_roll".to_owned(),
        environment: EnvironmentReport {
            gravity_m_s2: [0.0, -SABLE_GRAVITY_M_S2, 0.0],
            air_density_kg_m3: SABLE_AIR_DENSITY_KG_M3,
            fluid: false,
        },
        constants: ViscousConstants {
            dt_s: FIXED_DT,
            scenario_steps: VISCOUS_SCENARIO_STEPS,
            sample_every_steps: VISCOUS_SAMPLE_EVERY_STEPS,
            gravity_m_s2: [0.0, -SABLE_GRAVITY_M_S2, 0.0],
            terrain_side_blocks: VISCOUS_TERRAIN_SIDE_BLOCKS,
            terrain_block_count: VISCOUS_TERRAIN_BLOCK_COUNT,
            terrain_block_y: VISCOUS_TERRAIN_BLOCK_Y,
            body_density_kg_m3: VISCOUS_BODY_DENSITY_KG_M3,
            body_mass_kg: VISCOUS_BODY_MASS_KG,
            platform_side_blocks: VISCOUS_PLATFORM_SIDE_BLOCKS,
            platform_thickness_blocks: VISCOUS_PLATFORM_THICKNESS_BLOCKS,
            platform_block_count: VISCOUS_PLATFORM_BLOCK_COUNT,
            wheel_mounts_m: VISCOUS_WHEEL_MOUNTS
                .iter()
                .map(|mount| mount.to_array())
                .collect(),
            wheel_count: VISCOUS_WHEEL_MOUNTS.len(),
            tyre: "standard".to_owned(),
            tyre_radius_m: wheel.radius,
            ride_height_m: VISCOUS_RIDE_HEIGHT_M,
            suspension_rest_m: wheel.suspension_rest,
            scroll_value: VISCOUS_SCROLL_VALUE,
            suspension_stiffness_n_m: wheel.stiffness,
            suspension_damping_n_s_m: wheel.damping,
            wheel_friction: wheel.friction,
            rolling_lambda_1_s: offroad_core::ROLLING_DRAG_PER_S,
            lateral_lambda_1_s: offroad_core::LATERAL_DRAG_PER_S,
            initial_speed_m_s: VISCOUS_INITIAL_SPEED_M_S,
            start_position_m: [VISCOUS_START_X_M, VISCOUS_START_ALTITUDE_M, 0.0],
            contact_preload_m: VISCOUS_CONTACT_PRELOAD_M,
            angular_damping_1_s: VISCOUS_ANGULAR_DAMPING_1_S,
            static_compression_m: viscous_static_compression_m(),
            compression_tolerance: VISCOUS_COMPRESSION_TOLERANCE,
            exact_final_speed_m_s: exact,
            discrete_final_speed_m_s: viscous_discrete_final_speed_m_s(),
            final_speed_tolerance: VISCOUS_FINAL_SPEED_TOLERANCE,
            lateral_tolerance_m_s: VISCOUS_LATERAL_TOLERANCE_M_S,
            max_ride_drift_m: VISCOUS_MAX_RIDE_DRIFT_M,
            max_tilt_deg: VISCOUS_MAX_TILT_DEG,
            coulomb_min_final_speed_m_s: VISCOUS_COULOMB_MIN_FINAL_SPEED_M_S,
        },
        samples: viscous_result.samples,
        summary,
        checks,
        verdict,
    })
}
