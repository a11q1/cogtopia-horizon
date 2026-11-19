//! `hovercraft` scenario: Sable chassis + Simulated cargo constraint +
//! Aeronautics lift and thrust.
//!
//! # Geometry
//!
//! The chassis is a 2 × 1 × 2 m platform of four one-metre blocks at
//! [`PLATFORM_DENSITY_KG_M3`] = 120 kg/m³, i.e. **480 kg**. The body frame is
//! anchored on the minimum corner of block `(0,0,0)` (the Simulated
//! [`AssemblyPlan`] convention), so the centre of mass is at local
//! `(1.0, 0.5, 1.0)` and the platform spans local x/z `0..2`, y `0..1`.
//!
//! Four propellers on vertical `+Y` axes sit at the four top corners, symmetric
//! about the centre of mass. Two spin one way and two the other through
//! [`Propeller::with_spin`](aeronautics_core::Propeller::with_spin): thrust is
//! unaffected and the two positive and two negative reaction torques cancel, so
//! the chassis stays level (measured tilt 0.0°).
//!
//! Four wings use the same corner positions with normals `+Y`. In hover the
//! flow is vertical, the wings are past stall and produce no lift; they add a
//! small drag. The propellers carry the weight. This is deliberate: the
//! scenario proves the Aeronautics force path and the Simulated constraint,
//! not a wing-borne cruise.
//!
//! A 0.5 m cargo cube at 100 kg/m³ (**12.5 kg**) hangs below the platform
//! centre on a [`ConstraintSpec::fixed_at`] link with stiffness 10 000 (1/s²)
//! and damping 200 (1/s). The cargo keeps its 0.5 m collider, but the chassis
//! and cargo live on separate [`CollisionGroups`] layers that exclude each
//! other, so Rapier never builds the speculative contact pair that used to cost
//! ~3.0 ms per debug step. The constraint carries the cargo exactly as before:
//! the measured trajectory is bit-identical to the collider-less v0.1 body, and
//! the report records `cargo_collider_blocks = 1`. `CargoCollider` still exposes
//! the old collider-less variant and the unfiltered pair, for the regression
//! test that measures both costs.
//!
//! The Simulated solver's stiffness is an acceleration per metre, not a spring
//! constant in N/m: at 60 Hz the steady sag of a point-mass cargo is `g / k` =
//! 3.2 mm, and roughly 2.6 cm with the lever arm, scalar inertia and the
//! backward-Euler damping denominator of this cube. The 5 cm contract is
//! therefore met with margin, even though the same numbers read as N/m would
//! give ~14 cm.
//!
//! # Control
//!
//! A PD controller on the chassis centre of mass:
//!
//! ```text
//! a_cmd  = kp * (5 - y) - kd * v_y        kp = 1, kd = 2
//! throttle = sqrt(clamp(m_total * (32 + a_cmd) / T_max, 0, 1))
//! ```
//!
//! The square root is required because propeller thrust scales with throttle
//! squared (`T = Ct rho n^2 D^4`); a linear force-to-throttle mapping settles
//! at `g / kp` below the target instead of cancelling gravity.
//!
//! This is critically damped (`s² + 2s + 1`), so it reaches 5 m without
//! overshoot and holds it. The feed-forward mass includes the cargo, so the
//! steady constraint load does not create a static altitude error. Starting
//! from a 1 m body origin (1.5 m COM) it never needs full throttle: the
//! initial command is about 0.84. `docs/testkit-scenarios.md` describes a
//! two-second full-thrust climb, but a 0..1 throttle cannot both saturate for
//! two seconds and settle at 5 m by t = 10 s; the mission's PD requirement is
//! implemented instead. The measured throttle range is in the report.

use std::time::Instant;

use aeronautics_core::{AeroSurface, Aircraft, FlightInput, Propeller};
use cogtopia_physics_api::{
    BlockCollider, BodyDesc, BodyId, BodyKind, CollisionGroups, ForceSink, MassProperties,
    PhysicsWorld, WorldSnapshot,
};
use glam::{DMat3, DQuat, DVec3, IVec3};
use sable_core::SableWorld;
use simulated_core::{Assembly, AssemblyPlan, ConstraintId, ConstraintSpec};

use crate::error::TestkitError;
use crate::report::{
    BodyDivergence, Check, CheckOp, ControllerReport, DeterminismEntry, EnvironmentReport,
    SCHEMA_VERSION, SnapshotCheckReport, Verdict,
};
use crate::{FIXED_DT, MAX_BODY_DISTANCE_M, SNAPSHOT_STEP, TestEnvironment, new_world};

/// Block density of the hovercraft platform, in kg/m³.
///
/// The MC-like engine default ([`sable_core::DEFAULT_DENSITY`]) is 1000 kg/m³
/// (a one-tonne block); the measured Java profile uses 2.0 in its own numeric
/// scale. 120 kg/m³ gives a 480 kg four-block platform, light enough for four
/// 0.75 m propellers.
pub const PLATFORM_DENSITY_KG_M3: f64 = 120.0;

