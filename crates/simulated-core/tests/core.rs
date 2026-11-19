//! Behavioural tests for the Simulated core.
//!
//! These tests use [`RecordingSink`] from the frozen API for pure force checks
//! and a local `SimWorld` (a scalar-inertia semi-implicit integrator) when the
//! position of the bodies matters. `SimWorld` is deliberately dumb: it is the
//! test oracle, not a physics backend.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::time::Instant;

use cogtopia_physics_api::{BodyId, BodyState, DEFAULT_DT, ForceSink, RecordingSink, SubworldId};
use glam::{DQuat, DVec3, IVec3};
use serde::Serialize;
use simulated_core::{
    Assembly, AssemblyPlan, ConstraintId, ConstraintKind, ConstraintSolver, ConstraintSpec,
    ContraptionSource, ControlState, FACE_DIRECTIONS, HingeMotor, SimpleContraption,
};

const DT: f64 = DEFAULT_DT;
const MASS: f64 = 1.0;
const INERTIA: f64 = 0.25;

// ---------------------------------------------------------------------------
// Test world
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct SimBody {
    state: BodyState,
    inertia: f64,
}

#[derive(Debug, Clone)]
struct SimWorld {
    bodies: BTreeMap<BodyId, SimBody>,
    forces: BTreeMap<BodyId, DVec3>,
    torques: BTreeMap<BodyId, DVec3>,
    /// Body-local offset from the frame origin to the centre of mass.
    com_offsets: BTreeMap<BodyId, DVec3>,
    gravity: DVec3,
}

impl SimWorld {
    fn new() -> Self {
        Self {
            bodies: BTreeMap::new(),
            forces: BTreeMap::new(),
            torques: BTreeMap::new(),
            com_offsets: BTreeMap::new(),
            gravity: DVec3::ZERO,
        }
    }

    fn add(&mut self, id: u32, translation: DVec3, mass: f64, inertia: f64) -> &mut Self {
        self.bodies.insert(
            BodyId(id),
            SimBody {
                state: BodyState {
                    translation,
                    rotation: DQuat::IDENTITY,
                    linear_velocity: DVec3::ZERO,
                    angular_velocity: DVec3::ZERO,
                    mass,
                    asleep: false,
                },
                inertia,
            },
        );
        self
    }

    fn body(&self, id: u32) -> &SimBody {
        &self.bodies[&BodyId(id)]
    }

    /// Offset from the body frame origin to the centre of mass, body-local.
    fn set_com_offset(&mut self, id: u32, offset: DVec3) -> &mut Self {
        self.com_offsets.insert(BodyId(id), offset);
        self
    }

    /// World gravity applied to every body during [`SimWorld::step`].
    ///
    /// Gravity is integrated after the constraint solve, matching the engine
    /// order: the solver writes forces, then the backend applies them together
    /// with gravity and advances the bodies.
    fn set_gravity(&mut self, gravity: DVec3) -> &mut Self {
        self.gravity = gravity;
        self
    }

    fn position(&self, id: u32) -> DVec3 {
        self.body(id).state.translation
    }

    fn rotation(&self, id: u32) -> DQuat {
        self.body(id).state.rotation
    }

    fn velocity(&self, id: u32) -> DVec3 {
        self.body(id).state.linear_velocity
    }

    fn angular_velocity(&self, id: u32) -> DVec3 {
        self.body(id).state.angular_velocity
    }

    fn torque(&self, id: u32) -> DVec3 {
        self.torques
            .get(&BodyId(id))
            .copied()
            .unwrap_or(DVec3::ZERO)
    }

    /// One semi-implicit Euler step with scalar inertia, integrated about the
    /// centre of mass. The frame origin follows `com - rotation * offset`.
    fn step(&mut self, dt: f64) {
        for (id, body) in self.bodies.iter_mut() {
            let force = self.forces.get(id).copied().unwrap_or(DVec3::ZERO)
                + self.gravity * body.state.mass;
            let torque = self.torques.get(id).copied().unwrap_or(DVec3::ZERO);
            let inv_mass = if body.state.mass > 0.0 {
                1.0 / body.state.mass
            } else {
                0.0
            };
            let inv_inertia = if body.inertia > 0.0 {
                1.0 / body.inertia
            } else {
                0.0
            };
            body.state.linear_velocity += force * (inv_mass * dt);
            body.state.angular_velocity += torque * (inv_inertia * dt);

            let offset = self.com_offsets.get(id).copied().unwrap_or(DVec3::ZERO);
            let rotation = body.state.rotation;
            let com = body.state.translation + rotation * offset;
            let com_new = com + body.state.linear_velocity * dt;
            let omega = body.state.angular_velocity;
            let speed = omega.length();
            let rotation_new = if speed > 0.0 {
                (DQuat::from_axis_angle(omega / speed, speed * dt) * rotation).normalize()
            } else {
                rotation
            };
            body.state.rotation = rotation_new;
            body.state.translation = com_new - rotation_new * offset;
        }
        self.forces.clear();
        self.torques.clear();
    }

    fn snapshot_trace(&self, step: u32, trace: &mut Vec<TraceSample>) {
        for id in self.bodies.keys() {
            trace.push(TraceSample {
                step,
                body: id.0,
                force: self
                    .forces
                    .get(id)
                    .copied()
                    .unwrap_or(DVec3::ZERO)
                    .to_array(),
                torque: self
                    .torques
                    .get(id)
                    .copied()
                    .unwrap_or(DVec3::ZERO)
                    .to_array(),
            });
        }
    }
}

impl ForceSink for SimWorld {
    fn state(&self, body: BodyId) -> Option<BodyState> {
        self.bodies.get(&body).map(|b| b.state)
    }

    fn centre_of_mass(&self, body: BodyId) -> Option<DVec3> {
        let sim = self.bodies.get(&body)?;
        let offset = self.com_offsets.get(&body).copied().unwrap_or(DVec3::ZERO);
        Some(sim.state.translation + sim.state.rotation * offset)
    }

    fn apply_force(&mut self, body: BodyId, force: DVec3) {
        *self.forces.entry(body).or_insert(DVec3::ZERO) += force;
    }

    fn apply_force_at(&mut self, body: BodyId, force: DVec3, point: DVec3) {
        let com = self.centre_of_mass(body);
        *self.forces.entry(body).or_insert(DVec3::ZERO) += force;
        if let Some(com) = com {
            *self.torques.entry(body).or_insert(DVec3::ZERO) += (point - com).cross(force);
        }
    }

