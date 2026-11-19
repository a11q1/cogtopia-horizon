//! Deterministic tests for the offroad wheel model, driven through the
//! test-only [`FlatWorld`] fake.

use std::time::Instant;

use cogtopia_physics_api::{
    BODY_FORWARD, BODY_RIGHT, BODY_UP, BodyId, MC_GRAVITY, PhysicsWorld, StepConfig,
};
use glam::DVec3;

use super::flat_world::{Bump, FlatWorld};
use super::*;

const DT: f64 = 1.0 / 60.0;
const BODY: BodyId = BodyId(1);
const MASS: f64 = 400.0;
const STIFFNESS: f64 = 32_000.0;
const DAMPING: f64 = 2_500.0;

fn step_config() -> StepConfig {
    StepConfig {
        dt: DT,
        max_substeps: 1,
        gravity: DVec3::new(0.0, -MC_GRAVITY, 0.0),
    }
}

fn ride_height(mass: f64, stiffness: f64) -> f64 {
    let sag = mass * MC_GRAVITY / (4.0 * stiffness);
    (0.35 + 0.4 - sag).max(0.1)
}

/// Four-wheeled test rig sharing the standard geometry.
struct Rig {
    vehicle: Vehicle,
    world: FlatWorld,
}

impl Rig {
    fn new(mass: f64, stiffness: f64, damping: f64, friction: f64, torque: f64, awd: bool) -> Self {
        let wheel = |x: f64, z: f64, steerable: bool, rear: bool| Wheel {
            local_mount: DVec3::new(x, 0.0, z),
            radius: 0.35,
            suspension_rest: 0.4,
            stiffness,
            damping,
            friction,
            steerable,
            driven: awd || rear,
            brake_bias: 1.0,
        };
        let vehicle = Vehicle {
            body: BODY,
            wheels: vec![
                wheel(1.2, -0.8, true, false),
                wheel(1.2, 0.8, true, false),
                wheel(-1.2, -0.8, false, true),
                wheel(-1.2, 0.8, false, true),
            ],
            mass,
            engine: EngineSpec {
                max_torque: torque,
                idle_rpm: 800.0,
                max_rpm: 7_000.0,
                final_drive: 3.5,
                gear_ratios: vec![3.2, 2.1, 1.5, 1.1, 0.9],
                wheel_radius: 0.35,
            },
            rolling_resistance: 0.015,
        };
        let mut world = FlatWorld::new(mass, BODY);
        world.place(ride_height(mass, stiffness), 0.0);
        Self { vehicle, world }
    }

    fn at(mut self, y: f64) -> Self {
        self.world.place(y, 0.0);
        self
    }

    fn speed(&self) -> f64 {
        self.world.velocity().dot(DVec3::X)
    }

    fn run(&mut self, input: &DriveInput, steps: usize) -> VehicleTelemetry {
        let config = step_config();
        let mut last = self.vehicle.step(input, &mut self.world, DT);
        for _ in 0..steps {
            self.world.step(&config);
            last = self.vehicle.step(input, &mut self.world, DT);
        }
        last
    }

    fn settle(&mut self, steps: usize) -> VehicleTelemetry {
        self.run(&DriveInput::default(), steps)
    }

    fn mean_compression(&self, telemetry: &VehicleTelemetry) -> f64 {
        telemetry
            .wheel_contacts
            .iter()
            .map(|contact| contact.compression)
            .sum::<f64>()
            / telemetry.wheel_contacts.len() as f64
    }
}

fn assert_finite_telemetry(telemetry: &VehicleTelemetry) {
    assert!(telemetry.engine_rpm.is_finite(), "rpm");
    assert!(telemetry.speed.is_finite(), "speed");
    assert!(telemetry.longitudinal_accel.is_finite(), "accel");
    assert!(telemetry.lateral_accel.is_finite(), "lateral accel");
    assert!(telemetry.slip_ratio.is_finite(), "slip");
    for contact in &telemetry.wheel_contacts {
        assert!(contact.compression.is_finite(), "compression");
        assert!(contact.normal_force.is_finite(), "normal force");
        assert!(contact.friction_force.is_finite(), "friction force");
    }
}