/// The four platform blocks, in the Simulated plan's integer frame.
pub const PLATFORM_BLOCKS: [IVec3; 4] = [
    IVec3::new(0, 0, 0),
    IVec3::new(1, 0, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(1, 0, 1),
];

/// Platform mass: four 1 m³ blocks at 120 kg/m³.
pub const PLATFORM_MASS_KG: f64 = 480.0;

/// Cargo cube side, in metres.
pub const CARGO_SIDE_M: f64 = 0.5;

/// Cargo density, in kg/m³.
pub const CARGO_DENSITY_KG_M3: f64 = 100.0;

/// Cargo mass: 0.5³ m³ at 100 kg/m³.
pub const CARGO_MASS_KG: f64 = 12.5;

/// Chassis plus cargo: the mass the altitude controller feed-forward uses.
pub const TOTAL_MASS_KG: f64 = PLATFORM_MASS_KG + CARGO_MASS_KG;

/// Constraint position stiffness, in 1/s² (acceleration per metre of error).
pub const CONSTRAINT_STIFFNESS_1_S2: f64 = 10_000.0;

/// Constraint velocity damping, in 1/s.
pub const CONSTRAINT_DAMPING_1_S: f64 = 200.0;

/// Target altitude of the chassis centre of mass, in metres.
pub const TARGET_ALTITUDE_M: f64 = 5.0;

/// Spawn position of the chassis frame origin.
///
/// Local COM is `(1.0, 0.5, 1.0)`, so this puts the platform at world
/// x/z `-1..1`, y `1..2` and the initial COM at 1.5 m. No ground is added: the
/// scenario starts in free air and the controller lifts it to 5 m.
pub const START_ORIGIN: DVec3 = DVec3::new(-1.0, 1.0, -1.0);

/// Chassis-local cargo anchor: directly below the centre of mass.
pub const CHASSIS_ANCHOR: DVec3 = DVec3::new(1.0, 0.0, 1.0);

/// Cargo-local anchor: the centre of its top face.
pub const CARGO_ANCHOR: DVec3 = DVec3::new(0.0, 0.25, 0.0);

/// Cargo spawn position, chosen so both anchors coincide at t = 0.
pub const CARGO_START: DVec3 = DVec3::new(0.0, 0.75, 0.0);

/// Number of propellers.
pub const PROPELLER_COUNT: usize = 4;

/// Propeller radius, in metres (1.5 m diameter).
pub const PROPELLER_RADIUS_M: f64 = 0.75;

/// Shaft speed at full throttle, in RPM.
pub const PROPELLER_MAX_RPM: f64 = 6000.0;

/// Thrust coefficient, `T = Ct · rho · n² · D⁴`.
pub const PROPELLER_THRUST_COEFF: f64 = 0.1;

/// Torque coefficient magnitude, `Q = Cq · rho · n² · D⁵`.
pub const PROPELLER_TORQUE_COEFF: f64 = 0.002;

/// Propeller hubs, body-local, symmetric about the COM `(1, 0.5, 1)`.
const PROPELLER_HUBS: [DVec3; PROPELLER_COUNT] = [
    DVec3::new(0.25, 1.0, 0.25),
    DVec3::new(1.75, 1.0, 0.25),
    DVec3::new(0.25, 1.0, 1.75),
    DVec3::new(1.75, 1.0, 1.75),
];

/// Counter-rotation sign of each propeller; diagonal pairs rotate together, so
/// the net reaction torque about `+Y` is zero.
const PROPELLER_SPIN_SIGNS: [f64; PROPELLER_COUNT] = [1.0, -1.0, -1.0, 1.0];

/// Collision layer of the hovercraft chassis.
pub const CHASSIS_COLLISION_LAYER: u8 = 0;

/// Collision layer of the cargo.
pub const CARGO_COLLISION_LAYER: u8 = 1;

/// Which collider configuration the cargo body uses.
///
/// The shipped scenario is [`Self::Filtered`]. The other two exist so the
/// regression test can prove both halves of the v0.2 fix: the old collider-less
/// body and the slow speculative contact pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoCollider {
    /// Mass-only body, no collider: the v0.1 behaviour.
    None,
    /// 0.5 m collider on its own layer, filtered against the chassis.
    Filtered,
    /// 0.5 m collider with the backend's default groups: the pair Rapier used
    /// to keep, which costs ~3 ms per debug step.
    Unfiltered,
}

impl CargoCollider {
    /// Number of block colliders this variant gives the cargo.
    pub const fn block_count(self) -> usize {
        match self {
            Self::None => 0,
            Self::Filtered | Self::Unfiltered => 1,
        }
    }
}

/// Groups for a body that excludes the other end of the cargo link.
///
/// Terrain and every ungrouped body keep [`CollisionGroups::ALL`], so they still
/// collide with both layers.
pub const fn chassis_groups() -> CollisionGroups {
    CollisionGroups::layer(CHASSIS_COLLISION_LAYER).excluding_layer(CARGO_COLLISION_LAYER)
}

/// Mirror image of [`chassis_groups`] for the cargo.
pub const fn cargo_groups() -> CollisionGroups {
    CollisionGroups::layer(CARGO_COLLISION_LAYER).excluding_layer(CHASSIS_COLLISION_LAYER)
}

/// Number of lifting surfaces.
pub const WING_COUNT: usize = 4;

/// Reference area of each wing, in m².
pub const WING_AREA_M2: f64 = 1.2;

/// Wing lift slope, per radian.
pub const WING_LIFT_SLOPE_PER_RAD: f64 = 4.5;

/// Wing stall angle, in radians.
pub const WING_STALL_AOA_RAD: f64 = 0.26;

/// Wing profile drag coefficient at zero deflection.
pub const WING_DRAG_COEFF: f64 = 0.03;

/// Wing local height, just above the platform top.
const WING_LOCAL_Y: f64 = 1.05;

/// Proportional gain of the altitude controller, in 1/s².
pub const CONTROLLER_KP_1_S2: f64 = 1.0;

/// Derivative gain of the altitude controller, in 1/s.
pub const CONTROLLER_KD_1_S: f64 = 2.0;

/// Extra angular damping on the chassis, in 1/s.
///
/// A multicopter has rotor drag; without any attitude control this keeps the
/// symmetric body from slowly accumulating numerical yaw/pitch. It is small
/// enough not to mask the constraint or lift forces.
pub const HOVER_ANGULAR_DAMPING_1_S: f64 = 0.8;

/// Contract threshold: altitude at t = 10 s must exceed this, in metres.
pub const ALTITUDE_MIN_M: f64 = 3.0;

/// Contract threshold: vertical speed over the last window, in m/s.
pub const VERTICAL_SPEED_MAX_M_S: f64 = 1.0;

/// Contract window for the vertical-speed check: 2 s at 60 Hz.
pub const VERTICAL_SPEED_WINDOW_STEPS: usize = 120;

/// Contract threshold: cargo anchor gap, in metres.
pub const CARGO_GAP_MAX_M: f64 = 0.05;

/// Snapshot position tolerance, in metres.
pub const SNAPSHOT_POSITION_TOLERANCE_M: f64 = 0.01;

/// Snapshot velocity tolerance, in m/s.
pub const SNAPSHOT_VELOCITY_TOLERANCE_M_S: f64 = 0.05;

/// Contract scenario length: 10 s.
pub const SCENARIO_STEPS: usize = 600;

