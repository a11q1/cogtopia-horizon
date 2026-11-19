//! Dynamics behaviour: gravity, contacts, stacks, mass scaling and forces.

mod common;

use approx::assert_relative_eq;
use cogtopia_physics_api::{BodyKind, ForceSink, PhysicsWorld, StepConfig};
use glam::{DQuat, DVec3, IVec3};
use sable_core::SableWorld;

use common::{add_floor, assert_finite, assert_state_close, set_mass, single_block, world};

#[test]
fn free_fall_matches_the_analytic_solution_within_one_percent() {
    let mut world = world();
    let body = world
        .spawn(single_block(DVec3::new(0.0, 20.0, 0.0)))
        .expect("spawn");

    for _ in 0..60 {
        world.step(&StepConfig::default());
    }

    let state = world.state(body).expect("state");
    let drop = 20.0 - state.translation.y;
    assert_finite(state.translation);

    // ½ g t² = 16 m for g = 32 m/s² and t = 1 s.
    assert_relative_eq!(drop, 16.0, max_relative = 0.01);

    // Rapier 0.36's integrator lands at ½ g t² (1 + dt/4), not exactly ½ g t².
    // This pins the measured discretisation instead of hiding it: 0.42 % at
    // 60 Hz, 0.10 % at 240 Hz.
    assert_relative_eq!(drop, 16.0 * (1.0 + 1.0 / 240.0), max_relative = 1e-3);
    assert_relative_eq!(state.translation.x, 0.0, epsilon = 1e-6);
    assert_relative_eq!(state.translation.z, 0.0, epsilon = 1e-6);
}

#[test]
fn falling_box_lands_and_stops_on_a_plane() {
    let mut world = world();
    add_floor(&mut world, 0..8, 0..8, -1);
    let body = world
        .spawn(single_block(DVec3::new(3.0, 3.0, 3.0)))
        .expect("spawn");

    for _ in 0..240 {
        world.step(&StepConfig::default());
    }

    let state = world.state(body).expect("state");
    assert_finite(state.translation);
    // Body origin is the block's bottom corner, so rest is y ≈ 0.
    assert!(
        (-0.02..=0.02).contains(&state.translation.y),
        "box should rest on the plane, got y = {}",
        state.translation.y
    );
    assert!(
        state.linear_velocity.length() < 0.05,
        "box should have stopped, got v = {:?}",
        state.linear_velocity
    );
}

#[test]
fn thousand_kilogram_box_rests_without_sinking_more_than_one_centimetre() {
    let mut world = world();
    add_floor(&mut world, 0..8, 0..8, -1);
    let body = world
        .spawn(single_block(DVec3::new(3.0, 0.0, 3.0)))
        .expect("spawn");

    for _ in 0..180 {
        world.step(&StepConfig::default());
    }

    let state = world.state(body).expect("state");
    let bottom = state.translation.y; // block min.y == 0 in body-local space.
    assert!(
        bottom >= -0.01,
        "a 1000 kg box sank {bottom} m into the terrain"
    );
    assert!(bottom <= 0.01, "box floated above the terrain: {bottom}");
    approx::assert_relative_eq!(state.mass, 1000.0, max_relative = 1e-6);
}

#[test]
fn five_block_tower_stays_standing_for_six_hundred_steps() {
    let mut world = world();
    add_floor(&mut world, 0..12, 0..12, -1);

    let mut ids = Vec::new();
    for level in 0..5 {
        ids.push(
            world
                .spawn(single_block(DVec3::new(4.5, f64::from(level), 4.5)))
                .expect("spawn tower block"),
        );
    }

    for _ in 0..600 {
        world.step(&StepConfig::default());
    }

    for (level, id) in ids.iter().enumerate() {
        let state = world.state(*id).expect("state");
        assert_finite(state.translation);
        assert_finite(state.angular_velocity);
        assert!(
            (state.translation.x - 4.5).abs() < 0.05,
            "level {level} drifted in x: {state:?}"
        );
        assert!(
            (state.translation.z - 4.5).abs() < 0.05,
            "level {level} drifted in z: {state:?}"
        );
        assert!(
            (state.translation.y - level as f64).abs() < 0.05,
            "level {level} moved vertically: {state:?}"
        );
        assert!(
            state.angular_velocity.length() < 0.2,
            "level {level} is spinning: {state:?}"
        );
    }
}

#[test]
fn doubling_the_mass_halves_the_acceleration_under_the_same_force() {
    let config = StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    };
    let mut world = SableWorld::new(config);

    let mut light = single_block(DVec3::new(0.0, 10.0, 0.0));
    set_mass(&mut light, 1000.0);
    let mut heavy = single_block(DVec3::new(100.0, 10.0, 0.0));
    set_mass(&mut heavy, 2000.0);

    let light = world.spawn(light).expect("spawn light");
    let heavy = world.spawn(heavy).expect("spawn heavy");
    approx::assert_relative_eq!(
        world.state(light).unwrap().mass,
        1000.0,
        max_relative = 1e-6
    );

    let force = DVec3::new(10_000.0, 0.0, 0.0);
    for _ in 0..60 {
        world.apply_force(light, force);
        world.apply_force(heavy, force);
        world.step(&config);
    }

    let v_light = world.state(light).unwrap().linear_velocity.x;
    let v_heavy = world.state(heavy).unwrap().linear_velocity.x;
    assert_relative_eq!(v_light, 10.0, max_relative = 0.01);
    assert_relative_eq!(v_heavy, 5.0, max_relative = 0.01);
    assert_relative_eq!(v_light / v_heavy, 2.0, max_relative = 0.01);
}

