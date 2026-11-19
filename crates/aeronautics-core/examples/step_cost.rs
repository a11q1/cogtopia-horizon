//! Wall-clock cost of one `Aircraft::step`, for the workstream report.
//!
//! ```sh
//! CARGO_TARGET_DIR=/root/work/target/aero cargo run --release \
//!     --example step_cost -p aeronautics-core
//! ```

use std::hint::black_box;
use std::time::Instant;

use aeronautics_core::{AeroSurface, Aircraft, ControlAxis, FlightInput, Propeller, SurfaceKind};
use cogtopia_physics_api::{BodyId, BodyState, Environment, FluidSample, ForceSink};
use glam::{DQuat, DVec3};

const STEPS: u32 = 1_000_000;
const DT: f64 = 1.0 / 60.0;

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

fn main() {
    let body = BodyId(1);
    let mut aircraft = Aircraft::new(body, 1200.0).with_reference_area(24.0);
    aircraft.surfaces.push(AeroSurface::wing(
        DVec3::new(1.0, 0.8, 4.0),
        DVec3::Y,
        8.0,
        4.8,
        0.28,
        0.02,
    ));
    aircraft.surfaces.push(AeroSurface::wing(
        DVec3::new(1.0, 0.8, -4.0),
        DVec3::Y,
        8.0,
        4.8,
        0.28,
        0.02,
    ));
    aircraft.surfaces.push(AeroSurface::control(
        DVec3::new(0.0, 0.6, 4.0),
        DVec3::Y,
        2.0,
        ControlAxis::Roll,
        0.35,
        4.0,
        0.3,
        0.02,
    ));
    aircraft.surfaces.push(AeroSurface::control(
        DVec3::new(0.0, 0.6, -4.0),
        DVec3::Y,
        2.0,
        ControlAxis::Roll,
        0.35,
        4.0,
        0.3,
        0.02,
    ));
    aircraft.surfaces.push(AeroSurface::control(
        DVec3::new(-6.0, 0.5, 0.0),
        DVec3::Y,
        3.0,
        ControlAxis::Pitch,
        0.4,
        4.0,
        0.3,
        0.02,
    ));
    aircraft.surfaces.push(AeroSurface::control(
        DVec3::new(-6.0, 1.0, 0.0),
        DVec3::Z,
        2.0,
        ControlAxis::Yaw,
        0.4,
        3.5,
        0.3,
        0.02,
    ));
    aircraft.surfaces.push(AeroSurface::new(
        DVec3::new(2.0, 0.0, 0.0),
        DVec3::Y,
        1.5,
        SurfaceKind::BluffBody { drag_coeff: 0.6 },
    ));
    aircraft
        .surfaces
        .push(AeroSurface::float(DVec3::new(0.0, -1.0, 0.0), 1.0));
    aircraft.propellers.push(Propeller::new(
        DVec3::new(-5.0, 0.5, 2.0),
        DVec3::X,
        0.6,
        6000.0,
        0.1,
        0.01,
    ));
    aircraft.propellers.push(Propeller::new(
        DVec3::new(-5.0, 0.5, -2.0),
        DVec3::X,
        0.6,
        6000.0,
        0.1,
        0.01,
    ));

    let state = BodyState {
        translation: DVec3::new(1200.0, 80.0, -4000.0),
        rotation: DQuat::from_rotation_y(0.3),
        linear_velocity: DVec3::new(28.0, -2.0, 3.0),
        angular_velocity: DVec3::new(0.1, 0.05, 0.02),
        mass: 1200.0,
        asleep: false,
    };
    let mut sink = NullSink {
        state,
        force_sum: DVec3::ZERO,
        torque_sum: DVec3::ZERO,
    };
    let input = black_box(FlightInput::new(0.75, 0.2, -0.3, 0.1));
    let env = Air;

    // Warm up, then measure.
    for _ in 0..1_000 {
        black_box(aircraft.step(&input, &env, &mut sink, DT));
    }
    let start = Instant::now();
    for _ in 0..STEPS {
        black_box(aircraft.step(&input, &env, black_box(&mut sink), DT));
    }
    let elapsed = start.elapsed();

    black_box(sink.force_sum);
    black_box(sink.torque_sum);
    println!("{} steps, 8 surfaces + 2 propellers, release build", STEPS);
    println!("total: {elapsed:?}");
    println!(
        "per step: {:.0} ns ({:.2} us)",
        elapsed.as_secs_f64() * 1.0e9 / f64::from(STEPS),
        elapsed.as_secs_f64() * 1.0e6 / f64::from(STEPS)
    );
    println!(
        "throughput: {:.0} steps/s",
        f64::from(STEPS) / elapsed.as_secs_f64()
    );
}