/// Sample interval: every 10 steps.
pub const SAMPLE_EVERY_STEPS: usize = 10;

/// Total thrust at full throttle, in newtons.
pub fn max_total_thrust_n() -> f64 {
    let revolutions_per_second = PROPELLER_MAX_RPM / 60.0;
    let diameter = 2.0 * PROPELLER_RADIUS_M;
    let diameter_4 = diameter * diameter * diameter * diameter;
    PROPELLER_THRUST_COEFF
        * crate::TEST_AIR_DENSITY
        * revolutions_per_second
        * revolutions_per_second
        * diameter_4
        * PROPELLER_COUNT as f64
}

/// PD altitude command, clamped to `0..=1`.
///
/// `mass_kg` is the total suspended mass (chassis plus cargo), so the
/// feed-forward cancels both weights. A non-finite state produces a `NaN`,
/// which [`FlightInput::sanitized`] turns into zero throttle.
pub fn altitude_throttle(
    altitude_m: f64,
    vertical_speed_m_s: f64,
    mass_kg: f64,
    max_thrust_n: f64,
) -> f64 {
    if !max_thrust_n.is_finite() || max_thrust_n <= 0.0 {
        return 0.0;
    }
    let commanded_accel = CONTROLLER_KP_1_S2 * (TARGET_ALTITUDE_M - altitude_m)
        - CONTROLLER_KD_1_S * vertical_speed_m_s;
    let force = mass_kg * (-crate::TEST_GRAVITY.y + commanded_accel);
    if !force.is_finite() {
        return 0.0;
    }
    // Propeller thrust is `T = Ct rho n^2 D^4`, and `n` is proportional to
    // throttle: thrust goes with throttle squared. The PD law computes a force,
    // so the command is the square root of the force fraction. A linear command
    // would settle at `g/kp` below the target (observed: -3.15 m) because the
    // feed-forward would under-thrust by the same square.
    let ratio = force / max_thrust_n;
    if ratio <= 0.0 {
        0.0
    } else {
        ratio.sqrt().min(1.0)
    }
}

/// One sampled state of the hovercraft, every ten steps.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HovercraftSample {
    /// Logical step.
    pub step: usize,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// Chassis centre-of-mass altitude, in metres.
    pub altitude_m: f64,
    /// Chassis COM vertical speed, in m/s.
    pub vertical_speed_m_s: f64,
    /// Throttle commanded by the PD controller, `0..=1`.
    pub throttle: f64,
    /// Distance between the two constraint anchors, in metres.
    pub cargo_gap_m: f64,
    /// Angle between the chassis up axis and world up, in degrees.
    pub tilt_deg: f64,
}

/// Measured summary of a hovercraft run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HovercraftSummary {
    /// Steps actually executed.
    pub steps: usize,
    /// COM altitude after the last step, in metres.
    pub final_altitude_m: f64,
    /// Highest COM altitude seen, in metres.
    pub max_altitude_m: f64,
    /// Largest `|v_y|` over the last 120 steps, in m/s.
    pub max_abs_vertical_speed_last_window_m_s: f64,
    /// Largest anchor gap over the whole run, in metres.
    pub max_cargo_gap_m: f64,
    /// Largest tilt from world up, in degrees.
    pub max_tilt_deg: f64,
    /// Largest body distance from the world origin, in metres.
    pub max_body_distance_m: f64,
    /// Steps with a non-finite body state.
    pub non_finite_observations: usize,
    /// Lowest commanded throttle.
    pub min_throttle: f64,
    /// Highest commanded throttle.
    pub max_throttle: f64,
    /// Compilation profile that produced the timings.
    pub build_profile: String,
    /// Wall-clock time of the run, in milliseconds.
    pub wall_time_ms: f64,
    /// Wall-clock time per logical step, in microseconds (debug build).
    pub step_cost_us: f64,
}

/// Result of [`HovercraftRun::run_profile`].
#[derive(Debug, Clone, PartialEq)]
pub struct HovercraftRunResult {
    /// Samples every ten steps.
    pub samples: Vec<HovercraftSample>,
    /// Measured summary.
    pub summary: HovercraftSummary,
}

/// Constant inputs recorded in the report.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HovercraftConstants {
    /// Fixed step, in seconds.
    pub dt_s: f64,
    /// Scenario length, in steps.
    pub scenario_steps: usize,
    /// Platform block density, in kg/m³.
    pub platform_density_kg_m3: f64,
    /// Platform block count.
    pub platform_blocks: usize,
    /// Platform mass, in kg.
    pub platform_mass_kg: f64,
    /// Cargo cube side, in metres.
    pub cargo_side_m: f64,
    /// Cargo density, in kg/m³.
    pub cargo_density_kg_m3: f64,
    /// Cargo mass, in kg.
    pub cargo_mass_kg: f64,
    /// Cargo collider blocks. One in this scenario, on a layer that excludes the
    /// chassis; see the module docs.
    pub cargo_collider_blocks: usize,
    /// Constraint stiffness, in 1/s².
    pub constraint_stiffness_1_s2: f64,
    /// Constraint damping, in 1/s.
    pub constraint_damping_1_s: f64,
    /// Propeller count.
    pub propeller_count: usize,
    /// Propeller radius, in metres.
    pub propeller_radius_m: f64,
    /// Full-throttle shaft speed, in RPM.
    pub propeller_max_rpm: f64,
    /// Thrust coefficient.
    pub propeller_thrust_coeff: f64,
    /// Torque coefficient magnitude.
    pub propeller_torque_coeff: f64,
    /// Full-throttle thrust of all four propellers, in newtons.
    pub max_total_thrust_n: f64,
    /// Wing count.
    pub wing_count: usize,
    /// Wing reference area, in m².
    pub wing_area_m2: f64,
    /// Wing lift slope, per radian.
    pub wing_lift_slope_per_rad: f64,
    /// Wing stall angle, in radians.
    pub wing_stall_aoa_rad: f64,
    /// Wing profile drag coefficient.
    pub wing_drag_coeff: f64,
    /// Chassis frame origin at spawn.
    pub start_origin_m: [f64; 3],
    /// Extra chassis angular damping, in 1/s.
    pub angular_damping_1_s: f64,
}

