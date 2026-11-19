//! `rover` scenario: Sable chassis + Simulated assembly plan + Offroad wheels.
//!
//! # Geometry
//!
//! The chassis is a 3 × 1 × 2 m box of six one-metre blocks at 150 kg/m³, i.e.
//! **900 kg**. The Simulated [`AssemblyPlan`] origin is block `(1, 0, 1)`, so
//! the body frame is at the bottom of the middle block: local x spans `-1..2`,
//! y `0..1`, z `-1..1`, with the centre of mass at `(0.5, 0.5, 0)`. The signed
//! x axis matters because Offroad defines the handbrake axle as the wheels with
//! `local_mount.x < 0`.
//!
//! Four wheels sit at local x `-0.55` (rear) and `1.55` (front), z ±0.8:
//! wheelbase 2.1 m, track 1.6 m. Radius 0.4 m, suspension rest 0.25 m,
//! stiffness 60 kN/m and damping 4 kN·s/m. Static load is 225 kg per wheel, so
//! the equilibrium compression is `225 · 32 / 60 000 = 0.12 m`; the chassis is
//! spawned at `0.53 m`, which is exactly `rest + radius - 0.12`, and starts
//! without a bounce.
//!
//! # Terrain
//!
//! A 128 × 128 block slab at `y = -1` (top face at `y = 0`), i.e. 16 384 static
//! blocks in 64 Sable terrain sections. The world is the real [`SableWorld`];
//! Offroad reaches the ground only through `PhysicsWorld::raycast`.
//!
//! # Drive
//!
//! Rear-wheel drive, first gear, 220 N·m peak torque, 3.2 final drive and 2.8
//! first ratio: at the idle torque factor (0.556) that is
//! `220 · 0.556 · 2.8 · 3.2 / 0.4 ≈ 2 740 N`, about 3 m/s² for 900 kg; the
//! factor rises towards 1 as the engine speed leaves idle. Five seconds at full
//! throttle therefore covers roughly 37 m, inside the 128 m slab and above the
//! 20 m contract with margin. Full service brake (bias 1.0 on all wheels, μ 0.9)
//! then stops it in under a second. The profile stops stepping once the forward
//! speed falls below 0.05 m/s, or after 10 s of braking.
//!
//! The chassis never touches the ground: the wheels carry it through the
//! suspension, so there are no Rapier contacts in this scene either. That is
//! what makes the mid-run snapshot comparison meaningful without pretending
//! Rapier's warm-start cache is in the snapshot.

use std::time::Instant;

use cogtopia_physics_api::{BodyId, BodyKind, ForceSink, PhysicsWorld, WorldSnapshot};
use glam::{DQuat, DVec3, IVec3};
pub use offroad_core::DriveInput;
use offroad_core::{EngineSpec, Vehicle, Wheel};
use sable_core::SableWorld;
use simulated_core::{Assembly, AssemblyPlan};

use crate::error::TestkitError;
use crate::report::{
    BodyDivergence, Check, CheckOp, DeterminismEntry, EnvironmentReport, SCHEMA_VERSION,
    SnapshotCheckReport, Verdict,
};
use crate::{FIXED_DT, MAX_BODY_DISTANCE_M, SNAPSHOT_STEP, new_world};

// `DriveInput` is re-exported by the frozen API and by Offroad; the scenario
// uses the Offroad one because that is what `Vehicle::step` consumes.
/// Side of the square terrain, in blocks.
pub const TERRAIN_SIDE_BLOCKS: i32 = 128;

/// Half extent of the terrain, in blocks.
pub const TERRAIN_HALF_EXTENT: i32 = TERRAIN_SIDE_BLOCKS / 2;

/// Terrain layer, in blocks. The top face is at `y = 0`.
pub const TERRAIN_BLOCK_Y: i32 = -1;

/// Number of static terrain blocks.
pub const TERRAIN_BLOCK_COUNT: usize =
    (TERRAIN_SIDE_BLOCKS as usize) * (TERRAIN_SIDE_BLOCKS as usize);

/// Chassis block density, in kg/m³.
pub const CHASSIS_DENSITY_KG_M3: f64 = 150.0;

/// Chassis length in blocks.
pub const CHASSIS_BLOCKS_X: i32 = 3;

/// Chassis width in blocks.
pub const CHASSIS_BLOCKS_Z: i32 = 2;

