//! Snapshot persistence, restore semantics and deterministic replay.

mod common;

use approx::assert_relative_eq;
use cogtopia_physics_api::{
    BodyId, BodyKind, ForceSink, PhysicsError, PhysicsWorld, StepConfig, Subworld, SubworldId,
    WorldSnapshot,
};
use glam::{DQuat, DVec3, IVec3};
use sable_core::SableWorld;

use common::{ALL, add_floor, assert_state_close, single_block, world};

fn populated_world() -> (SableWorld, Vec<BodyId>) {
    let mut world = world();
    let subworld = Subworld {
        id: SubworldId(7),
        origin: IVec3::new(100, 64, -100),
        rotation: DQuat::from_rotation_y(0.3),
        scale: 1.0,
    };
    world.add_subworld(subworld).expect("add subworld");
    add_floor(&mut world, 0..8, 0..8, -1);

    let dynamic = world
        .spawn_assembly(
            Some(subworld.id),
            IVec3::ZERO,
            &[IVec3::ZERO],
            DVec3::new(2.5, 2.0, 2.5),
            DQuat::from_rotation_y(0.1),
        )
        .expect("spawn dynamic");

    let mut fixed = single_block(DVec3::new(10.0, 0.0, 10.0));
    fixed.kind = BodyKind::Static;
    let fixed = world.spawn(fixed).expect("spawn fixed");

    let mut kinematic = single_block(DVec3::new(20.0, 5.0, 20.0));
    kinematic.kind = BodyKind::Kinematic;
    kinematic.linear_velocity = DVec3::new(0.5, 0.0, 0.0);
    let kinematic = world.spawn(kinematic).expect("spawn kinematic");

    for _ in 0..120 {
        world.step(&StepConfig::default());
    }

    (world, vec![dynamic, fixed, kinematic])
}

#[test]
fn snapshot_json_round_trip_preserves_ids_order_state_and_time() {
    let (original, ids) = populated_world();
    let snapshot = original.snapshot();
    let json = serde_json::to_string(&snapshot).expect("serialize snapshot");
    let decoded: WorldSnapshot = serde_json::from_str(&json).expect("deserialize snapshot");

    let mut restored = world();
    restored
        .add_subworld(Subworld {
            id: SubworldId(7),
            origin: IVec3::new(100, 64, -100),
            rotation: DQuat::from_rotation_y(0.3),
            scale: 1.0,
        })
        .expect("add subworld");
    add_floor(&mut restored, 0..8, 0..8, -1);
    let extra = restored
        .spawn_assembly(
            None,
            IVec3::ZERO,
            &[IVec3::ZERO],
            DVec3::new(30.0, 3.0, 30.0),
            DQuat::IDENTITY,
        )
        .expect("spawn extra");

    assert_eq!(restored.body_ids().len(), 1);
    restored.restore(&decoded).expect("restore");

    // The extra live body is gone; ids are reused by the snapshot's bodies.
    assert_eq!(restored.body_ids(), ids);
    assert_eq!(restored.body_ids().len(), 3);
    let _ = extra;
    assert_eq!(restored.terrain_block_count(), 64);

    let after = restored.snapshot();
    assert_eq!(after.bodies.len(), snapshot.bodies.len());
    assert_eq!(after.subworlds.len(), snapshot.subworlds.len());
    for (actual, expected) in after.subworlds.iter().zip(snapshot.subworlds.iter()) {
        assert_eq!(actual.id, expected.id);
        assert_eq!(actual.origin, expected.origin);
        approx::assert_relative_eq!(actual.scale, expected.scale, epsilon = 1e-12);
        approx::assert_relative_eq!(actual.rotation.x, expected.rotation.x, epsilon = 1e-12);
        approx::assert_relative_eq!(actual.rotation.y, expected.rotation.y, epsilon = 1e-12);
        approx::assert_relative_eq!(actual.rotation.z, expected.rotation.z, epsilon = 1e-12);
        approx::assert_relative_eq!(actual.rotation.w, expected.rotation.w, epsilon = 1e-12);
    }
    for (body, expected) in after.bodies.iter().zip(snapshot.bodies.iter()) {
        assert_eq!(body.id, expected.id);
        assert_state_close(&body.state, &expected.state, 1e-9);
        assert_eq!(body.desc.blocks.len(), expected.desc.blocks.len());
        assert_relative_eq!(
            body.desc.translation.x,
            expected.desc.translation.x,
            epsilon = 1e-12
        );
    }
    assert_relative_eq!(after.time, snapshot.time, epsilon = 1e-9);
    approx::assert_relative_eq!(after.time, 2.0, epsilon = 1e-9);

    // Terrain is kept across restore (the frozen snapshot has no terrain field).
    let floor = restored
        .raycast_world(
            DVec3::new(0.5, 5.0, 0.5),
            DVec3::new(0.0, -1.0, 0.0),
            10.0,
            ALL,
        )
        .expect("terrain survives restore");
    assert_eq!(floor.block, Some(IVec3::new(0, -1, 0)));

    // The restored world continues to step without NaNs.
    for _ in 0..30 {
        restored.step(&StepConfig::default());
    }
    assert!(restored.body_world_transform(ids[0]).unwrap().0.is_finite());
}