/// Contractual thresholds, unfiltered.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HovercraftThresholds {
    /// Minimum altitude at t = 10 s, in metres.
    pub altitude_min_m: f64,
    /// Maximum `|v_y|` over the last window, in m/s.
    pub vertical_speed_max_m_s: f64,
    /// Window length, in steps.
    pub vertical_speed_window_steps: usize,
    /// Maximum cargo anchor gap, in metres.
    pub cargo_gap_max_m: f64,
    /// Maximum body distance from the origin, in metres.
    pub max_body_distance_m: f64,
    /// Snapshot position tolerance, in metres.
    pub snapshot_position_max_m: f64,
    /// Snapshot velocity tolerance, in m/s.
    pub snapshot_velocity_max_m_s: f64,
}

/// Full `hovercraft.json` document.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HovercraftReport {
    /// Report schema version.
    pub schema: u32,
    /// Scenario name.
    pub scenario: String,
    /// Environment used.
    pub environment: EnvironmentReport,
    /// Constant inputs.
    pub constants: HovercraftConstants,
    /// Altitude controller configuration and observed throttle range.
    pub controller: ControllerReport,
    /// Contractual thresholds.
    pub thresholds: HovercraftThresholds,
    /// Samples every ten steps, plus t = 0 and the final step.
    pub samples: Vec<HovercraftSample>,
    /// Measured summary.
    pub summary: HovercraftSummary,
    /// Mid-run snapshot comparison.
    pub snapshot: SnapshotCheckReport,
    /// Every check, including the snapshot checks.
    pub checks: Vec<Check>,
    /// Aggregate verdict.
    pub verdict: Verdict,
}

/// A live hovercraft: world, bodies, aircraft descriptor, constraint assembly
/// and the logical step counter.
pub struct HovercraftRun {
    /// Sable world that owns the dynamics.
    pub world: SableWorld,
    /// Chassis body id.
    pub chassis: BodyId,
    /// Cargo body id.
    pub cargo: BodyId,
    /// Aeronautics descriptor rebuilt after a restore.
    pub aircraft: Aircraft,
    /// Simulated assembly with the cargo constraint.
    pub assembly: Assembly,
    /// Logical step counter (one `advance` per step).
    pub step: usize,
    /// Last commanded throttle, for sampling.
    pub last_throttle: f64,
}

impl HovercraftRun {
    /// Builds a fresh world with the shipped cargo configuration: a 0.5 m
    /// collider on a layer that excludes the chassis.
    pub fn new() -> Result<Self, TestkitError> {
        Self::new_with_cargo(CargoCollider::Filtered)
    }

    /// Builds a fresh world with propellers on `propeller_axis`.
    ///
    /// The inverted-axis variant exists for the negative control: a vertical
    /// propeller pointing down must fail the altitude threshold.
    pub fn new_with_axis(propeller_axis: DVec3) -> Result<Self, TestkitError> {
        Self::new_with(CargoCollider::Filtered, propeller_axis)
    }

    /// Builds a fresh world with an explicit cargo collider variant.
    ///
    /// [`CargoCollider::Filtered`] is the shipped scenario. The other variants
    /// exist for the trajectory and cost regression tests.
    pub fn new_with_cargo(cargo_collider: CargoCollider) -> Result<Self, TestkitError> {
        Self::new_with(cargo_collider, DVec3::Y)
    }

    fn new_with(
        cargo_collider: CargoCollider,
        propeller_axis: DVec3,
    ) -> Result<Self, TestkitError> {
        let mut world = new_world();
        let plan = platform_plan(START_ORIGIN);
        let mut desc = plan
            .to_body_desc(BodyKind::Dynamic)
            .ok_or(TestkitError::Invariant("platform plan has no mass"))?;
        desc.angular_damping = HOVER_ANGULAR_DAMPING_1_S;
        let chassis = world.spawn_body(desc)?;
        let cargo = world.spawn_body(cargo_desc(CARGO_START, cargo_collider))?;
        apply_collision_groups(&mut world, chassis, cargo, cargo_collider)?;

        let mut assembly = Assembly::new(plan, chassis);
        assembly.register_inertia(cargo, cargo_inertia_kg_m2());
        if !assembly.attach(hovercraft_constraint(chassis, cargo)) {
            return Err(TestkitError::Invariant("hovercraft constraint rejected"));
        }

        let aircraft = build_aircraft(chassis, propeller_axis);
        let altitude = world
            .centre_of_mass(chassis)
            .map_or(f64::NAN, |point| point.y);
        let last_throttle = altitude_throttle(altitude, 0.0, TOTAL_MASS_KG, max_total_thrust_n());

        Ok(Self {
            world,
            chassis,
            cargo,
            aircraft,
            assembly,
            step: 0,
            last_throttle,
        })
    }

    /// Rebuilds the descriptors around a restored world.
    ///
    /// The snapshot contains the body descriptors and ids, so the chassis and
    /// cargo keep their `BodyId`. The terrain is absent by contract; this
    /// scenario has no terrain. The constraint, aircraft and inertia
    /// registration are recreated with the same constants as [`Self::new`].
    ///
    /// Collision groups are runtime state and are **not** in `WorldSnapshot`,
    /// so the filter is reapplied after `restore`. Whether the cargo had a
    /// collider is read back from its descriptor (empty block list = collider
    /// removed).
    pub fn from_snapshot(snapshot: &WorldSnapshot) -> Result<Self, TestkitError> {
        let mut world = new_world();
        world.restore(snapshot)?;

        let chassis = snapshot
            .bodies
            .iter()
            .find(|body| body.desc.blocks.len() == PLATFORM_BLOCKS.len())
            .map(|body| body.id)
            .ok_or(TestkitError::Invariant(
                "snapshot has no hovercraft chassis",
            ))?;
        let cargo_body = snapshot
            .bodies
            .iter()
            .find(|body| body.id != chassis)
            .ok_or(TestkitError::Invariant("snapshot has no hovercraft cargo"))?;
        let cargo = cargo_body.id;
        let cargo_collider = if cargo_body.desc.blocks.is_empty() {
            CargoCollider::None
        } else {
            CargoCollider::Filtered
        };
        apply_collision_groups(&mut world, chassis, cargo, cargo_collider)?;

        let plan = platform_plan(START_ORIGIN);
        let mut assembly = Assembly::new(plan, chassis);
        assembly.register_inertia(cargo, cargo_inertia_kg_m2());
        if !assembly.attach(hovercraft_constraint(chassis, cargo)) {
            return Err(TestkitError::Invariant(
                "hovercraft constraint rejected after restore",
            ));
        }

        let aircraft = build_aircraft(chassis, DVec3::Y);
        let altitude = world
            .centre_of_mass(chassis)
            .map_or(f64::NAN, |point| point.y);
        let vertical_speed = world
            .state(chassis)
            .map_or(0.0, |state| state.linear_velocity.y);
        let last_throttle = altitude_throttle(
            altitude,
            vertical_speed,
            TOTAL_MASS_KG,
            max_total_thrust_n(),
        );
        let step = (snapshot.time / FIXED_DT).round() as usize;

        Ok(Self {
            world,
            chassis,
            cargo,
            aircraft,
            assembly,
            step,
            last_throttle,
        })
    }

