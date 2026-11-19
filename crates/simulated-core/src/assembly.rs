//! Runtime assembly: one plan, its body, its constraints and the solver.

use std::collections::BTreeSet;

use cogtopia_physics_api::{BodyId, ForceSink, SubworldId};
use glam::{DQuat, DVec3, IVec3};

use crate::constraint::{ConstraintId, ConstraintSpec};
use crate::plan::AssemblyPlan;
use crate::solver::{ConstraintSolver, SolveStats};

/// A spawned (or ready to spawn) Simulated assembly.
///
/// The assembly owns the constraints that link its body to other bodies. It does
/// not integrate anything and does not spawn into Sable: the caller creates the
/// [`cogtopia_physics_api::BodyDesc`] from [`AssemblyPlan::to_body_desc`], spawns
/// it, then calls [`Assembly::step`] once per fixed step before the backend
/// integrates forces.
#[derive(Debug, Clone, PartialEq)]
pub struct Assembly {
    pub plan: AssemblyPlan,
    /// Primary body of the assembly in Sable.
    pub body: BodyId,
    /// Constraints in insertion order; the solver iterates them by id.
    pub constraints: Vec<ConstraintSpec>,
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

    /// Remove one constraint by id. Other constraints keep their identity and
    /// their order; the removed spec is returned so it can be persisted. The
    /// constraint's warm-start impulse is dropped immediately, so a later
    /// constraint with the same id starts cold.
    pub fn detach(&mut self, id: ConstraintId) -> Option<ConstraintSpec> {
        let position = self.constraints.iter().position(|spec| spec.id == id)?;
        self.solver.forget_constraint(id);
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

    /// Apply the constraint solver for one fixed step.
    pub fn step(&mut self, world: &mut dyn ForceSink, dt: f64) -> SolveStats {
        self.solver.solve(&self.constraints, world, dt)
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
}
