//! Runtime assembly: one plan, its body, its constraints and the solver.

use std::collections::BTreeSet;

use cogtopia_physics_api::{BodyId, BodyKind, ForceSink, SubworldId};
use glam::{DQuat, DVec3, IVec3};
use serde::{Deserialize, Serialize};

use crate::constraint::{ConstraintId, ConstraintKind, ConstraintSpec};
use crate::motor::{HingeMotor, signed_twist};
use crate::plan::AssemblyPlan;
use crate::solver::{ConstraintSolver, SolveStats};

/// A spawned (or ready to spawn) Simulated assembly.
///
/// The assembly owns the constraints that link its body to other bodies. It does
/// not integrate anything and does not spawn into Sable: the caller creates the
/// [`cogtopia_physics_api::BodyDesc`] from [`AssemblyPlan::to_body_desc`], spawns
/// it, then calls [`Assembly::step`] once per fixed step before the backend
/// integrates forces.
///
/// Hinge angle motors ([`HingeMotor`]) are additive runtime data: they are
/// solved after the constraint solve and never change the constraint rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assembly {
    pub plan: AssemblyPlan,
    /// Primary body of the assembly in Sable.
    pub body: BodyId,
    /// Constraints in insertion order; the solver iterates them by id.
    pub constraints: Vec<ConstraintSpec>,
    /// Hinge angle motors, sorted by constraint id.
    ///
    /// [`Assembly::attach_motor`] keeps the vector sorted and rejects
    /// duplicates, so stepping does not depend on motor insertion order. The
    /// field is public like `constraints`; hand edits are tolerated by
    /// [`Assembly::step`], which sorts a copy before applying torques when the
    /// vector is out of order.
    #[serde(default)]
    pub motors: Vec<HingeMotor>,
    pub solver: ConstraintSolver,
}

impl Assembly {
    /// Build an assembly and register the plan's scalar inertia for `body`.
    pub fn new(plan: AssemblyPlan, body: BodyId) -> Self {
        let mut solver = ConstraintSolver::new();
        if let Some(inertia) = plan.mean_inertia_about_com() {
            solver.set_inertia(body, inertia);
        }
        Self {
            plan,
            body,
            constraints: Vec::new(),
            motors: Vec::new(),
            solver,
        }
    }

    /// Convenience constructor from integer blocks.
    pub fn from_blocks(
        body: BodyId,
        origin: IVec3,
        blocks: &[IVec3],
        subworld: Option<SubworldId>,
        translation: DVec3,
        rotation: DQuat,
    ) -> Self {
        Self::new(
            AssemblyPlan::from_blocks(origin, blocks, subworld, translation, rotation),
            body,
        )
    }

    /// Add a constraint. Rejects invalid specs and duplicate ids so ids stay a
    /// stable key for detaching and persisting.
    pub fn attach(&mut self, spec: ConstraintSpec) -> bool {
        if !spec.is_valid() || self.constraint(spec.id).is_some() {
            return false;
        }
        self.constraints.push(spec);
        true
    }

    /// Attach an angle motor to an existing hinge.
    ///
    /// Rejected (returns `false`, no state change) when:
    ///
    /// * the motor has a non-finite target, stiffness, damping or cap, or a
    ///   non-positive cap ([`HingeMotor::is_valid`]);
    /// * no constraint has the motor's id;
    /// * the constraint is not a [`ConstraintKind::Hinge`] (a slider's free
    ///   degree of freedom is a length, not an angle), or the hinge spec is
    ///   invalid (for example both sides name the same body);
    /// * the hinge already has a motor.
    ///
    /// On success the motor is inserted so [`Assembly::motors`] stays sorted by
    /// [`ConstraintId`], which makes the applied torque trace independent of
    /// attachment order.
    pub fn attach_motor(&mut self, motor: HingeMotor) -> bool {
        if !motor.is_valid() {
            return false;
        }
        let Some(spec) = self.constraint(motor.constraint) else {
            return false;
        };
        if !spec.is_valid() || !matches!(spec.kind, ConstraintKind::Hinge { .. }) {
            return false;
        }
        if self.motors.iter().any(|m| m.constraint == motor.constraint) {
            return false;
        }
        self.motors.push(motor);
        self.motors.sort_by_key(|m| m.constraint);
        true
    }

    /// Remove the motor of `constraint`, if any, and return it.
    pub fn detach_motor(&mut self, constraint: ConstraintId) -> Option<HingeMotor> {
        let position = self
            .motors
            .iter()
            .position(|m| m.constraint == constraint)?;
        Some(self.motors.remove(position))
    }