/// Chassis block count.
pub const CHASSIS_BLOCK_COUNT: usize = 6;

/// Chassis mass, in kg.
pub const CHASSIS_MASS_KG: f64 = 900.0;

/// Wheel radius, in metres.
pub const WHEEL_RADIUS_M: f64 = 0.4;

/// Suspension travel at zero spring force, in metres.
pub const SUSPENSION_REST_M: f64 = 0.25;

/// Suspension spring rate, in N/m.
pub const SUSPENSION_STIFFNESS_N_M: f64 = 60_000.0;

/// Suspension damper rate, in N·s/m.
pub const SUSPENSION_DAMPING_N_S_M: f64 = 4_000.0;

/// Tyre friction coefficient.
pub const WHEEL_FRICTION: f64 = 0.9;

/// Equilibrium suspension compression at rest, in metres.
pub const SPAWN_COMPRESSION_M: f64 = 0.12;

/// Chassis frame origin at spawn: the mount plane sits exactly at
/// `rest + radius - compression` above the ground.
pub const START_POSITION: DVec3 = DVec3::new(
    -40.0,
    SUSPENSION_REST_M + WHEEL_RADIUS_M - SPAWN_COMPRESSION_M,
    0.0,
);

/// Full-throttle phase length, in steps (5 s).
pub const THROTTLE_STEPS: usize = 300;

/// Maximum braking phase length, in steps (10 s).
pub const BRAKE_STEPS_MAX: usize = 600;

/// Hard cap on the whole profile, in steps.
pub const TOTAL_STEPS_MAX: usize = THROTTLE_STEPS + BRAKE_STEPS_MAX;

/// Minimum braking steps before the stop condition may fire. This avoids
/// stopping on the one-step numerical transient at the throttle/brake switch.
pub const MIN_BRAKE_STEPS: usize = 10;

/// Speed below which the braking phase is considered finished, in m/s.
pub const STOP_SPEED_M_S: f64 = 0.05;

/// Contract threshold: distance travelled, in metres.
pub const DISTANCE_MIN_M: f64 = 20.0;

/// Contract threshold: final absolute forward speed, in m/s.
pub const FINAL_SPEED_MAX_M_S: f64 = 0.5;

/// Contract threshold: minimum normal force, in newtons.
pub const NORMAL_FORCE_MIN_N: f64 = 0.0;

/// Snapshot position tolerance, in metres.
pub const SNAPSHOT_POSITION_TOLERANCE_M: f64 = 0.01;

/// Snapshot velocity tolerance, in m/s.
pub const SNAPSHOT_VELOCITY_TOLERANCE_M_S: f64 = 0.05;

/// Sample interval: every 10 steps.
pub const SAMPLE_EVERY_STEPS: usize = 10;

/// Rolling resistance coefficient.
pub const ROLLING_RESISTANCE: f64 = 0.015;

/// Peak engine torque, in N·m.
pub const ENGINE_MAX_TORQUE_NM: f64 = 220.0;

/// Idle speed, in RPM.
pub const ENGINE_IDLE_RPM: f64 = 800.0;

/// Rev limiter, in RPM.
pub const ENGINE_MAX_RPM: f64 = 6_000.0;

/// Differential ratio.
pub const FINAL_DRIVE: f64 = 3.2;

/// Forward gear ratios.
pub const GEAR_RATIOS: [f64; 4] = [2.8, 1.8, 1.3, 1.0];

/// One sampled state of the rover, every ten steps.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoverSample {
    /// Logical step.
    pub step: usize,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// Chassis frame origin x, in metres.
    pub x_m: f64,
    /// Chassis frame origin z, in metres.
    pub z_m: f64,
    /// Horizontal distance from the spawn origin, in metres.
    pub distance_m: f64,
    /// Signed forward speed, in m/s.
    pub speed_m_s: f64,
    /// Engine speed, in RPM.
    pub engine_rpm: f64,
    /// Throttle input, `0..=1`.
    pub throttle: f64,
    /// Service brake input, `0..=1`.
    pub brake: f64,
    /// Wheels with a ray hit.
    pub contacts: usize,
    /// Smallest normal force among contacting wheels, in newtons.
    pub min_normal_force_n: f64,
}

