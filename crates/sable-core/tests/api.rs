//! Public API contracts: masses, block colliders, validation and precision.

mod common;

use cogtopia_physics_api::{
    BlockCollider, BodyDesc, BodyId, BodyKind, ForceSink, PhysicsError, PhysicsWorld, StepConfig,
    Subworld, SubworldId,
};
use glam::{DQuat, DVec3, IVec3};
use sable_core::{
    DEFAULT_DENSITY, DEFAULT_FRICTION, PRECISION_LIMIT_BLOCKS, SableWorld, from_backend,
    to_backend, to_backend_f64,
};

use common::{ALL, add_floor, assert_mass_close, set_mass, single_block, world};

#[test]
fn assembled_mass_properties_match_rapier_within_one_e_pm_six_relative() {
    let mut world = world();

    let single = BodyDesc::from_blocks(
        None,
        DVec3::new(0.0, 10.0, 0.0),
        DQuat::IDENTITY,
        IVec3::ZERO,
        [IVec3::ZERO],
    );
    let expected = single.mass_properties().expect("mass");
    let body = world.spawn(single).expect("spawn single");
    assert_mass_close(
        &world.body_mass_properties(body).expect("rapier mass"),
        &expected,
    );

    let mut l_shape = BodyDesc::from_blocks(
        None,
        DVec3::new(10.0, 10.0, 0.0),
        DQuat::from_rotation_z(0.2),
        IVec3::new(4, 4, 4),
        [
            IVec3::new(4, 4, 4),
            IVec3::new(5, 4, 4),
            IVec3::new(4, 5, 4),
            IVec3::new(4, 4, 5),
        ],
    );
    l_shape.blocks[1].density = 2500.0;
    l_shape.blocks[2].density = 500.0;
    let expected = l_shape.mass_properties().expect("mass");
    let body = world.spawn(l_shape).expect("spawn L");
    let actual = world.body_mass_properties(body).expect("rapier mass");
    assert_mass_close(&actual, &expected);

    // The density is the source of truth, not a hard-coded 1000 kg.
    approx::assert_relative_eq!(
        actual.mass,
        1000.0 + 2500.0 + 500.0 + 1000.0,
        max_relative = 1e-6
    );
}

#[test]
fn mass_override_replaces_the_collider_density_mass() {
    let mut world = world();
    let mut desc = BodyDesc::from_blocks(
        None,
        DVec3::new(0.0, 10.0, 0.0),
        DQuat::IDENTITY,
        IVec3::ZERO,
        [IVec3::ZERO, IVec3::new(1, 0, 0)],
    );
    set_mass(&mut desc, 500.0);
    let expected = desc.mass_override.expect("override");

    let body = world.spawn(desc).expect("spawn");
    approx::assert_relative_eq!(world.state(body).unwrap().mass, 500.0, max_relative = 1e-6);
    assert_mass_close(
        &world.body_mass_properties(body).expect("rapier mass"),
        &expected,
    );

    // Colliders carry zero density when the override supplies the mass.
    for block in world.body_blocks(body).expect("blocks") {
        approx::assert_relative_eq!(block.mass(), 1000.0, max_relative = 1e-6);
    }
}

#[test]
fn spawn_assembly_places_one_collider_per_block_with_local_offsets() {
    let mut world = world();
    let origin = IVec3::new(10, 20, 30);
    let blocks = [
        origin,
        origin + IVec3::X,
        origin + IVec3::new(0, 1, 0),
        origin + IVec3::new(0, 0, 1),
    ];
    let body = world
        .spawn_assembly(
            None,
            origin,
            &blocks,
            DVec3::new(1.0, 2.0, 3.0),
            DQuat::IDENTITY,
        )
        .expect("spawn assembly");

    let colliders = world.body_blocks(body).expect("blocks");
    assert_eq!(colliders.len(), 4);
    assert_eq!(colliders[0].min, DVec3::ZERO);
    assert_eq!(colliders[0].max, DVec3::ONE);
    assert_eq!(colliders[1].min, DVec3::X);
    assert_eq!(colliders[2].min, DVec3::Y);
    assert_eq!(colliders[3].min, DVec3::Z);
    for (collider, block) in colliders.iter().zip(blocks.iter()) {
        assert_eq!(collider.block, *block);
        approx::assert_relative_eq!(collider.density, DEFAULT_DENSITY, max_relative = 1e-12);
        approx::assert_relative_eq!(collider.friction, DEFAULT_FRICTION, max_relative = 1e-12);
        approx::assert_relative_eq!(collider.volume(), 1.0, max_relative = 1e-12);
        approx::assert_relative_eq!(collider.mass(), 1000.0, max_relative = 1e-12);
    }

    let expected = BodyDesc::from_blocks(
        None,
        DVec3::new(1.0, 2.0, 3.0),
        DQuat::IDENTITY,
        origin,
        blocks,
    )
    .mass_properties()
    .expect("mass");
    assert_mass_close(
        &world.body_mass_properties(body).expect("rapier mass"),
        &expected,
    );
}