    fn apply_torque(&mut self, body: BodyId, torque: DVec3) {
        *self.torques.entry(body).or_insert(DVec3::ZERO) += torque;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct TraceSample {
    step: u32,
    body: u32,
    force: [f64; 3],
    torque: [f64; 3],
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn plan(origin: IVec3, blocks: &[IVec3]) -> AssemblyPlan {
    AssemblyPlan::from_blocks(origin, blocks, None, DVec3::ZERO, DQuat::IDENTITY)
}

fn face_count(blocks: &[IVec3]) -> usize {
    plan(IVec3::ZERO, blocks).exposed_face_count()
}

fn single_block_plan() -> AssemblyPlan {
    plan(IVec3::ZERO, &[IVec3::ZERO])
}

fn world_anchor(world: &SimWorld, body: u32, local: DVec3) -> DVec3 {
    world.position(body) + world.rotation(body) * local
}

fn rotation_between(world: &SimWorld, a: u32, b: u32) -> DVec3 {
    let qa = world.rotation(a);
    let qb = world.rotation(b);
    let relative = qa.inverse() * qb;
    let q = if relative.w < 0.0 {
        -relative
    } else {
        relative
    };
    let vector = q.xyz();
    let sine = vector.length();
    if sine < 1e-12 {
        vector * 2.0
    } else {
        vector * (2.0 * sine.atan2(q.w) / sine)
    }
}

/// Signed twist of body B about a body-A-local axis, in radians.
fn twist_about(world: &SimWorld, a: u32, b: u32, axis_local: DVec3) -> f64 {
    let q_rel = world.rotation(a).conjugate() * world.rotation(b);
    let projected = q_rel.xyz().dot(axis_local);
    let angle = 2.0 * projected.atan2(q_rel.w);
    let wrapped = angle.rem_euclid(std::f64::consts::TAU);
    if wrapped > std::f64::consts::PI {
        wrapped - std::f64::consts::TAU
    } else {
        wrapped
    }
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} vs {expected} (tolerance {tolerance})"
    );
}

fn assert_below(actual: f64, limit: f64, what: &str) {
    assert!(actual < limit, "{what}: {actual} >= {limit}");
}

// ---------------------------------------------------------------------------
// Geometry and mass
// ---------------------------------------------------------------------------

#[test]
fn one_block_has_six_exposed_faces() {
    assert_eq!(face_count(&[IVec3::ZERO]), 6);
    let plan = plan(IVec3::ZERO, &[IVec3::new(4, -7, 9)]);
    assert_eq!(plan.attachments.len(), 6);
    // The face order is part of the contract.
    for (attachment, direction) in plan.attachments.iter().zip(FACE_DIRECTIONS) {
        assert_eq!(attachment.normal, direction.as_dvec3());
        assert_close(attachment.area, 1.0, 1e-12, "face area");
    }
}

#[test]
fn two_adjacent_blocks_have_ten_exposed_faces() {
    assert_eq!(face_count(&[IVec3::ZERO, IVec3::new(1, 0, 0)]), 10);
    assert_eq!(face_count(&[IVec3::ZERO, IVec3::new(0, 1, 0)]), 10);
    assert_eq!(face_count(&[IVec3::ZERO, IVec3::new(0, 0, 1)]), 10);
}

#[test]
fn two_by_two_by_two_cube_has_twenty_four_exposed_faces() {
    let mut blocks = Vec::new();
    for x in 0..2 {
        for y in 0..2 {
            for z in 0..2 {
                blocks.push(IVec3::new(x, y, z));
            }
        }
    }
    let plan = plan(IVec3::ZERO, &blocks);
    assert_eq!(plan.exposed_face_count(), 24);
    assert_eq!(plan.block_count(), 8);
    // Four faces per side of the cube.
    for direction in FACE_DIRECTIONS {
        let count = plan
            .attachments
            .iter()
            .filter(|a| a.normal == direction.as_dvec3())
            .count();
        assert_eq!(count, 4, "faces with normal {direction:?}");
    }
}

#[test]
fn duplicate_blocks_are_deduplicated_and_order_independent() {
    let a = plan(
        IVec3::ZERO,
        &[
            IVec3::new(1, 2, 3),
            IVec3::ZERO,
            IVec3::new(1, 2, 3),
            IVec3::ZERO,
        ],
    );
    let b = plan(IVec3::ZERO, &[IVec3::ZERO, IVec3::new(1, 2, 3)]);
    assert_eq!(a, b);
    assert_eq!(a.blocks, vec![IVec3::ZERO, IVec3::new(1, 2, 3)]);
    assert_eq!(a.attachments.len(), 12);
}

#[test]
fn assembly_mass_matches_block_count_density_and_volume() {
    let blocks = [
        IVec3::ZERO,
        IVec3::new(1, 0, 0),
        IVec3::new(0, 1, 0),
        IVec3::new(0, 0, 1),
    ];
    let plan = plan(IVec3::new(7, -3, 2), &blocks);
    let expected = 4.0 * 1000.0 * 1.0;
    assert_close(plan.mass_kg(), expected, 1e-9, "assembly mass");
    assert_close(plan.volume(), 4.0, 1e-12, "assembly volume");
    let mass = plan.mass.expect("mass");
    assert!(mass.centre_of_mass.is_finite());
    let body = plan
        .to_body_desc(cogtopia_physics_api::BodyKind::Dynamic)
        .expect("body desc");
    assert_eq!(body.blocks.len(), 4);
    assert_close(
        body.mass_override.unwrap().mass,
        expected,
        1e-9,
        "desc mass",
    );
}

#[test]
fn custom_density_scales_mass_linearly() {
    let plan = AssemblyPlan::from_blocks_with_density(
        IVec3::ZERO,
        &[IVec3::ZERO, IVec3::new(1, 0, 0)],
        None,
        DVec3::ZERO,
        DQuat::IDENTITY,
        250.0,
    );
    assert_close(plan.mass_kg(), 500.0, 1e-9, "2 blocks at 250 kg/m3");
}

// ---------------------------------------------------------------------------
// Constraints
// ---------------------------------------------------------------------------

#[test]
fn fixed_constraint_closes_a_half_metre_gap() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::new(0.5, 0.2, 0.0), MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1),)));

    let initial = (world.position(1) - world.position(0)).length();
    assert_close(
        initial,
        (0.5f64 * 0.5 + 0.2 * 0.2).sqrt(),
        1e-12,
        "initial gap",
    );

    for _ in 0..180 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }

    let gap = (world.position(1) - world.position(0)).length();
    assert_below(gap, 0.01, "gap after 3 s");
}