#[test]
fn engine_torque_peaks_near_sixty_percent_rpm() {
    let engine = EngineSpec {
        max_torque: 500.0,
        idle_rpm: 0.0,
        max_rpm: 5_000.0,
        final_drive: 3.0,
        gear_ratios: vec![3.0],
        wheel_radius: 0.35,
    };
    let peak = engine.torque_at(3_000.0);
    assert!((peak - 500.0).abs() < 1e-9, "peak torque {peak}");
    assert!(engine.torque_at(2_000.0) < peak);
    assert!(engine.torque_at(4_000.0) < peak);
    assert!(engine.torque_at(2_000.0) > engine.torque_at(500.0));
    assert!(engine.torque_at(4_800.0) > 0.0);
    assert!((engine.torque_factor(1_000_000.0) - engine.torque_factor(5_000.0)).abs() < 1e-12);
    assert_eq!(engine.torque_at(f64::NAN), 0.0);
    assert_eq!(engine.gear_ratio(0), None);
    assert_eq!(engine.gear_ratio(1), Some(3.0));
    assert_eq!(engine.gear_ratio(-1), Some(3.0));
    assert_eq!(engine.gear_ratio(99), Some(3.0));
}

#[test]
fn static_ride_height_matches_wheel_load() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true).at(0.75);
    let telemetry = rig.settle(600);
    let expected = MASS * MC_GRAVITY / 4.0 / STIFFNESS;
    for contact in &telemetry.wheel_contacts {
        assert!(contact.contact, "wheel {} airborne", contact.wheel);
        assert!(
            (contact.compression - expected).abs() < expected * 0.02,
            "wheel {} compression {} vs {expected}",
            contact.wheel,
            contact.compression
        );
        let load = MASS * MC_GRAVITY / 4.0;
        assert!(
            (contact.normal_force - load).abs() < load * 0.05,
            "wheel {} load {}",
            contact.wheel,
            contact.normal_force
        );
    }
    assert_finite_telemetry(&telemetry);
    println!(
        "ride height: compression {:.4} m, normal force {:.1} N, body y {:.4} m",
        telemetry.wheel_contacts[0].compression,
        telemetry.wheel_contacts[0].normal_force,
        rig.world.body_state().translation.y
    );
}

#[test]
fn heavier_vehicle_compresses_more() {
    let mut previous = -1.0;
    for mass in [300.0, 400.0, 600.0] {
        let mut rig = Rig::new(mass, STIFFNESS, DAMPING, 1.0, 400.0, true).at(0.75);
        let telemetry = rig.settle(600);
        let mean = rig.mean_compression(&telemetry);
        assert!(
            mean > previous,
            "mass {mass} mean compression {mean} not above {previous}"
        );
        assert!(mean > 0.0);
        previous = mean;
    }
}

#[test]
fn bump_raises_normal_force() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    let settled = rig.settle(600);
    let before = settled.wheel_contacts[0];
    assert!(before.contact);

    rig.world.add_bump(Bump {
        centre_x: 1.2,
        centre_z: -0.8,
        half_x: 0.3,
        half_z: 0.3,
        height: 0.05,
    });
    rig.world.set_frozen(true);
    let after = rig
        .vehicle
        .step(&DriveInput::default(), &mut rig.world, DT)
        .wheel_contacts[0];

    assert!(after.contact);
    assert!(
        (after.compression - before.compression - 0.05).abs() < 1e-9,
        "compression {} -> {}",
        before.compression,
        after.compression
    );
    assert!(
        after.normal_force > before.normal_force * 1.2,
        "normal force {} -> {}",
        before.normal_force,
        after.normal_force
    );

    let unaffected = rig
        .vehicle
        .step(&DriveInput::default(), &mut rig.world, DT)
        .wheel_contacts[1];
    assert!((unaffected.normal_force - before.normal_force).abs() < 1.0);
}

struct DropResult {
    max_compression: f64,
    residual_speed: f64,
    sign_changes: usize,
}

fn drop_test(damping: f64) -> DropResult {
    let mut rig = Rig::new(MASS, STIFFNESS, damping, 1.0, 400.0, true).at(0.95);
    let config = step_config();
    let input = DriveInput::default();
    let mut max_compression: f64 = 0.0;
    let mut sign_changes = 0;
    let mut last_sign = 0.0_f64;

    for _ in 0..900 {
        let telemetry = rig.vehicle.step(&input, &mut rig.world, DT);
        for contact in &telemetry.wheel_contacts {
            max_compression = max_compression.max(contact.compression);
        }
        rig.world.step(&config);
        let speed = rig.world.velocity().y;
        if speed.abs() > 0.05 {
            let sign = speed.signum();
            if last_sign != 0.0 && sign != last_sign {
                sign_changes += 1;
            }
            last_sign = sign;
        }
    }

    DropResult {
        max_compression,
        residual_speed: rig.world.velocity().y.abs(),
        sign_changes,
    }
}

