//! Raycasts, terrain seams and sub-world conversions.

mod common;

use approx::assert_relative_eq;
use cogtopia_physics_api::{ForceSink, PhysicsWorld, RayFilter, StepConfig, Subworld, SubworldId};
use glam::{DQuat, DVec3, IVec3};

use common::{ALL, single_block, world};

#[test]
fn raycast_hits_terrain_at_the_expected_distance_and_normal() {
    let mut world = world();
    world.add_static_block(IVec3::new(0, -1, 0));

    let hit = world
        .raycast_world(
            DVec3::new(0.5, 2.5, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            ALL,
        )
        .expect("ray should hit the floor");

    assert_relative_eq!(hit.distance, 2.5, epsilon = 1e-3, max_relative = 1e-6);
    assert_relative_eq!(hit.point.x, 0.5, epsilon = 1e-6);
    assert_relative_eq!(hit.point.y, 0.0, epsilon = 1e-6);
    assert_relative_eq!(hit.point.z, 0.5, epsilon = 1e-6);
    assert_relative_eq!(hit.normal.y, 1.0, epsilon = 1e-6);
    assert_eq!(hit.block, Some(IVec3::new(0, -1, 0)));
    assert_eq!(hit.body, None);

    // A direction that is not normalised must not change the distance.
    let diagonal = world
        .raycast_world(
            DVec3::new(0.5, 5.0, 0.5),
            DVec3::new(0.0, -2.0, 0.0),
            10.0,
            ALL,
        )
        .expect("scaled direction should still hit");
    assert_relative_eq!(diagonal.distance, 5.0, epsilon = 1e-3);

    // Max distance is exclusive: 4.999 m is short of the 5 m floor.
    assert!(
        world
            .raycast_world(
                DVec3::new(0.5, 5.0, 0.5),
                DVec3::new(0.0, -1.0, 0.0),
                4.999,
                ALL,
            )
            .is_none()
    );
}

#[test]
fn raycast_miss_returns_none() {
    let mut world = world();
    world.add_static_block(IVec3::new(0, -1, 0));

    assert!(
        world
            .raycast_world(
                DVec3::new(0.5, 5.0, 0.5),
                DVec3::new(0.0, 1.0, 0.0),
                10.0,
                ALL,
            )
            .is_none()
    );
    assert!(
        world
            .raycast_world(
                DVec3::new(50.5, 5.0, 50.5),
                DVec3::new(0.0, -1.0, 0.0),
                10.0,
                ALL,
            )
            .is_none()
    );
    assert!(
        world
            .raycast_world(DVec3::ZERO, DVec3::ZERO, 10.0, ALL)
            .is_none()
    );
    assert!(
        world
            .raycast_world(DVec3::ZERO, DVec3::new(0.0, -1.0, 0.0), f64::NAN, ALL,)
            .is_none()
    );
}

#[test]
fn raycast_exclude_skips_the_caster() {
    let mut world = world();
    world.add_static_block(IVec3::new(0, -1, 0));
    let caster = world
        .spawn(single_block(DVec3::new(0.0, 5.0, 0.0)))
        .expect("spawn caster");

    // From inside the caster, a solid ray hits it at distance zero.
    let inside = world
        .raycast_world(
            DVec3::new(0.5, 5.5, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            ALL,
        )
        .expect("inside hit");
    assert_eq!(inside.body, Some(caster));
    assert_relative_eq!(inside.distance, 0.0, epsilon = 1e-6);

    let excluded = world
        .raycast_world(
            DVec3::new(0.5, 5.5, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            RayFilter::excluding(caster),
        )
        .expect("floor behind the caster");
    assert_eq!(excluded.body, None);
    assert_eq!(excluded.block, Some(IVec3::new(0, -1, 0)));
    assert_relative_eq!(excluded.distance, 5.5, epsilon = 1e-3);
}

#[test]
fn raycast_filter_respects_static_and_kinematic_flags() {
    let mut world = world();
    world.add_static_block(IVec3::new(0, -1, 0));
    let mut kinematic = single_block(DVec3::new(0.0, 5.0, 0.0));
    kinematic.kind = cogtopia_physics_api::BodyKind::Kinematic;
    let kinematic = world.spawn(kinematic).expect("spawn kinematic");

    let no_static = world
        .raycast_world(
            DVec3::new(0.5, 10.0, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            20.0,
            RayFilter {
                exclude: None,
                include_static: false,
                include_kinematic: true,
            },
        )
        .expect("kinematic body");
    assert_eq!(no_static.body, Some(kinematic));
    assert_relative_eq!(no_static.distance, 4.0, epsilon = 1e-3);

    let no_kinematic = world
        .raycast_world(
            DVec3::new(0.5, 10.0, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            20.0,
            RayFilter {
                exclude: None,
                include_static: true,
                include_kinematic: false,
            },
        )
        .expect("terrain");
    assert_eq!(no_kinematic.body, None);
    assert_relative_eq!(no_kinematic.distance, 10.0, epsilon = 1e-3);

    // The contract's Default includes static and kinematic bodies, so the
    // nearest hit is the kinematic body at 4 m, before the terrain at 10 m.
    let default_hit = world
        .raycast_world(
            DVec3::new(0.5, 10.0, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            20.0,
            RayFilter::default(),
        )
        .expect("default filter includes kinematic bodies");
    assert_eq!(default_hit.body, Some(kinematic));
    assert_relative_eq!(default_hit.distance, 4.0, epsilon = 1e-3);

    let nothing = RayFilter {
        exclude: None,
        include_static: false,
        include_kinematic: false,
    };
    assert!(
        world
            .raycast_world(
                DVec3::new(0.5, 10.0, 0.5),
                DVec3::new(0.0, -1.0, 0.0),
                20.0,
                nothing,
            )
            .is_none()
    );
}

#[test]
fn terrain_chunk_seam_does_not_catch_a_slider() {
    let mut world = world();
    // Three 16-block sections along +X: the seams are x = 16 and x = 32.
    world.add_static_blocks_with_friction(
        (0..48).flat_map(|x| (0..4).map(move |z| IVec3::new(x, -1, z))),
        0.0,
    );

    let mut desc = single_block(DVec3::new(2.5, 0.0, 1.5));
    desc.blocks[0].friction = 0.0;
    desc.linear_velocity = DVec3::new(8.0, 0.0, 0.0);
    let body = world.spawn(desc).expect("spawn slider");

    for _ in 0..120 {
        world.step(&StepConfig::default());
        let state = world.state(body).expect("state");
        assert!(
            state.translation.y.abs() < 0.01,
            "slider caught at step: {state:?}"
        );
        assert!(
            state.linear_velocity.y.abs() < 0.02,
            "vertical velocity spike at the seam: {state:?}"
        );
    }

    let state = world.state(body).expect("state");
    assert!(
        state.translation.x > 16.5,
        "slider did not cross the first seam: {state:?}"
    );
    assert!(state.angular_velocity.length() < 0.05, "{state:?}");
    assert_relative_eq!(state.translation.z, 1.5, epsilon = 1e-2);
}

#[test]
fn subworld_transform_round_trips_for_bodies() {
    let mut world = world();
    let subworld = Subworld {
        id: SubworldId(42),
        origin: IVec3::new(1000, 64, -1000),
        rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
        scale: 1.0,
    };
    world.add_subworld(subworld).expect("add subworld");

    let local = DVec3::new(3.0, 5.0, 7.0);
    let world_position = subworld.local_to_world(local);
    let body = world
        .spawn_assembly(
            Some(subworld.id),
            IVec3::ZERO,
            &[IVec3::ZERO],
            world_position,
            subworld.rotation,
        )
        .expect("spawn in subworld");

    let (translation, rotation) = world
        .body_transform_in_subworld(body)
        .expect("subworld transform");
    // f32 at |x| ≈ 1000 has a 6e-5 m step; 0.1 mm is a generous bound.
    approx::assert_relative_eq!(translation.x, local.x, epsilon = 1e-4);
    approx::assert_relative_eq!(translation.y, local.y, epsilon = 1e-4);
    approx::assert_relative_eq!(translation.z, local.z, epsilon = 1e-4);
    let expected_rotation = subworld.rotation.conjugate() * subworld.rotation;
    approx::assert_relative_eq!(rotation.x, expected_rotation.x, epsilon = 1e-6);
    approx::assert_relative_eq!(rotation.y, expected_rotation.y, epsilon = 1e-6);
    approx::assert_relative_eq!(rotation.z, expected_rotation.z, epsilon = 1e-6);
    approx::assert_relative_eq!(rotation.w, expected_rotation.w, epsilon = 1e-6);

    let back = world
        .subworld_to_world(subworld.id, translation)
        .expect("to world");
    approx::assert_relative_eq!(back.x, world_position.x, epsilon = 1e-4);
    approx::assert_relative_eq!(back.y, world_position.y, epsilon = 1e-4);
    approx::assert_relative_eq!(back.z, world_position.z, epsilon = 1e-4);

    let re_local = world
        .world_to_subworld(subworld.id, world_position)
        .expect("to local");
    approx::assert_relative_eq!(re_local.x, local.x, epsilon = 1e-4);
    approx::assert_relative_eq!(re_local.y, local.y, epsilon = 1e-4);
    approx::assert_relative_eq!(re_local.z, local.z, epsilon = 1e-4);
}

#[test]
fn raycast_from_subworld_translates_the_ray_origin() {
    let mut world = world();
    world.add_static_blocks((16..24).flat_map(|x| (0..4).map(move |z| IVec3::new(x, -1, z))));
    let subworld = Subworld::new(SubworldId(7), IVec3::new(16, 0, 0));
    world.add_subworld(subworld).expect("add subworld");

    let hit = world
        .raycast_from_subworld(
            subworld.id,
            DVec3::new(0.5, 5.0, 1.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            ALL,
        )
        .expect("subworld ray should hit terrain");
    assert_relative_eq!(hit.distance, 5.0, epsilon = 1e-3);
    assert_eq!(hit.block, Some(IVec3::new(16, -1, 1)));
    assert_relative_eq!(hit.point.x, 16.5, epsilon = 1e-3);
}