#[test]
fn fixed_constraint_anchors_meet_at_a_point() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::new(0.8, 0.0, 0.0), MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    let anchor_a = DVec3::new(0.5, 0.5, 0.0);
    let anchor_b = DVec3::new(-0.3, 0.0, 0.0);
    // Both bodies are offset and rotated enough that the anchors cannot meet
    // by pure translation.
    world.bodies.get_mut(&BodyId(0)).unwrap().state.rotation = DQuat::from_rotation_y(0.3);
    assembly.attach(ConstraintSpec::fixed_at(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        anchor_a,
        anchor_b,
    ));

    for _ in 0..360 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    let pa = world_anchor(&world, 0, anchor_a);
    let pb = world_anchor(&world, 1, anchor_b);
    assert_below((pb - pa).length(), 0.01, "anchor separation");
    // Fixed locks orientation as well.
    assert_below(rotation_between(&world, 0, 1).length(), 0.01, "swing");
}

#[test]
fn hinge_keeps_anchors_coincident_and_allows_rotation_about_the_axis() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::new(0.5, 0.0, 0.0), MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    let anchor_a = DVec3::new(0.5, 0.0, 0.0);
    let anchor_b = DVec3::ZERO;
    assert!(assembly.attach(ConstraintSpec::hinge(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        anchor_a,
        anchor_b,
        DVec3::Z,
        None,
    )));

    // One separating impulse, then a spin about the hinge axis.
    world.apply_force_at(
        BodyId(1),
        DVec3::new(0.0, 2.0, 0.0),
        world_anchor(&world, 1, anchor_b),
    );
    let mut max_error: f64 = 0.0;
    for step in 0..180 {
        if step >= 30 {
            world.apply_torque(BodyId(1), DVec3::new(0.0, 0.0, 0.3));
        }
        assembly.step(&mut world, DT);
        world.step(DT);
        let pa = world_anchor(&world, 0, anchor_a);
        let pb = world_anchor(&world, 1, anchor_b);
        max_error = max_error.max((pb - pa).length());
    }

    let pa = world_anchor(&world, 0, anchor_a);
    let pb = world_anchor(&world, 1, anchor_b);
    assert_below((pb - pa).length(), 1e-3, "final anchor separation");
    assert_below(max_error, 0.35, "transient anchor separation");

    let rotation = rotation_between(&world, 0, 1);
    assert!(
        rotation.z.abs() > 0.1,
        "expected spin about Z, got {rotation:?}"
    );
    assert_below(rotation.x.abs(), 0.01, "swing about X");
    assert_below(rotation.y.abs(), 0.01, "swing about Y");
}

#[test]
fn hinge_limits_stop_the_twist() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::new(0.5, 0.0, 0.0), MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assembly.attach(
        ConstraintSpec::hinge(
            ConstraintId(1),
            BodyId(0),
            BodyId(1),
            DVec3::new(0.5, 0.0, 0.0),
            DVec3::ZERO,
            DVec3::Z,
            Some((-0.2, 0.2)),
        )
        .with_stiffness(2500.0)
        .with_damping(100.0),
    );
    for _ in 0..300 {
        world.apply_torque(BodyId(1), DVec3::new(0.0, 0.0, 0.5));
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    let twist = rotation_between(&world, 0, 1).z;
    assert!(
        twist <= 0.2 + 1e-3,
        "hinge limit overshoot: twist {twist} > 0.2"
    );
    assert!(twist > 0.15, "hinge should reach the limit, got {twist}");
}

#[test]
fn slider_respects_limits_without_overshoot() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::ZERO, MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assert!(assembly.attach(ConstraintSpec::slider(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        DVec3::ZERO,
        DVec3::ZERO,
        DVec3::X,
        Some((-0.2, 0.2)),
    )));

    let mut max_axial: f64 = f64::NEG_INFINITY;
    for _ in 0..600 {
        world.apply_force(BodyId(1), DVec3::new(1.0, 0.5, 0.0));
        assembly.step(&mut world, DT);
        world.step(DT);
        let separation = world.position(1) - world.position(0);
        max_axial = max_axial.max(separation.x);
    }

    let separation = world.position(1) - world.position(0);
    assert!(
        separation.x > 0.19,
        "slider never advanced: {}",
        separation.x
    );
    assert!(
        separation.x <= 0.2 + 1e-3,
        "slider overshoot: {} > 0.201",
        separation.x
    );
    assert!(
        max_axial <= 0.2 + 1e-3,
        "slider overshot during run: {max_axial}"
    );
    // Radial locking keeps the slider on its axis.
    assert_below(separation.y.abs(), 0.01, "radial Y error");
    assert_below(separation.z.abs(), 0.01, "radial Z error");
    // All rotations are locked, including about the sliding axis.
    assert_below(
        rotation_between(&world, 0, 1).length(),
        0.02,
        "slider rotation",
    );
}

#[test]
fn slider_min_limit_holds_under_negative_push() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::ZERO, MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assembly.attach(ConstraintSpec::slider(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        DVec3::ZERO,
        DVec3::ZERO,
        DVec3::Y,
        Some((-0.05, 0.25)),
    ));
    for _ in 0..300 {
        world.apply_force(BodyId(1), DVec3::new(0.0, -1.0, 0.0));
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    let separation = world.position(1) - world.position(0);
    assert!(
        separation.y >= -0.05 - 1e-3,
        "slider min overshoot: {}",
        separation.y
    );
    assert!(
        separation.y < -0.04,
        "slider did not reach the min: {}",
        separation.y
    );
}

#[test]
fn off_centre_com_uses_the_lever_arm_from_the_centre_of_mass() {
    // Static anchor at (0.5, 0, 0), dynamic body whose frame origin is 0.5 m
    // below the anchor and whose COM is +0.5 m on X from that origin. The hinge
    // pulls the origin down; the force acts 0.5 m to the -X side of the COM, so
    // it must produce a positive Z spin. A solver that confused
    // `BodyState::translation` with the centre of mass would use a zero arm and
    // over-estimate the effective mass (v_y = -2.25 m/s, spin = 4.5 rad/s
    // instead of the exact -1.125 m/s and 2.25 rad/s below).
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, 0.0, 0.0);
    world.add(1, DVec3::new(0.5, 0.6, 0.0), MASS, INERTIA);
    world.set_com_offset(1, DVec3::new(0.5, 0.0, 0.0));

    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assert!(assembly.attach(ConstraintSpec::hinge(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        DVec3::new(0.5, 0.0, 0.0),
        DVec3::ZERO,
        DVec3::Z,
        None,
    )));

    assembly.step(&mut world, DT);
    world.step(DT);

    let linear = world.velocity(1);
    let angular = world.angular_velocity(1);
    let com = world.centre_of_mass(BodyId(1)).expect("centre of mass");
    assert_close(com.x, 1.0, 1e-12, "COM X");
    assert_close(com.y, 0.6 - 1.125 * DT, 1e-9, "COM Y after one step");
    assert!(
        linear.y < -1.0,
        "expected a downward correction, got {linear:?}"
    );
    assert_close(linear.y, -1.125, 1e-6, "linear velocity Y");
    assert_close(angular.z, 2.25, 1e-6, "Z spin from the COM lever arm");
    assert_below(angular.x.abs() + angular.y.abs(), 1e-9, "off-axis spin");
}