#[test]
fn damping_reduces_oscillation() {
    let undamped = drop_test(0.0);
    let damped = drop_test(DAMPING);

    assert!(
        damped.max_compression < undamped.max_compression * 0.85,
        "peak compression {} vs {}",
        damped.max_compression,
        undamped.max_compression
    );
    assert!(
        damped.residual_speed < undamped.residual_speed * 0.1,
        "residual {} vs {}",
        damped.residual_speed,
        undamped.residual_speed
    );
    assert!(
        damped.sign_changes < undamped.sign_changes,
        "bounces {} vs {}",
        damped.sign_changes,
        undamped.sign_changes
    );
    println!(
        "drop test: peak compression {:.4} m undamped vs {:.4} m damped, residual {:.4} vs {:.4} m/s, {} vs {} bounces",
        undamped.max_compression,
        damped.max_compression,
        undamped.residual_speed,
        damped.residual_speed,
        undamped.sign_changes,
        damped.sign_changes
    );
}

#[test]
fn airborne_wheels_apply_no_force() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    rig.world.place(5.0, 0.0);
    rig.world.set_frozen(true);
    let telemetry = rig.vehicle.step(&DriveInput::default(), &mut rig.world, DT);
    assert!(telemetry.wheel_contacts.iter().all(|c| !c.contact));
    assert!(
        telemetry
            .wheel_contacts
            .iter()
            .all(|c| c.normal_force == 0.0)
    );
    assert_eq!(rig.world.applied_force(), DVec3::ZERO);

    // One millimetre out of reach is still airborne.
    rig.world.place(0.35 + 0.4 + 0.001, 0.0);
    let telemetry = rig.vehicle.step(&DriveInput::default(), &mut rig.world, DT);
    assert!(telemetry.wheel_contacts.iter().all(|c| !c.contact));
}

#[test]
fn acceleration_is_bounded_by_friction() {
    let mu = 1.0;
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, mu, 2_000.0, true);
    let start = rig.speed();
    let input = DriveInput {
        throttle: 1.0,
        gear: 1,
        ..Default::default()
    };
    let telemetry = rig.run(&input, 60);
    let measured = (rig.speed() - start) / (60.0 * DT);
    let limit = mu * MC_GRAVITY;
    assert!(
        measured <= limit * 1.1,
        "acceleration {measured} above limit {limit}"
    );
    assert!(
        measured >= limit * 0.9,
        "acceleration {measured} far below limit {limit}"
    );
    assert!(telemetry.slip_ratio > 0.99);
    assert!(telemetry.longitudinal_accel > 0.0);
    println!(
        "acceleration: {measured:.3} m/s2 (limit {limit}), slip {:.3}",
        telemetry.slip_ratio
    );
}

fn braking_distance(mu: f64, initial_speed: f64) -> f64 {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, mu, 400.0, true);
    rig.world.place(ride_height(MASS, STIFFNESS), initial_speed);
    let config = step_config();
    let input = DriveInput {
        brake: 1.0,
        ..Default::default()
    };
    let start = rig.world.body_state().translation.x;
    for _ in 0..4_000 {
        let telemetry = rig.vehicle.step(&input, &mut rig.world, DT);
        rig.world.step(&config);
        if telemetry.speed.abs() < 0.2 {
            break;
        }
    }
    (rig.world.body_state().translation.x - start).abs()
}

#[test]
fn braking_distance_grows_with_speed() {
    let slow = braking_distance(0.8, 10.0);
    let fast = braking_distance(0.8, 20.0);
    assert!(slow > 0.5, "slow stop distance {slow}");
    assert!(
        fast > slow * 2.0,
        "20 m/s stop {fast} not clearly longer than 10 m/s stop {slow}"
    );
    println!("braking distance at mu 0.8: 10 m/s -> {slow:.2} m, 20 m/s -> {fast:.2} m");
}

#[test]
fn higher_friction_shortens_braking() {
    let low = braking_distance(0.6, 20.0);
    let high = braking_distance(1.2, 20.0);
    assert!(
        high < low * 0.8,
        "high friction stop {high} not shorter than low friction stop {low}"
    );
    println!("20 m/s stop: mu 0.6 -> {low:.2} m, mu 1.2 -> {high:.2} m");
}

#[test]
fn reverse_gear_decelerates_forward_motion() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    rig.world.place(ride_height(MASS, STIFFNESS), 12.0);
    let input = DriveInput {
        throttle: 1.0,
        gear: -1,
        ..Default::default()
    };
    let telemetry = rig.run(&input, 15);
    assert!(
        telemetry.longitudinal_accel < -5.0,
        "reverse accel {}",
        telemetry.longitudinal_accel
    );
    assert!(rig.speed() < 7.0, "speed {} still high", rig.speed());
}