/// Measured summary of a rover run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoverSummary {
    /// Steps actually executed.
    pub steps: usize,
    /// Steps of the full-throttle phase.
    pub throttle_steps: usize,
    /// Steps of the braking phase.
    pub brake_steps: usize,
    /// Final horizontal distance from the spawn origin, in metres.
    pub distance_m: f64,
    /// Largest horizontal distance reached, in metres.
    pub max_distance_m: f64,
    /// Signed forward speed after the last step, in m/s.
    pub final_speed_m_s: f64,
    /// Smallest normal force seen on any wheel, in newtons.
    pub min_normal_force_n: f64,
    /// Largest normal force seen on any wheel, in newtons.
    pub max_normal_force_n: f64,
    /// Fewest wheels in contact on any observed step.
    pub min_contacts: usize,
    /// Most wheels in contact on any observed step.
    pub max_contacts: usize,
    /// Largest body distance from the world origin, in metres.
    pub max_body_distance_m: f64,
    /// Steps with a non-finite body state or telemetry.
    pub non_finite_observations: usize,
    /// Compilation profile that produced the timings.
    pub build_profile: String,
    /// Wall-clock time of the run, in milliseconds.
    pub wall_time_ms: f64,
    /// Wall-clock time per logical step, in microseconds (debug build).
    pub step_cost_us: f64,
}

/// Result of [`RoverRun::run_profile`].
#[derive(Debug, Clone, PartialEq)]
pub struct RoverRunResult {
    /// Samples every ten steps.
    pub samples: Vec<RoverSample>,
    /// Measured summary.
    pub summary: RoverSummary,
}

/// Constant inputs recorded in the report.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoverConstants {
    /// Fixed step, in seconds.
    pub dt_s: f64,
    /// Terrain side, in blocks.
    pub terrain_side_blocks: i32,
    /// Terrain block count.
    pub terrain_block_count: usize,
    /// Terrain layer, in blocks.
    pub terrain_block_y: i32,
    /// Chassis block density, in kg/m³.
    pub chassis_density_kg_m3: f64,
    /// Chassis block count.
    pub chassis_blocks: usize,
    /// Chassis mass, in kg.
    pub chassis_mass_kg: f64,
    /// Wheel count.
    pub wheel_count: usize,
    /// Wheel radius, in metres.
    pub wheel_radius_m: f64,
    /// Suspension rest travel, in metres.
    pub suspension_rest_m: f64,
    /// Suspension spring rate, in N/m.
    pub suspension_stiffness_n_m: f64,
    /// Suspension damper rate, in N·s/m.
    pub suspension_damping_n_s_m: f64,
    /// Tyre friction coefficient.
    pub wheel_friction: f64,
    /// Rolling resistance coefficient.
    pub rolling_resistance: f64,
    /// Peak engine torque, in N·m.
    pub engine_max_torque_nm: f64,
    /// Idle speed, in RPM.
    pub engine_idle_rpm: f64,
    /// Rev limiter, in RPM.
    pub engine_max_rpm: f64,
    /// Differential ratio.
    pub final_drive: f64,
    /// Forward gear ratios.
    pub gear_ratios: Vec<f64>,
    /// Chassis frame origin at spawn.
    pub start_position_m: [f64; 3],
}

/// Fixed input trace.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoverInputTrace {
    /// Steps at full throttle.
    pub throttle_steps: usize,
    /// Maximum braking steps.
    pub brake_steps_max: usize,
    /// Gear used by both phases.
    pub gear: i32,
    /// Throttle during the first phase.
    pub throttle: f64,
    /// Service brake during the second phase.
    pub brake: f64,
    /// Speed at which braking stops, in m/s.
    pub stop_speed_m_s: f64,
}

/// Contractual thresholds, unfiltered.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoverThresholds {
    /// Minimum distance travelled, in metres.
    pub distance_min_m: f64,
    /// Maximum final speed, in m/s.
    pub final_speed_max_m_s: f64,
    /// Minimum normal force, in newtons.
    pub normal_force_min_n: f64,
    /// Maximum body distance from the origin, in metres.
    pub max_body_distance_m: f64,
    /// Snapshot position tolerance, in metres.
    pub snapshot_position_max_m: f64,
    /// Snapshot velocity tolerance, in m/s.
    pub snapshot_velocity_max_m_s: f64,
}