// ---------------------------------------------------------------------------
// Energy, detach, controls, determinism
// ---------------------------------------------------------------------------

#[test]
fn resting_assembly_gains_no_energy_over_a_thousand_steps() {
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::new(0.5, 0.0, 0.0), MASS, INERTIA);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1)));

    // Let the 0.5 m gap settle first, then verify the settled state is inert.
    for _ in 0..300 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    assert_below(
        (world.position(1) - world.position(0)).length(),
        1e-3,
        "settled gap",
    );

    let mut max_speed: f64 = 0.0;
    let mut max_force: f64 = 0.0;
    for _ in 0..1_000 {
        let stats = assembly.step(&mut world, DT);
        max_force = max_force.max(stats.impulse);
        world.step(DT);
        max_speed = max_speed.max(world.velocity(0).length());
        max_speed = max_speed.max(world.velocity(1).length());
        max_speed = max_speed.max(world.angular_velocity(0).length());
        max_speed = max_speed.max(world.angular_velocity(1).length());
    }
    assert_below(max_speed, 1e-6, "speed in the resting state");
    assert_below(max_force, 1e-6, "impulse in the resting state");
}

#[test]
fn detaching_one_constraint_leaves_the_others_intact() {
    let mut sink = RecordingSink::default();
    for id in 0..4 {
        sink = sink.with_body(
            BodyId(id),
            BodyState {
                translation: DVec3::new(id as f64 * 0.5, 0.0, 0.0),
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::ZERO,
                angular_velocity: DVec3::ZERO,
                mass: 1000.0,
                asleep: false,
            },
        );
    }
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    for id in 0..3u64 {
        assert!(assembly.attach(ConstraintSpec::fixed(
            ConstraintId(id),
            BodyId(0),
            BodyId(id as u32 + 1),
        )));
    }
    let removed = assembly.detach(ConstraintId(1)).expect("constraint 1");
    assert_eq!(removed.id, ConstraintId(1));
    assert_eq!(
        assembly.constraint_ids(),
        vec![ConstraintId(0), ConstraintId(2)]
    );

    let stats = assembly.step(&mut sink, DT);
    assert_eq!(stats.constraints, 2);
    assert!(
        sink.force(BodyId(1)).length() > 1.0,
        "body 1 should be pulled"
    );
    assert_eq!(
        sink.force(BodyId(2)),
        DVec3::ZERO,
        "detached pair must be free"
    );
    assert!(
        sink.force(BodyId(3)).length() > 1.0,
        "body 3 should be pulled"
    );
    assert_eq!(
        sink.force(BodyId(0)),
        -(sink.force(BodyId(1)) + sink.force(BodyId(3)))
    );
}

#[test]
fn control_state_clamps_every_field() {
    let raw = ControlState {
        throttle: f64::NAN,
        steer: f64::INFINITY,
        pitch: f64::NEG_INFINITY,
        roll: 4.0,
        yaw: -4.0,
        brake: 0.5,
    };
    let clean = raw.sanitized();
    assert_eq!(clean.throttle, 0.0);
    assert_eq!(clean.steer, 0.0);
    assert_eq!(clean.pitch, 0.0);
    assert_eq!(clean.roll, 1.0);
    assert_eq!(clean.yaw, -1.0);
    assert_eq!(clean.brake, 0.5);
    assert!(clean.is_finite());

    let out_of_range = ControlState {
        throttle: 7.0,
        steer: -7.0,
        pitch: 2.0,
        roll: -2.0,
        yaw: 0.25,
        brake: -1.0,
    }
    .sanitized();
    assert_eq!(out_of_range.throttle, 1.0);
    assert_eq!(out_of_range.steer, -1.0);
    assert_eq!(out_of_range.pitch, 1.0);
    assert_eq!(out_of_range.roll, -1.0);
    assert_eq!(out_of_range.yaw, 0.25);
    assert_eq!(out_of_range.brake, 0.0);

    assert_eq!(raw.sanitized(), raw.sanitized());
    assert!(!raw.is_finite());
}

#[test]
fn same_plan_produces_identical_force_trace_json() {
    fn trace(reverse: bool) -> String {
        let mut world = SimWorld::new();
        world.add(0, DVec3::ZERO, 1000.0, 250.0);
        world.add(1, DVec3::new(0.61, 0.05, 0.0), 1000.0, 250.0);
        world.add(2, DVec3::new(1.2, -0.04, 0.1), 500.0, 125.0);
        let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
        let specs = [
            ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1)),
            ConstraintSpec::slider(
                ConstraintId(2),
                BodyId(1),
                BodyId(2),
                DVec3::ZERO,
                DVec3::ZERO,
                DVec3::X,
                Some((-1.0, 1.0)),
            ),
        ];
        if reverse {
            for spec in specs.iter().rev() {
                assembly.attach(*spec);
            }
        } else {
            for spec in specs {
                assembly.attach(spec);
            }
        }

        let mut trace = Vec::new();
        for step in 0..120 {
            let stats = assembly.step(&mut world, DT);
            assert_eq!(stats.constraints, 2);
            world.snapshot_trace(step, &mut trace);
            world.step(DT);
        }
        serde_json::to_string(&trace).expect("trace json")
    }

    let first = trace(false);
    let second = trace(false);
    let reversed = trace(true);
    assert_eq!(first, second, "two identical runs must match exactly");
    assert_eq!(first, reversed, "insertion order must not change the trace");
    assert!(first.len() > 1_000);
}

// ---------------------------------------------------------------------------
// Warm start
// ---------------------------------------------------------------------------

fn hanging_world(mass: f64) -> SimWorld {
    let mut world = SimWorld::new();
    world.set_gravity(DVec3::new(0.0, -32.0, 0.0));
    // Body 0 is the static anchor; body 1 hangs half a metre below it.
    world.add(0, DVec3::ZERO, 0.0, 0.0);
    world.add(1, DVec3::new(0.0, -0.5, 0.0), mass, 0.25);
    world
}

fn static_sag(mass: f64, warm: bool) -> f64 {
    let mut world = hanging_world(mass);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assembly.solver.warm_start = warm;
    assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1),)));
    for _ in 0..600 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    (world.position(1) - world.position(0)).length()
}

#[test]
fn warm_start_reduces_static_sag_under_gravity() {
    let warm = static_sag(1.0, true);
    let cold = static_sag(1.0, false);
    println!("static sag (m): warm {warm:.6}, cold {cold:.6}");
    assert_below(warm, 0.05, "warm static sag");
    assert!(
        cold > 0.10,
        "cold static sag should reproduce the ~14 cm baseline, got {cold}"
    );
    assert!(
        warm < cold * 0.5,
        "warm start should at least halve the sag: warm {warm}, cold {cold}"
    );
}