#[test]
fn off_centre_force_produces_the_expected_angular_velocity_sign_and_magnitude() {
    let config = StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    };
    let mut world = SableWorld::new(config);

    let top = world
        .spawn(single_block(DVec3::new(0.0, 10.0, 0.0)))
        .expect("spawn top");
    let bottom = world
        .spawn(single_block(DVec3::new(50.0, 10.0, 0.0)))
        .expect("spawn bottom");

    // One newton-second-scale impulse: F = 100 N along +Z, at the top/bottom
    // face centre. r = (0, ±0.5, 0), so τ = r × F = (±50, 0, 0) N·m.
    world.apply_force_at(top, DVec3::new(0.0, 0.0, 100.0), DVec3::new(0.5, 11.0, 0.5));
    world.apply_force_at(
        bottom,
        DVec3::new(0.0, 0.0, 100.0),
        DVec3::new(50.5, 10.0, 0.5),
    );
    world.step(&config);
    for _ in 0..9 {
        world.step(&config);
    }

    let top_state = world.state(top).expect("top state");
    let bottom_state = world.state(bottom).expect("bottom state");

    // I_com = m/6 = 166.67 kg·m² for a 1 m cube; α = 50 / 166.67 = 0.3 rad/s²;
    // one 1/60 s step gives |ω| = 0.005 rad/s. The remaining nine steps have no
    // force, so the angular velocity stays there (the sleep threshold would
    // zero it after 0.5 s, which is why this test stops well before that).
    assert!(
        top_state.angular_velocity.x > 0.0,
        "top force should spin +X: {:?}",
        top_state.angular_velocity
    );
    assert!(
        bottom_state.angular_velocity.x < 0.0,
        "bottom force should spin -X: {:?}",
        bottom_state.angular_velocity
    );
    assert_relative_eq!(
        top_state.angular_velocity.x.abs(),
        0.005,
        max_relative = 0.02
    );
    assert_relative_eq!(
        bottom_state.angular_velocity.x.abs(),
        0.005,
        max_relative = 0.02
    );
    assert!(top_state.angular_velocity.length() < 0.01);
    assert!(bottom_state.angular_velocity.length() < 0.01);

    // The same force also translates the body: a = 100/1000 = 0.1 m/s².
    assert_relative_eq!(top_state.linear_velocity.z, 0.1 / 60.0, max_relative = 0.02);
}

#[test]
fn centre_of_mass_drives_torque_and_differs_from_the_body_origin() {
    let config = StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    };
    let mut world = SableWorld::new(config);

    // Two blocks along +X: body origin at the first block's corner, local COM
    // at (1.0, 0.5, 0.5). The world COM is therefore 0.5 m from the origin on
    // every axis and 1.0 m along X.
    let body = world
        .spawn_assembly(
            None,
            IVec3::ZERO,
            &[IVec3::ZERO, IVec3::new(1, 0, 0)],
            DVec3::new(0.0, 10.0, 0.0),
            DQuat::IDENTITY,
        )
        .expect("spawn two-block assembly");

    let origin = world.body_world_transform(body).expect("transform").0;
    let com = world.centre_of_mass(body).expect("centre of mass");
    approx::assert_relative_eq!(origin.x, 0.0, epsilon = 1e-6);
    approx::assert_relative_eq!(origin.y, 10.0, epsilon = 1e-6);
    approx::assert_relative_eq!(origin.z, 0.0, epsilon = 1e-6);
    approx::assert_relative_eq!(com.x, 1.0, epsilon = 1e-6);
    approx::assert_relative_eq!(com.y, 10.5, epsilon = 1e-6);
    approx::assert_relative_eq!(com.z, 0.5, epsilon = 1e-6);
    assert!(
        (com - origin).length() > 0.9,
        "the two-block COM must not coincide with the body origin"
    );

    // BodyState::translation is the body frame origin, not the balance point.
    let state = world.state(body).expect("state");
    approx::assert_relative_eq!(state.translation.x, origin.x, epsilon = 1e-9);
    approx::assert_relative_eq!(state.translation.y, origin.y, epsilon = 1e-9);
    approx::assert_relative_eq!(state.translation.z, origin.z, epsilon = 1e-9);
    assert!((state.translation - com).length() > 0.9);

    // F = 100 N along +Z at (1, 11, 0.5). About the COM, r = (0, 0.5, 0), so
    // τ = (50, 0, 0) N·m and I_com,x = 2·(1000/6) = 333.33 kg·m².
    // ω_x = (50 / 333.33) / 60 = 0.0025 rad/s. Using point - translation
    // (= (1, 1, 0.5)) instead would give τ = (100, -100, 0) and a visible
    // ω_y ≈ -2.0e-3 rad/s, which this test rejects.
    world.apply_force_at(
        body,
        DVec3::new(0.0, 0.0, 100.0),
        DVec3::new(1.0, 11.0, 0.5),
    );
    world.step(&config);

    let state = world.state(body).expect("state");
    eprintln!(
        "2-block COM: origin={origin:?} com={com:?} omega={:?}",
        state.angular_velocity
    );
    approx::assert_relative_eq!(state.angular_velocity.x, 0.0025, max_relative = 0.02);
    approx::assert_relative_eq!(state.angular_velocity.y, 0.0, epsilon = 1e-5);
    approx::assert_relative_eq!(state.angular_velocity.z, 0.0, epsilon = 1e-5);
    approx::assert_relative_eq!(
        state.linear_velocity.z,
        100.0 / 2000.0 / 60.0,
        max_relative = 0.02
    );
}