#[test]
fn steering_produces_yaw_of_expected_sign() {
    for (steer, expected) in [(1.0, -1.0), (-1.0, 1.0)] {
        let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
        rig.world.place(ride_height(MASS, STIFFNESS), 15.0);
        rig.world.set_frozen(true);
        let input = DriveInput {
            steer,
            ..Default::default()
        };
        let _ = rig.vehicle.step(&input, &mut rig.world, DT);
        let torque = rig.world.applied_torque().dot(DVec3::Y);
        assert!(
            torque * expected > 0.0,
            "steer {steer} gave yaw torque {torque}"
        );
    }

    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    rig.world.place(ride_height(MASS, STIFFNESS), 15.0);
    let input = DriveInput {
        steer: 0.6,
        throttle: 0.3,
        gear: 2,
        ..Default::default()
    };
    rig.run(&input, 90);
    assert!(
        rig.world.yaw_rate() < -0.05,
        "yaw rate {} after turning right (expected negative about +Y)",
        rig.world.yaw_rate()
    );
}

#[test]
fn ackermann_turns_the_inner_wheel_more() {
    let rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    let outer = rig.vehicle.steer_angle(0, 1.0, 0.0);
    let inner = rig.vehicle.steer_angle(1, 1.0, 0.0);

    assert!(inner > outer, "inner {inner} vs outer {outer}");
    assert!(inner > MAX_STEER_ANGLE);
    assert!(outer < MAX_STEER_ANGLE);
    assert!(outer > 0.0);
    assert_eq!(rig.vehicle.steer_angle(2, 1.0, 0.0), 0.0);
    assert_eq!(rig.vehicle.steer_angle(99, 1.0, 0.0), 0.0);

    let fast = rig.vehicle.steer_angle(1, 1.0, STEER_FADE_SPEED);
    assert!(fast < inner * 0.6, "high-speed lock {fast}");
    assert!((rig.vehicle.steer_angle(1, 0.0, 0.0)).abs() < 1e-12);
}

#[test]
fn handbrake_locks_rear_wheels_and_adds_yaw() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, false);
    rig.world.place(ride_height(MASS, STIFFNESS), 15.0);
    let turn = DriveInput {
        throttle: 0.4,
        steer: 0.35,
        gear: 2,
        ..Default::default()
    };
    rig.run(&turn, 90);
    let yaw_before = rig.world.yaw_rate();
    assert!(yaw_before < -0.05, "no initial right turn: {yaw_before}");

    let handbrake_turn = DriveInput {
        handbrake: 1.0,
        ..turn
    };
    let telemetry = rig.run(&handbrake_turn, 12);
    let yaw_after = rig.world.yaw_rate();

    assert!(
        yaw_after < yaw_before && yaw_after.abs() > yaw_before.abs(),
        "yaw {yaw_before} -> {yaw_after} with handbrake"
    );
    assert!(
        telemetry.slip_ratio > 0.9,
        "slip proxy {} after handbrake",
        telemetry.slip_ratio
    );
}

#[test]
fn zero_speed_and_zero_mass_stay_finite() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    rig.world.set_frozen(true);
    let telemetry = rig.vehicle.step(&DriveInput::default(), &mut rig.world, DT);
    assert_eq!(telemetry.engine_rpm, 800.0);
    assert_eq!(telemetry.speed, 0.0);
    assert_eq!(telemetry.slip_ratio, 0.0);
    assert_finite_telemetry(&telemetry);

    let mut broken = rig.vehicle.clone();
    broken.mass = 0.0;
    assert_eq!(broken.validate(), Err(VehicleError::ZeroMass));
    let zero = broken.step(&DriveInput::default(), &mut rig.world, DT);
    assert_eq!(zero.wheel_contacts.len(), 4);
    assert!(zero.wheel_contacts.iter().all(|c| !c.contact));
    assert_eq!(zero.speed, 0.0);
    assert_finite_telemetry(&zero);

    let no_wheels = Vehicle {
        wheels: Vec::new(),
        ..rig.vehicle.clone()
    };
    assert_eq!(no_wheels.validate(), Err(VehicleError::NoWheels));
}

fn rpm_for(vehicle: &Vehicle, world: &mut FlatWorld, gear: i32) -> f64 {
    vehicle
        .step(
            &DriveInput {
                gear,
                ..Default::default()
            },
            world,
            DT,
        )
        .engine_rpm
}

