//! Deterministic scenario harness for the Cogtopia Horizon vehicle cores.
//!
//! This crate composes the four engine cores on a real [`SableWorld`]:
//!
//! * **Sable** integrates every body (there is no mock physics world);
//! * **Simulated** supplies assembly mass/centre of mass and the soft
//!   constraint that carries the hovercraft cargo;
//! * **Aeronautics** applies wing, drag and propeller forces;
//! * **Offroad** casts the suspension rays and applies tyre forces.
//!
//! The scenarios are defined below, matching `docs/testkit-scenarios.md`:
//!
//! * [`hovercraft`] climbs to and holds 5 m with four vertical propellers and
//!   four wings, while a 12.5 kg cargo hangs from a fixed Simulated constraint;
//! * [`rover`] drives a 900 kg four-wheeled chassis 5 s at full throttle and
//!   brakes to a stop on a 128 × 128 static ground;
//! * [`hinge`] drives a real articulated Sable rig (18 t base + 2 t arm) with a
//!   Simulated [`HingeMotor`](simulated_core::HingeMotor), and measures the
//!   target tracking, static sag under gravity, torque saturation and snapshot
//!   continuation;
//! * [`java_parity`] replays the Sable 2.0.3 Java oracle measurements (gravity,
//!   damping, mass table, impulse, inertia, rest) on the same engine;
//! * [`measured`] proves the two **measured** models in the Sable profile
//!   (10.951 m/s² gravity, 2.0 kg/m³ stone in the numeric game-unit scale):
//!   sail-propeller thrust on a real body, and the viscous rolling decay of a
//!   98 kg platform against its Coulomb control.
//!
//! The hovercraft, rover and hinge rigs also replay 120 steps, snapshot in
//! the middle, restore into a fresh world and compare the continuation against
//! the uninterrupted run. Each scenario also runs twice in two fresh worlds and
//! compares the serialised [`cogtopia_physics_api::WorldSnapshot`] byte for
//! byte; [`determinism`] bundles the hovercraft and rover entries, and the hinge
//! report carries its own.
//!
//! **Status: test-only engine harness.** It does not register blocks, items or
//! entities. `java_parity` is the only scenario that makes a numerical parity
//! claim, and it reports its residual instead of hiding it.

#![forbid(unsafe_code)]

mod env;
mod error;
pub mod report;

pub mod determinism;
pub mod hinge;
pub mod hovercraft;
pub mod java_parity;
pub mod measured;
pub mod rover;

pub use env::{TEST_AIR_DENSITY, TEST_GRAVITY, TestEnvironment};
pub use error::TestkitError;

use cogtopia_physics_api::StepConfig;
use sable_core::SableWorld;

/// Fixed logical step, in seconds (60 Hz), shared by every scenario.
pub const FIXED_DT: f64 = 1.0 / 60.0;

/// Step at which the mid-run snapshot is taken (2 s).
pub const SNAPSHOT_STEP: usize = 120;

/// The contract rejects any body found further than this from the world origin.
pub const MAX_BODY_DISTANCE_M: f64 = 10_000.0;

/// Workstream marker kept for the workspace audit.
pub const WORKSTREAM: &str = "testkit";

/// Compilation profile of the running test binary (`"debug"` or `"release"`).
///
/// The step-cost numbers in the reports are only comparable within the same
/// profile; this field records which one produced them.
pub fn build_profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

/// A fresh Sable world with the contract gravity, 60 Hz step and exactly one
/// fixed substep per [`SableWorld::advance`] call.
///
/// `max_substeps = 1` is deliberate: the harness calls `advance(1/60)` once per
/// logical step and would rather drop accumulated time than silently run two
/// steps in one call.
pub fn new_world() -> SableWorld {
    SableWorld::new(StepConfig {
        dt: FIXED_DT,
        max_substeps: 1,
        gravity: TEST_GRAVITY,
    })
}