    /// Motors in [`ConstraintId`] order.
    pub fn motors(&self) -> &[HingeMotor] {
        &self.motors
    }

    /// Remove one constraint by id. Other constraints keep their identity and
    /// their order; the removed spec is returned so it can be persisted. The
    /// constraint's warm-start impulse and its hinge motor (if any) are dropped
    /// immediately, so a later constraint with the same id starts cold and
    /// unmotorized.
    pub fn detach(&mut self, id: ConstraintId) -> Option<ConstraintSpec> {
        let position = self.constraints.iter().position(|spec| spec.id == id)?;
        self.solver.forget_constraint(id);
        self.detach_motor(id);
        Some(self.constraints.remove(position))
    }

    /// Look up a constraint by id.
    pub fn constraint(&self, id: ConstraintId) -> Option<&ConstraintSpec> {
        self.constraints.iter().find(|spec| spec.id == id)
    }

    /// Constraint ids in insertion order.
    pub fn constraint_ids(&self) -> Vec<ConstraintId> {
        self.constraints.iter().map(|spec| spec.id).collect()
    }

    /// Primary body plus every body referenced by a constraint, sorted.
    pub fn bodies(&self) -> Vec<BodyId> {
        let mut ids = BTreeSet::new();
        ids.insert(self.body);
        for spec in &self.constraints {
            ids.insert(spec.body_a);
            ids.insert(spec.body_b);
        }
        ids.into_iter().collect()
    }

    /// Register a scalar inertia for one of the assembly bodies.
    pub fn register_inertia(&mut self, body: BodyId, inertia: f64) {
        self.solver.set_inertia(body, inertia);
    }

    /// Signed twist of the hinge `constraint`, in radians, normalized to
    /// `[-π, π]`.
    ///
    /// # Axis convention
    ///
    /// The hinge axis is stored body-A-local. The returned angle is the twist of
    /// `q_rel = q_a⁻¹ · q_b` about that **local** axis, projected on the axis
    /// itself:
    ///
    /// ```text
    /// angle = wrap_to_pi(2 · atan2(dot(q_rel.xyz, axis_local), q_rel.w))
    /// ```
    ///
    /// Positive means body B rotates counter-clockwise about
    /// `normalize(q_a · axis_local)`, i.e. it increases the twist of
    /// `q_a⁻¹ · q_b`. That is exactly the angle and sign convention
    /// [`HingeMotor`] drives, so a caller can compare this value with
    /// [`HingeMotor::target_angle`] without duplicating the projection.
    ///
    /// The result is wrapped into `[-π, π]`: a physical rotation of `θ + 2πk`
    /// reads as the equivalent angle on the short arc. A target outside that
    /// range therefore drives toward the long arc; keep the target on the same
    /// branch as this read-back.
    ///
    /// Returns `None` when the constraint is unknown, is not a hinge, has an
    /// invalid spec or zero axis, references a body the sink does not know, or
    /// reports a non-finite pose.
    pub fn hinge_angle(&self, constraint: ConstraintId, world: &dyn ForceSink) -> Option<f64> {
        let spec = self.constraint(constraint)?;
        self.hinge_kinematics(spec, world).map(|hinge| hinge.angle)
    }

    /// Axis, twist and relative axial speed of one hinge, or `None` when the
    /// spec or the body states are unusable. Shared by [`Self::hinge_angle`]
    /// and the motor, so both read the same twist.
    fn hinge_kinematics(
        &self,
        spec: &ConstraintSpec,
        world: &dyn ForceSink,
    ) -> Option<HingeKinematics> {
        if !spec.is_valid() {
            return None;
        }
        let ConstraintKind::Hinge { axis, .. } = spec.kind else {
            return None;
        };
        let axis_local = axis.try_normalize()?;
        let state_a = world.state(spec.body_a)?;
        let state_b = world.state(spec.body_b)?;
        if !state_a.rotation.is_finite()
            || !state_b.rotation.is_finite()
            || !state_a.angular_velocity.is_finite()
            || !state_b.angular_velocity.is_finite()
        {
            return None;
        }
        let axis_world = (state_a.rotation * axis_local).try_normalize()?;
        let q_rel = state_a.rotation.conjugate() * state_b.rotation;
        let angle = signed_twist(q_rel, axis_local);
        let omega = (state_b.angular_velocity - state_a.angular_velocity).dot(axis_world);
        if !angle.is_finite() || !omega.is_finite() {
            return None;
        }
        Some(HingeKinematics {
            axis_world,
            angle,
            omega,
        })
    }

