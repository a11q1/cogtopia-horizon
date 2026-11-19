//! `hinge_servo` scenario: a real articulated Sable rig driven by a
//! [`HingeMotor`](simulated_core::HingeMotor).
//!
//! # Why a second rig
//!
//! `simulated-core` proved [`HingeMotor`](simulated_core::HingeMotor) against a
//! scalar `SimWorld` with a fake gravity torque. This scenario puts the same
//! motor on **real Sable bodies** (real `f32` Rapier integration, real mass
//! properties) linked by a real
//! [`ConstraintSpec::hinge`](simulated_core::ConstraintSpec::hinge), and checks
//! the four claims the fake bench could not make:
//!
//! 1. the servo reaches 0.5 rad and holds it;
//! 2. a static error under gravity is finite and shrinks with stiffness;
//! 3. a low torque cap really saturates and still stays bounded;
//! 4. snapshot → JSON → restore → continue reproduces the uninterrupted run.
//!
//! # Rig
//!
//! ```text
//! base: 3 × 1 × 3 stone blocks, density 2000 → 18 000 kg
//! arm:  1 × 1 × 4 blocks, density 500 → 2 000 kg, length 4 m
//! hinge: axis +Z, base anchor at the top face centre (1.5, 1.501, 1.5),
//!        arm anchor at the centre of its root face (0, 0.5, 0.5)
//! motor: k = 1600 s⁻², d = 40 s⁻¹, max_torque = 10 MN·m (safety cap),
//!        target 0.5 rad
//! ```
//!
//! The arm starts 1 mm above the base, so the two colliders never overlap and
//! the scenario needs no collision filter (collision groups are runtime state
//! and would have to be reapplied after every restore). The hinge's five
//! blocked rows keep their Simulated defaults (`k = 400`, `d = 40`): the motor
//! only drives the free twist.
//!
//! # Two supports
//!
//! * [`HingeRig::floating`] spawns the heavy base as a **dynamic** body with
//!   `gravity_scale = 0` and the arm with `gravity_scale = 0`. The world still
//!   has `-32 m/s²`, but the rig is a free-flying pair: the motor is a pure
//!   couple, so its reaction spins the 18 t base the other way and the relative
//!   twist is the only driven degree of freedom. Zero gravity is deliberate:
//!   at 0.5 rad the arm's own weight would add a static offset that is larger
//!   than the 2 % band the servo is asked to hit, and a falling rig would make
//!   the absolute snapshot comparison meaningless.
//! * [`HingeRig::anchored`] uses a **real static Sable body** (the same
//!   3 × 1 × 3 stone base) as a fixed anchor and gives the arm
//!   `gravity_scale = 1`, so the arm's weight loads the servo and the measured
//!   twist is the static sag. The base still reports its 18 000 kg descriptor
//!   mass through [`BodyState`](cogtopia_physics_api::BodyState); the solver
//!   and the motor know it is immovable because [`ForceSink::body_kind`]
//!   returns `Static`. The base is sunk one metre so the drooping arm never
//!   touches it.
//!
//! A static body that carries blocks reports its real mass through
//! [`BodyState`](cogtopia_physics_api::BodyState), because `BodyState` has no
//! `BodyKind`. Before the `body_kind` contract addition the solver and the motor
//! would have treated this base as an 18 t dynamic body and applied half of
//! every impulse to a body the backend refuses to move. They now read the kind
//! and give it infinite mass; the anchored rig exercises exactly that path on a
//! real Sable body, including a static body with geometry.
//!
//! # Scalar inertia
//!
//! `BodyState` has no inertia tensor, so the solver carries one scalar per
//! body: [`AssemblyPlan::mean_inertia_about_com`](simulated_core::AssemblyPlan::mean_inertia_about_com)
//! (19 000 kg·m² for the base, 2 000 kg·m² for the arm). The motor's reduced
//! inertia is the harmonic sum of those two scalars, `I_eff = 1 / (1/I_a +
//! 1/I_b)`. A pure couple produces `α = τ / I` about each body's own centre of
//! mass, so this is the value that makes `k` a true angular acceleration. Using
//! the inertia *about the hinge* instead would overstate the driven inertia by
//! 5.4× for the arm and 1.7× for the base.
//!
//! # Warm start is not in the snapshot
//!
//! A restored [`Assembly`](simulated_core::Assembly) starts with a cold
//! [`ConstraintSolver`](simulated_core::ConstraintSolver) cache: the solver
//! serialises its configuration but not the accumulated impulses, and
//! `WorldSnapshot` has no field for them. The uninterrupted run reaches step
//! 120 with 120 steps of baked-in impulses; the restored run starts from zero.
//! Because the floating rig carries no gravity load, the steady-state impulses
//! are near zero and the continuation still matches. The snapshot report records
//! the divergence and this note.
//!
//! # Residual common rotation
//!
//! A free-flying pair has an undamped rigid-body mode. The soft hinge and the
//! scalar inertia both feed it: during the slew the arm's root pulls up to
//! 0.47 m away from the base anchor, so the solver's equal-and-opposite pair is
//! applied at two separated points, and the arm's mean inertia (2 000 kg·m²)
//! overstates its roll inertia (333 kg·m²) by 6×. The rig therefore ends the
//! 10 s run in a rigid common rotation of about 0.051 rad/s: the base reacts to
//! −0.312 rad, then the whole pair slowly turns and the base finishes at
//! +0.313 rad. The servo's own error stays at 3 × 10⁻⁶ rad, so the checks are
//! unaffected; the residual is reported as
//! [`HingeSummary::final_common_speed_rad_s`] and analysed in
//! `reports/workstreams/hinge-servo.md`. A rigid revolute joint, or a solver
//! that applied the pair at the common midpoint, would not have it.
//!
//! # Determinism
//!
//! [`determinism_entry`] builds two fresh rigs, runs the same 600 steps and
//! compares the serialised [`WorldSnapshot`] byte for byte. There are no
//! contacts, no random numbers and no wall-clock input, so the two strings must
//! match exactly.

use std::time::Instant;

use cogtopia_physics_api::{
    BodyId, BodyKind, BodySnapshot, ForceSink, PhysicsWorld, WorldSnapshot,
};
use glam::{DQuat, DVec3, IVec3};
use sable_core::SableWorld;
use serde::{Deserialize, Serialize};
use simulated_core::{
    Assembly, AssemblyPlan, ConstraintId, ConstraintSpec, DEFAULT_DAMPING,
    DEFAULT_MOTOR_MAX_TORQUE, DEFAULT_STIFFNESS, HingeMotor, signed_twist,
};

use crate::error::TestkitError;
use crate::report::{
    BodyDivergence, Check, CheckOp, DeterminismEntry, EnvironmentReport, SCHEMA_VERSION, Verdict,
};
use crate::{FIXED_DT, MAX_BODY_DISTANCE_M, SNAPSHOT_STEP, TEST_GRAVITY, new_world};

/// Length of the tracked run, in steps (10 s at 60 Hz).
pub const SCENARIO_STEPS: usize = 600;

/// Sample interval in the report: every 10 steps.
pub const SAMPLE_EVERY_STEPS: usize = 10;

/// Window over which the arm must stay on target, in steps (2 s).
pub const SETTLE_WINDOW_STEPS: usize = 120;

/// Latest step at which the arm may still be outside the 2 % band.
pub const SETTLED_STEP_MAX: usize = 300;

/// Target twist about the hinge axis, in radians.
pub const TARGET_ANGLE_RAD: f64 = 0.5;

/// Contract tolerance on the target: 2 % of [`TARGET_ANGLE_RAD`], in radians.
pub const ANGLE_TOLERANCE_RAD: f64 = 0.01;