#[test]
fn warm_start_sag_is_mass_independent() {
    let light = static_sag(1.0, true);
    let heavy = static_sag(1000.0, true);
    println!("static sag (m): 1 kg {light:.6}, 1000 kg {heavy:.6}");
    assert_below((light - heavy).abs(), 0.01, "mass-independent sag");
    assert_below(light, 0.05, "light warm sag");
    assert_below(heavy, 0.05, "heavy warm sag");
}

#[test]
fn warm_start_resting_assembly_gains_no_energy() {
    let mut world = hanging_world(1.0);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1),)));
    for _ in 0..600 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }

    let mut max_speed: f64 = 0.0;
    for _ in 0..1_000 {
        assembly.step(&mut world, DT);
        world.step(DT);
        max_speed = max_speed.max(world.velocity(0).length());
        max_speed = max_speed.max(world.velocity(1).length());
        max_speed = max_speed.max(world.angular_velocity(0).length());
        max_speed = max_speed.max(world.angular_velocity(1).length());
    }
    println!("max speed at rest under gravity: {max_speed:.3e} m/s");
    assert_below(max_speed, 1e-6, "speed in the gravity-loaded resting state");
}

#[test]
fn warm_start_is_deterministic_and_order_independent() {
    fn run(reverse: bool) -> (String, String) {
        let mut world = SimWorld::new();
        world.set_gravity(DVec3::new(0.0, -32.0, 0.0));
        world.add(0, DVec3::ZERO, 0.0, 0.0);
        world.add(1, DVec3::new(0.0, -0.6, 0.0), 1.0, 0.25);
        world.add(2, DVec3::new(0.0, -1.4, 0.0), 2.0, 0.5);
        let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
        let specs = [
            ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1)),
            ConstraintSpec::fixed_at(
                ConstraintId(2),
                BodyId(1),
                BodyId(2),
                DVec3::ZERO,
                DVec3::ZERO,
            ),
        ];
        if reverse {
            for spec in specs.iter().rev() {
                assert!(assembly.attach(*spec));
            }
        } else {
            for spec in specs {
                assert!(assembly.attach(spec));
            }
        }

        let mut trace = Vec::new();
        for step in 0..120 {
            let stats = assembly.step(&mut world, DT);
            assert_eq!(stats.constraints, 2);
            world.snapshot_trace(step, &mut trace);
            world.step(DT);
        }
        (
            serde_json::to_string(&trace).expect("trace json"),
            serde_json::to_string(&assembly.solver.warm_start_snapshot()).expect("cache json"),
        )
    }

    let (trace_a, cache_a) = run(false);
    let (trace_b, cache_b) = run(false);
    let (trace_r, cache_r) = run(true);
    assert_eq!(trace_a, trace_b, "identical runs must match exactly");
    assert_eq!(cache_a, cache_b, "warm-start cache must be deterministic");
    assert_eq!(
        trace_a, trace_r,
        "insertion order must not change the trace"
    );
    assert_eq!(
        cache_a, cache_r,
        "insertion order must not change the cache"
    );
    assert!(cache_a.len() > 2, "expected a populated cache: {cache_a}");
}

#[test]
fn detaching_a_constraint_prunes_its_warm_start_cache() {
    let mut world = SimWorld::new();
    world.set_gravity(DVec3::new(0.0, -32.0, 0.0));
    world.add(0, DVec3::ZERO, 0.0, 0.0);
    world.add(1, DVec3::new(-0.4, -0.5, 0.0), 1.0, 0.25);
    world.add(2, DVec3::new(0.4, -0.5, 0.0), 1.0, 0.25);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1),)));
    assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(2), BodyId(0), BodyId(2),)));
    for _ in 0..300 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    let held_1 = world.position(1);
    let held_2 = world.position(2);
    assert!(
        assembly
            .solver
            .warm_start_snapshot()
            .iter()
            .any(|(id, _, _)| *id == ConstraintId(1)),
        "constraint 1 should have a cached impulse"
    );

    let removed = assembly.detach(ConstraintId(1)).expect("constraint 1");
    assert_eq!(removed.id, ConstraintId(1));
    assert!(
        assembly
            .solver
            .warm_start_snapshot()
            .iter()
            .all(|(id, _, _)| *id != ConstraintId(1)),
        "detach must drop the constraint's cached impulse immediately"
    );
    assert!(
        assembly
            .solver
            .warm_start_snapshot()
            .iter()
            .any(|(id, _, _)| *id == ConstraintId(2)),
        "the other constraint keeps its cache"
    );

    assembly.step(&mut world, DT);
    world.step(DT);
    let v1 = world.velocity(1);
    let v2 = world.velocity(2);
    println!("after detach: v1 {v1:?}, v2 {v2:?}");
    assert!(v1.y < -0.5, "detached body 1 must fall, got {v1:?}");
    assert_below(v2.length(), 1e-3, "body 2 must still be held");
    assert_below(
        (world.position(2) - held_2).length(),
        1e-3,
        "body 2 position drift",
    );
    assert!(
        (world.position(1) - held_1).y < 0.0,
        "body 1 should move down"
    );
    assert!(
        assembly
            .solver
            .warm_start_snapshot()
            .iter()
            .all(|(id, _, _)| *id != ConstraintId(1)),
        "a step must not resurrect the detached id"
    );
}

#[test]
fn changed_constraint_spec_resets_the_warm_start_cache() {
    let mut world = hanging_world(1.0);
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1),)));
    for _ in 0..600 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    let before = assembly.solver.warm_start_snapshot();
    assert!(
        before
            .iter()
            .any(|(id, slot, value)| *id == ConstraintId(1) && *slot == 1 && value.abs() > 0.1),
        "expected a Y support impulse, got {before:?}"
    );

    // Same id, new anchors and stiffness. The new anchors coincide at the
    // current pose, so a stale Y impulse would be a visible spurious force.
    let y = world.position(1).y;
    let new_spec = ConstraintSpec::fixed_at(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        DVec3::new(0.0, y, 0.0),
        DVec3::ZERO,
    )
    .with_stiffness(1600.0)
    .with_damping(80.0);
    let index = assembly
        .constraints
        .iter()
        .position(|spec| spec.id == ConstraintId(1))
        .expect("constraint 1");
    assembly.constraints[index] = new_spec;

    let mut cold_world = world.clone();
    let mut cold_assembly = Assembly::new(single_block_plan(), BodyId(0));
    cold_assembly.solver.warm_start = false;
    assert!(cold_assembly.attach(new_spec));

    assembly.step(&mut world, DT);
    cold_assembly.step(&mut cold_world, DT);
    let warm_force = world.forces.get(&BodyId(1)).copied().unwrap_or(DVec3::ZERO);
    let cold_force = cold_world
        .forces
        .get(&BodyId(1))
        .copied()
        .unwrap_or(DVec3::ZERO);
    println!("changed spec first step: warm {warm_force:?}, cold {cold_force:?}");
    assert_eq!(
        warm_force, cold_force,
        "a changed spec must not reuse the stale impulse"
    );
    assert_below(
        warm_force.length(),
        1e-9,
        "coincident anchors must produce no force",
    );
    assert!(
        assembly
            .solver
            .warm_start_snapshot()
            .iter()
            .all(|(id, _, value)| *id != ConstraintId(1) || value.abs() < 1e-9),
        "the stale impulse must be gone"
    );
}