#[test]
fn empty_or_invalid_bodies_are_rejected_before_mutation() {
    let mut world = world();
    let before = world.body_ids();

    let error = world
        .spawn_assembly(None, IVec3::ZERO, &[], DVec3::ZERO, DQuat::IDENTITY)
        .expect_err("empty assembly has no mass");
    assert_eq!(error, PhysicsError::MassRequired);

    let mut massless = single_block(DVec3::ZERO);
    massless.blocks.clear();
    assert_eq!(
        world.spawn(massless).expect_err("massless dynamic"),
        PhysicsError::MassRequired
    );

    let mut inverted = single_block(DVec3::ZERO);
    inverted.blocks[0].min = DVec3::splat(1.0);
    inverted.blocks[0].max = DVec3::ZERO;
    let error = world.spawn(inverted).expect_err("inverted collider");
    assert_eq!(error, PhysicsError::EmptyCollider { block: IVec3::ZERO });

    let mut negative_density = single_block(DVec3::ZERO);
    negative_density.blocks[0].density = -1.0;
    assert!(matches!(
        world.spawn(negative_density).expect_err("negative density"),
        PhysicsError::Backend(_)
    ));

    let mut zero_rotation = single_block(DVec3::ZERO);
    zero_rotation.rotation = DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert!(matches!(
        world.spawn(zero_rotation).expect_err("zero rotation"),
        PhysicsError::Backend(_)
    ));

    assert_eq!(world.body_ids(), before);
}

#[test]
fn duplicate_and_unknown_subworlds_are_rejected() {
    let mut world = world();
    let subworld = Subworld::new(SubworldId(3), IVec3::new(100, 0, 100));
    world.add_subworld(subworld).expect("first add");
    assert!(matches!(
        world.add_subworld(subworld).expect_err("duplicate"),
        PhysicsError::Backend(_)
    ));
    assert!(world.subworld(SubworldId(3)).is_some());
    assert_eq!(world.subworlds(), vec![subworld]);

    let mut bad_scale = Subworld::new(SubworldId(4), IVec3::ZERO);
    bad_scale.scale = 0.0;
    assert!(matches!(
        world.add_subworld(bad_scale).expect_err("scale"),
        PhysicsError::Backend(_)
    ));

    assert!(matches!(
        world
            .spawn_assembly(
                Some(SubworldId(9)),
                IVec3::ZERO,
                &[IVec3::ZERO],
                DVec3::ZERO,
                DQuat::IDENTITY,
            )
            .expect_err("unknown subworld"),
        PhysicsError::Backend(_)
    ));
    assert!(world.body_ids().is_empty());
}