/// Base block density, in kg/m³ ("stone").
pub const BASE_DENSITY_KG_M3: f64 = 2000.0;

/// Base block count (3 × 1 × 3).
pub const BASE_BLOCKS: usize = 9;

/// Base mass: nine 1 m³ blocks at 2000 kg/m³.
pub const BASE_MASS_KG: f64 = 18_000.0;

/// Base mean inertia about its centre of mass, kg·m².
pub const BASE_MEAN_INERTIA_KG_M2: f64 = 19_000.0;

/// Arm block density, in kg/m³.
pub const ARM_DENSITY_KG_M3: f64 = 500.0;

/// Arm block count (1 × 1 × 4).
pub const ARM_BLOCKS: usize = 4;

/// Arm mass: four 1 m³ blocks at 500 kg/m³.
pub const ARM_MASS_KG: f64 = 2_000.0;

/// Arm mean inertia about its centre of mass, kg·m².
pub const ARM_MEAN_INERTIA_KG_M2: f64 = 2_000.0;

/// Hinge axis, body-A-local (the base's frame). +Z is horizontal.
pub const HINGE_AXIS: DVec3 = DVec3::Z;

/// World point shared by both anchors at spawn.
///
/// It is 0.501 m above the base's top face (y = 1) so the arm, whose root face
/// centre is at its half-thickness, keeps its bottom face 1 mm clear of the
/// base.
pub const HINGE_WORLD: DVec3 = DVec3::new(1.5, 1.501, 1.5);

/// Hinge anchor on the base, in its body frame (floating rig).
pub const BASE_ANCHOR_LOCAL: DVec3 = DVec3::new(1.5, 1.501, 1.5);

/// World translation of the static base in the anchored rig.
///
/// The same 3 × 1 × 3 stone body is spawned one metre below the floating base,
/// so its top face is at y = 0 and the arm, which droops up to 0.16 rad at
/// `k = 400`, stays clear of its colliders. The hinge itself does not move:
/// [`HINGE_WORLD`] is unchanged.
pub const STATIC_BASE_TRANSLATION: DVec3 = DVec3::new(0.0, -1.0, 0.0);

/// Hinge anchor on the static base, in its body frame.
///
/// `HINGE_WORLD - STATIC_BASE_TRANSLATION`: the anchor is one metre above the
/// static body's top face instead of on it.
pub const STATIC_BASE_ANCHOR_LOCAL: DVec3 = DVec3::new(
    HINGE_WORLD.x,
    HINGE_WORLD.y - STATIC_BASE_TRANSLATION.y,
    HINGE_WORLD.z,
);

/// Hinge anchor on the arm: the centre of its root face.
pub const ARM_ANCHOR_LOCAL: DVec3 = DVec3::new(0.0, 0.5, 0.5);

/// Horizontal distance from the hinge to the arm's centre of mass, in metres.
pub const ARM_GRAVITY_LEVER_M: f64 = 2.0;

/// Measured servo position gain, in 1/s².
pub const MOTOR_STIFFNESS_1_S2: f64 = 1600.0;

/// Measured servo damping, in 1/s.
pub const MOTOR_DAMPING_1_S: f64 = 40.0;

/// Servo torque cap of the tracked run, in N·m.
///
/// The default is a **safety cap, not a physical limit**: 10 MN·m, above the
/// 1.448 MN·m first-step demand of this rig. The low-cap saturation run uses
/// [`CLAMP_MAX_TORQUE_NM`] instead.
pub const MOTOR_MAX_TORQUE_NM: f64 = DEFAULT_MOTOR_MAX_TORQUE;

/// Stiff servo used by the first sag measurement, in 1/s².
pub const SAG_STIFFNESS_1_S2: f64 = 1600.0;

/// Soft servo used by the second sag measurement, in 1/s².
pub const SAG_SOFT_STIFFNESS_1_S2: f64 = 400.0;

/// Length of one sag run, in steps.
pub const SAG_STEPS: usize = 600;

/// Largest accepted sag at `k = 1600`, in radians (4°).
pub const SAG_STIFF_MAX_RAD: f64 = 0.069_813;

/// Largest accepted sag at `k = 400`, in radians (10°).
pub const SAG_SOFT_MAX_RAD: f64 = 0.174_533;

/// Low torque cap of the saturation test, in N·m.
pub const CLAMP_MAX_TORQUE_NM: f64 = 1.0;

/// Length of the saturation run, in steps.
pub const CLAMP_STEPS: usize = 600;

/// The clamped arm must stay inside this angle, in radians.
pub const CLAMP_MAX_ABS_ANGLE_RAD: f64 = 0.05;

/// The clamped arm must stay at least this far from the target, in radians.
pub const CLAMP_MIN_UNREACHED_ERROR_RAD: f64 = 0.4;

/// Snapshot continuation tolerance on a centre of mass, in metres.
pub const SNAPSHOT_POSITION_TOLERANCE_M: f64 = 0.01;

/// Snapshot continuation tolerance on a linear velocity, in m/s.
pub const SNAPSHOT_VELOCITY_TOLERANCE_M_S: f64 = 0.05;

/// Snapshot continuation tolerance on the hinge angle, in radians.
pub const SNAPSHOT_ANGLE_TOLERANCE_RAD: f64 = 0.05;

/// Stable constraint id used by every rig.
pub const HINGE_CONSTRAINT: ConstraintId = ConstraintId(1);

/// Motor settings of one rig.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HingeSettings {
    /// Target twist about the hinge axis, in radians.
    pub target_angle_rad: f64,
    /// Position stiffness `k`, in 1/s².
    pub stiffness_1_s2: f64,
    /// Velocity damping `d`, in 1/s.
    pub damping_1_s: f64,
    /// Torque cap, in N·m.
    pub max_torque_nm: f64,
}

impl Default for HingeSettings {
    fn default() -> Self {
        Self {
            target_angle_rad: TARGET_ANGLE_RAD,
            stiffness_1_s2: MOTOR_STIFFNESS_1_S2,
            damping_1_s: MOTOR_DAMPING_1_S,
            max_torque_nm: MOTOR_MAX_TORQUE_NM,
        }
    }
}

impl HingeSettings {
    fn motor(self) -> HingeMotor {
        HingeMotor::new(HINGE_CONSTRAINT, self.target_angle_rad)
            .with_stiffness(self.stiffness_1_s2)
            .with_damping(self.damping_1_s)
            .with_max_torque(self.max_torque_nm)
    }
}

/// Scalar inertias the motor and the solver see, in kg·m².
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HingeInertias {
    /// Base mean inertia about its centre of mass; 0 for a static anchor.
    pub base_kg_m2: f64,
    /// Arm mean inertia about its centre of mass.
    pub arm_kg_m2: f64,
    /// Harmonic sum `1 / (1/I_base + 1/I_arm)` driving the motor.
    pub effective_kg_m2: f64,
}

/// One sampled state of the hinge rig, every ten steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeSample {
    /// Logical step.
    pub step: usize,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// Relative twist about the hinge axis, in radians.
    pub angle_rad: f64,
    /// Motor target, in radians.
    pub target_angle_rad: f64,
    /// Relative angular speed about the axis, in rad/s.
    pub angular_speed_rad_s: f64,
    /// Absolute twist of the base about the same axis, in radians.
    pub base_angle_rad: f64,
    /// Distance between the two hinge anchors, in metres.
    pub anchor_separation_m: f64,
}