// ---------------------------------------------------------------------------
// Adapters, serialization and cost
// ---------------------------------------------------------------------------

struct FakeContraption {
    calls: Cell<u32>,
}

impl ContraptionSource for FakeContraption {
    fn blocks(&self) -> Vec<IVec3> {
        vec![
            IVec3::new(2, 0, 0),
            IVec3::ZERO,
            IVec3::new(0, 1, 0),
            IVec3::new(2, 0, 0),
        ]
    }

    fn origin(&self) -> IVec3 {
        IVec3::ZERO
    }

    fn local_transform(&self, block: IVec3) -> (DVec3, DQuat) {
        self.calls.set(self.calls.get() + 1);
        (
            block.as_dvec3() + DVec3::splat(0.5),
            DQuat::from_rotation_y(0.1 * block.x as f64),
        )
    }
}

#[test]
fn contraption_source_adapter_builds_a_three_block_plan() {
    let source = FakeContraption {
        calls: Cell::new(0),
    };
    let plan = AssemblyPlan::from_source(&source, Some(SubworldId(9)));
    assert_eq!(plan.block_count(), 3);
    assert_eq!(
        plan.blocks,
        vec![IVec3::ZERO, IVec3::new(0, 1, 0), IVec3::new(2, 0, 0)]
    );
    assert_eq!(plan.attachments.len(), 16);
    assert_eq!(
        source.calls.get(),
        3,
        "local_transform runs once per unique block"
    );
    assert_eq!(plan.placements.len(), 3);
    assert_eq!(plan.placements[0].block, IVec3::ZERO);
    assert_eq!(plan.placements[0].centre, DVec3::splat(0.5));
    assert_eq!(plan.subworld, Some(SubworldId(9)));
    assert_close(plan.mass_kg(), 3000.0, 1e-9, "fake contraption mass");

    let simple = SimpleContraption::new(IVec3::ZERO, vec![IVec3::ZERO, IVec3::new(1, 0, 0)]);
    let simple_plan = AssemblyPlan::from_source(&simple, None);
    assert_eq!(simple_plan.exposed_face_count(), 10);
}

#[test]
fn plans_and_constraints_round_trip_through_json() {
    let plan = plan(
        IVec3::new(-4, 12, 7),
        &[IVec3::ZERO, IVec3::new(1, 0, 0), IVec3::new(0, 1, 0)],
    );
    let encoded = serde_json::to_string(&plan).expect("plan json");
    let decoded: AssemblyPlan = serde_json::from_str(&encoded).expect("plan decode");
    assert_eq!(plan, decoded);

    let spec = ConstraintSpec::hinge(
        ConstraintId(42),
        BodyId(3),
        BodyId(4),
        DVec3::new(0.5, 0.0, 0.0),
        DVec3::ZERO,
        DVec3::Z,
        Some((-1.0, 1.0)),
    );
    let encoded = serde_json::to_string(&spec).expect("spec json");
    let decoded: ConstraintSpec = serde_json::from_str(&encoded).expect("spec decode");
    assert_eq!(spec, decoded);
    assert!(matches!(decoded.kind, ConstraintKind::Hinge { .. }));
}

#[test]
fn missing_and_static_bodies_are_skipped_or_anchored() {
    let mut sink = RecordingSink::default();
    let mut solver = ConstraintSolver::new();
    // No bodies at all: no rows, no panic.
    let stats = solver.solve(
        &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
        &mut sink,
        DT,
    );
    assert_eq!(stats.rows, 0);

    // A static anchor (mass 0) holds a dynamic body.
    sink = sink
        .with_body(
            BodyId(10),
            BodyState {
                translation: DVec3::ZERO,
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::ZERO,
                angular_velocity: DVec3::ZERO,
                mass: 0.0,
                asleep: false,
            },
        )
        .with_body(
            BodyId(11),
            BodyState {
                translation: DVec3::new(0.5, 0.0, 0.0),
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::ZERO,
                angular_velocity: DVec3::ZERO,
                mass: 1000.0,
                asleep: false,
            },
        );
    let stats = solver.solve(
        &[ConstraintSpec::fixed(
            ConstraintId(2),
            BodyId(10),
            BodyId(11),
        )],
        &mut sink,
        DT,
    );
    assert_eq!(stats.rows, 6);
    assert_eq!(
        sink.force(BodyId(10)),
        DVec3::ZERO,
        "static body takes no force"
    );
    assert!(
        sink.force(BodyId(11)).length() > 1.0,
        "dynamic body is corrected"
    );
}

#[test]
fn sixty_four_constraints_solve_under_one_millisecond() {
    const COUNT: u32 = 64;
    let mut sink = RecordingSink::default();
    for id in 0..=COUNT {
        sink = sink.with_body(
            BodyId(id),
            BodyState {
                translation: DVec3::new(id as f64 * 0.51, (id % 3) as f64 * 0.02, 0.0),
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::new(0.0, 0.0, 0.0),
                angular_velocity: DVec3::ZERO,
                mass: 10.0,
                asleep: false,
            },
        );
    }
    let constraints: Vec<ConstraintSpec> = (0..COUNT)
        .map(|id| ConstraintSpec::fixed(ConstraintId(id as u64), BodyId(id), BodyId(id + 1)))
        .collect();
    assert_eq!(constraints.len(), 64);

    let mut solver = ConstraintSolver::new();
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let start = Instant::now();
        let stats = solver.solve(&constraints, &mut sink, DT);
        let elapsed = start.elapsed().as_secs_f64();
        assert_eq!(stats.rows, 64 * 6);
        best = best.min(elapsed);
    }
    println!("64 constraints: best {:.3} ms", best * 1e3);
    assert_below(best, 1e-3, "64-constraint solve cost in seconds");
}

// ---------------------------------------------------------------------------
// Hinge motors
// ---------------------------------------------------------------------------

fn motor_test_assembly() -> Assembly {
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    assembly.register_inertia(BodyId(0), INERTIA);
    assembly.register_inertia(BodyId(1), INERTIA);
    assembly
}