#[test]
fn engine_rpm_follows_gear_ratio() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    rig.world.place(ride_height(MASS, STIFFNESS), 15.0);
    rig.world.set_frozen(true);

    let first = rpm_for(&rig.vehicle, &mut rig.world, 1);
    let second = rpm_for(&rig.vehicle, &mut rig.world, 2);
    let expected = 15.0 / (std::f64::consts::TAU * 0.35) * 60.0 * 3.5 * 2.1;
    assert!(
        (second - expected).abs() < expected * 0.01,
        "rpm {second} vs {expected}"
    );
    assert!(
        (second / first - 2.1 / 3.2).abs() < 0.01,
        "ratio {} vs {}",
        second / first,
        2.1 / 3.2
    );
    assert_eq!(rpm_for(&rig.vehicle, &mut rig.world, 0), 800.0);

    rig.world.place(ride_height(MASS, STIFFNESS), 300.0);
    assert_eq!(rpm_for(&rig.vehicle, &mut rig.world, 1), 7_000.0);
}

fn recorded_trace_with(model: Option<&TyreModel>) -> (Vec<VehicleTelemetry>, DVec3) {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 0.9, 600.0, true);
    rig.world.place(0.7, 8.0);
    let config = step_config();
    let mut trace = Vec::with_capacity(300);
    for step in 0..300 {
        let t = step as f64 * DT;
        let input = DriveInput {
            throttle: (t * 1.7).sin().abs(),
            steer: (t * 0.9).sin(),
            brake: if step > 220 { 0.3 } else { 0.0 },
            handbrake: if step > 260 { 0.5 } else { 0.0 },
            gear: 2,
        };
        let telemetry = match model {
            Some(model) => rig
                .vehicle
                .step_with_tyre_model(&input, &mut rig.world, DT, model),
            None => rig.vehicle.step(&input, &mut rig.world, DT),
        };
        trace.push(telemetry);
        rig.world.step(&config);
    }
    (trace, rig.world.body_state().translation)
}

fn recorded_trace() -> (Vec<VehicleTelemetry>, DVec3) {
    recorded_trace_with(None)
}

#[test]
fn force_trace_is_deterministic() {
    assert_eq!(recorded_trace(), recorded_trace());
}

#[test]
fn drive_input_is_clamped_and_nan_safe() {
    let raw = DriveInput {
        throttle: f64::NAN,
        steer: f64::INFINITY,
        brake: -5.0,
        handbrake: 7.0,
        gear: 999,
    };
    let safe = raw.sanitised();
    assert_eq!(safe.throttle, 0.0);
    assert_eq!(safe.steer, 1.0);
    assert_eq!(safe.brake, 0.0);
    assert_eq!(safe.handbrake, 1.0);
    assert_eq!(safe.gear, MAX_GEAR);

    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    let telemetry = rig.run(&raw, 10);
    assert_finite_telemetry(&telemetry);
    assert_eq!(telemetry.gear, MAX_GEAR);
}

#[test]
fn missing_body_returns_zero_telemetry() {
    let rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    let mut world = FlatWorld::new(MASS, BodyId(9));
    world.place(ride_height(MASS, STIFFNESS), 0.0);

    let telemetry = rig.vehicle.step(&DriveInput::default(), &mut world, DT);
    assert_eq!(telemetry.wheel_contacts.len(), 4);
    assert!(
        telemetry
            .wheel_contacts
            .iter()
            .all(|c| !c.contact && c.normal_force == 0.0)
    );
    assert_eq!(telemetry.engine_rpm, 800.0);
    assert_eq!(telemetry.speed, 0.0);
    assert_finite_telemetry(&telemetry);
}

#[test]
fn vehicle_telemetry_default_is_empty() {
    let telemetry = VehicleTelemetry::default();
    assert!(telemetry.wheel_contacts.is_empty(), "no wheel contact");
    assert_eq!(telemetry.engine_rpm, 0.0);
    assert_eq!(telemetry.gear, 0);
    assert_eq!(telemetry.speed, 0.0);
    assert_eq!(telemetry.longitudinal_accel, 0.0);
    assert_eq!(telemetry.lateral_accel, 0.0);
    assert_eq!(telemetry.slip_ratio, 0.0);
}

#[test]
fn neutral_gear_applies_no_traction() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    let input = DriveInput {
        throttle: 1.0,
        gear: 0,
        ..Default::default()
    };
    let telemetry = rig.run(&input, 60);
    assert!(rig.speed().abs() < 1e-9, "neutral moved at {}", rig.speed());
    assert_eq!(telemetry.engine_rpm, 800.0);
    assert_eq!(telemetry.slip_ratio, 0.0);
}