/// Measured summary of the tracked run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeSummary {
    /// Steps executed.
    pub steps: usize,
    /// Motor target, in radians.
    pub target_angle_rad: f64,
    /// Angle at the last step, in radians.
    pub final_angle_rad: f64,
    /// Largest `|angle - target|` over the last [`SETTLE_WINDOW_STEPS`], rad.
    pub max_abs_error_last_window_rad: f64,
    /// First step after which the angle never leaves the 2 % band again.
    pub settled_step: usize,
    /// Largest `|angle|` over the whole run, in radians.
    pub max_abs_angle_rad: f64,
    /// Largest relative angular speed, in rad/s.
    pub max_relative_speed_rad_s: f64,
    /// Largest distance between the two anchors, in metres.
    pub max_anchor_separation_m: f64,
    /// Largest body distance from the world origin, in metres.
    pub max_body_distance_m: f64,
    /// Absolute twist of the base at the last step, in radians.
    ///
    /// A free-flying rig keeps whatever common rotation the slew leaves behind;
    /// this records where the 18 t base ended up, not the reaction itself.
    pub base_final_angle_rad: f64,
    /// Most negative absolute twist the base reached, in radians.
    ///
    /// This is the motor reaction: the base must turn against the arm while the
    /// arm accelerates towards the target.
    pub base_min_angle_rad: f64,
    /// Magnitude of the base's absolute angular velocity at the last step, rad/s.
    ///
    /// Once the servo has settled the two bodies share this rigid common
    /// rotation; it is not damped because the bench gives the bodies no
    /// absolute angular damping.
    pub final_common_speed_rad_s: f64,
    /// Steps with a non-finite body state or telemetry.
    pub non_finite_observations: usize,
    /// Scalar inertias used by the solver and the motor.
    pub inertias: HingeInertias,
    /// Compilation profile that produced the timings.
    pub build_profile: String,
    /// Wall-clock time of the run, in milliseconds.
    pub wall_time_ms: f64,
    /// Wall-clock time per logical step, in microseconds.
    pub step_cost_us: f64,
}

/// Result of [`HingeRig::run_steps`].
#[derive(Debug, Clone, PartialEq)]
pub struct HingeRunResult {
    /// Samples every [`SAMPLE_EVERY_STEPS`] steps, plus t = 0 and the last step.
    pub samples: Vec<HingeSample>,
    /// Measured summary.
    pub summary: HingeSummary,
}

/// A live articulated rig: Sable world, two bodies, one hinge and one motor.
pub struct HingeRig {
    /// Sable world that owns the dynamics.
    pub world: SableWorld,
    /// Base body (heavy dynamic or static anchor, depending on the rig).
    pub base: BodyId,
    /// Arm body.
    pub arm: BodyId,
    /// Simulated assembly holding the hinge and the motor.
    pub assembly: Assembly,
    /// Id of the hinge constraint.
    pub constraint: ConstraintId,
    /// Base-local hinge anchor.
    pub base_anchor: DVec3,
    /// Arm-local hinge anchor.
    pub arm_anchor: DVec3,
    /// Scalar inertias registered for the solver and the motor.
    pub inertias: HingeInertias,
    /// True when the base is the static anchor body.
    pub anchored: bool,
    /// Logical step counter (one `step` per fixed step).
    pub step: usize,
}

impl HingeRig {
    /// Builds the tracked rig: heavy dynamic base + arm, both weightless.
    ///
    /// The world still uses the contract gravity; `gravity_scale = 0` on both
    /// bodies keeps the pair free-flying so the motor's pure couple is the only
    /// torque in the system.
    pub fn floating(settings: HingeSettings) -> Result<Self, TestkitError> {
        Self::build(false, settings)
    }

    /// Builds the sag rig: a real static stone base + arm under real gravity.
    pub fn anchored(settings: HingeSettings) -> Result<Self, TestkitError> {
        Self::build(true, settings)
    }

    fn build(anchored: bool, settings: HingeSettings) -> Result<Self, TestkitError> {
        let mut world = new_world();
        let base_plan = base_plan();
        let arm_plan = arm_plan();

        let (base, base_anchor) = if anchored {
            (
                spawn_static_plan(&mut world, &base_plan, STATIC_BASE_TRANSLATION)?,
                STATIC_BASE_ANCHOR_LOCAL,
            )
        } else {
            (
                spawn_dynamic_plan(&mut world, &base_plan, 0.0)?,
                BASE_ANCHOR_LOCAL,
            )
        };
        let arm_gravity_scale = if anchored { 1.0 } else { 0.0 };
        let arm = spawn_dynamic_plan(&mut world, &arm_plan, arm_gravity_scale)?;

        let (assembly, inertias) =
            build_assembly(arm_plan, base, arm, base_anchor, anchored, settings)?;
        Ok(Self {
            world,
            base,
            arm,
            assembly,
            constraint: HINGE_CONSTRAINT,
            base_anchor,
            arm_anchor: ARM_ANCHOR_LOCAL,
            inertias,
            anchored,
            step: 0,
        })
    }

    /// Rebuilds the tracked rig around a restored snapshot.
    ///
    /// The snapshot owns the bodies, their ids and their state; the scenario
    /// recreates the same plans, the same constraint and a fresh (cold) motor
    /// assembly with those ids. The static-anchor rig is not restored: it has
    /// no snapshot workflow in this scenario.
    pub fn from_snapshot(
        snapshot: &WorldSnapshot,
        settings: HingeSettings,
    ) -> Result<Self, TestkitError> {
        let mut world = new_world();
        world.restore(snapshot)?;
        let base = find_body(&snapshot.bodies, BASE_BLOCKS, "snapshot has no hinge base")?;
        let arm = find_body(&snapshot.bodies, ARM_BLOCKS, "snapshot has no hinge arm")?;
        let (assembly, inertias) =
            build_assembly(arm_plan(), base, arm, BASE_ANCHOR_LOCAL, false, settings)?;
        let step = (snapshot.time / FIXED_DT).round() as usize;
        Ok(Self {
            world,
            base,
            arm,
            assembly,
            constraint: HINGE_CONSTRAINT,
            base_anchor: BASE_ANCHOR_LOCAL,
            arm_anchor: ARM_ANCHOR_LOCAL,
            inertias,
            anchored: false,
            step,
        })
    }

    /// Runs one fixed step: constraint solve + motor, then Sable integration.
    pub fn step(&mut self) -> u32 {
        self.assembly.step(&mut self.world, FIXED_DT);
        let advanced = self.world.advance(FIXED_DT);
        self.step += 1;
        advanced
    }

    /// Runs `steps` fixed steps, sampling every `sample_every` steps.
    ///
    /// `sample_every = 0` disables sampling but still collects the metrics.
    pub fn run_steps(&mut self, steps: usize, sample_every: usize) -> HingeRunResult {
        let started = Instant::now();
        let end_step = self.step + steps;
        let mut samples = Vec::new();
        let mut metrics = Metrics::new();
        metrics.observe(self);
        if sample_every > 0 {
            samples.push(self.sample());
        }

        for _ in 0..steps {
            let advanced = self.step();
            debug_assert_eq!(advanced, 1, "advance must run exactly one fixed step");
            metrics.observe(self);
            if sample_every > 0 && (self.step.is_multiple_of(sample_every) || self.step == end_step)
            {
                samples.push(self.sample());
            }
        }
        if sample_every > 0 && samples.last().map(|sample| sample.step) != Some(self.step) {
            samples.push(self.sample());
        }

        let wall_time_ms = started.elapsed().as_secs_f64() * 1000.0;
        let summary = self.summarise(&metrics, steps, wall_time_ms);
        HingeRunResult { samples, summary }
    }