fn attach_z_hinge(assembly: &mut Assembly, id: u64) -> bool {
    assembly.attach(ConstraintSpec::hinge(
        ConstraintId(id),
        BodyId(0),
        BodyId(1),
        DVec3::ZERO,
        DVec3::ZERO,
        DVec3::Z,
        None,
    ))
}

#[test]
fn hinge_motor_reaches_target_angle_within_one_percent() {
    const TARGET: f64 = 0.3;
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, 0.0, 0.0);
    world.add(1, DVec3::ZERO, MASS, INERTIA);
    let mut assembly = motor_test_assembly();
    assert!(attach_z_hinge(&mut assembly, 1));
    assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), TARGET)));

    for _ in 0..240 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }

    let angle = twist_about(&world, 0, 1, DVec3::Z);
    let error = (TARGET - angle).abs();
    println!(
        "hinge motor target {TARGET} rad: angle {angle:.17e}, error {error:.17e} rad ({:.4} %)",
        100.0 * error / TARGET
    );
    assert_below(error, 0.01 * TARGET, "target-angle error");
    assert_close(angle, TARGET, 0.01 * TARGET, "target angle");
}

/// Static sag of one motor under gravity, in radians about the hinge axis.
///
/// Body A is static, body B (1 kg, I = 0.25 kg·m²) hangs 0.5 m from the hinge
/// at `g = 32 m/s²`, so gravity applies 16 N·m about the axis. The motor
/// balances it at `theta = 16 / (I_eff * k)`.
fn motor_static_sag(stiffness: f64) -> f64 {
    let mut world = SimWorld::new();
    world.set_gravity(DVec3::new(0.0, -32.0, 0.0));
    world.add(0, DVec3::ZERO, 0.0, 0.0);
    world.add(1, DVec3::new(0.5, 0.0, 0.0), MASS, INERTIA);
    let mut assembly = motor_test_assembly();
    assert!(assembly.attach(ConstraintSpec::hinge(
        ConstraintId(1),
        BodyId(0),
        BodyId(1),
        DVec3::ZERO,
        DVec3::new(-0.5, 0.0, 0.0),
        DVec3::Z,
        None,
    )));
    assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.0).with_stiffness(stiffness)));
    for _ in 0..600 {
        assembly.step(&mut world, DT);
        world.step(DT);
    }
    twist_about(&world, 0, 1, DVec3::Z)
}

#[test]
fn hinge_motor_static_sag_under_gravity_shrinks_with_stiffness() {
    let sag_1600 = motor_static_sag(simulated_core::SIMULATED_SWIVEL_STIFFNESS).abs();
    let sag_400 = motor_static_sag(400.0).abs();
    println!(
        "hinge motor static sag: k=1600 {sag_1600:.6} rad, k=400 {sag_400:.6} rad, ratio {:.3}",
        sag_400 / sag_1600
    );
    assert!(sag_1600.is_finite(), "sag must stay finite");
    assert_close(sag_1600, 0.04, 0.002, "static sag at k=1600");
    assert!(
        sag_400 > 3.0 * sag_1600,
        "sag must shrink with stiffness: k=400 {sag_400}, k=1600 {sag_1600}"
    );
    assert_below(sag_1600, 0.1, "static sag at the measured swivel stiffness");
}

#[test]
fn hinge_motor_torque_is_opposite_and_follows_the_target_sign() {
    fn first_step_torques(target: f64) -> (DVec3, DVec3) {
        let mut world = SimWorld::new();
        world.add(0, DVec3::ZERO, MASS, INERTIA);
        world.add(1, DVec3::ZERO, MASS, INERTIA);
        let mut assembly = motor_test_assembly();
        assert!(attach_z_hinge(&mut assembly, 1));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), target)));
        assembly.step(&mut world, DT);
        (world.torque(0), world.torque(1))
    }

    let (a_pos, b_pos) = first_step_torques(0.4);
    let (a_neg, b_neg) = first_step_torques(-0.4);
    // k * target * I_eff = 1600 * 0.4 * 0.125 = 80 N·m.
    assert_close(b_pos.z, 80.0, 1e-9, "torque on B about +Z");
    assert_close(a_pos.z, -80.0, 1e-9, "torque on A about +Z");
    assert_below((a_pos + b_pos).length(), 1e-9, "opposite torques");
    assert_below(
        b_pos.length(),
        simulated_core::DEFAULT_MOTOR_MAX_TORQUE,
        "torque cap",
    );
    assert!(b_neg.z < 0.0 && b_pos.z > 0.0, "sign follows the target");
    assert_close(b_neg.z, -b_pos.z, 1e-9, "reversed target torque");
    assert_close(a_neg.z, -a_pos.z, 1e-9, "reversed target reaction");
}

#[test]
fn hinge_motor_torque_clamp_saturates() {
    fn first_step_magnitude(motor: HingeMotor) -> f64 {
        let mut world = SimWorld::new();
        world.add(0, DVec3::ZERO, MASS, INERTIA);
        world.add(1, DVec3::ZERO, MASS, INERTIA);
        let mut assembly = motor_test_assembly();
        assert!(attach_z_hinge(&mut assembly, 1));
        assert!(assembly.attach_motor(motor));
        assembly.step(&mut world, DT);
        world.torque(1).length()
    }

    // 1600 * 1.0 * 0.125 = 200 N·m before the cap.
    let raw = HingeMotor::new(ConstraintId(1), 1.0).with_max_torque(1.0e6);
    let capped = HingeMotor::new(ConstraintId(1), 1.0).with_max_torque(0.75);
    assert_close(first_step_magnitude(raw), 200.0, 1e-9, "unsaturated torque");
    assert_close(
        first_step_magnitude(capped),
        0.75,
        1e-12,
        "saturated torque",
    );
}