    /// Apply the constraint solver, then the hinge motors, for one fixed step.
    ///
    /// The solver runs first, so its blocked rows and warm start sample the same
    /// pose as the motors. Each motor then adds a pure couple through
    /// [`ForceSink::apply_torque`] and never writes a solver row. A degenerate
    /// `dt` (non-finite or `<= 0`) skips both, matching
    /// [`ConstraintSolver::solve`].
    pub fn step(&mut self, world: &mut dyn ForceSink, dt: f64) -> SolveStats {
        let stats = self.solver.solve(&self.constraints, world, dt);
        self.apply_motors(world, dt);
        stats
    }

    /// Apply every valid hinge motor once. Called by [`Assembly::step`] after
    /// the constraint solve.
    fn apply_motors(&self, world: &mut dyn ForceSink, dt: f64) {
        if self.motors.is_empty() || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // `attach_motor` keeps the vector sorted; a hand-edited assembly could
        // be out of order, so sort references only when needed. The order is
        // what makes a multi-motor torque sum independent of insertion order.
        let mut ordered: Vec<&HingeMotor> = self.motors.iter().collect();
        if !ordered.is_sorted_by_key(|motor| motor.constraint) {
            ordered.sort_by_key(|motor| motor.constraint);
        }
        for motor in ordered {
            if !motor.is_valid() {
                continue;
            }
            let Some(spec) = self.constraint(motor.constraint) else {
                continue;
            };
            // The helper rejects a non-hinge spec, a zero axis, a missing body
            // and a non-finite pose, and returns the exact twist the public
            // `hinge_angle` reports.
            let Some(hinge) = self.hinge_kinematics(spec, world) else {
                continue;
            };
            let (Some(state_a), Some(state_b)) =
                (world.state(spec.body_a), world.state(spec.body_b))
            else {
                continue;
            };
            let inv_inertia_a = inverse_inertia(
                self.solver.inertia_of(spec.body_a, state_a.mass),
                state_a.mass,
                is_movable(world.body_kind(spec.body_a)),
            );
            let inv_inertia_b = inverse_inertia(
                self.solver.inertia_of(spec.body_b, state_b.mass),
                state_b.mass,
                is_movable(world.body_kind(spec.body_b)),
            );
            let inverse = inv_inertia_a + inv_inertia_b;
            if !inverse.is_finite() || inverse <= 0.0 {
                // Both bodies are static or kinematic: nothing to accelerate.
                continue;
            }
            let torque = motor.torque(1.0 / inverse, hinge.angle, hinge.omega);
            if torque == 0.0 {
                continue;
            }
            let world_torque = hinge.axis_world * torque;
            if inv_inertia_b > 0.0 {
                world.apply_torque(spec.body_b, world_torque);
            }
            if inv_inertia_a > 0.0 {
                world.apply_torque(spec.body_a, -world_torque);
            }
        }
    }
}

/// A hinge's world axis, current twist and relative axial speed.
#[derive(Debug, Clone, Copy)]
struct HingeKinematics {
    axis_world: DVec3,
    angle: f64,
    omega: f64,
}

/// Whether a body kind can receive forces.
///
/// `None` (a sink that does not report a kind for a body it otherwise knows)
/// keeps the historical behaviour and is treated as dynamic.
fn is_movable(kind: Option<BodyKind>) -> bool {
    !matches!(kind, Some(BodyKind::Static | BodyKind::Kinematic))
}