    /// One sample of the current state.
    pub fn sample(&self) -> HingeSample {
        HingeSample {
            step: self.step,
            t_s: self.world.time(),
            angle_rad: self.angle_rad().unwrap_or(f64::NAN),
            target_angle_rad: self.target_angle_rad(),
            angular_speed_rad_s: self.relative_angular_speed_rad_s().unwrap_or(f64::NAN),
            base_angle_rad: self.absolute_angle_rad(self.base).unwrap_or(f64::NAN),
            anchor_separation_m: self.anchor_separation_m().unwrap_or(f64::NAN),
        }
    }

    /// Motor target, in radians, or `NaN` when the assembly carries no motor.
    pub fn target_angle_rad(&self) -> f64 {
        self.assembly
            .motors()
            .first()
            .map_or(f64::NAN, |motor| motor.target_angle)
    }

    /// Relative twist of the arm about the hinge axis, in radians.
    ///
    /// This is [`Assembly::hinge_angle`], the same signed twist the motor
    /// drives, so the scenario reads the angle instead of duplicating the
    /// quaternion projection.
    pub fn angle_rad(&self) -> Option<f64> {
        self.assembly.hinge_angle(self.constraint, &self.world)
    }

    /// Relative angular speed about the hinge axis, in rad/s.
    pub fn relative_angular_speed_rad_s(&self) -> Option<f64> {
        let base = self.world.state(self.base)?;
        let arm = self.world.state(self.arm)?;
        if !base.rotation.is_finite()
            || !base.angular_velocity.is_finite()
            || !arm.angular_velocity.is_finite()
        {
            return None;
        }
        let axis = (base.rotation * HINGE_AXIS).try_normalize()?;
        let speed = (arm.angular_velocity - base.angular_velocity).dot(axis);
        speed.is_finite().then_some(speed)
    }

    /// Absolute twist of `body` about +Z, in radians.
    pub fn absolute_angle_rad(&self, body: BodyId) -> Option<f64> {
        let state = self.world.state(body)?;
        if !state.rotation.is_finite() {
            return None;
        }
        let angle = signed_twist(state.rotation, HINGE_AXIS);
        angle.is_finite().then_some(angle)
    }

    /// Distance between the two hinge anchors, in metres.
    pub fn anchor_separation_m(&self) -> Option<f64> {
        let base = self.world.state(self.base)?;
        let arm = self.world.state(self.arm)?;
        let base_anchor = base.translation + base.rotation * self.base_anchor;
        let arm_anchor = arm.translation + arm.rotation * self.arm_anchor;
        let separation = (arm_anchor - base_anchor).length();
        separation.is_finite().then_some(separation)
    }

    /// Centre of mass of the arm relative to the base, in metres.
    pub fn relative_com_offset(&self) -> Option<DVec3> {
        let base = self.world.centre_of_mass(self.base)?;
        let arm = self.world.centre_of_mass(self.arm)?;
        Some(arm - base)
    }

    /// Linear velocity of the arm minus that of the base, in m/s.
    pub fn relative_linear_velocity(&self) -> Option<DVec3> {
        let base = self.world.state(self.base)?;
        let arm = self.world.state(self.arm)?;
        Some(arm.linear_velocity - base.linear_velocity)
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

    fn summarise(&self, metrics: &Metrics, steps: usize, wall_time_ms: f64) -> HingeSummary {
        let target = self.target_angle_rad();
        let angles = &metrics.angles;
        let window = angles.len().min(SETTLE_WINDOW_STEPS);
        let max_abs_error_last_window_rad = if window == 0 {
            f64::NAN
        } else {
            angles[angles.len() - window..]
                .iter()
                .map(|angle| (angle - target).abs())
                .fold(0.0_f64, f64::max)
        };
        let max_abs_angle_rad = angles
            .iter()
            .map(|angle| angle.abs())
            .fold(0.0_f64, f64::max);
        let final_angle_rad = angles.last().copied().unwrap_or(f64::NAN);
        let step_cost_us = if steps == 0 {
            0.0
        } else {
            wall_time_ms * 1000.0 / steps as f64
        };
        HingeSummary {
            steps,
            target_angle_rad: target,
            final_angle_rad,
            max_abs_error_last_window_rad,
            settled_step: settled_step(angles, target, ANGLE_TOLERANCE_RAD),
            max_abs_angle_rad,
            max_relative_speed_rad_s: metrics.max_relative_speed_rad_s,
            max_anchor_separation_m: metrics.max_anchor_separation_m,
            max_body_distance_m: metrics.max_body_distance_m,
            base_final_angle_rad: self.absolute_angle_rad(self.base).unwrap_or(f64::NAN),
            base_min_angle_rad: if metrics.min_base_angle_rad.is_finite() {
                metrics.min_base_angle_rad
            } else {
                f64::NAN
            },
            final_common_speed_rad_s: self
                .world
                .state(self.base)
                .map(|state| state.angular_velocity.length())
                .unwrap_or(f64::NAN),
            non_finite_observations: metrics.non_finite_observations,
            inertias: self.inertias,
            build_profile: crate::build_profile().to_owned(),
            wall_time_ms,
            step_cost_us,
        }
    }
}

/// One static-sag measurement under gravity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SagMeasurement {
    /// Motor stiffness used, in 1/s².
    pub stiffness_1_s2: f64,
    /// Motor damping used, in 1/s.
    pub damping_1_s: f64,
    /// Steps executed.
    pub steps: usize,
    /// Gravity torque about the hinge at the spawn pose, in N·m.
    pub gravity_torque_nm: f64,
    /// Reduced scalar inertia of the anchored rig, kg·m².
    pub effective_inertia_kg_m2: f64,
    /// Model prediction `τ_g / (I_eff · k)`, in radians.
    pub predicted_sag_rad: f64,
    /// Measured `|angle|` at the last step, in radians.
    pub measured_sag_rad: f64,
    /// Signed angle at the last step, in radians (negative = arm droops).
    pub final_angle_rad: f64,
    /// Largest anchor separation during the run, in metres.
    pub anchor_separation_m: f64,
    /// Steps with a non-finite observation.
    pub non_finite_observations: usize,
}

/// The two sag runs and their ratio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SagReport {
    /// Stiff servo (`k = 1600`).
    pub stiff: SagMeasurement,
    /// Soft servo (`k = 400`).
    pub soft: SagMeasurement,
    /// `soft.measured / stiff.measured`; 4.0 for a linear spring.
    pub ratio: f64,
}

/// Result of the low-torque-cap saturation run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClampMeasurement {
    /// Cap applied, in N·m.
    pub max_torque_nm: f64,
    /// Target angle, in radians.
    pub target_angle_rad: f64,
    /// Steps executed.
    pub steps: usize,
    /// Torque the unclamped servo would ask for at spawn, in N·m.
    pub required_torque_nm: f64,
    /// Signed angle at the last step, in radians.
    pub final_angle_rad: f64,
    /// Largest `|angle|` over the run, in radians.
    pub max_abs_angle_rad: f64,
    /// Relative angular speed at the last step, in rad/s.
    pub final_relative_speed_rad_s: f64,
    /// Whether the arm still ended inside the 2 % band (must be false).
    pub reached: bool,
    /// Steps with a non-finite observation.
    pub non_finite_observations: usize,
}

/// Snapshot → JSON → restore → continue comparison for the tracked rig.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeSnapshotReport {
    /// Step at which the snapshot was taken.
    pub step: usize,
    /// Size of the serialised snapshot in bytes.
    pub json_bytes: usize,
    /// Per-body divergence after the same number of continuation steps.
    pub bodies: Vec<BodyDivergence>,
    /// Hinge-angle divergence, in radians.
    pub angle_error_rad: f64,
    /// Checks generated from the divergences.
    pub checks: Vec<Check>,
    /// True when every check passed.
    pub passed: bool,
    /// Why exact equality is not expected.
    pub note: String,
}