    /// Runs one logical step: PD command, Aeronautics forces, Simulated
    /// constraint, then exactly one Sable fixed step.
    pub fn step(&mut self) -> u32 {
        let throttle = altitude_throttle(
            self.chassis_altitude(),
            self.chassis_vertical_speed(),
            TOTAL_MASS_KG,
            max_total_thrust_n(),
        );
        self.step_with_throttle(throttle)
    }

    /// Runs one logical step with a fixed throttle, bypassing the controller.
    ///
    /// This is the hook used by the zero-throttle negative control and by
    /// diagnostics. The input is sanitised by Aeronautics before use.
    pub fn step_with_throttle(&mut self, throttle: f64) -> u32 {
        let input = FlightInput::new(throttle, 0.0, 0.0, 0.0).sanitized();
        let environment = TestEnvironment;
        self.aircraft
            .step(&input, &environment, &mut self.world, FIXED_DT);
        self.assembly.step(&mut self.world, FIXED_DT);
        let advanced = self.world.advance(FIXED_DT);
        self.last_throttle = input.throttle;
        self.step += 1;
        advanced
    }

    /// Runs `steps` logical steps without collecting samples.
    pub fn run_steps(&mut self, steps: usize) {
        for _ in 0..steps {
            let advanced = self.step();
            debug_assert_eq!(advanced, 1, "advance must run exactly one fixed step");
        }
    }

    /// Runs `steps` logical steps, sampling every `sample_every` steps.
    ///
    /// Metrics are accumulated on every step, not only on sampled steps, so a
    /// one-step cargo-gap spike cannot hide between samples.
    pub fn run_profile(&mut self, steps: usize, sample_every: usize) -> HovercraftRunResult {
        let started = Instant::now();
        let mut samples = Vec::new();
        let mut metrics = Metrics::new();
        metrics.observe(self, false);
        if sample_every > 0 {
            samples.push(self.sample());
        }

        let window_start = steps.saturating_sub(VERTICAL_SPEED_WINDOW_STEPS);
        for _ in 0..steps {
            let advanced = self.step();
            debug_assert_eq!(advanced, 1, "advance must run exactly one fixed step");
            metrics.observe(self, self.step >= window_start);
            if sample_every > 0 && (self.step.is_multiple_of(sample_every) || self.step == steps) {
                samples.push(self.sample());
            }
        }

        let wall_time_ms = started.elapsed().as_secs_f64() * 1000.0;
        let step_cost_us = if steps == 0 {
            0.0
        } else {
            wall_time_ms * 1000.0 / steps as f64
        };
        let summary = HovercraftSummary {
            steps,
            final_altitude_m: self.chassis_altitude(),
            max_altitude_m: metrics.max_altitude_m,
            max_abs_vertical_speed_last_window_m_s: metrics.max_abs_vertical_speed_last_window_m_s,
            max_cargo_gap_m: metrics.max_cargo_gap_m,
            max_tilt_deg: metrics.max_tilt_deg,
            max_body_distance_m: metrics.max_body_distance_m,
            non_finite_observations: metrics.non_finite_observations,
            min_throttle: metrics.min_throttle,
            max_throttle: metrics.max_throttle,
            build_profile: crate::build_profile().to_owned(),
            wall_time_ms,
            step_cost_us,
        };
        HovercraftRunResult { samples, summary }
    }

    /// One sample of the current state.
    pub fn sample(&self) -> HovercraftSample {
        HovercraftSample {
            step: self.step,
            t_s: self.world.time(),
            altitude_m: self.chassis_altitude(),
            vertical_speed_m_s: self.chassis_vertical_speed(),
            throttle: self.last_throttle,
            cargo_gap_m: self.cargo_gap().unwrap_or(f64::NAN),
            tilt_deg: self.chassis_tilt_deg(),
        }
    }

    /// Chassis centre-of-mass altitude, in metres.
    pub fn chassis_altitude(&self) -> f64 {
        self.world
            .centre_of_mass(self.chassis)
            .map_or(f64::NAN, |point| point.y)
    }

    /// Chassis centre-of-mass vertical speed, in m/s.
    pub fn chassis_vertical_speed(&self) -> f64 {
        self.world
            .state(self.chassis)
            .map_or(f64::NAN, |state| state.linear_velocity.y)
    }

    /// Chassis tilt from world up, in degrees.
    pub fn chassis_tilt_deg(&self) -> f64 {
        let Some(state) = self.world.state(self.chassis) else {
            return f64::NAN;
        };
        let up = state.rotation * DVec3::Y;
        up.dot(DVec3::Y).clamp(-1.0, 1.0).acos().to_degrees()
    }

    /// Distance between the two constraint anchors, in metres.
    pub fn cargo_gap(&self) -> Option<f64> {
        let (chassis_translation, chassis_rotation) =
            self.world.body_world_transform(self.chassis)?;
        let (cargo_translation, cargo_rotation) = self.world.body_world_transform(self.cargo)?;
        let chassis_anchor = chassis_translation + chassis_rotation * CHASSIS_ANCHOR;
        let cargo_anchor = cargo_translation + cargo_rotation * CARGO_ANCHOR;
        Some((cargo_anchor - chassis_anchor).length())
    }

