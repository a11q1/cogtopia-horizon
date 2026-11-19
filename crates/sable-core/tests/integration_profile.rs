//! `IntegrationProfile` behaviour: default equivalence, determinism, explicit
//! damping and substep refinement.
//!
//! The default profile must stay bit-identical to `SableWorld::new`; the
//! explicit profile is a deliberate change of integrator and is only checked
//! against its own documented recurrence.

use cogtopia_physics_api::{
    BlockCollider, BodyDesc, BodyKind, ForceSink, PhysicsWorld, StepConfig,
};
use glam::{DQuat, DVec3, IVec3};
use sable_core::{IntegrationProfile, SableWorld};

const DT: f64 = 1.0 / 60.0;

fn config(gravity_y: f64) -> StepConfig {
    StepConfig {
        dt: DT,
        max_substeps: 1,
        gravity: DVec3::new(0.0, gravity_y, 0.0),
    }
}

fn block(block: IVec3, origin: IVec3, density: f64) -> BlockCollider {
    BlockCollider::cube(block, origin, density)
}

fn desc(translation: DVec3, linear_velocity: DVec3, damping: f64) -> BodyDesc {
    BodyDesc {
        kind: BodyKind::Dynamic,
        subworld: None,
        translation,
        rotation: DQuat::IDENTITY,
        linear_velocity,
        angular_velocity: DVec3::new(0.0, 0.0, 0.25),
        blocks: vec![block(IVec3::ZERO, IVec3::ZERO, 1_000.0)],
        mass_override: None,
        linear_damping: damping,
        angular_damping: damping,
        gravity_scale: 1.0,
        ccd: false,
    }
}

/// A small scenario with two dynamic bodies, one force and 30 steps.
fn run(profile: IntegrationProfile, apply_profile: bool) -> String {
    let mut world = SableWorld::new(config(-9.81));
    if apply_profile {
        world = world.with_integration(profile);
    }
    let first = world
        .spawn_body(desc(DVec3::new(0.5, 10.5, 0.5), DVec3::ZERO, 0.3))
        .expect("first body");
    let second = world
        .spawn_body(desc(
            DVec3::new(3.5, 8.5, 0.5),
            DVec3::new(1.0, 0.0, 0.0),
            0.0,
        ))
        .expect("second body");
    for step in 0..30 {
        if step == 5 {
            world.apply_force(first, DVec3::new(0.0, 200.0, 50.0));
            world.apply_torque(second, DVec3::new(0.0, 10.0, 0.0));
        }
        if step == 12 {
            world.wake_body(second, false);
        }
        let advanced = world.advance(DT);
        assert_eq!(advanced, 1, "one fixed step per advance");
    }
    serde_json::to_string(&world.snapshot()).expect("serialize snapshot")
}

fn explicit(substeps: u32) -> IntegrationProfile {
    IntegrationProfile::new(substeps, true)
}

#[test]
fn new_world_uses_the_default_profile() {
    let world = SableWorld::new(config(-9.81));
    assert!(world.integration().is_default());
    assert_eq!(world.integration(), IntegrationProfile::default());
    assert_eq!(world.integration().substeps, 1);
    assert!(!world.integration().explicit_damping);
}

#[test]
fn default_profile_is_bit_identical_to_the_shipped_world() {
    let shipped = run(IntegrationProfile::default(), false);
    let reinstalled = run(IntegrationProfile::default(), true);
    assert_eq!(
        shipped, reinstalled,
        "installing the default profile must not change a single bit"
    );
}

#[test]
fn default_profile_matches_the_implicit_world_after_a_long_run() {
    // 600 steps of the same trace: the default profile is not just equal at
    // step 30, it is the same integrator for the whole run.
    let mut plain = SableWorld::new(config(-9.81));
    let mut profiled =
        SableWorld::new(config(-9.81)).with_integration(IntegrationProfile::default());
    let a = plain
        .spawn_body(desc(DVec3::new(0.5, 50.5, 0.5), DVec3::ZERO, 0.2))
        .expect("body");
    let b = profiled
        .spawn_body(desc(DVec3::new(0.5, 50.5, 0.5), DVec3::ZERO, 0.2))
        .expect("body");
    for _ in 0..600 {
        plain.advance(DT);
        profiled.advance(DT);
    }
    let a_state = plain.state(a).expect("state");
    let b_state = profiled.state(b).expect("state");
    assert_eq!(
        a_state.translation.to_array().map(f64::to_bits),
        b_state.translation.to_array().map(f64::to_bits)
    );
    assert_eq!(
        a_state.linear_velocity.to_array().map(f64::to_bits),
        b_state.linear_velocity.to_array().map(f64::to_bits)
    );
    assert_eq!(a_state.asleep, b_state.asleep);
}

#[test]
fn explicit_profile_is_deterministic_on_replay() {
    for substeps in [1, 2, 4, 8] {
        let first = run(explicit(substeps), true);
        let second = run(explicit(substeps), true);
        assert_eq!(first, second, "replay diverged at {substeps} substep(s)");
    }
}