/// Constant inputs recorded in the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeConstants {
    /// Fixed step, in seconds.
    pub dt_s: f64,
    /// Steps of the tracked run.
    pub steps: usize,
    /// Sample interval, in steps.
    pub sample_every_steps: usize,
    /// Motor target of the tracked run, in radians.
    pub target_angle_rad: f64,
    /// Servo position gain, in 1/s².
    pub motor_stiffness_1_s2: f64,
    /// Servo damping, in 1/s.
    pub motor_damping_1_s: f64,
    /// Servo torque cap, in N·m.
    pub motor_max_torque_nm: f64,
    /// Hinge row stiffness (`ConstraintSpec`), in 1/s².
    pub hinge_stiffness_1_s2: f64,
    /// Hinge row damping, in 1/s.
    pub hinge_damping_1_s: f64,
    /// Hinge axis, body-A-local.
    pub axis: [f64; 3],
    /// World gravity, in m/s².
    pub gravity_m_s2: [f64; 3],
    /// `gravity_scale` of both bodies in the tracked rig.
    pub tracked_gravity_scale: f64,
    /// `gravity_scale` of the arm in the anchored sag rig.
    pub sag_gravity_scale: f64,
    /// Base density, in kg/m³.
    pub base_density_kg_m3: f64,
    /// Base block count.
    pub base_blocks: usize,
    /// Base mass, in kg.
    pub base_mass_kg: f64,
    /// Base mean inertia about its centre of mass, kg·m².
    pub base_mean_inertia_kg_m2: f64,
    /// Arm density, in kg/m³.
    pub arm_density_kg_m3: f64,
    /// Arm block count.
    pub arm_blocks: usize,
    /// Arm mass, in kg.
    pub arm_mass_kg: f64,
    /// Arm mean inertia about its centre of mass, kg·m².
    pub arm_mean_inertia_kg_m2: f64,
    /// Reduced inertia of the tracked rig, kg·m².
    pub effective_inertia_kg_m2: f64,
    /// Horizontal hinge-to-COM distance of the arm, in metres.
    pub arm_gravity_lever_m: f64,
    /// World hinge point at spawn.
    pub hinge_world_m: [f64; 3],
    /// Sag stiffnesses, in 1/s².
    pub sag_stiffness_1_s2: Vec<f64>,
    /// Sag run length, in steps.
    pub sag_steps: usize,
    /// Saturation torque cap, in N·m.
    pub clamp_max_torque_nm: f64,
    /// Saturation run length, in steps.
    pub clamp_steps: usize,
    /// Snapshot step.
    pub snapshot_step: usize,
}

/// Contractual thresholds, unfiltered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeThresholds {
    /// Target angle, in radians.
    pub target_angle_rad: f64,
    /// Allowed `|angle - target|`, in radians.
    pub angle_tolerance_rad: f64,
    /// Latest accepted settling step.
    pub settled_step_max: usize,
    /// Maximum body distance from the origin, in metres.
    pub max_body_distance_m: f64,
    /// Maximum sag at `k = 1600`, in radians.
    pub sag_stiff_max_rad: f64,
    /// Maximum sag at `k = 400`, in radians.
    pub sag_soft_max_rad: f64,
    /// Saturation torque cap, in N·m.
    pub clamp_max_torque_nm: f64,
    /// Maximum `|angle|` under saturation, in radians.
    pub clamp_max_abs_angle_rad: f64,
    /// Minimum distance from the target under saturation, in radians.
    pub clamp_min_unreached_error_rad: f64,
    /// Snapshot position tolerance, in metres.
    pub snapshot_position_max_m: f64,
    /// Snapshot velocity tolerance, in m/s.
    pub snapshot_velocity_max_m_s: f64,
    /// Snapshot angle tolerance, in radians.
    pub snapshot_angle_max_rad: f64,
}

/// Full `hinge.json` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeReport {
    /// Report schema version.
    pub schema: u32,
    /// Scenario name.
    pub scenario: String,
    /// Environment used.
    pub environment: EnvironmentReport,
    /// Constant inputs.
    pub constants: HingeConstants,
    /// Contractual thresholds.
    pub thresholds: HingeThresholds,
    /// Samples every ten steps of the tracked run.
    pub samples: Vec<HingeSample>,
    /// Measured summary of the tracked run.
    pub summary: HingeSummary,
    /// Static sag at `k = 1600` and `k = 400`.
    pub sag: SagReport,
    /// Low-torque-cap saturation run.
    pub clamp: ClampMeasurement,
    /// Mid-run snapshot comparison.
    pub snapshot: HingeSnapshotReport,
    /// Two fresh tracked runs, byte for byte.
    pub determinism: DeterminismEntry,
    /// Every check, including the snapshot checks.
    pub checks: Vec<Check>,
    /// Aggregate verdict.
    pub verdict: Verdict,
}

struct Metrics {
    angles: Vec<f64>,
    min_base_angle_rad: f64,
    max_body_distance_m: f64,
    max_anchor_separation_m: f64,
    max_relative_speed_rad_s: f64,
    non_finite_observations: usize,
}

impl Metrics {
    fn new() -> Self {
        Self {
            angles: Vec::new(),
            min_base_angle_rad: f64::INFINITY,
            max_body_distance_m: 0.0,
            max_anchor_separation_m: 0.0,
            max_relative_speed_rad_s: 0.0,
            non_finite_observations: 0,
        }
    }

    fn observe(&mut self, rig: &HingeRig) {
        let angle = rig.angle_rad();
        let speed = rig.relative_angular_speed_rad_s();
        let anchor = rig.anchor_separation_m();
        if !rig.all_states_finite() || angle.is_none() || speed.is_none() || anchor.is_none() {
            self.non_finite_observations += 1;
        }
        self.angles.push(angle.unwrap_or(f64::NAN));
        if let Some(base_angle) = rig.absolute_angle_rad(rig.base) {
            self.min_base_angle_rad = self.min_base_angle_rad.min(base_angle);
        }
        if let Some(speed) = speed {
            self.max_relative_speed_rad_s = self.max_relative_speed_rad_s.max(speed.abs());
        }
        if let Some(anchor) = anchor {
            self.max_anchor_separation_m = self.max_anchor_separation_m.max(anchor);
        }
        self.max_body_distance_m = self.max_body_distance_m.max(rig.max_body_distance_m());
    }
}

/// First step after which `angles` never leaves `target ± tolerance` again.
///
/// A non-finite angle counts as outside the band, so a NaN run can never look
/// settled.
fn settled_step(angles: &[f64], target: f64, tolerance: f64) -> usize {
    let mut last_outside = None;
    for (index, angle) in angles.iter().enumerate() {
        let error = (angle - target).abs();
        if !error.is_finite() || error > tolerance {
            last_outside = Some(index);
        }
    }
    last_outside.map_or(0, |index| index + 1)
}

fn base_plan() -> AssemblyPlan {
    let blocks: Vec<IVec3> = (0..3)
        .flat_map(|x| (0..3).map(move |z| IVec3::new(x, 0, z)))
        .collect();
    AssemblyPlan::from_blocks_with_density(
        IVec3::ZERO,
        &blocks,
        None,
        DVec3::ZERO,
        DQuat::IDENTITY,
        BASE_DENSITY_KG_M3,
    )
}