    /// True when every body state is finite.
    pub fn all_states_finite(&self) -> bool {
        self.world.body_ids().into_iter().all(|body| {
            self.world.state(body).is_some_and(|state| {
                state.translation.is_finite()
                    && state.rotation.is_finite()
                    && state.linear_velocity.is_finite()
                    && state.angular_velocity.is_finite()
                    && state.mass.is_finite()
            })
        })
    }

    /// Largest body distance from the world origin, in metres.
    pub fn max_body_distance_m(&self) -> f64 {
        self.world
            .body_ids()
            .into_iter()
            .filter_map(|body| self.world.state(body))
            .fold(0.0_f64, |maximum, state| {
                let distance = if state.translation.is_finite() {
                    state.translation.length()
                } else {
                    f64::INFINITY
                };
                maximum.max(distance)
            })
    }
}

fn platform_plan(translation: DVec3) -> AssemblyPlan {
    AssemblyPlan::from_blocks_with_density(
        IVec3::ZERO,
        &PLATFORM_BLOCKS,
        None,
        translation,
        DQuat::IDENTITY,
        PLATFORM_DENSITY_KG_M3,
    )
}

fn cargo_desc(translation: DVec3, collider: CargoCollider) -> BodyDesc {
    // The mass override keeps the exact v0.1 mass, centre of mass and inertia
    // (a solid 0.5 m cube) whether or not the collider is present. When a
    // collider exists, its density is documented but Sable sets it to zero
    // because the override supplies the mass.
    let blocks = match collider {
        CargoCollider::None => Vec::new(),
        CargoCollider::Filtered | CargoCollider::Unfiltered => vec![cargo_block()],
    };
    BodyDesc {
        kind: BodyKind::Dynamic,
        subworld: None,
        translation,
        rotation: DQuat::IDENTITY,
        linear_velocity: DVec3::ZERO,
        angular_velocity: DVec3::ZERO,
        blocks,
        mass_override: Some(MassProperties {
            mass: CARGO_MASS_KG,
            centre_of_mass: DVec3::ZERO,
            inertia: DMat3::IDENTITY * cargo_inertia_kg_m2(),
        }),
        linear_damping: 0.05,
        angular_damping: 0.2,
        gravity_scale: 1.0,
        ccd: true,
    }
}

/// The cargo's 0.5 m collider, centred on its body origin.
fn cargo_block() -> BlockCollider {
    let half = CARGO_SIDE_M * 0.5;
    BlockCollider {
        block: IVec3::ZERO,
        min: DVec3::splat(-half),
        max: DVec3::splat(half),
        friction: 0.6,
        restitution: 0.0,
        density: CARGO_DENSITY_KG_M3,
    }
}

/// Applies the chassis/cargo filter, when the cargo has a collider at all.
///
/// [`CargoCollider::Unfiltered`] deliberately does nothing: both bodies keep
/// [`CollisionGroups::ALL`], which is the slow pair the cost test measures.
fn apply_collision_groups(
    world: &mut SableWorld,
    chassis: BodyId,
    cargo: BodyId,
    collider: CargoCollider,
) -> Result<(), TestkitError> {
    if collider != CargoCollider::Filtered {
        return Ok(());
    }
    if !world.set_collision_groups(chassis, chassis_groups()) {
        return Err(TestkitError::Invariant(
            "chassis collision groups were not applied",
        ));
    }
    if !world.set_collision_groups(cargo, cargo_groups()) {
        return Err(TestkitError::Invariant(
            "cargo collision groups were not applied",
        ));
    }
    Ok(())
}

fn cargo_inertia_kg_m2() -> f64 {
    // Solid cube of side s: I = m s² / 6 about any axis through the COM.
    CARGO_MASS_KG * CARGO_SIDE_M * CARGO_SIDE_M / 6.0
}

fn hovercraft_constraint(chassis: BodyId, cargo: BodyId) -> ConstraintSpec {
    ConstraintSpec::fixed_at(
        ConstraintId(1),
        chassis,
        cargo,
        CHASSIS_ANCHOR,
        CARGO_ANCHOR,
    )
    .with_stiffness(CONSTRAINT_STIFFNESS_1_S2)
    .with_damping(CONSTRAINT_DAMPING_1_S)
}

fn build_aircraft(chassis: BodyId, propeller_axis: DVec3) -> Aircraft {
    let mut aircraft =
        Aircraft::new(chassis, TOTAL_MASS_KG).with_reference_area(WING_AREA_M2 * WING_COUNT as f64);

    for (index, hub) in PROPELLER_HUBS.iter().enumerate() {
        aircraft = aircraft.with_propeller(
            Propeller::new(
                *hub,
                propeller_axis,
                PROPELLER_RADIUS_M,
                PROPELLER_MAX_RPM,
                PROPELLER_THRUST_COEFF,
                PROPELLER_TORQUE_COEFF,
            )
            .with_spin(PROPELLER_SPIN_SIGNS[index]),
        );
        aircraft = aircraft.with_surface(AeroSurface::wing(
            DVec3::new(hub.x, WING_LOCAL_Y, hub.z),
            DVec3::Y,
            WING_AREA_M2,
            WING_LIFT_SLOPE_PER_RAD,
            WING_STALL_AOA_RAD,
            WING_DRAG_COEFF,
        ));
    }

    aircraft
}

struct Metrics {
    max_altitude_m: f64,
    max_abs_vertical_speed_last_window_m_s: f64,
    max_cargo_gap_m: f64,
    max_tilt_deg: f64,
    max_body_distance_m: f64,
    non_finite_observations: usize,
    min_throttle: f64,
    max_throttle: f64,
}

impl Metrics {
    fn new() -> Self {
        Self {
            max_altitude_m: f64::NEG_INFINITY,
            max_abs_vertical_speed_last_window_m_s: 0.0,
            max_cargo_gap_m: 0.0,
            max_tilt_deg: 0.0,
            max_body_distance_m: 0.0,
            non_finite_observations: 0,
            min_throttle: f64::INFINITY,
            max_throttle: f64::NEG_INFINITY,
        }
    }