/// Full `rover.json` document.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoverReport {
    /// Report schema version.
    pub schema: u32,
    /// Scenario name.
    pub scenario: String,
    /// Environment used.
    pub environment: EnvironmentReport,
    /// Constant inputs.
    pub constants: RoverConstants,
    /// Fixed input trace.
    pub input_trace: RoverInputTrace,
    /// Contractual thresholds.
    pub thresholds: RoverThresholds,
    /// Samples every ten steps, plus t = 0 and the final step.
    pub samples: Vec<RoverSample>,
    /// Measured summary.
    pub summary: RoverSummary,
    /// Mid-run snapshot comparison.
    pub snapshot: SnapshotCheckReport,
    /// Every check, including the snapshot checks.
    pub checks: Vec<Check>,
    /// Aggregate verdict.
    pub verdict: Verdict,
}

/// A live rover: world, chassis, Offroad descriptor and assembly plan.
pub struct RoverRun {
    /// Sable world that owns the dynamics.
    pub world: SableWorld,
    /// Chassis body id.
    pub chassis: BodyId,
    /// Offroad descriptor rebuilt after a restore.
    pub vehicle: Vehicle,
    /// Simulated assembly plan wrapper (no constraints in this scenario).
    pub assembly: Assembly,
    /// Logical step counter (one `advance` per step).
    pub step: usize,
    /// Last Offroad telemetry.
    pub last_telemetry: offroad_core::VehicleTelemetry,
    /// Last sanitised driver input.
    pub last_input: DriveInput,
    start_position: DVec3,
}

impl RoverRun {
    /// Builds a fresh world, adds the 128 × 128 ground and spawns the chassis.
    pub fn new() -> Result<Self, TestkitError> {
        let mut world = new_world();
        add_ground(&mut world);

        let plan = rover_plan(START_POSITION);
        let mut desc = plan
            .to_body_desc(BodyKind::Dynamic)
            .ok_or(TestkitError::Invariant("rover chassis plan has no mass"))?;
        desc.linear_damping = 0.02;
        desc.angular_damping = 0.2;
        let chassis = world.spawn_body(desc)?;

        let vehicle = build_vehicle(chassis);
        vehicle.validate()?;
        let assembly = Assembly::new(plan, chassis);

        Ok(Self {
            world,
            chassis,
            vehicle,
            assembly,
            step: 0,
            last_telemetry: offroad_core::VehicleTelemetry::default(),
            last_input: DriveInput::default(),
            start_position: START_POSITION,
        })
    }

    /// Rebuilds the terrain, restores the snapshot and recreates the Offroad
    /// descriptor with the snapshot's `BodyId`.
    ///
    /// Terrain is not part of `WorldSnapshot` (the frozen contract has no
    /// terrain field), so the same 128 × 128 slab is added before `restore`.
    pub fn from_snapshot(snapshot: &WorldSnapshot) -> Result<Self, TestkitError> {
        let mut world = new_world();
        add_ground(&mut world);
        world.restore(snapshot)?;

        let chassis = snapshot
            .bodies
            .first()
            .map(|body| body.id)
            .ok_or(TestkitError::Invariant("snapshot has no rover chassis"))?;
        let vehicle = build_vehicle(chassis);
        vehicle.validate()?;
        let assembly = Assembly::new(rover_plan(START_POSITION), chassis);
        let step = (snapshot.time / FIXED_DT).round() as usize;

        Ok(Self {
            world,
            chassis,
            vehicle,
            assembly,
            step,
            last_telemetry: offroad_core::VehicleTelemetry::default(),
            last_input: DriveInput::default(),
            start_position: START_POSITION,
        })
    }

    /// Runs one step of the contractual profile: 5 s throttle, then full brake.
    pub fn step(&mut self) -> u32 {
        let input = if self.step < THROTTLE_STEPS {
            DriveInput {
                throttle: 1.0,
                gear: 1,
                ..DriveInput::default()
            }
        } else {
            DriveInput {
                brake: 1.0,
                gear: 1,
                ..DriveInput::default()
            }
        };
        self.step_with(input)
    }