fn arm_plan() -> AssemblyPlan {
    let blocks: Vec<IVec3> = (0..4).map(|x| IVec3::new(x, 0, 0)).collect();
    AssemblyPlan::from_blocks_with_density(
        IVec3::ZERO,
        &blocks,
        None,
        HINGE_WORLD - ARM_ANCHOR_LOCAL,
        DQuat::IDENTITY,
        ARM_DENSITY_KG_M3,
    )
}

fn spawn_dynamic_plan(
    world: &mut SableWorld,
    plan: &AssemblyPlan,
    gravity_scale: f64,
) -> Result<BodyId, TestkitError> {
    let mut desc = plan
        .to_body_desc(BodyKind::Dynamic)
        .ok_or(TestkitError::Invariant("hinge plan has no mass"))?;
    // A servo bench: no damping of the measured degree of freedom other than
    // the motor's own `d`, and no CCD cost for a scene without contacts.
    desc.gravity_scale = gravity_scale;
    desc.linear_damping = 0.0;
    desc.angular_damping = 0.0;
    desc.ccd = false;
    Ok(world.spawn_body(desc)?)
}

/// Spawns a plan as a static body at `translation`.
///
/// The body keeps its descriptor mass: a static 3 × 1 × 3 stone plan reports
/// 18 000 kg through `BodyState`. That is deliberate; immovability comes from
/// `BodyKind::Static` (`ForceSink::body_kind`), not from a zero state mass.
fn spawn_static_plan(
    world: &mut SableWorld,
    plan: &AssemblyPlan,
    translation: DVec3,
) -> Result<BodyId, TestkitError> {
    let mut desc = plan
        .to_body_desc(BodyKind::Static)
        .ok_or(TestkitError::Invariant("hinge plan has no mass"))?;
    desc.translation = translation;
    desc.gravity_scale = 0.0;
    desc.linear_damping = 0.0;
    desc.angular_damping = 0.0;
    desc.ccd = false;
    Ok(world.spawn_body(desc)?)
}

fn build_assembly(
    arm_plan: AssemblyPlan,
    base: BodyId,
    arm: BodyId,
    base_anchor: DVec3,
    anchored: bool,
    settings: HingeSettings,
) -> Result<(Assembly, HingeInertias), TestkitError> {
    let arm_inertia = arm_plan
        .mean_inertia_about_com()
        .ok_or(TestkitError::Invariant("arm plan has no inertia"))?;
    let base_inertia = if anchored {
        0.0
    } else {
        base_plan()
            .mean_inertia_about_com()
            .ok_or(TestkitError::Invariant("base plan has no inertia"))?
    };
    let effective_inertia = if base_inertia > 0.0 {
        1.0 / (1.0 / base_inertia + 1.0 / arm_inertia)
    } else {
        arm_inertia
    };

    let mut assembly = Assembly::new(arm_plan, arm);
    if base_inertia > 0.0 {
        assembly.register_inertia(base, base_inertia);
    }
    let hinge = ConstraintSpec::hinge(
        HINGE_CONSTRAINT,
        base,
        arm,
        base_anchor,
        ARM_ANCHOR_LOCAL,
        HINGE_AXIS,
        None,
    );
    if !assembly.attach(hinge) {
        return Err(TestkitError::Invariant("hinge constraint rejected"));
    }
    if !assembly.attach_motor(settings.motor()) {
        return Err(TestkitError::Invariant("hinge motor rejected"));
    }

    Ok((
        assembly,
        HingeInertias {
            base_kg_m2: base_inertia,
            arm_kg_m2: arm_inertia,
            effective_kg_m2: effective_inertia,
        },
    ))
}

fn find_body(
    bodies: &[BodySnapshot],
    blocks: usize,
    missing: &'static str,
) -> Result<BodyId, TestkitError> {
    bodies
        .iter()
        .find(|body| body.desc.blocks.len() == blocks)
        .map(|body| body.id)
        .ok_or(TestkitError::Invariant(missing))
}

/// Gravity torque of the arm about the hinge at the spawn pose, in N·m.
fn arm_weight_torque_nm() -> f64 {
    ARM_MASS_KG * TEST_GRAVITY.length() * ARM_GRAVITY_LEVER_M
}

/// Runs the anchored rig at `stiffness` and measures the static sag.
pub fn sag_measurement(stiffness: f64) -> Result<SagMeasurement, TestkitError> {
    let settings = HingeSettings {
        target_angle_rad: 0.0,
        stiffness_1_s2: stiffness,
        ..HingeSettings::default()
    };
    let mut rig = HingeRig::anchored(settings)?;
    let result = rig.run_steps(SAG_STEPS, 0);
    let gravity_torque_nm = arm_weight_torque_nm();
    let predicted_sag_rad = gravity_torque_nm / (rig.inertias.effective_kg_m2 * stiffness);
    Ok(SagMeasurement {
        stiffness_1_s2: stiffness,
        damping_1_s: settings.damping_1_s,
        steps: result.summary.steps,
        gravity_torque_nm,
        effective_inertia_kg_m2: rig.inertias.effective_kg_m2,
        predicted_sag_rad,
        measured_sag_rad: result.summary.final_angle_rad.abs(),
        final_angle_rad: result.summary.final_angle_rad,
        anchor_separation_m: result.summary.max_anchor_separation_m,
        non_finite_observations: result.summary.non_finite_observations,
    })
}

/// Runs the tracked rig with a 1 N·m cap and measures the saturation.
pub fn clamp_measurement() -> Result<ClampMeasurement, TestkitError> {
    let settings = HingeSettings {
        max_torque_nm: CLAMP_MAX_TORQUE_NM,
        ..HingeSettings::default()
    };
    let mut rig = HingeRig::floating(settings)?;
    let result = rig.run_steps(CLAMP_STEPS, 0);
    let required_torque_nm =
        rig.inertias.effective_kg_m2 * settings.stiffness_1_s2 * settings.target_angle_rad;
    Ok(ClampMeasurement {
        max_torque_nm: CLAMP_MAX_TORQUE_NM,
        target_angle_rad: settings.target_angle_rad,
        steps: result.summary.steps,
        required_torque_nm,
        final_angle_rad: result.summary.final_angle_rad,
        max_abs_angle_rad: result.summary.max_abs_angle_rad,
        final_relative_speed_rad_s: rig.relative_angular_speed_rad_s().unwrap_or(f64::NAN),
        reached: (result.summary.final_angle_rad - settings.target_angle_rad).abs()
            < ANGLE_TOLERANCE_RAD,
        non_finite_observations: result.summary.non_finite_observations,
    })
}