#[test]
fn canonical_axes_drive_toward_plus_x_and_steer_starboard() {
    // The shared contract frame, checked without touching the vehicle.
    assert_eq!(BODY_FORWARD, DVec3::X);
    assert_eq!(BODY_UP, DVec3::Y);
    assert_eq!(BODY_RIGHT, DVec3::Z);
    assert_eq!(BODY_FORWARD.cross(BODY_UP), BODY_RIGHT);

    // One driven wheel mounted on +X: full throttle must push along
    // BODY_FORWARD and not leak sideways.
    let solo = Vehicle {
        body: BODY,
        wheels: vec![Wheel {
            local_mount: BODY_FORWARD * 1.2,
            radius: 0.35,
            suspension_rest: 0.4,
            stiffness: STIFFNESS,
            damping: DAMPING,
            friction: 1.0,
            steerable: false,
            driven: true,
            brake_bias: 1.0,
        }],
        mass: MASS,
        engine: EngineSpec {
            max_torque: 2_000.0,
            idle_rpm: 800.0,
            max_rpm: 7_000.0,
            final_drive: 3.5,
            gear_ratios: vec![3.2],
            wheel_radius: 0.35,
        },
        rolling_resistance: 0.0,
    };
    let mut world = FlatWorld::new(MASS, BODY);
    world.place(ride_height(MASS, STIFFNESS), 0.0);
    world.set_frozen(true);
    let input = DriveInput {
        throttle: 1.0,
        gear: 1,
        ..Default::default()
    };
    let _ = solo.step(&input, &mut world, DT);
    let force = world.applied_force();
    assert!(
        force.dot(BODY_FORWARD) > 0.0,
        "drive force {force:?} does not point along +X"
    );
    assert!(
        force.dot(BODY_RIGHT).abs() < 1e-9,
        "drive force leaks sideways: {force:?}"
    );
    assert!(
        force.dot(BODY_UP) > 0.0,
        "normal force should push up: {force:?}"
    );

    // Identity rotation: the four-wheel rig advances toward world +X, not +Z.
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 2_000.0, true);
    let input = DriveInput {
        throttle: 0.5,
        gear: 1,
        ..Default::default()
    };
    rig.run(&input, 60);
    let position = rig.world.body_state().translation;
    assert!(position.x > 1.0, "moved {position:?}");
    assert!(position.z.abs() < 1e-6, "sideways drift {position:?}");

    // Positive steer turns starboard: a negative yaw torque about +Y.
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 400.0, true);
    rig.world.place(ride_height(MASS, STIFFNESS), 15.0);
    rig.world.set_frozen(true);
    let _ = rig.vehicle.step(
        &DriveInput {
            steer: 1.0,
            ..Default::default()
        },
        &mut rig.world,
        DT,
    );
    let torque = rig.world.applied_torque();
    assert!(
        torque.dot(BODY_UP) < 0.0,
        "starboard steer gave yaw torque {torque:?} about +Y"
    );
}

#[test]
fn step_cost_is_reported() {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 1.0, 2_000.0, true);
    rig.world.set_frozen(true);
    let input = DriveInput {
        throttle: 1.0,
        steer: 0.2,
        gear: 2,
        ..Default::default()
    };
    let config = step_config();
    let iterations = 100_000_u32;

    for _ in 0..1_000 {
        let _ = rig.vehicle.step(&input, &mut rig.world, DT);
        rig.world.step(&config);
    }
    let start = Instant::now();
    for _ in 0..iterations {
        let _ = rig.vehicle.step(&input, &mut rig.world, DT);
        rig.world.step(&config);
    }
    let nanos = start.elapsed().as_secs_f64() * 1e9 / f64::from(iterations);
    println!("offroad-core: {nanos:.0} ns per four-wheel step (frozen FlatWorld)");
    assert!(nanos < 100_000.0, "step cost {nanos} ns");
}