#[test]
fn explicit_damping_applies_the_tick_recurrence_once() {
    // No gravity, d = 0.5, v0 = 10 m/s: one tick must give exactly
    // v0 * (1 - d*dt). If Rapier damped as well the result would be lower by
    // about 2*d*dt (1.7 %), far above the 1e-6 tolerance.
    let mut world = SableWorld::new(config(0.0)).with_integration(explicit(4));
    let body = world
        .spawn_body(desc(DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0), 0.5))
        .expect("body");
    world.advance(DT);
    let state = world.state(body).expect("state");
    let expected = 10.0 * (1.0 - 0.5 * DT);
    assert!(
        (state.linear_velocity.x - expected).abs() < 1e-6,
        "v = {} instead of {expected}",
        state.linear_velocity.x
    );
    // The descriptor keeps the coefficient for snapshots.
    assert_eq!(
        world.body_desc(body).expect("desc").linear_damping,
        f64::from(0.5_f32)
    );
    // Angular damping uses the same recurrence.
    let expected_omega = 0.25 * (1.0 - 0.5 * DT);
    assert!((state.angular_velocity.z - expected_omega).abs() < 1e-6);
}

#[test]
fn switching_to_explicit_mid_run_retunes_existing_bodies() {
    let mut world = SableWorld::new(config(0.0));
    let body = world
        .spawn_body(desc(DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0), 0.5))
        .expect("body");
    world.advance(DT);
    let implicit = world.state(body).expect("state").linear_velocity.x;
    assert!((implicit - 10.0 / (1.0 + 0.5 * DT)).abs() < 1e-6);

    let mut world = world.with_integration(explicit(1));
    world.advance(DT);
    let explicit_v = world.state(body).expect("state").linear_velocity.x;
    assert!(
        (explicit_v - implicit * (1.0 - 0.5 * DT)).abs() < 1e-6,
        "switch did not take effect: {explicit_v}"
    );
}

#[test]
fn substeps_refine_free_fall_towards_the_closed_form() {
    // Damping is zero, so the exact continuous drop is 0.5*g*t^2 and every
    // symplectic scheme lands above it by 0.5*g*t*h. More substeps means a
    // smaller h and a smaller offset.
    let g = 9.81;
    let analytic = |t: f64| -0.5 * g * t * t;
    let mut errors = Vec::new();
    for substeps in [1u32, 4, 8] {
        let mut world = SableWorld::new(config(-g)).with_integration(explicit(substeps));
        let body = world
            .spawn_body(desc(DVec3::new(0.5, 0.5, 0.5), DVec3::ZERO, 0.0))
            .expect("body");
        for _ in 0..60 {
            world.advance(DT);
        }
        let y = world.body_world_transform(body).expect("transform").0.y - 0.5;
        let error = y - analytic(1.0);
        assert!(
            error < 0.0,
            "symplectic must fall further than the closed form, not {error}"
        );
        errors.push(-error);
    }
    assert!(errors[1] < errors[0], "4 substeps: {errors:?}");
    assert!(errors[2] < errors[1], "8 substeps: {errors:?}");
}

#[test]
fn explicit_damping_does_not_wake_a_sleeping_body() {
    let mut world = SableWorld::new(config(-9.81)).with_integration(explicit(1));
    world.add_static_blocks((0..3).flat_map(|x| (0..3).map(move |z| IVec3::new(x, -1, z))));
    let body = world
        .spawn_body(desc(DVec3::new(1.5, 0.5, 1.5), DVec3::ZERO, 0.1))
        .expect("body");
    for _ in 0..600 {
        world.advance(DT);
    }
    assert_eq!(
        world.is_sleeping(body),
        Some(true),
        "body must settle asleep"
    );
    let before = world.state(body).expect("state");
    for _ in 0..50 {
        world.advance(DT);
    }
    let after = world.state(body).expect("state");
    assert_eq!(world.is_sleeping(body), Some(true), "damping woke the body");
    assert_eq!(before.translation, after.translation);
    assert_eq!(before.linear_velocity, after.linear_velocity);
}

#[test]
fn restore_keeps_the_descriptor_damping_and_the_profile() {
    let mut world = SableWorld::new(config(-9.81)).with_integration(explicit(2));
    let body = world
        .spawn_body(desc(DVec3::new(0.5, 20.5, 0.5), DVec3::ZERO, 0.4))
        .expect("body");
    for _ in 0..10 {
        world.advance(DT);
    }
    let snapshot = world.snapshot();
    let mut restored = SableWorld::new(config(-9.81)).with_integration(explicit(2));
    restored.restore(&snapshot).expect("restore");

    assert_eq!(restored.integration(), explicit(2));
    assert_eq!(restored.body_desc(body).expect("desc").linear_damping, 0.4);
    let state = restored.state(body).expect("state");
    assert_eq!(
        state.linear_velocity.to_array().map(f64::to_bits),
        snapshot.bodies[0]
            .state
            .linear_velocity
            .to_array()
            .map(f64::to_bits)
    );
    // The restored world keeps applying the explicit recurrence: damping of
    // the restored velocity first, then the tick's gravity.
    restored.advance(DT);
    let next = restored.state(body).expect("state");
    let expected_y = state.linear_velocity.y * (1.0 - 0.4 * DT) - 9.81 * DT;
    assert!(
        (next.linear_velocity.y - expected_y).abs() < 1e-5,
        "restore lost the explicit damping: {} vs {expected_y}",
        next.linear_velocity.y
    );
}