/// Runs 600 steps uninterrupted, then 120 steps, snapshots to JSON, restores
/// into a fresh world and runs 480 more.
pub fn snapshot_continuation() -> Result<HingeSnapshotReport, TestkitError> {
    let settings = HingeSettings::default();
    let mut baseline = HingeRig::floating(settings)?;
    baseline.run_steps(SCENARIO_STEPS, 0);

    let mut split = HingeRig::floating(settings)?;
    split.run_steps(SNAPSHOT_STEP, 0);
    let snapshot = split.world.snapshot();
    let json = serde_json::to_string(&snapshot)?;
    let decoded: WorldSnapshot = serde_json::from_str(&json)?;
    let mut restored = HingeRig::from_snapshot(&decoded, settings)?;
    restored.run_steps(SCENARIO_STEPS - SNAPSHOT_STEP, 0);

    let base_position_error_m = com_error(&baseline, &restored, baseline.base, restored.base)?;
    let base_velocity_error_m_s =
        velocity_error(&baseline, &restored, baseline.base, restored.base)?;
    let relative_position_error_m =
        relative_offset(&baseline)?.distance(relative_offset(&restored)?);
    let relative_velocity_error_m_s =
        relative_velocity(&baseline)?.distance(relative_velocity(&restored)?);
    let angle_error_rad = (angle(&baseline)? - angle(&restored)?).abs();

    let bodies = vec![
        BodyDivergence {
            body: "base".to_owned(),
            position_error_m: base_position_error_m,
            velocity_error_m_s: base_velocity_error_m_s,
        },
        BodyDivergence {
            body: "arm_relative".to_owned(),
            position_error_m: relative_position_error_m,
            velocity_error_m_s: relative_velocity_error_m_s,
        },
    ];
    let mut checks = Vec::with_capacity(bodies.len() * 2 + 1);
    for body in &bodies {
        checks.push(Check::new(
            format!("snapshot_position_{}", body.body),
            body.position_error_m,
            CheckOp::Lt,
            SNAPSHOT_POSITION_TOLERANCE_M,
        ));
        checks.push(Check::new(
            format!("snapshot_velocity_{}", body.body),
            body.velocity_error_m_s,
            CheckOp::Lt,
            SNAPSHOT_VELOCITY_TOLERANCE_M_S,
        ));
    }
    checks.push(Check::new(
        "snapshot_angle",
        angle_error_rad,
        CheckOp::Lt,
        SNAPSHOT_ANGLE_TOLERANCE_RAD,
    ));
    let passed = checks.iter().all(|check| check.passed);

    Ok(HingeSnapshotReport {
        step: SNAPSHOT_STEP,
        json_bytes: json.len(),
        bodies,
        angle_error_rad,
        checks,
        passed,
        note: "The Simulated warm-start impulse cache is not part of WorldSnapshot and a restored Assembly starts cold, so exact equality is not expected. `arm_relative` compares the arm's COM offset from the base and its relative velocity, which is the articulated state the motor drives; `base` is absolute because the floating rig never translates.".to_owned(),
    })
}

fn com_error(
    baseline: &HingeRig,
    restored: &HingeRig,
    baseline_body: BodyId,
    restored_body: BodyId,
) -> Result<f64, TestkitError> {
    let baseline_com =
        baseline
            .world
            .centre_of_mass(baseline_body)
            .ok_or(TestkitError::Invariant(
                "baseline body has no centre of mass",
            ))?;
    let restored_com =
        restored
            .world
            .centre_of_mass(restored_body)
            .ok_or(TestkitError::Invariant(
                "restored body has no centre of mass",
            ))?;
    Ok(baseline_com.distance(restored_com))
}

fn velocity_error(
    baseline: &HingeRig,
    restored: &HingeRig,
    baseline_body: BodyId,
    restored_body: BodyId,
) -> Result<f64, TestkitError> {
    let baseline_state = baseline
        .world
        .state(baseline_body)
        .ok_or(TestkitError::Invariant("baseline body state missing"))?;
    let restored_state = restored
        .world
        .state(restored_body)
        .ok_or(TestkitError::Invariant("restored body state missing"))?;
    Ok(baseline_state
        .linear_velocity
        .distance(restored_state.linear_velocity))
}

fn relative_offset(rig: &HingeRig) -> Result<DVec3, TestkitError> {
    rig.relative_com_offset().ok_or(TestkitError::Invariant(
        "rig has no relative centre of mass",
    ))
}

fn relative_velocity(rig: &HingeRig) -> Result<DVec3, TestkitError> {
    rig.relative_linear_velocity()
        .ok_or(TestkitError::Invariant("rig has no relative velocity"))
}

fn angle(rig: &HingeRig) -> Result<f64, TestkitError> {
    rig.angle_rad()
        .ok_or(TestkitError::Invariant("rig has no hinge angle"))
}

/// Runs two fresh tracked rigs and compares their serialised snapshots.
pub fn determinism_entry() -> Result<DeterminismEntry, TestkitError> {
    let settings = HingeSettings::default();
    let mut first = HingeRig::floating(settings)?;
    first.run_steps(SCENARIO_STEPS, 0);
    let mut second = HingeRig::floating(settings)?;
    second.run_steps(SCENARIO_STEPS, 0);
    let first_json = serde_json::to_string(&first.world.snapshot())?;
    let second_json = serde_json::to_string(&second.world.snapshot())?;
    Ok(DeterminismEntry::new(
        "hinge",
        SCENARIO_STEPS,
        SCENARIO_STEPS,
        &first_json,
        &second_json,
    ))
}