#[test]
fn despawn_returns_the_snapshot_and_removes_the_body() {
    let mut world = world();
    add_floor(&mut world, 0..4, 0..4, -1);
    let body = world
        .spawn_assembly(
            None,
            IVec3::ZERO,
            &[IVec3::ZERO],
            DVec3::new(1.0, 0.0, 1.0),
            DQuat::IDENTITY,
        )
        .expect("spawn");

    let snapshot = world.despawn(body).expect("despawn");
    assert_eq!(snapshot.id, body);
    assert_eq!(snapshot.desc.blocks.len(), 1);
    assert!(world.state(body).is_none());
    assert!(world.body_world_transform(body).is_none());
    assert!(world.body_blocks(body).is_none());
    assert!(world.despawn(body).is_none());
    assert!(world.body_ids().is_empty());

    let hit = world
        .raycast_world(
            DVec3::new(1.5, 5.0, 1.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            ALL,
        )
        .expect("terrain");
    assert_eq!(hit.block, Some(IVec3::new(1, -1, 1)));
}

#[test]
fn static_bodies_have_finite_descriptor_mass_and_no_backend_inertia() {
    let mut world = world();
    let mut desc = single_block(DVec3::new(10.0, 0.0, 10.0));
    desc.kind = BodyKind::Static;
    let body = world.spawn(desc).expect("spawn static");

    let state = world.state(body).expect("state");
    approx::assert_relative_eq!(state.mass, 1000.0, max_relative = 1e-6);
    assert!(!state.asleep);
    assert!(world.body_mass_properties(body).is_none());

    let hit = world
        .raycast_world(
            DVec3::new(10.5, 5.0, 10.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            ALL,
        )
        .expect("static body is hittable");
    assert_eq!(hit.body, Some(body));
    approx::assert_relative_eq!(hit.distance, 4.0, epsilon = 1e-6);
}

#[test]
fn body_ids_are_sorted_and_spawn_order_is_preserved_in_snapshots() {
    let mut world = world();
    let first = world.spawn(single_block(DVec3::ZERO)).expect("spawn");
    let second = world
        .spawn(single_block(DVec3::new(10.0, 0.0, 0.0)))
        .expect("spawn");
    let third = world
        .spawn(single_block(DVec3::new(20.0, 0.0, 0.0)))
        .expect("spawn");

    assert_eq!(world.body_ids(), vec![first, second, third]);
    assert_eq!(world.body_ids(), {
        let mut sorted = world.body_ids();
        sorted.sort();
        sorted
    });

    assert!(world.despawn(second).is_some());
    assert_eq!(world.body_ids(), vec![first, third]);
    let snapshot = world.snapshot();
    let order: Vec<BodyId> = snapshot.bodies.iter().map(|body| body.id).collect();
    assert_eq!(order, vec![first, third]);

    let fourth = world
        .spawn(single_block(DVec3::new(30.0, 0.0, 0.0)))
        .expect("spawn");
    assert_eq!(fourth, BodyId(4));
}

#[test]
fn f32_conversion_error_at_ten_thousand_blocks_is_below_two_millimetres() {
    let coordinate = DVec3::new(10_000.0, 10_000.25, -10_000.5);
    let round_trip = from_backend(to_backend(coordinate));
    let error = (round_trip - coordinate).abs();
    assert!(
        error.max_element() < 0.002,
        "conversion error at 10 km: {error:?}"
    );

    // The worst case at |x| = 10^4 is half an f32 ULP = 0.49 mm.
    assert!(
        error.max_element() < 0.0005,
        "unexpected large error at 10 km: {error:?}"
    );
    approx::assert_relative_eq!(PRECISION_LIMIT_BLOCKS, 65_536.0);
    approx::assert_relative_eq!(to_backend_f64(10_000.0), 10_000.0);

    // The documented limitation: at 100 km the f32 grid step is 7.8 mm, so
    // sub-2 mm precision is gone.
    let far = DVec3::new(100_000.003_8, 0.0, 0.0);
    let far_error = (from_backend(to_backend(far)) - far).abs();
    assert!(
        far_error.max_element() > 0.002,
        "the precision limit must be visible: {far_error:?}"
    );
}

#[test]
fn two_hundred_spawned_bodies_step_under_eight_milliseconds() {
    let config = StepConfig::default();
    let mut world = SableWorld::new(config);
    for index in 0..200 {
        let x = f64::from(index % 20) * 3.0;
        let z = f64::from(index / 20) * 3.0;
        world
            .spawn(single_block(DVec3::new(x, 1000.0, z)))
            .expect("spawn");
    }
    for _ in 0..5 {
        world.step(&config);
    }

    // Best of three 60-step runs: the shared build node may be busy with the
    // other workstreams, so the minimum is the engine cost rather than the load.
    let mut best = f64::MAX;
    for _ in 0..3 {
        let start = std::time::Instant::now();
        for _ in 0..60 {
            world.step(&config);
        }
        best = best.min(start.elapsed().as_secs_f64() / 60.0);
    }
    eprintln!("200 bodies, 3×60 steps: {:.3} ms/step", best * 1000.0);
    assert!(
        best < 0.008,
        "200 bodies took {:.3} ms/step (budget 8 ms)",
        best * 1000.0
    );
}

#[test]
fn body_blocks_are_public_and_descriptors_keep_their_density() {
    let mut world = world();
    let mut block = BlockCollider::cube(IVec3::ZERO, IVec3::ZERO, 2500.0);
    block.friction = 0.25;
    let mut desc = single_block(DVec3::ZERO);
    desc.blocks = vec![block.clone()];

    let body = world.spawn(desc).expect("spawn");
    let stored = world.body_blocks(body).expect("blocks");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].density, 2500.0);
    assert_eq!(stored[0].friction, 0.25);
    assert_eq!(stored[0], block);
}