#[test]
fn restore_rejects_duplicate_ids_before_mutating_the_world() {
    let (mut original, _) = populated_world();
    let snapshot = original.snapshot();

    let mut duplicate = snapshot.clone();
    duplicate.bodies.push(duplicate.bodies[0].clone());

    let before = serde_json::to_string(&original.snapshot()).expect("snapshot");
    let error = original.restore(&duplicate).expect_err("duplicate ids");
    assert_eq!(error, PhysicsError::DuplicateBody(snapshot.bodies[0].id));
    let after = serde_json::to_string(&original.snapshot()).expect("snapshot");
    assert_eq!(before, after, "failed restore must not mutate the world");

    // An unknown sub-world reference is rejected the same way.
    let mut orphaned = snapshot.clone();
    orphaned.bodies[0].desc.subworld = Some(SubworldId(999));
    let error = original.restore(&orphaned).expect_err("unknown subworld");
    assert!(matches!(error, PhysicsError::InvalidSnapshot(_)));
    assert_eq!(
        serde_json::to_string(&original.snapshot()).expect("snapshot"),
        before
    );
}

#[test]
fn six_hundred_step_replay_produces_byte_identical_json_snapshots() {
    fn build() -> SableWorld {
        let mut world = world();
        add_floor(&mut world, 0..12, 0..12, -1);
        for index in 0..6 {
            world
                .spawn_assembly(
                    None,
                    IVec3::ZERO,
                    &[IVec3::ZERO],
                    DVec3::new(1.0 + f64::from(index), 2.0 + f64::from(index), 3.0),
                    DQuat::from_rotation_x(0.1 * f64::from(index)),
                )
                .expect("spawn replay body");
        }
        world
    }

    let mut left = build();
    let mut right = build();
    let config = StepConfig::default();

    for step in 0..600 {
        left.step(&config);
        right.step(&config);
        if step % 60 == 0 {
            let id = left.body_ids()[0];
            let force = DVec3::new(0.0, 400.0, 0.0);
            left.apply_force(id, force);
            right.apply_force(id, force);
        }
    }

    let left_json = serde_json::to_string(&left.snapshot()).expect("left snapshot");
    let right_json = serde_json::to_string(&right.snapshot()).expect("right snapshot");
    assert_eq!(left_json, right_json);
    assert_eq!(left.body_ids(), right.body_ids());
}

#[test]
fn advance_accumulates_caps_substeps_and_drops_extra_time() {
    let config = StepConfig {
        dt: 1.0 / 60.0,
        max_substeps: 4,
        ..StepConfig::default()
    };
    let mut world = SableWorld::new(config);

    // 0.2 s needs 12 steps but the cap is 4; the extra time is dropped.
    assert_eq!(world.advance(0.2), 4);
    assert_relative_eq!(world.time(), 4.0 / 60.0, epsilon = 1e-12);
    assert_relative_eq!(world.accumulator(), 0.0, epsilon = 1e-12);

    // Half a step does nothing, the second half completes it.
    assert_eq!(world.advance(1.0 / 120.0), 0);
    assert_relative_eq!(world.accumulator(), 1.0 / 120.0, epsilon = 1e-12);
    assert_eq!(world.advance(1.0 / 120.0), 1);
    assert_relative_eq!(world.time(), 5.0 / 60.0, epsilon = 1e-12);
    assert_relative_eq!(world.accumulator(), 0.0, epsilon = 1e-12);
}

#[test]
fn step_runs_exactly_one_fixed_step_and_does_not_consume_the_accumulator() {
    let mut world = world();
    let config = StepConfig::default();
    world.advance(1.0 / 120.0);
    let accumulator = world.accumulator();

    world.step(&config);
    assert_relative_eq!(world.time(), 1.0 / 60.0, epsilon = 1e-12);
    assert_relative_eq!(world.accumulator(), accumulator, epsilon = 1e-15);

    // `step` also stores the config used by later `advance` calls.
    let half = StepConfig {
        dt: 1.0 / 30.0,
        ..StepConfig::default()
    };
    world.step(&half);
    assert_relative_eq!(world.time(), 1.0 / 60.0 + 1.0 / 30.0, epsilon = 1e-12);
    assert_eq!(world.advance(1.0 / 30.0), 1);
    assert_relative_eq!(world.time(), 1.0 / 60.0 + 2.0 / 30.0, epsilon = 1e-12);
}

#[test]
fn static_terrain_is_deduplicated_and_counted() {
    let mut world = world();
    assert_eq!(world.add_static_block(IVec3::new(0, -1, 0)), 1);
    assert_eq!(world.add_static_block(IVec3::new(0, -1, 0)), 0);
    assert_eq!(world.add_static_blocks([IVec3::new(1, -1, 0)]), 1);
    assert_eq!(world.terrain_block_count(), 2);
    assert_eq!(
        world.terrain_blocks(),
        vec![IVec3::new(0, -1, 0), IVec3::new(1, -1, 0)]
    );

    world.clear_terrain();
    assert_eq!(world.terrain_block_count(), 0);
    assert!(
        world
            .raycast_world(
                DVec3::new(0.5, 5.0, 0.5),
                DVec3::new(0.0, -1.0, 0.0),
                10.0,
                ALL,
            )
            .is_none()
    );
}