#[test]
fn from_scroll_value_reproduces_measured_suspension() {
    let standard = Wheel::from_scroll_value(DVec3::ZERO, 10, Tyre::Standard);
    assert!(
        (standard.stiffness - 4_000.0).abs() <= 4_000.0 * 0.01,
        "k {} at S=10 (measured 4 007)",
        standard.stiffness
    );
    assert!(
        (standard.damping - 106.0).abs() <= 106.0 * 0.05,
        "d {} at S=10 (measured extrapolation 106)",
        standard.damping
    );
    assert!(
        (standard.ride_height() - TYRE_RIDE_HEIGHT_STANDARD_M).abs() <= 0.02,
        "ride height {} (measured 1.4662)",
        standard.ride_height()
    );
    assert_eq!(standard.radius, STANDARD_TYRE_RADIUS_M);
    assert_eq!(
        standard.friction, 0.0,
        "the measured tyre has no Coulomb mu"
    );
    assert!(
        standard.suspension_rest < SUSPENSION_TRAVEL_M,
        "the raycast wheel cannot use the full 0.9687 m of Java travel"
    );

    // The two measured ring-down points: k = 398.6 / 797.5 N/m, d = 10.8 / 21.7.
    for (scroll, stiffness, damping) in [(1, 398.6, 10.8), (2, 797.5, 21.7)] {
        let wheel = Wheel::from_scroll_value(DVec3::ZERO, scroll, Tyre::Standard);
        assert!(
            (wheel.stiffness - stiffness).abs() / stiffness <= 0.01,
            "S={scroll} k {} vs {stiffness}",
            wheel.stiffness
        );
        assert!(
            (wheel.damping - damping).abs() / damping <= 0.05,
            "S={scroll} d {} vs {damping}",
            wheel.damping
        );
    }

    // S=0 is the fully retracted wheel; negative NBT values clamp to it.
    for scroll in [0, -3] {
        assert_eq!(
            Wheel::from_scroll_value(DVec3::ZERO, scroll, Tyre::Standard).stiffness,
            0.0
        );
    }

    // Every tyre reproduces the measured axle height above the contact.
    for (tyre, height, radius) in [
        (Tyre::Small, TYRE_RIDE_HEIGHT_SMALL_M, TYRE_RADIUS_SMALL_M),
        (
            Tyre::Standard,
            TYRE_RIDE_HEIGHT_STANDARD_M,
            STANDARD_TYRE_RADIUS_M,
        ),
        (Tyre::Large, TYRE_RIDE_HEIGHT_LARGE_M, TYRE_RADIUS_LARGE_M),
        (
            Tyre::Monstrous,
            TYRE_RIDE_HEIGHT_MONSTROUS_M,
            TYRE_RADIUS_MONSTROUS_M,
        ),
    ] {
        let wheel = Wheel::from_scroll_value(DVec3::ZERO, DEFAULT_SCROLL_VALUE, tyre);
        assert_eq!(wheel.radius, radius);
        assert!(
            (wheel.ride_height() - height).abs() < 1e-9,
            "{tyre:?} ride height {} vs {height}",
            wheel.ride_height()
        );
    }
    assert!((Tyre::Standard.extension_m() - 0.4662).abs() < 1e-9);
    assert!((Tyre::Large.extension_m() - 0.4975).abs() < 1e-9);

    println!(
        "from_scroll_value(10): k = {:.1} N/m, d = {:.2} N.s/m, ride = {:.4} m, radius = {:.2} m",
        standard.stiffness,
        standard.damping,
        standard.ride_height(),
        standard.radius
    );
}

/// Runs `steps` steps of the viscous model on a level body and returns the
/// world.
fn viscous_decay(
    initial: DVec3,
    lambda: f64,
    lateral_lambda: f64,
    dt: f64,
    steps: usize,
) -> FlatWorld {
    let mut rig = Rig::new(MASS, STIFFNESS, DAMPING, 0.0, 400.0, false);
    rig.world.place(ride_height(MASS, STIFFNESS), 0.0);
    rig.world.set_linear_velocity(initial);
    let config = StepConfig {
        dt,
        max_substeps: 1,
        gravity: DVec3::new(0.0, -MC_GRAVITY, 0.0),
    };
    let input = DriveInput::default();
    let model = TyreModel::Viscous {
        rolling_lambda: lambda,
        lateral_lambda,
    };
    let mut world = rig.world;
    let mut telemetry = rig
        .vehicle
        .step_with_tyre_model(&input, &mut world, dt, &model);
    for _ in 0..steps {
        world.step(&config);
        telemetry = rig
            .vehicle
            .step_with_tyre_model(&input, &mut world, dt, &model);
    }
    assert_finite_telemetry(&telemetry);
    assert_eq!(
        telemetry.slip_ratio, 0.0,
        "no Coulomb limit in viscous mode"
    );
    world
}

#[test]
fn viscous_rolling_drag_matches_measured_lambda() {
    let world = viscous_decay(
        DVec3::X * 10.0,
        ROLLING_DRAG_PER_S,
        LATERAL_DRAG_PER_S,
        DT,
        60,
    );
    let measured = world.velocity().x;
    let expected = 10.0 * (-ROLLING_DRAG_PER_S * 1.0).exp();
    let error = (measured - expected).abs() / expected;
    assert!(
        error <= 0.02,
        "rolling drag: {measured:.4} m/s vs {expected:.4} m/s after 1 s ({:.2} %)",
        error * 100.0
    );
    assert!(
        world.velocity().z.abs() < 1e-9,
        "rolling drag leaked laterally"
    );
    println!(
        "viscous rolling: {measured:.4} m/s vs 10·e^-0.88 = {expected:.4} m/s, error {:.2} %",
        error * 100.0
    );
}