#[test]
fn per_block_friction_changes_the_sliding_distance() {
    let mut world = world();
    world.add_static_blocks_with_friction(
        (0..40).flat_map(|x| (0..8).map(move |z| IVec3::new(x, -1, z))),
        0.6,
    );

    let mut slippery = single_block(DVec3::new(2.5, 0.0, 2.5));
    slippery.blocks[0].friction = 0.0;
    slippery.linear_velocity = DVec3::new(6.0, 0.0, 0.0);

    let mut grippy = single_block(DVec3::new(22.5, 0.0, 2.5));
    grippy.blocks[0].friction = 0.6;
    grippy.linear_velocity = DVec3::new(6.0, 0.0, 0.0);

    let start_slippery = slippery.translation;
    let start_grippy = grippy.translation;
    let slippery = world.spawn(slippery).expect("spawn slippery");
    let grippy = world.spawn(grippy).expect("spawn grippy");

    for _ in 0..30 {
        world.step(&StepConfig::default());
    }

    let slippery = world.state(slippery).expect("slippery state");
    let grippy = world.state(grippy).expect("grippy state");
    let slippery_distance = slippery.translation.x - start_slippery.x;
    let grippy_distance = grippy.translation.x - start_grippy.x;

    assert!(
        slippery_distance > grippy_distance + 0.2,
        "per-block friction should matter: slippery {slippery_distance} m, grippy {grippy_distance} m"
    );
    assert!(slippery.translation.y >= -0.01);
    assert!(grippy.translation.y >= -0.01);
}

#[test]
fn kinematic_bodies_move_at_constant_velocity_and_ignore_gravity() {
    let mut world = world();
    let mut desc = single_block(DVec3::new(0.0, 100.0, 0.0));
    desc.kind = BodyKind::Kinematic;
    desc.linear_velocity = DVec3::new(1.0, 0.0, 0.0);
    let body = world.spawn(desc).expect("spawn kinematic");

    for _ in 0..60 {
        world.step(&StepConfig::default());
    }

    let state = world.state(body).expect("state");
    assert_relative_eq!(state.translation.x, 1.0, max_relative = 0.01);
    assert_relative_eq!(state.translation.y, 100.0, epsilon = 1e-3);
    assert_relative_eq!(state.linear_velocity.x, 1.0, max_relative = 1e-6);
}

#[test]
fn sleeping_bodies_can_be_woken() {
    let mut world = world();
    add_floor(&mut world, 0..8, 0..8, -1);
    let body = world
        .spawn(single_block(DVec3::new(3.0, 0.0, 3.0)))
        .expect("spawn");

    for _ in 0..180 {
        world.step(&StepConfig::default());
    }
    assert_eq!(world.is_sleeping(body), Some(true));
    assert!(world.state(body).expect("state").asleep);

    world.wake_body(body, true);
    assert_eq!(world.is_sleeping(body), Some(false));

    // A sleeping body keeps its pose; waking it must not teleport it.
    let before = world.state(body).expect("state");
    world.step(&StepConfig::default());
    let after = world.state(body).expect("state");
    approx::assert_relative_eq!(
        after.translation.y,
        before.translation.y,
        epsilon = 1e-3,
        max_relative = 1e-6
    );
    assert_finite(after.translation);
    assert!(matches!(
        world.body_desc(body).map(|desc| desc.kind),
        Some(BodyKind::Dynamic)
    ));
}

#[test]
fn zero_and_negative_time_do_not_advance_the_world() {
    let mut world = world();
    let body = world
        .spawn(single_block(DVec3::new(0.0, 10.0, 0.0)))
        .expect("spawn");
    let before = world.state(body).expect("state");

    assert_eq!(world.advance(0.0), 0);
    assert_eq!(world.advance(-1.0), 0);
    assert_eq!(world.advance(f64::NAN), 0);
    assert_eq!(world.advance(f64::INFINITY), 0);
    assert_eq!(world.time(), 0.0);

    let after = world.state(body).expect("state");
    assert_state_close(&after, &before, 0.0);
}