    fn observe(&mut self, run: &HovercraftRun, in_window: bool) {
        if !run.all_states_finite() {
            self.non_finite_observations += 1;
        }

        let altitude = run.chassis_altitude();
        if altitude.is_finite() {
            self.max_altitude_m = self.max_altitude_m.max(altitude);
        } else {
            self.max_altitude_m = f64::INFINITY;
        }

        let vertical_speed = run.chassis_vertical_speed();
        if in_window {
            if vertical_speed.is_finite() {
                self.max_abs_vertical_speed_last_window_m_s = self
                    .max_abs_vertical_speed_last_window_m_s
                    .max(vertical_speed.abs());
            } else {
                self.max_abs_vertical_speed_last_window_m_s = f64::INFINITY;
            }
        }

        match run.cargo_gap() {
            Some(gap) if gap.is_finite() => {
                self.max_cargo_gap_m = self.max_cargo_gap_m.max(gap);
            }
            Some(_) => self.max_cargo_gap_m = f64::INFINITY,
            None => self.max_cargo_gap_m = f64::INFINITY,
        }

        let tilt = run.chassis_tilt_deg();
        if tilt.is_finite() {
            self.max_tilt_deg = self.max_tilt_deg.max(tilt);
        } else {
            self.max_tilt_deg = f64::INFINITY;
        }

        let distance = run.max_body_distance_m();
        if distance.is_finite() {
            self.max_body_distance_m = self.max_body_distance_m.max(distance);
        } else {
            self.max_body_distance_m = f64::INFINITY;
        }

        if run.last_throttle.is_finite() {
            self.min_throttle = self.min_throttle.min(run.last_throttle);
            self.max_throttle = self.max_throttle.max(run.last_throttle);
        }
    }
}

/// Evaluates the contractual hovercraft thresholds against `summary`.
pub fn evaluate(summary: &HovercraftSummary) -> Vec<Check> {
    vec![
        Check::new(
            "altitude_at_10s",
            summary.final_altitude_m,
            CheckOp::Gt,
            ALTITUDE_MIN_M,
        ),
        Check::new(
            "vertical_speed_last_2s",
            summary.max_abs_vertical_speed_last_window_m_s,
            CheckOp::Lt,
            VERTICAL_SPEED_MAX_M_S,
        ),
        Check::new(
            "cargo_constraint_gap",
            summary.max_cargo_gap_m,
            CheckOp::Lt,
            CARGO_GAP_MAX_M,
        ),
        Check::new(
            "non_finite_observations",
            summary.non_finite_observations as f64,
            CheckOp::Le,
            0.0,
        ),
        Check::new(
            "max_body_distance",
            summary.max_body_distance_m,
            CheckOp::Lt,
            MAX_BODY_DISTANCE_M,
        ),
    ]
}

/// Runs 240 steps uninterrupted, then 120 steps, snapshots to JSON, restores
/// into a fresh world and runs the same 120 steps again.
pub fn snapshot_continuation() -> Result<SnapshotCheckReport, TestkitError> {
    let mut baseline = HovercraftRun::new()?;
    baseline.run_steps(SNAPSHOT_STEP * 2);

    let mut run = HovercraftRun::new()?;
    run.run_steps(SNAPSHOT_STEP);
    let snapshot = run.world.snapshot();
    let json = serde_json::to_string(&snapshot)?;
    let decoded: WorldSnapshot = serde_json::from_str(&json)?;
    let mut restored = HovercraftRun::from_snapshot(&decoded)?;
    restored.run_steps(SNAPSHOT_STEP);

    let bodies = vec![
        divergence(
            "chassis",
            &baseline.world,
            &restored.world,
            baseline.chassis,
        )?,
        divergence("cargo", &baseline.world, &restored.world, baseline.cargo)?,
    ];
    Ok(SnapshotCheckReport::new(
        SNAPSHOT_STEP,
        json.len(),
        bodies,
        SNAPSHOT_POSITION_TOLERANCE_M,
        SNAPSHOT_VELOCITY_TOLERANCE_M_S,
        "Rapier's contact and warm-start caches are not part of WorldSnapshot, so exact equality is not expected. This scene has no Rapier contacts: both bodies are force-driven, so divergence comes from f32 round-off only.",
    ))
}

fn divergence(
    label: &str,
    baseline: &SableWorld,
    restored: &SableWorld,
    body: BodyId,
) -> Result<BodyDivergence, TestkitError> {
    let baseline_state = baseline
        .state(body)
        .ok_or(TestkitError::Invariant("baseline body missing"))?;
    let restored_state = restored
        .state(body)
        .ok_or(TestkitError::Invariant("restored body missing"))?;
    let baseline_com = baseline
        .centre_of_mass(body)
        .ok_or(TestkitError::Invariant("baseline centre of mass missing"))?;
    let restored_com = restored
        .centre_of_mass(body)
        .ok_or(TestkitError::Invariant("restored centre of mass missing"))?;
    Ok(BodyDivergence {
        body: label.to_owned(),
        position_error_m: (baseline_com - restored_com).length(),
        velocity_error_m_s: (baseline_state.linear_velocity - restored_state.linear_velocity)
            .length(),
    })
}

/// Runs one full determinism replay of the hovercraft.
pub fn determinism_entry(steps: usize) -> Result<DeterminismEntry, TestkitError> {
    let mut first = HovercraftRun::new()?;
    first.run_steps(steps);
    let mut second = HovercraftRun::new()?;
    second.run_steps(steps);
    let first_json = serde_json::to_string(&first.world.snapshot())?;
    let second_json = serde_json::to_string(&second.world.snapshot())?;
    Ok(DeterminismEntry::new(
        "hovercraft",
        steps,
        steps,
        &first_json,
        &second_json,
    ))
}

/// Measured cost and trajectory delta between the three cargo configurations.
///
/// Produced by [`measure_cargo_collider_variants`] in the running build
/// profile; the numbers are only comparable within one profile and one machine.
#[derive(Debug, Clone, PartialEq)]
pub struct CargoColliderMeasurement {
    /// Steps executed per variant.
    pub steps: usize,
    /// Debug step cost without a cargo collider, in microseconds.
    pub no_collider_step_us: f64,
    /// Debug step cost with the filtered 0.5 m collider, in microseconds.
    pub filtered_step_us: f64,
    /// Debug step cost with the unfiltered 0.5 m collider, in microseconds.
    pub unfiltered_step_us: f64,
    /// Largest centre-of-mass delta between the no-collider and filtered runs,
    /// in metres (chassis and cargo).
    pub max_com_delta_m: f64,
    /// Largest altitude delta over the sampled trajectory, in metres.
    pub max_altitude_delta_m: f64,
    /// Largest cargo-anchor-gap delta over the sampled trajectory, in metres.
    pub max_cargo_gap_delta_m: f64,
}

