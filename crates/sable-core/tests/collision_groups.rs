//! Per-pair collision filtering through `PhysicsWorld::set_collision_groups`.
//!
//! The contract's predicate is strict: two bodies interact only when each
//! membership mask meets the other filter mask. These tests pin the three
//! observable consequences: default bodies collide, explicitly separated
//! layers pass through each other, and applying groups neither changes the
//! body id nor its state.

mod common;

use cogtopia_physics_api::{
    BodyDesc, BodyId, BodyKind, CollisionGroups, ForceSink, MassProperties, PhysicsWorld,
    StepConfig,
};
use glam::{DMat3, DQuat, DVec3};
use sable_core::SableWorld;

use common::{add_floor, single_block, world};

/// A world without gravity, so only contacts can move the bodies.
fn weightless_world() -> SableWorld {
    SableWorld::new(StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    })
}

#[test]
fn overlapping_dynamic_bodies_collide_with_all_groups() {
    let config = StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    };
    let mut world = weightless_world();
    let first = world
        .spawn(single_block(DVec3::ZERO))
        .expect("spawn first cube");
    // Two one-metre cubes overlapping by half a metre along X.
    let second = world
        .spawn(single_block(DVec3::new(0.5, 0.0, 0.0)))
        .expect("spawn second cube");

    assert!(world.set_collision_groups(first, CollisionGroups::ALL));
    assert!(world.set_collision_groups(second, CollisionGroups::ALL));

    for _ in 0..30 {
        world.step(&config);
    }

    let first_state = world.state(first).expect("first state");
    let second_state = world.state(second).expect("second state");
    let separation = (second_state.translation - first_state.translation).length();
    assert!(
        separation > 0.75,
        "overlapping bodies must be pushed apart, separation {separation} m"
    );
    assert!(
        first_state.linear_velocity.x < 0.0 && second_state.linear_velocity.x > 0.0,
        "the contact impulse must separate them: {:?} / {:?}",
        first_state.linear_velocity,
        second_state.linear_velocity
    );
    assert!(first_state.translation.is_finite());
    assert!(second_state.translation.is_finite());
}

#[test]
fn separated_layers_pass_through_each_other_without_a_contact() {
    let config = StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    };
    let mut world = weightless_world();
    let first = world
        .spawn(single_block(DVec3::ZERO))
        .expect("spawn first cube");
    let second = world
        .spawn(single_block(DVec3::new(0.5, 0.0, 0.0)))
        .expect("spawn second cube");

    // Layer 1 filtering out layer 2, and the exact mirror image.
    let first_groups = CollisionGroups::layer(1).excluding_layer(2);
    let second_groups = CollisionGroups::layer(2).excluding_layer(1);
    assert!(!first_groups.interacts_with(second_groups));
    assert!(world.set_collision_groups(first, first_groups));
    assert!(world.set_collision_groups(second, second_groups));

    let first_before = world.state(first).expect("first state");
    let second_before = world.state(second).expect("second state");
    for _ in 0..60 {
        world.step(&config);
    }
    let first_after = world.state(first).expect("first state");
    let second_after = world.state(second).expect("second state");

    // No contact means no impulse at all: the poses must be bit-identical.
    assert_eq!(first_after.translation, first_before.translation);
    assert_eq!(second_after.translation, second_before.translation);
    assert_eq!(first_after.rotation, first_before.rotation);
    assert_eq!(second_after.rotation, second_before.rotation);
    assert_eq!(first_after.linear_velocity, DVec3::ZERO);
    assert_eq!(second_after.linear_velocity, DVec3::ZERO);
}

#[test]
fn filtered_body_still_collides_with_unfiltered_terrain() {
    let config = StepConfig::default();
    let mut world = world();
    add_floor(&mut world, 0..4, 0..4, -1);
    let body = world
        .spawn(single_block(DVec3::new(1.0, 2.0, 1.0)))
        .expect("spawn cube");

    // Excluding another layer must not exclude the all-groups terrain.
    let groups = CollisionGroups::layer(5).excluding_layer(6);
    assert!(groups.interacts_with(CollisionGroups::ALL));
    assert!(world.set_collision_groups(body, groups));

    for _ in 0..240 {
        world.step(&config);
    }

    let state = world.state(body).expect("state");
    assert!(
        (-0.02..=0.02).contains(&state.translation.y),
        "filtered cube must still land on the terrain, got y = {}",
        state.translation.y
    );
}

#[test]
fn setting_groups_keeps_the_id_and_state_and_is_idempotent() {
    let mut world = world();
    let body = world
        .spawn(single_block(DVec3::new(2.0, 5.0, -3.0)))
        .expect("spawn cube");
    let ids_before = world.body_ids();
    let state_before = world.state(body).expect("state");
    let snapshot_before = world.snapshot();

    let groups = CollisionGroups::layer(4).excluding_layer(5);
    assert!(world.set_collision_groups(body, groups));

    assert_eq!(world.body_ids(), ids_before);
    assert_eq!(world.state(body).expect("state"), state_before);
    assert_eq!(world.snapshot(), snapshot_before);

    // Reapplying the same filter is a no-op on every observable field.
    assert!(world.set_collision_groups(body, groups));
    assert_eq!(world.state(body).expect("state"), state_before);

    // An unknown id is refused rather than silently accepted.
    assert!(!world.set_collision_groups(BodyId(9_999), groups));
    assert_eq!(world.body_ids(), ids_before);
}

#[test]
fn group_changes_are_deterministic_across_two_worlds() {
    let config = StepConfig {
        gravity: DVec3::ZERO,
        ..StepConfig::default()
    };
    let build = || {
        let mut world = weightless_world();
        let first = world
            .spawn(single_block(DVec3::ZERO))
            .expect("spawn first cube");
        let second = world
            .spawn(single_block(DVec3::new(0.5, 0.0, 0.0)))
            .expect("spawn second cube");
        assert!(world.set_collision_groups(first, CollisionGroups::layer(1).excluding_layer(2)));
        assert!(world.set_collision_groups(second, CollisionGroups::layer(2)));
        for _ in 0..30 {
            world.step(&config);
        }
        world
    };

    let first = serde_json::to_string(&build().snapshot()).expect("first snapshot JSON");
    let second = serde_json::to_string(&build().snapshot()).expect("second snapshot JSON");
    assert_eq!(first, second, "group placement must replay byte for byte");
}

#[test]
fn mass_only_body_has_no_collider_to_filter() {
    let mut world = world();
    let desc = BodyDesc {
        kind: BodyKind::Dynamic,
        subworld: None,
        translation: DVec3::new(0.0, 5.0, 0.0),
        rotation: DQuat::IDENTITY,
        linear_velocity: DVec3::ZERO,
        angular_velocity: DVec3::ZERO,
        blocks: Vec::new(),
        mass_override: Some(MassProperties {
            mass: 1.0,
            centre_of_mass: DVec3::ZERO,
            inertia: DMat3::IDENTITY,
        }),
        linear_damping: 0.0,
        angular_damping: 0.0,
        gravity_scale: 1.0,
        ccd: true,
    };
    let body = world.spawn(desc).expect("spawn mass-only body");
    assert!(
        !world.set_collision_groups(body, CollisionGroups::none()),
        "a body without colliders has nothing to filter and must say so"
    );
    assert!(world.state(body).is_some(), "the body still exists");
}