/// Inverse inertia of a body, matching the solver: a static, kinematic, zero
/// mass or non-finite body has no inverse inertia, even when an inertia was
/// registered for its id.
fn inverse_inertia(inertia: f64, mass: f64, movable: bool) -> f64 {
    if movable && mass.is_finite() && mass > 0.0 && inertia.is_finite() && inertia > 0.0 {
        1.0 / inertia
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> AssemblyPlan {
        AssemblyPlan::from_blocks(
            IVec3::ZERO,
            &[IVec3::ZERO, IVec3::new(1, 0, 0)],
            None,
            DVec3::ZERO,
            DQuat::IDENTITY,
        )
    }

    #[test]
    fn attach_rejects_duplicate_ids() {
        let mut assembly = Assembly::new(plan(), BodyId(0));
        let spec = ConstraintSpec::fixed(ConstraintId(7), BodyId(0), BodyId(1));
        assert!(assembly.attach(spec));
        assert!(!assembly.attach(spec));
        assert_eq!(assembly.constraints.len(), 1);
    }

    #[test]
    fn detach_returns_the_spec_and_keeps_the_rest() {
        let mut assembly = Assembly::new(plan(), BodyId(0));
        for id in 0..3 {
            assert!(assembly.attach(ConstraintSpec::fixed(
                ConstraintId(id),
                BodyId(0),
                BodyId(id as u32 + 1),
            )));
        }
        let removed = assembly.detach(ConstraintId(1)).unwrap();
        assert_eq!(removed.id, ConstraintId(1));
        assert_eq!(
            assembly.constraint_ids(),
            vec![ConstraintId(0), ConstraintId(2)]
        );
        assert!(assembly.detach(ConstraintId(1)).is_none());
    }

    #[test]
    fn bodies_are_sorted_and_include_the_primary() {
        let mut assembly = Assembly::new(plan(), BodyId(4));
        assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(4), BodyId(2)));
        assert_eq!(assembly.bodies(), vec![BodyId(2), BodyId(4)]);
    }

    #[test]
    fn new_registers_the_plan_inertia() {
        let assembly = Assembly::new(plan(), BodyId(3));
        assert!(assembly.solver.inertias.contains_key(&BodyId(3)));
    }

    fn motor_assembly() -> Assembly {
        let mut assembly = Assembly::new(plan(), BodyId(0));
        assembly.register_inertia(BodyId(0), 0.25);
        assembly.register_inertia(BodyId(1), 0.25);
        assembly
    }

    #[test]
    fn attach_motor_requires_a_hinge_and_rejects_duplicates() {
        let mut assembly = motor_assembly();
        assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))));
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(2),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));

        // Unknown constraint, fixed constraint, invalid values.
        assert!(!assembly.attach_motor(HingeMotor::new(ConstraintId(9), 0.1)));
        assert!(!assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.1)));
        assert!(!assembly.attach_motor(HingeMotor::new(ConstraintId(2), f64::NAN)));

        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(2), 0.1)));
        assert!(
            !assembly.attach_motor(HingeMotor::new(ConstraintId(2), 0.2)),
            "one motor per hinge"
        );
        assert_eq!(assembly.motors().len(), 1);
    }

    #[test]
    fn attach_motor_keeps_the_list_sorted_by_constraint() {
        let mut assembly = motor_assembly();
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(9),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(3),
            BodyId(1),
            BodyId(0),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Y,
            None,
        )));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(9), 0.1)));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(3), 0.2)));
        let ids: Vec<ConstraintId> = assembly.motors().iter().map(|m| m.constraint).collect();
        assert_eq!(ids, vec![ConstraintId(3), ConstraintId(9)]);
    }

    #[test]
    fn detach_removes_the_motor_of_the_constraint() {
        let mut assembly = motor_assembly();
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(1),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.1)));
        assert!(assembly.detach(ConstraintId(1)).is_some());
        assert!(assembly.motors().is_empty());
        assert!(assembly.detach_motor(ConstraintId(1)).is_none());
    }

    #[test]
    fn motor_step_applies_a_pure_couple() {
        let state = cogtopia_physics_api::BodyState {
            translation: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: 1.0,
            asleep: false,
        };
        let mut sink = cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), state)
            .with_body(BodyId(1), state);
        let mut assembly = motor_assembly();
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(1),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.4)));
        let stats = assembly.step(&mut sink, cogtopia_physics_api::DEFAULT_DT);
        assert_eq!(stats.constraints, 1);
        assert_eq!(sink.force(BodyId(0)), DVec3::ZERO);
        assert_eq!(sink.force(BodyId(1)), DVec3::ZERO);
        // k * target * I_eff = 1600 * 0.4 * 0.125 = 80 N·m about +Z.
        assert!((sink.torque(BodyId(1)) - DVec3::Z * 80.0).length() < 1e-9);
        assert!((sink.torque(BodyId(0)) + sink.torque(BodyId(1))).length() < 1e-9);
    }

    #[test]
    fn hinge_angle_reads_the_signed_twist_with_wrapping() {
        fn angle_of(rotation_b: DQuat) -> Option<f64> {
            let state = cogtopia_physics_api::BodyState {
                translation: DVec3::ZERO,
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::ZERO,
                angular_velocity: DVec3::ZERO,
                mass: 1.0,
                asleep: false,
            };
            let mut other = state;
            other.rotation = rotation_b;
            let sink = cogtopia_physics_api::RecordingSink::default()
                .with_body(BodyId(0), state)
                .with_body(BodyId(1), other);
            let mut assembly = Assembly::new(plan(), BodyId(0));
            assert!(assembly.attach(ConstraintSpec::hinge(
                ConstraintId(1),
                BodyId(0),
                BodyId(1),
                DVec3::ZERO,
                DVec3::ZERO,
                DVec3::Z,
                None,
            )));
            assembly.hinge_angle(ConstraintId(1), &sink)
        }

        let positive = angle_of(DQuat::from_rotation_z(0.35)).expect("positive twist");
        assert!((positive - 0.35).abs() < 1e-12, "{positive}");
        let negative = angle_of(DQuat::from_rotation_z(-0.6)).expect("negative twist");
        assert!((negative + 0.6).abs() < 1e-12, "{negative}");
        assert!(angle_of(DQuat::IDENTITY).is_some_and(|angle| angle == 0.0));

        // 3.5 rad is the same pose as -2.783 rad, the branch the motor drives.
        let wrapped = angle_of(DQuat::from_rotation_z(3.5)).expect("wrapped twist");
        assert!(
            (wrapped - (3.5 - std::f64::consts::TAU)).abs() < 1e-12,
            "{wrapped}"
        );
        assert!((-std::f64::consts::PI..=std::f64::consts::PI).contains(&wrapped));

        // Swing is not twist: a rotation about X alone reads zero about Z.
        let swing = angle_of(DQuat::from_rotation_x(0.5)).expect("swing");
        assert!(swing.abs() < 1e-12, "{swing}");

        // Unknown and non-hinge constraints have no angle.
        let sink = cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), state_with_mass(1.0))
            .with_body(BodyId(1), state_with_mass(1.0));
        let mut assembly = Assembly::new(plan(), BodyId(0));
        assert!(assembly.attach(ConstraintSpec::fixed(ConstraintId(2), BodyId(0), BodyId(1))));
        assert_eq!(assembly.hinge_angle(ConstraintId(2), &sink), None);
        assert_eq!(assembly.hinge_angle(ConstraintId(9), &sink), None);
    }

    fn state_with_mass(mass: f64) -> cogtopia_physics_api::BodyState {
        cogtopia_physics_api::BodyState {
            translation: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass,
            asleep: false,
        }
    }

    #[test]
    fn motor_gives_nothing_to_a_static_body_with_a_real_mass() {
        let mut sink = cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), state_with_mass(18_000.0))
            .with_kind(BodyId(0), BodyKind::Static)
            .with_body(BodyId(1), state_with_mass(2_000.0));
        let mut assembly = motor_assembly();
        assembly.register_inertia(BodyId(0), 19_000.0);
        assembly.register_inertia(BodyId(1), 2_000.0);
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(1),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.4)));
        assembly.step(&mut sink, cogtopia_physics_api::DEFAULT_DT);

        // The static side receives no torque; the whole couple goes to the arm.
        assert_eq!(sink.torque(BodyId(0)), DVec3::ZERO);
        // I_eff is the arm alone (2 000), so 2 000 * 1600 * 0.4 = 1.28 MN·m.
        let expected = DVec3::Z * 1_280_000.0;
        assert!(
            (sink.torque(BodyId(1)) - expected).length() < 1e-6,
            "{:?}",
            sink.torque(BodyId(1))
        );

        // Two non-dynamic bodies: the motor is inert.
        let mut sink = cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), state_with_mass(18_000.0))
            .with_kind(BodyId(0), BodyKind::Static)
            .with_body(BodyId(1), state_with_mass(18_000.0))
            .with_kind(BodyId(1), BodyKind::Kinematic);
        assembly.step(&mut sink, cogtopia_physics_api::DEFAULT_DT);
        assert!(sink.torques.is_empty());
    }

    #[test]
    fn assembly_json_round_trip_includes_motors() {
        let mut assembly = motor_assembly();
        assert!(assembly.attach(ConstraintSpec::hinge(
            ConstraintId(1),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::Z,
            None,
        )));
        assert!(assembly.attach_motor(HingeMotor::new(ConstraintId(1), 0.25)));

        let encoded = serde_json::to_string(&assembly).expect("assembly json");
        assert!(encoded.contains("motors"));
        assert!(encoded.contains("target_angle"));
        let decoded: Assembly = serde_json::from_str(&encoded).expect("assembly decode");
        assert_eq!(decoded, assembly);
        assert_eq!(decoded.motors(), assembly.motors());

        // JSON written before motors existed still decodes, with no motor.
        let mut value: serde_json::Value = serde_json::from_str(&encoded).expect("json value");
        value
            .as_object_mut()
            .expect("object")
            .remove("motors")
            .expect("motors field");
        let legacy: Assembly = serde_json::from_value(value).expect("legacy decode");
        assert!(legacy.motors().is_empty());
    }
}