/// Runs the three cargo variants for `steps` steps each and measures their
/// cost and trajectory difference.
///
/// The comparison is between [`CargoCollider::None`] (the v0.1 body) and
/// [`CargoCollider::Filtered`] (the shipped v0.2 body). The unfiltered variant
/// is measured for the "before" number only.
pub fn measure_cargo_collider_variants(
    steps: usize,
) -> Result<CargoColliderMeasurement, TestkitError> {
    let mut measured = Vec::with_capacity(3);
    for collider in [
        CargoCollider::None,
        CargoCollider::Filtered,
        CargoCollider::Unfiltered,
    ] {
        let mut run = HovercraftRun::new_with_cargo(collider)?;
        let result = run.run_profile(steps, SAMPLE_EVERY_STEPS);
        let chassis_com = run
            .world
            .centre_of_mass(run.chassis)
            .ok_or(TestkitError::Invariant("chassis centre of mass missing"))?;
        let cargo_com = run
            .world
            .centre_of_mass(run.cargo)
            .ok_or(TestkitError::Invariant("cargo centre of mass missing"))?;
        measured.push((result, chassis_com, cargo_com));
    }

    let (no_collider, no_chassis_com, no_cargo_com) = &measured[0];
    let (filtered, filtered_chassis_com, filtered_cargo_com) = &measured[1];
    let (unfiltered, _, _) = &measured[2];

    let max_com_delta_m = (no_chassis_com - filtered_chassis_com)
        .length()
        .max((no_cargo_com - filtered_cargo_com).length());
    let mut max_altitude_delta_m: f64 = 0.0;
    let mut max_cargo_gap_delta_m: f64 = 0.0;
    for (none, filtered) in no_collider.samples.iter().zip(&filtered.samples) {
        max_altitude_delta_m =
            max_altitude_delta_m.max((none.altitude_m - filtered.altitude_m).abs());
        max_cargo_gap_delta_m =
            max_cargo_gap_delta_m.max((none.cargo_gap_m - filtered.cargo_gap_m).abs());
    }

    Ok(CargoColliderMeasurement {
        steps,
        no_collider_step_us: no_collider.summary.step_cost_us,
        filtered_step_us: filtered.summary.step_cost_us,
        unfiltered_step_us: unfiltered.summary.step_cost_us,
        max_com_delta_m,
        max_altitude_delta_m,
        max_cargo_gap_delta_m,
    })
}

/// Builds the `hovercraft.json` report, including the snapshot check.
pub fn build_report() -> Result<HovercraftReport, TestkitError> {
    let mut run = HovercraftRun::new()?;
    let result = run.run_profile(SCENARIO_STEPS, SAMPLE_EVERY_STEPS);
    let mut checks = evaluate(&result.summary);
    let snapshot = snapshot_continuation()?;
    checks.extend(snapshot.checks.iter().cloned());
    let verdict = Verdict::from_checks(&checks);

    let controller = ControllerReport {
        target_altitude_m: TARGET_ALTITUDE_M,
        kp_1_s2: CONTROLLER_KP_1_S2,
        kd_1_s: CONTROLLER_KD_1_S,
        total_mass_kg: TOTAL_MASS_KG,
        min_throttle: result.summary.min_throttle,
        max_throttle: result.summary.max_throttle,
    };

    Ok(HovercraftReport {
        schema: SCHEMA_VERSION,
        scenario: "hovercraft".to_owned(),
        environment: EnvironmentReport::new(),
        constants: HovercraftConstants {
            dt_s: FIXED_DT,
            scenario_steps: SCENARIO_STEPS,
            platform_density_kg_m3: PLATFORM_DENSITY_KG_M3,
            platform_blocks: PLATFORM_BLOCKS.len(),
            platform_mass_kg: PLATFORM_MASS_KG,
            cargo_side_m: CARGO_SIDE_M,
            cargo_density_kg_m3: CARGO_DENSITY_KG_M3,
            cargo_mass_kg: CARGO_MASS_KG,
            cargo_collider_blocks: CargoCollider::Filtered.block_count(),
            constraint_stiffness_1_s2: CONSTRAINT_STIFFNESS_1_S2,
            constraint_damping_1_s: CONSTRAINT_DAMPING_1_S,
            propeller_count: PROPELLER_COUNT,
            propeller_radius_m: PROPELLER_RADIUS_M,
            propeller_max_rpm: PROPELLER_MAX_RPM,
            propeller_thrust_coeff: PROPELLER_THRUST_COEFF,
            propeller_torque_coeff: PROPELLER_TORQUE_COEFF,
            max_total_thrust_n: max_total_thrust_n(),
            wing_count: WING_COUNT,
            wing_area_m2: WING_AREA_M2,
            wing_lift_slope_per_rad: WING_LIFT_SLOPE_PER_RAD,
            wing_stall_aoa_rad: WING_STALL_AOA_RAD,
            wing_drag_coeff: WING_DRAG_COEFF,
            start_origin_m: START_ORIGIN.to_array(),
            angular_damping_1_s: HOVER_ANGULAR_DAMPING_1_S,
        },
        controller,
        thresholds: HovercraftThresholds {
            altitude_min_m: ALTITUDE_MIN_M,
            vertical_speed_max_m_s: VERTICAL_SPEED_MAX_M_S,
            vertical_speed_window_steps: VERTICAL_SPEED_WINDOW_STEPS,
            cargo_gap_max_m: CARGO_GAP_MAX_M,
            max_body_distance_m: MAX_BODY_DISTANCE_M,
            snapshot_position_max_m: SNAPSHOT_POSITION_TOLERANCE_M,
            snapshot_velocity_max_m_s: SNAPSHOT_VELOCITY_TOLERANCE_M_S,
        },
        samples: result.samples,
        summary: result.summary,
        snapshot,
        checks,
        verdict,
    })
}