#[test]
fn hinge_motor_ignores_missing_constraint_body_and_invalid_specs() {
    fn state() -> BodyState {
        BodyState {
            translation: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: MASS,
            asleep: false,
        }
    }

    // A motor whose constraint does not exist: no lookup, no torque.
    let mut world = SimWorld::new();
    world.add(0, DVec3::ZERO, MASS, INERTIA);
    world.add(1, DVec3::ZERO, MASS, INERTIA);
    let mut assembly = motor_test_assembly();
    assembly.motors.push(HingeMotor::new(ConstraintId(42), 0.5));
    let stats = assembly.step(&mut world, DT);
    assert_eq!(stats.constraints, 0);
    assert!(
        world.torques.is_empty(),
        "missing constraint must not torque"
    );
    assembly.motors.clear();

    // A hinge whose second body is absent from the sink: the solver skips it
    // and the motor must skip it too.
    let mut sink = RecordingSink::default().with_body(BodyId(0), state());
    assert!(attach_z_hinge(&mut assembly, 1));
    assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.5)));
    assembly.step(&mut sink, DT);
    assert!(sink.torques.is_empty(), "missing body must not torque");

    // A NaN motor is rejected by attach_motor and inert when pushed by hand.
    assert!(!assembly.attach_motor(HingeMotor::new(ConstraintId(1), f64::NAN)));
    assert_no_torque_for_invalid_motors(
        &mut assembly,
        &[
            HingeMotor::new(ConstraintId(1), 0.5).with_stiffness(f64::NAN),
            HingeMotor::new(ConstraintId(1), 0.5).with_damping(f64::NAN),
            HingeMotor::new(ConstraintId(1), 0.5).with_max_torque(f64::NAN),
            HingeMotor::new(ConstraintId(1), f64::INFINITY),
        ],
    );

    // A non-finite body pose is skipped instead of producing NaN forces.
    let mut assembly = motor_test_assembly();
    assert!(attach_z_hinge(&mut assembly, 1));
    assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.5)));
    let mut broken = state();
    broken.rotation = DQuat::from_xyzw(f64::NAN, 0.0, 0.0, 0.0);
    let mut sink = RecordingSink::default()
        .with_body(BodyId(0), state())
        .with_body(BodyId(1), broken);
    assembly.step(&mut sink, DT);
    assert!(sink.torques.is_empty(), "non-finite pose must not torque");
}

/// Push each `motor` by hand (bypassing validation), step, and assert that the
/// sink receives no torque. Leaves `assembly.motors` empty.
fn assert_no_torque_for_invalid_motors(assembly: &mut Assembly, motors: &[HingeMotor]) {
    for motor in motors {
        assembly.detach_motor(motor.constraint);
        assembly.motors.push(*motor);
        let mut sink = RecordingSink::default()
            .with_body(
                BodyId(0),
                BodyState {
                    translation: DVec3::ZERO,
                    rotation: DQuat::IDENTITY,
                    linear_velocity: DVec3::ZERO,
                    angular_velocity: DVec3::ZERO,
                    mass: MASS,
                    asleep: false,
                },
            )
            .with_body(
                BodyId(1),
                BodyState {
                    translation: DVec3::ZERO,
                    rotation: DQuat::IDENTITY,
                    linear_velocity: DVec3::ZERO,
                    angular_velocity: DVec3::ZERO,
                    mass: MASS,
                    asleep: false,
                },
            );
        assembly.step(&mut sink, DT);
        assert!(
            sink.torques.is_empty(),
            "invalid motor {:?} must not torque",
            motor
        );
        assembly.motors.clear();
    }
}

#[test]
fn hinge_motor_is_deterministic_and_order_independent() {
    fn run(reverse: bool) -> (String, String) {
        let mut world = SimWorld::new();
        world.add(0, DVec3::ZERO, 1000.0, 250.0);
        world.add(1, DVec3::new(0.5, 0.02, 0.0), 1000.0, 250.0);
        world.add(2, DVec3::new(1.0, -0.03, 0.01), 500.0, 125.0);
        let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
        assembly.register_inertia(BodyId(0), 250.0);
        assembly.register_inertia(BodyId(1), 250.0);
        assembly.register_inertia(BodyId(2), 125.0);
        let specs = [
            ConstraintSpec::hinge(
                ConstraintId(7),
                BodyId(0),
                BodyId(1),
                DVec3::ZERO,
                DVec3::ZERO,
                DVec3::Z,
                None,
            ),
            ConstraintSpec::hinge(
                ConstraintId(3),
                BodyId(1),
                BodyId(2),
                DVec3::ZERO,
                DVec3::ZERO,
                DVec3::Y,
                None,
            ),
        ];
        let motors = [
            HingeMotor::new(ConstraintId(7), 0.2),
            HingeMotor::new(ConstraintId(3), -0.15)
                .with_stiffness(400.0)
                .with_damping(20.0),
        ];
        if reverse {
            for spec in specs.iter().rev() {
                assert!(assembly.attach(*spec));
            }
            for motor in motors.iter().rev() {
                assert!(assembly.attach_motor(*motor));
            }
        } else {
            for spec in specs {
                assert!(assembly.attach(spec));
            }
            for motor in motors {
                assert!(assembly.attach_motor(motor));
            }
        }

        let mut trace = Vec::new();
        for step in 0..120 {
            assembly.step(&mut world, DT);
            world.snapshot_trace(step, &mut trace);
            world.step(DT);
        }
        (
            serde_json::to_string(&trace).expect("trace json"),
            serde_json::to_string(&assembly.motors).expect("motors json"),
        )
    }

    let (trace_a, motors_a) = run(false);
    let (trace_b, motors_b) = run(false);
    let (trace_r, motors_r) = run(true);
    assert_eq!(trace_a, trace_b, "identical runs must match exactly");
    assert_eq!(
        trace_a, trace_r,
        "motor insertion order must not change the trace"
    );
    assert_eq!(motors_a, motors_b, "motor json is deterministic");
    assert_eq!(
        motors_a, motors_r,
        "motor insertion order must not change the json"
    );
    assert!(motors_a.len() > 10, "expected a real motors trace");
}

#[test]
fn one_hundred_hinge_motors_stay_under_a_reasonable_debug_cost() {
    const MOTORS: u32 = 100;
    const STEPS: u32 = 30;
    let mut sink = RecordingSink::default();
    for id in 0..=MOTORS {
        sink = sink.with_body(
            BodyId(id),
            BodyState {
                translation: DVec3::new(id as f64 * 0.5, 0.0, 0.0),
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::ZERO,
                angular_velocity: DVec3::ZERO,
                mass: 10.0,
                asleep: false,
            },
        );
    }
    let mut assembly = Assembly::new(single_block_plan(), BodyId(0));
    for id in 0..MOTORS {
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(id as u64),
            BodyId(id),
            BodyId(id + 1),
            DVec3::new(0.5, 0.0, 0.0),
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(id as u64), 0.05)));
    }
    assert_eq!(assembly.motors().len(), MOTORS as usize);

    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let start = Instant::now();
        for _ in 0..STEPS {
            let stats = assembly.step(&mut sink, DT);
            assert_eq!(stats.constraints, MOTORS as usize);
        }
        best = best.min(start.elapsed().as_secs_f64());
    }
    let per_step_ms = best * 1e3 / STEPS as f64;
    println!(
        "100 motors / 100 hinges / 101 bodies: {:.3} ms for {STEPS} steps, {per_step_ms:.3} ms per step (debug)",
        best * 1e3
    );
    assert_below(per_step_ms, 20.0, "per-step cost in ms with 100 motors");
}