#[test]
fn viscous_lateral_drag_matches_measured_lambda() {
    // λ_lat = 7.624 s⁻¹ needs a small step to stay within 2 % of the
    // exponential: 1/960 s over 0.3 s (2.3 time constants).
    let dt = 1.0 / 960.0;
    let steps = 288;
    let initial = 3.77;
    let world = viscous_decay(
        DVec3::Z * initial,
        ROLLING_DRAG_PER_S,
        LATERAL_DRAG_PER_S,
        dt,
        steps,
    );
    let measured = world.velocity().z;
    let expected = initial * (-LATERAL_DRAG_PER_S * steps as f64 * dt).exp();
    let error = (measured - expected).abs() / expected;
    assert!(
        error <= 0.02,
        "lateral drag: {measured:.5} m/s vs {expected:.5} m/s after 0.3 s ({:.2} %)",
        error * 100.0
    );
    assert!(
        world.velocity().x.abs() < 1e-9,
        "lateral drag leaked longitudinally"
    );
    println!(
        "viscous lateral: {measured:.5} m/s vs 3.77·e^-7.624·0.3 = {expected:.5} m/s, error {:.2} %",
        error * 100.0
    );
}

#[test]
fn coulomb_mode_is_bit_identical_to_step() {
    let direct = recorded_trace();
    let via_model = recorded_trace_with(Some(&TyreModel::Coulomb));
    assert_eq!(direct, via_model, "Coulomb model diverged from step");

    // Frozen reference measured on the pre-viscous crate (commit 4f6cb0b,
    // examples of the same 300-step trace), so a refactor of the Coulomb arm
    // cannot move the default silently.
    let (_, position) = direct;
    assert!(
        (position - FROZEN_TRACE_POSITION).length() < 1e-12,
        "default step position moved: {position:?} vs {FROZEN_TRACE_POSITION:?}"
    );
    println!("coulomb identity: final position {position:?}");
}

/// Final body position of the 300-step Coulomb trace, measured before the
/// viscous model was added.
const FROZEN_TRACE_POSITION: DVec3 = DVec3::new(
    -64.257_058_121_871_04,
    0.665_340_959_421_536_4,
    108.826_863_287_953_26,
);

#[test]
fn viscous_four_wheel_vehicle_stays_finite() {
    let mass = 120.0;
    let wheel = |x: f64, z: f64, steerable: bool, driven: bool| Wheel {
        steerable,
        driven,
        ..Wheel::from_scroll_value(DVec3::new(x, 0.0, z), DEFAULT_SCROLL_VALUE, Tyre::Standard)
    };
    let vehicle = Vehicle {
        body: BODY,
        wheels: vec![
            wheel(1.2, -0.8, true, false),
            wheel(1.2, 0.8, true, false),
            wheel(-1.2, -0.8, false, true),
            wheel(-1.2, 0.8, false, true),
        ],
        mass,
        engine: EngineSpec {
            max_torque: 200.0,
            idle_rpm: 800.0,
            max_rpm: 5_000.0,
            final_drive: 3.5,
            gear_ratios: vec![4.0, 2.1, 1.5],
            wheel_radius: STANDARD_TYRE_RADIUS_M,
        },
        rolling_resistance: 0.015,
    };
    assert_eq!(vehicle.validate(), Ok(()));

    let mut world = FlatWorld::new(mass, BODY);
    world.place(TYRE_RIDE_HEIGHT_STANDARD_M, 0.0);
    let config = step_config();
    let input = DriveInput {
        throttle: 0.6,
        gear: 1,
        ..Default::default()
    };
    let model = TyreModel::measured();
    let mut telemetry = vehicle.step_with_tyre_model(&input, &mut world, DT, &model);
    for _ in 0..900 {
        world.step(&config);
        telemetry = vehicle.step_with_tyre_model(&input, &mut world, DT, &model);
    }

    assert_finite_telemetry(&telemetry);
    for contact in &telemetry.wheel_contacts {
        assert!(contact.contact, "wheel {} airborne", contact.wheel);
        assert!(
            contact.normal_force >= 0.0,
            "wheel {} normal force {} is negative",
            contact.wheel,
            contact.normal_force
        );
        assert!(contact.normal_force.is_finite());
        assert!(contact.compression >= 0.0);
        assert!(contact.compression <= SUSPENSION_TRAVEL_M);
    }
    let state = world.body_state();
    assert!(state.translation.is_finite());
    assert!(state.linear_velocity.is_finite());
    assert!(state.translation.y > 0.5, "body sank: {state:?}");
    assert!(telemetry.speed > 1.0, "vehicle did not accelerate");
    println!(
        "viscous 4-wheel: y {:.4} m, speed {:.3} m/s, Fz {:?} N",
        state.translation.y,
        telemetry.speed,
        telemetry
            .wheel_contacts
            .iter()
            .map(|c| c.normal_force.round())
            .collect::<Vec<_>>()
    );
}