/// Evaluates the servo, sag and saturation thresholds against the measurements.
pub fn evaluate(summary: &HingeSummary, sag: &SagReport, clamp: &ClampMeasurement) -> Vec<Check> {
    vec![
        Check::new(
            "angle_reaches_target",
            summary.max_abs_error_last_window_rad,
            CheckOp::Lt,
            ANGLE_TOLERANCE_RAD,
        ),
        Check::new(
            "angle_settles",
            summary.settled_step as f64,
            CheckOp::Le,
            SETTLED_STEP_MAX as f64,
        ),
        Check::new(
            "final_angle",
            (summary.final_angle_rad - summary.target_angle_rad).abs(),
            CheckOp::Lt,
            ANGLE_TOLERANCE_RAD,
        ),
        Check::new(
            "base_takes_the_reaction",
            summary.base_min_angle_rad,
            CheckOp::Lt,
            -0.05,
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
        Check::new(
            "sag_k1600_finite",
            sag.stiff.measured_sag_rad,
            CheckOp::Lt,
            SAG_STIFF_MAX_RAD,
        ),
        Check::new(
            "sag_k400_finite",
            sag.soft.measured_sag_rad,
            CheckOp::Lt,
            SAG_SOFT_MAX_RAD,
        ),
        Check::new(
            "sag_shrinks_with_stiffness",
            sag.stiff.measured_sag_rad,
            CheckOp::Lt,
            sag.soft.measured_sag_rad,
        ),
        Check::new(
            "sag_non_finite_observations",
            (sag.stiff.non_finite_observations + sag.soft.non_finite_observations) as f64,
            CheckOp::Le,
            0.0,
        ),
        Check::new(
            "clamp_target_not_reached",
            (clamp.final_angle_rad - clamp.target_angle_rad).abs(),
            CheckOp::Gt,
            CLAMP_MIN_UNREACHED_ERROR_RAD,
        ),
        Check::new(
            "clamp_angle_bounded",
            clamp.max_abs_angle_rad,
            CheckOp::Lt,
            CLAMP_MAX_ABS_ANGLE_RAD,
        ),
        Check::new(
            "clamp_non_finite_observations",
            clamp.non_finite_observations as f64,
            CheckOp::Le,
            0.0,
        ),
    ]
}

/// Builds the `hinge.json` report, including every side run.
pub fn build_report() -> Result<HingeReport, TestkitError> {
    let settings = HingeSettings::default();
    let mut tracked = HingeRig::floating(settings)?;
    let result = tracked.run_steps(SCENARIO_STEPS, SAMPLE_EVERY_STEPS);

    let stiff = sag_measurement(SAG_STIFFNESS_1_S2)?;
    let soft = sag_measurement(SAG_SOFT_STIFFNESS_1_S2)?;
    let ratio = if stiff.measured_sag_rad > 0.0 {
        soft.measured_sag_rad / stiff.measured_sag_rad
    } else {
        f64::NAN
    };
    let sag = SagReport { stiff, soft, ratio };
    let clamp = clamp_measurement()?;
    let snapshot = snapshot_continuation()?;
    let determinism = determinism_entry()?;

    let mut checks = evaluate(&result.summary, &sag, &clamp);
    checks.extend(snapshot.checks.iter().cloned());
    checks.push(Check::new(
        "determinism_byte_identical",
        if determinism.byte_identical { 1.0 } else { 0.0 },
        CheckOp::Ge,
        1.0,
    ));
    let verdict = Verdict::from_checks(&checks);

    Ok(HingeReport {
        schema: SCHEMA_VERSION,
        scenario: "hinge".to_owned(),
        environment: EnvironmentReport::new(),
        constants: HingeConstants {
            dt_s: FIXED_DT,
            steps: SCENARIO_STEPS,
            sample_every_steps: SAMPLE_EVERY_STEPS,
            target_angle_rad: TARGET_ANGLE_RAD,
            motor_stiffness_1_s2: MOTOR_STIFFNESS_1_S2,
            motor_damping_1_s: MOTOR_DAMPING_1_S,
            motor_max_torque_nm: MOTOR_MAX_TORQUE_NM,
            hinge_stiffness_1_s2: DEFAULT_STIFFNESS,
            hinge_damping_1_s: DEFAULT_DAMPING,
            axis: HINGE_AXIS.to_array(),
            gravity_m_s2: TEST_GRAVITY.to_array(),
            tracked_gravity_scale: 0.0,
            sag_gravity_scale: 1.0,
            base_density_kg_m3: BASE_DENSITY_KG_M3,
            base_blocks: BASE_BLOCKS,
            base_mass_kg: BASE_MASS_KG,
            base_mean_inertia_kg_m2: BASE_MEAN_INERTIA_KG_M2,
            arm_density_kg_m3: ARM_DENSITY_KG_M3,
            arm_blocks: ARM_BLOCKS,
            arm_mass_kg: ARM_MASS_KG,
            arm_mean_inertia_kg_m2: ARM_MEAN_INERTIA_KG_M2,
            effective_inertia_kg_m2: tracked.inertias.effective_kg_m2,
            arm_gravity_lever_m: ARM_GRAVITY_LEVER_M,
            hinge_world_m: HINGE_WORLD.to_array(),
            sag_stiffness_1_s2: vec![SAG_STIFFNESS_1_S2, SAG_SOFT_STIFFNESS_1_S2],
            sag_steps: SAG_STEPS,
            clamp_max_torque_nm: CLAMP_MAX_TORQUE_NM,
            clamp_steps: CLAMP_STEPS,
            snapshot_step: SNAPSHOT_STEP,
        },
        thresholds: HingeThresholds {
            target_angle_rad: TARGET_ANGLE_RAD,
            angle_tolerance_rad: ANGLE_TOLERANCE_RAD,
            settled_step_max: SETTLED_STEP_MAX,
            max_body_distance_m: MAX_BODY_DISTANCE_M,
            sag_stiff_max_rad: SAG_STIFF_MAX_RAD,
            sag_soft_max_rad: SAG_SOFT_MAX_RAD,
            clamp_max_torque_nm: CLAMP_MAX_TORQUE_NM,
            clamp_max_abs_angle_rad: CLAMP_MAX_ABS_ANGLE_RAD,
            clamp_min_unreached_error_rad: CLAMP_MIN_UNREACHED_ERROR_RAD,
            snapshot_position_max_m: SNAPSHOT_POSITION_TOLERANCE_M,
            snapshot_velocity_max_m_s: SNAPSHOT_VELOCITY_TOLERANCE_M_S,
            snapshot_angle_max_rad: SNAPSHOT_ANGLE_TOLERANCE_RAD,
        },
        samples: result.samples,
        summary: result.summary,
        sag,
        clamp,
        snapshot,
        determinism,
        checks,
        verdict,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_have_the_documented_masses_and_inertias() {
        let base = base_plan();
        assert_eq!(base.blocks.len(), BASE_BLOCKS);
        assert!((base.mass_kg() - BASE_MASS_KG).abs() < 1e-9);
        assert!(
            (base.mean_inertia_about_com().unwrap_or(0.0) - BASE_MEAN_INERTIA_KG_M2).abs() < 1e-9
        );

        let arm = arm_plan();
        assert_eq!(arm.blocks.len(), ARM_BLOCKS);
        assert!((arm.mass_kg() - ARM_MASS_KG).abs() < 1e-9);
        assert!(
            (arm.mean_inertia_about_com().unwrap_or(0.0) - ARM_MEAN_INERTIA_KG_M2).abs() < 1e-9
        );
    }

    #[test]
    fn anchors_coincide_at_spawn() {
        let mut world = new_world();
        let base = spawn_dynamic_plan(&mut world, &base_plan(), 0.0).expect("base");
        let arm = spawn_dynamic_plan(&mut world, &arm_plan(), 0.0).expect("arm");
        let base_state = world.state(base).expect("base state");
        let arm_state = world.state(arm).expect("arm state");
        let base_anchor = base_state.translation + base_state.rotation * BASE_ANCHOR_LOCAL;
        let arm_anchor = arm_state.translation + arm_state.rotation * ARM_ANCHOR_LOCAL;
        // f32 is the Sable backend precision: a spawn pose is rounded once.
        assert!(
            base_anchor.distance(arm_anchor) < 1e-6,
            "{base_anchor} {arm_anchor}"
        );
    }

    #[test]
    fn settled_step_rejects_nan_and_late_excursions() {
        let target = 0.5;
        let tolerance = 0.01;
        assert_eq!(settled_step(&[0.5; 5], target, tolerance), 0);
        assert_eq!(settled_step(&[0.0, 0.5, 0.5], target, tolerance), 1);
        assert_eq!(settled_step(&[0.0, 0.5, 0.0, 0.5], target, tolerance), 3);
        assert_eq!(settled_step(&[0.5, f64::NAN, 0.5], target, tolerance), 2);
    }

    #[test]
    fn hinge_angle_is_the_assembly_read_back() {
        let mut rig = HingeRig::floating(HingeSettings::default()).expect("rig");
        assert_eq!(
            rig.angle_rad(),
            rig.assembly.hinge_angle(rig.constraint, &rig.world)
        );
        assert_eq!(rig.angle_rad(), Some(0.0), "spawn pose has zero twist");
        rig.run_steps(60, 0);
        assert_eq!(
            rig.angle_rad(),
            rig.assembly.hinge_angle(rig.constraint, &rig.world)
        );
        assert!(
            rig.angle_rad().is_some_and(|angle| angle > 0.1),
            "the arm must have moved: {:?}",
            rig.angle_rad()
        );
    }

    #[test]
    fn floating_rig_registers_the_harmonic_inertia() {
        let rig = HingeRig::floating(HingeSettings::default()).expect("rig");
        let expected = 1.0 / (1.0 / BASE_MEAN_INERTIA_KG_M2 + 1.0 / ARM_MEAN_INERTIA_KG_M2);
        assert!((rig.inertias.effective_kg_m2 - expected).abs() < 1e-9);
        assert_eq!(rig.assembly.bodies().len(), 2);
        assert_eq!(rig.assembly.motors().len(), 1);
    }

    #[test]
    fn anchored_rig_uses_a_static_body_with_geometry() {
        let rig = HingeRig::anchored(HingeSettings::default()).expect("rig");
        assert_eq!(rig.world.body_kind(rig.base), Some(BodyKind::Static));
        assert_eq!(
            rig.world.body_blocks(rig.base).map(|blocks| blocks.len()),
            Some(BASE_BLOCKS)
        );
        let base = rig.world.state(rig.base).expect("base state");
        // Sable reports the descriptor mass, not zero: body_kind is the signal.
        assert_eq!(base.mass, BASE_MASS_KG);
        assert!((rig.inertias.effective_kg_m2 - ARM_MEAN_INERTIA_KG_M2).abs() < 1e-9);
        assert_eq!(rig.assembly.bodies().len(), 2);
    }
}
