//! Wall-clock cost of the measured sail-propeller law, for the workstream
//! report.
//!
//! ```sh
//! CARGO_TARGET_DIR=/root/work/target/aero cargo run --release \
//!     --example sail_cost -p aeronautics-core
//! ```

use std::hint::black_box;
use std::time::Instant;

use aeronautics_core::{SailPropeller, apply_sail_propellers};
use cogtopia_physics_api::{BodyId, BodyState, Environment, FluidSample, ForceSink};
use glam::{DQuat, DVec3};

const THRUST_STEPS: u32 = 10_000_000;
const APPLY_STEPS: u32 = 1_000_000;

struct NullSink {
    state: BodyState,
    force_sum: DVec3,
    torque_sum: DVec3,
}

impl ForceSink for NullSink {
    fn state(&self, body: BodyId) -> Option<BodyState> {
        (body == BodyId(1)).then_some(self.state)
    }

    fn apply_force(&mut self, _body: BodyId, force: DVec3) {
        self.force_sum += force;
    }

    fn apply_force_at(&mut self, _body: BodyId, force: DVec3, point: DVec3) {
        self.force_sum += force;
        self.torque_sum += (point - self.state.translation).cross(force);
    }

    fn apply_torque(&mut self, _body: BodyId, torque: DVec3) {
        self.torque_sum += torque;
    }
}

struct Air;

impl Environment for Air {
    fn gravity(&self) -> DVec3 {
        DVec3::new(0.0, -32.0, 0.0)
    }

    fn air_density(&self, _point: DVec3) -> f64 {
        1.225
    }

    fn fluid(&self, _point: DVec3) -> Option<FluidSample> {
        None
    }
}

fn rpm_to_rad_s(rpm: f64) -> f64 {
    rpm * 2.0 * std::f64::consts::PI / 60.0
}

fn main() {
    let propellers = [
        SailPropeller::new(DVec3::new(3.0, 1.0, 2.0), DVec3::X, 25, rpm_to_rad_s(-16.0)),
        SailPropeller::new(DVec3::new(3.0, 1.0, -2.0), DVec3::X, 49, rpm_to_rad_s(16.0)),
    ];

    // Law only, no sink: isolates the powf cost.
    let mut sum = 0.0;
    for propeller in &propellers {
        sum += black_box(propeller.thrust());
    }
    let start = Instant::now();
    for _ in 0..THRUST_STEPS {
        let mut total = 0.0;
        for propeller in black_box(&propellers) {
            total += black_box(propeller.thrust());
        }
        sum += black_box(total);
    }
    let thrust_elapsed = start.elapsed();

    // Full application: state read, quaternion, density gate, apply_force_at.
    let state = BodyState {
        translation: DVec3::new(1200.0, 80.0, -4000.0),
        rotation: DQuat::from_rotation_y(0.3),
        linear_velocity: DVec3::new(20.0, -1.0, 0.5),
        angular_velocity: DVec3::ZERO,
        mass: 460.0,
        asleep: false,
    };
    let mut sink = NullSink {
        state,
        force_sum: DVec3::ZERO,
        torque_sum: DVec3::ZERO,
    };
    let env = Air;
    for _ in 0..1_000 {
        apply_sail_propellers(&propellers, BodyId(1), &env, &mut sink);
    }
    let start = Instant::now();
    for _ in 0..APPLY_STEPS {
        apply_sail_propellers(
            black_box(&propellers),
            BodyId(1),
            &env,
            black_box(&mut sink),
        );
    }
    let apply_elapsed = start.elapsed();

    black_box(sum);
    black_box(sink.force_sum);
    black_box(sink.torque_sum);
    println!(
        "{} thrust() calls, 2 sail propellers, release build",
        THRUST_STEPS
    );
    println!(
        "per thrust(): {:.1} ns",
        thrust_elapsed.as_secs_f64() * 1.0e9 / f64::from(THRUST_STEPS)
    );
    println!(
        "{} applications of 2 propellers: {:.1} ns each ({:.2} us)",
        APPLY_STEPS,
        apply_elapsed.as_secs_f64() * 1.0e9 / f64::from(APPLY_STEPS),
        apply_elapsed.as_secs_f64() * 1.0e6 / f64::from(APPLY_STEPS)
    );
}