    /// Runs one logical step with an explicit driver input.
    ///
    /// This is the hook used by the zero-throttle negative control.
    pub fn step_with(&mut self, input: DriveInput) -> u32 {
        let telemetry = self.vehicle.step(&input, &mut self.world, FIXED_DT);
        self.assembly.step(&mut self.world, FIXED_DT);
        let advanced = self.world.advance(FIXED_DT);
        self.last_telemetry = telemetry;
        self.last_input = input.sanitised();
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

    /// Runs the profile until the stop condition or the 10 s braking cap.
    pub fn run_profile(&mut self, sample_every: usize) -> RoverRunResult {
        let started = Instant::now();
        let mut samples = Vec::new();
        let mut metrics = Metrics::new();
        metrics.observe(self);
        if sample_every > 0 {
            samples.push(self.sample());
        }

        for _ in 0..TOTAL_STEPS_MAX {
            let advanced = self.step();
            debug_assert_eq!(advanced, 1, "advance must run exactly one fixed step");
            metrics.observe(self);
            if sample_every > 0
                && (self.step.is_multiple_of(sample_every) || self.step == TOTAL_STEPS_MAX)
            {
                samples.push(self.sample());
            }
            if self.step >= THROTTLE_STEPS + MIN_BRAKE_STEPS
                && self.last_telemetry.speed.abs() < STOP_SPEED_M_S
            {
                break;
            }
        }
        if sample_every > 0 && samples.last().map(|sample| sample.step) != Some(self.step) {
            samples.push(self.sample());
        }

        let wall_time_ms = started.elapsed().as_secs_f64() * 1000.0;
        let step_cost_us = if self.step == 0 {
            0.0
        } else {
            wall_time_ms * 1000.0 / self.step as f64
        };
        let summary = RoverSummary {
            steps: self.step,
            throttle_steps: self.step.min(THROTTLE_STEPS),
            brake_steps: self.step.saturating_sub(THROTTLE_STEPS),
            distance_m: self.distance_m(),
            max_distance_m: metrics.max_distance_m,
            final_speed_m_s: self.last_telemetry.speed,
            min_normal_force_n: if metrics.min_normal_force_n.is_finite() {
                metrics.min_normal_force_n
            } else {
                0.0
            },
            max_normal_force_n: metrics.max_normal_force_n,
            min_contacts: if metrics.min_contacts == usize::MAX {
                0
            } else {
                metrics.min_contacts
            },
            max_contacts: metrics.max_contacts,
            max_body_distance_m: metrics.max_body_distance_m,
            non_finite_observations: metrics.non_finite_observations,
            build_profile: crate::build_profile().to_owned(),
            wall_time_ms,
            step_cost_us,
        };
        RoverRunResult { samples, summary }
    }

    /// One sample of the current state.
    pub fn sample(&self) -> RoverSample {
        let (x_m, z_m) = self
            .world
            .state(self.chassis)
            .map_or((f64::NAN, f64::NAN), |state| {
                (state.translation.x, state.translation.z)
            });
        let contacts = self
            .last_telemetry
            .wheel_contacts
            .iter()
            .filter(|contact| contact.contact)
            .count();
        let min_normal = self
            .last_telemetry
            .wheel_contacts
            .iter()
            .filter(|contact| contact.contact)
            .map(|contact| contact.normal_force)
            .fold(f64::INFINITY, f64::min);
        RoverSample {
            step: self.step,
            t_s: self.world.time(),
            x_m,
            z_m,
            distance_m: self.distance_m(),
            speed_m_s: self.last_telemetry.speed,
            engine_rpm: self.last_telemetry.engine_rpm,
            throttle: self.last_input.throttle,
            brake: self.last_input.brake,
            contacts,
            min_normal_force_n: if min_normal.is_finite() {
                min_normal
            } else {
                0.0
            },
        }
    }

    /// Horizontal distance from the spawn origin, in metres.
    pub fn distance_m(&self) -> f64 {
        let Some(state) = self.world.state(self.chassis) else {
            return f64::NAN;
        };
        let delta = state.translation - self.start_position;
        DVec3::new(delta.x, 0.0, delta.z).length()
    }

    /// True when the chassis state is finite.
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

    /// True when the last Offroad telemetry is finite.
    pub fn telemetry_finite(&self) -> bool {
        let telemetry = &self.last_telemetry;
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

fn add_ground(world: &mut SableWorld) -> usize {
    world.add_static_blocks((-TERRAIN_HALF_EXTENT..TERRAIN_HALF_EXTENT).flat_map(|x| {
        (-TERRAIN_HALF_EXTENT..TERRAIN_HALF_EXTENT).map(move |z| IVec3::new(x, TERRAIN_BLOCK_Y, z))
    }))
}

fn rover_plan(translation: DVec3) -> AssemblyPlan {
    let blocks: Vec<IVec3> = (0..CHASSIS_BLOCKS_X)
        .flat_map(|x| (0..CHASSIS_BLOCKS_Z).map(move |z| IVec3::new(x, 0, z)))
        .collect();
    AssemblyPlan::from_blocks_with_density(
        IVec3::new(1, 0, 1),
        &blocks,
        None,
        translation,
        DQuat::IDENTITY,
        CHASSIS_DENSITY_KG_M3,
    )
}

fn build_vehicle(chassis: BodyId) -> Vehicle {
    let wheel = |local_mount: DVec3, steerable: bool, driven: bool| Wheel {
        local_mount,
        radius: WHEEL_RADIUS_M,
        suspension_rest: SUSPENSION_REST_M,
        stiffness: SUSPENSION_STIFFNESS_N_M,
        damping: SUSPENSION_DAMPING_N_S_M,
        friction: WHEEL_FRICTION,
        steerable,
        driven,
        brake_bias: 1.0,
    };

    Vehicle {
        body: chassis,
        wheels: vec![
            wheel(DVec3::new(-0.55, 0.0, -0.8), false, true),
            wheel(DVec3::new(-0.55, 0.0, 0.8), false, true),
            wheel(DVec3::new(1.55, 0.0, -0.8), true, false),
            wheel(DVec3::new(1.55, 0.0, 0.8), true, false),
        ],
        mass: CHASSIS_MASS_KG,
        engine: EngineSpec {
            max_torque: ENGINE_MAX_TORQUE_NM,
            idle_rpm: ENGINE_IDLE_RPM,
            max_rpm: ENGINE_MAX_RPM,
            final_drive: FINAL_DRIVE,
            gear_ratios: GEAR_RATIOS.to_vec(),
            wheel_radius: WHEEL_RADIUS_M,
        },
        rolling_resistance: ROLLING_RESISTANCE,
    }
}

struct Metrics {
    min_normal_force_n: f64,
    max_normal_force_n: f64,
    min_contacts: usize,
    max_contacts: usize,
    max_distance_m: f64,
    max_body_distance_m: f64,
    non_finite_observations: usize,
}

impl Metrics {
    fn new() -> Self {
        Self {
            min_normal_force_n: f64::INFINITY,
            max_normal_force_n: 0.0,
            min_contacts: usize::MAX,
            max_contacts: 0,
            max_distance_m: 0.0,
            max_body_distance_m: 0.0,
            non_finite_observations: 0,
        }
    }

    fn observe(&mut self, run: &RoverRun) {
        if !run.all_states_finite() || !run.telemetry_finite() {
            self.non_finite_observations += 1;
        }

        if !run.last_telemetry.wheel_contacts.is_empty() {
            let mut contacts = 0usize;
            for contact in &run.last_telemetry.wheel_contacts {
                self.min_normal_force_n = self.min_normal_force_n.min(contact.normal_force);
                self.max_normal_force_n = self.max_normal_force_n.max(contact.normal_force);
                if contact.contact {
                    contacts += 1;
                }
            }
            self.min_contacts = self.min_contacts.min(contacts);
            self.max_contacts = self.max_contacts.max(contacts);
        }

        let distance = run.distance_m();
        if distance.is_finite() {
            self.max_distance_m = self.max_distance_m.max(distance);
        } else {
            self.max_distance_m = f64::INFINITY;
        }

        let body_distance = run.max_body_distance_m();
        if body_distance.is_finite() {
            self.max_body_distance_m = self.max_body_distance_m.max(body_distance);
        } else {
            self.max_body_distance_m = f64::INFINITY;
        }
    }
}

/// Evaluates the contractual rover thresholds against `summary`.
pub fn evaluate(summary: &RoverSummary) -> Vec<Check> {
    vec![
        Check::new(
            "distance_travelled",
            summary.distance_m,
            CheckOp::Gt,
            DISTANCE_MIN_M,
        ),
        Check::new(
            "final_speed",
            summary.final_speed_m_s.abs(),
            CheckOp::Lt,
            FINAL_SPEED_MAX_M_S,
        ),
        Check::new(
            "normal_force_non_negative",
            summary.min_normal_force_n,
            CheckOp::Ge,
            NORMAL_FORCE_MIN_N,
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
            "wheels_loaded",
            summary.max_normal_force_n,
            CheckOp::Gt,
            0.0,
        ),
    ]
}

/// Runs 240 steps uninterrupted, then 120 steps, snapshots to JSON, restores
/// into a fresh world (with the same terrain) and runs 120 more.
pub fn snapshot_continuation() -> Result<SnapshotCheckReport, TestkitError> {
    let mut baseline = RoverRun::new()?;
    baseline.run_steps(SNAPSHOT_STEP * 2);

    let mut run = RoverRun::new()?;
    run.run_steps(SNAPSHOT_STEP);
    let snapshot = run.world.snapshot();
    let json = serde_json::to_string(&snapshot)?;
    let decoded: WorldSnapshot = serde_json::from_str(&json)?;
    let mut restored = RoverRun::from_snapshot(&decoded)?;
    restored.run_steps(SNAPSHOT_STEP);

    let bodies = vec![divergence(
        "chassis",
        &baseline.world,
        &restored.world,
        baseline.chassis,
    )?];
    Ok(SnapshotCheckReport::new(
        SNAPSHOT_STEP,
        json.len(),
        bodies,
        SNAPSHOT_POSITION_TOLERANCE_M,
        SNAPSHOT_VELOCITY_TOLERANCE_M_S,
        "Rapier's contact and warm-start caches are not part of WorldSnapshot, so exact equality is not expected. The wheels are raycast force generators and the chassis does not touch the ground, so divergence comes from f32 round-off and terrain/query rebuild order.",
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

/// Runs one full determinism replay of the rover profile.
pub fn determinism_entry() -> Result<DeterminismEntry, TestkitError> {
    let mut first = RoverRun::new()?;
    let first_result = first.run_profile(SAMPLE_EVERY_STEPS);
    let mut second = RoverRun::new()?;
    let second_result = second.run_profile(SAMPLE_EVERY_STEPS);
    let first_json = serde_json::to_string(&first.world.snapshot())?;
    let second_json = serde_json::to_string(&second.world.snapshot())?;
    Ok(DeterminismEntry::new(
        "rover",
        first_result.summary.steps,
        second_result.summary.steps,
        &first_json,
        &second_json,
    ))
}

/// Builds the `rover.json` report, including the snapshot check.
pub fn build_report() -> Result<RoverReport, TestkitError> {
    let mut run = RoverRun::new()?;
    let result = run.run_profile(SAMPLE_EVERY_STEPS);
    let mut checks = evaluate(&result.summary);
    let snapshot = snapshot_continuation()?;
    checks.extend(snapshot.checks.iter().cloned());
    let verdict = Verdict::from_checks(&checks);

    Ok(RoverReport {
        schema: SCHEMA_VERSION,
        scenario: "rover".to_owned(),
        environment: EnvironmentReport::new(),
        constants: RoverConstants {
            dt_s: FIXED_DT,
            terrain_side_blocks: TERRAIN_SIDE_BLOCKS,
            terrain_block_count: TERRAIN_BLOCK_COUNT,
            terrain_block_y: TERRAIN_BLOCK_Y,
            chassis_density_kg_m3: CHASSIS_DENSITY_KG_M3,
            chassis_blocks: CHASSIS_BLOCK_COUNT,
            chassis_mass_kg: CHASSIS_MASS_KG,
            wheel_count: 4,
            wheel_radius_m: WHEEL_RADIUS_M,
            suspension_rest_m: SUSPENSION_REST_M,
            suspension_stiffness_n_m: SUSPENSION_STIFFNESS_N_M,
            suspension_damping_n_s_m: SUSPENSION_DAMPING_N_S_M,
            wheel_friction: WHEEL_FRICTION,
            rolling_resistance: ROLLING_RESISTANCE,
            engine_max_torque_nm: ENGINE_MAX_TORQUE_NM,
            engine_idle_rpm: ENGINE_IDLE_RPM,
            engine_max_rpm: ENGINE_MAX_RPM,
            final_drive: FINAL_DRIVE,
            gear_ratios: GEAR_RATIOS.to_vec(),
            start_position_m: START_POSITION.to_array(),
        },
        input_trace: RoverInputTrace {
            throttle_steps: THROTTLE_STEPS,
            brake_steps_max: BRAKE_STEPS_MAX,
            gear: 1,
            throttle: 1.0,
            brake: 1.0,
            stop_speed_m_s: STOP_SPEED_M_S,
        },
        thresholds: RoverThresholds {
            distance_min_m: DISTANCE_MIN_M,
            final_speed_max_m_s: FINAL_SPEED_MAX_M_S,
            normal_force_min_n: NORMAL_FORCE_MIN_N,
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
