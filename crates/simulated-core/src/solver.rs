//! Soft constraint solver: springs and dampers applied through [`ForceSink`].
//!
//! # Model
//!
//! Each constraint is turned into at most six scalar rows: three translation
//! degrees of freedom and up to three rotations. A row is a damped spring
//! between two world anchor points. For a row with axis `n`, signed position
//! error `C` and relative velocity `v` along `n`, the solver targets the
//! backward-Euler velocity of `a = -(k·C + d·v)`:
//!
//! ```text
//! v_target = (v - dt * k * C) / (1 + dt * d + dt² * k)
//! ```
//!
//! and applies the impulse `λ = (v_target - v) / k_hard` to body B, opposite to
//! body A, where `k_hard` is the inverse effective mass of the row including
//! the lever arms. The damping sits in the denominator, so it damps the *new*
//! velocity instead of reversing the approach velocity like an explicit
//! `-d·v` term would. Iterations are Gauss-Seidel passes over the rows in
//! [`ConstraintId`] order with the velocity cached inside the step; the final
//! accumulated impulses are converted to forces (`λ / dt`) and pushed to the
//! sink once per constraint, so a row is never applied twice.
//!
//! # Warm start
//!
//! The solver keeps the accumulated impulse of every row between calls, keyed
//! by [`ConstraintId`] and a stable row slot. On the next step the cached
//! impulse is decayed by a leak factor `q` and used as a **feed-forward**
//! impulse: it is added to the row accumulator and to the force written to the
//! sink, but it is not written into the scratch velocity. The Gauss-Seidel
//! correction is therefore the same problem as a cold solve, evaluated on the
//! sink's current velocity. That split is what lets the accumulated impulse
//! carry a static load while the position bias only corrects the residual.
//!
//! A pure integral accumulator (`q = 1`) is unstable with the
//! solver-before-gravity ordering used by the backends: the position bias and
//! the accumulated force form a discrete double integrator. The leak keeps the
//! extra pole inside the unit circle. For a constraint with `k > 0` and at
//! least critical damping (`d >= 2·sqrt(k)`),
//!
//! ```text
//! q = 1 / (1 + max(3 · dt² · k, 0.3))
//! ```
//!
//! Underdamped constraints, pure dampers (`k = 0`) and one-sided limit rows are
//! solved cold: an underdamped spring cannot tolerate the extra integrator
//! pole, and a limit is a contact whose previous push-back must not be replayed
//! before the body has left the limit. With the default `k = 400`, `d = 40` and
//! `dt = 1/60`, `q = 0.75`; a body hanging under `g = 32 m/s²` settles at
//! `g · (1 + dt·d + dt²·k) · (1 - q) / k` ≈ 3.6 cm instead of ≈ 14.2 cm cold.
//!
//! The cache is **not serialized**. [`ConstraintSolver`] serializes its
//! configuration (`warm_start` included) but deserializing resets the impulse
//! memory, because the memory belongs to one particular body state. Set
//! `warm_start = false` or call [`ConstraintSolver::clear_warm_start`] to
//! reproduce the cold solver. Entries are dropped when a constraint is
//! detached, when its spec changes (anchors, kind, stiffness or damping), when
//! it is absent from the next solve, and when a conditional limit row
//! disappears.
//!
//! # Frames
//!
//! `ConstraintSpec` anchors are body-local. A world anchor is
//! `BodyState::translation + BodyState::rotation * local_anchor`, because
//! `translation` is the **body frame origin**, not the centre of mass. The lever
//! arms used for the effective mass and for anchor velocities are measured from
//! [`ForceSink::centre_of_mass`], with a fallback to `state.translation` when a
//! sink does not distinguish the two. Force application passes the world anchor
//! to `apply_force_at`; the backend resolves the torque about the centre of mass.
//!
//! # Stability
//!
//! The intuitive condition is `dt * ω << 1` with `ω = sqrt(k)`: at 60 Hz
//! (`dt = 1/60`) a stiffness of 400 gives `dt * ω = 0.33`, and 3600 would give
//! `1.0`, the practical ceiling. The implicit denominator extends that ceiling
//! but does not remove it: the position error is sampled once per step from the
//! pose at the start of the step, so a very stiff constraint can still
//! overshoot between steps. Recommended pairs are `d ≈ 2 * sqrt(k)` (critical
//! damping), `k <= 1 / dt²`, and `dt * d < 1`.
//!
//! Limits are one-sided velocity rows. The allowed closing speed is
//! `(limit - s) / dt`, so a body is stopped at the limit within the current
//! step instead of travelling past it for one step. The accumulated impulse is
//! clamped to the legal sign, which keeps the row from pulling a body that is
//! still inside its range.
//!
//! # What the solver does not do
//!
//! It does not integrate bodies (Sable owns that), it does not know the applied
//! external forces (warm start learns a constant load a posteriori but cannot
//! anticipate a load that was never seen), and it does not persist the
//! warm-start memory across serialization. [`cogtopia_physics_api::BodyState`]
//! carries mass but no inertia tensor, so rotations use one scalar inertia per
//! body: [`AssemblyPlan::mean_inertia_about_com`] for an assembly, or
//! `mass * radius_of_gyration²` as a fallback.
//!
//! [`ConstraintId`]: crate::ConstraintId
//! [`AssemblyPlan::mean_inertia_about_com`]: crate::AssemblyPlan::mean_inertia_about_com

use std::collections::{BTreeMap, BTreeSet};

use cogtopia_physics_api::{BodyId, BodyKind, BodyState, ForceSink};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::constraint::{ConstraintId, ConstraintKind, ConstraintSpec};

/// Default position stiffness, in 1/s².
pub const DEFAULT_STIFFNESS: f64 = 400.0;
/// Default velocity damping, in 1/s. Critical for [`DEFAULT_STIFFNESS`].
pub const DEFAULT_DAMPING: f64 = 40.0;

/// Stiffness of the Simulated 1.3.0 swivel-bearing servo, in 1/s².
///
/// Measured in the Java lab (CT 154, `simulated_runtime.json`): the public
/// `setMotor(DEFAULT_AXIS, target, k·I, d·I, false, 0)` call uses `k = 1600`
/// and `d = 40`, and the static sag fit gives `k = 1652.6` (+3.3 %). It acts
/// on the **free** axis of a rotary hinge, so the Rust analogue is a fixed
/// constraint with this stiffness, not a `Hinge` whose blocked rows use it.
pub const SIMULATED_SWIVEL_STIFFNESS: f64 = 1600.0;

/// Damping of the Simulated 1.3.0 swivel-bearing servo, in 1/s.
pub const SIMULATED_SWIVEL_DAMPING: f64 = 40.0;
/// Default number of Gauss-Seidel passes per step.
pub const DEFAULT_MAX_ITERATIONS: u32 = 4;
/// Position error below which a row is considered satisfied, in metres.
pub const POSITION_SLOP: f64 = 1e-6;
/// Cap on the correction velocity a single row may request, in m/s.
pub const MAX_CORRECTION_VELOCITY: f64 = 5.0;
/// Fallback radius of gyration when a body has no registered inertia, in metres.
pub const DEFAULT_RADIUS_OF_GYRATION: f64 = 0.5;
/// Stiffness coefficient of the warm-start leak: `leak >= 3 · dt² · k`.
///
/// The leak is what keeps the warm-start integrator stable; see the module
/// documentation.
const WARM_START_LEAK_GAIN: f64 = 3.0;
/// Minimum warm-start leak, which stabilises very soft constraints.
const WARM_START_LEAK_FLOOR: f64 = 0.3;

/// Result of one [`ConstraintSolver::solve`] call.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SolveStats {
    /// Constraints submitted to the solver, including skipped ones.
    pub constraints: usize,
    /// Scalar rows built for this step.
    pub rows: usize,
    /// Gauss-Seidel passes executed.
    pub iterations: u32,
    /// Largest raw position error seen while building rows, in metres/radians.
    pub max_error: f64,
    /// Sum of the absolute accumulated impulses applied this step, feed-forward
    /// and correction included, in N·s or N·m·s.
    pub impulse: f64,
}

/// Soft constraint solver.
///
/// Equality compares configuration only; the warm-start cache is runtime state
/// and is deliberately ignored by [`PartialEq`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintSolver {
    /// Position stiffness in 1/s².
    pub stiffness: f64,
    /// Velocity damping in 1/s.
    pub damping: f64,
    /// Maximum Gauss-Seidel passes per step; values below 1 behave as 1.
    pub max_iterations: u32,
    /// Errors below this are treated as zero, in metres.
    pub position_slop: f64,
    /// Cap on the correction velocity, in m/s.
    pub max_correction_velocity: f64,
    /// Fallback radius of gyration for bodies without a registered inertia.
    pub radius_of_gyration: f64,
    /// Explicit scalar inertia about the centre of mass, per body.
    #[serde(with = "inertia_map")]
    pub inertias: BTreeMap<BodyId, f64>,
    /// Carry accumulated impulses across steps. `false` disables the memory;
    /// the next solve clears the cache and reproduces the cold force trace.
    #[serde(default = "warm_start_enabled")]
    pub warm_start: bool,
    /// Accumulated impulses from the previous solve, sorted by constraint and
    /// stable row slot. A sorted vector, not a map: rows are already generated
    /// in this order, so the per-step update is a linear merge. Never
    /// serialized; deserializing starts cold.
    #[serde(skip)]
    warm_impulses: Vec<((ConstraintId, RowSlot), f64)>,
    /// Constraint specs seen on the previous solve, sorted by id, used to
    /// invalidate the cache when anchors, kind, stiffness or damping change.
    #[serde(skip)]
    warm_specs: Vec<(ConstraintId, ConstraintSpec)>,
}

fn warm_start_enabled() -> bool {
    true
}

impl Default for ConstraintSolver {
    fn default() -> Self {
        Self {
            stiffness: DEFAULT_STIFFNESS,
            damping: DEFAULT_DAMPING,
            max_iterations: DEFAULT_MAX_ITERATIONS,
            position_slop: POSITION_SLOP,
            max_correction_velocity: MAX_CORRECTION_VELOCITY,
            radius_of_gyration: DEFAULT_RADIUS_OF_GYRATION,
            inertias: BTreeMap::new(),
            warm_start: true,
            warm_impulses: Vec::new(),
            warm_specs: Vec::new(),
        }
    }
}

impl PartialEq for ConstraintSolver {
    fn eq(&self, other: &Self) -> bool {
        self.stiffness == other.stiffness
            && self.damping == other.damping
            && self.max_iterations == other.max_iterations
            && self.position_slop == other.position_slop
            && self.max_correction_velocity == other.max_correction_velocity
            && self.radius_of_gyration == other.radius_of_gyration
            && self.inertias == other.inertias
            && self.warm_start == other.warm_start
    }
}

impl ConstraintSolver {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register the scalar inertia of a body, in kg·m².
    pub fn set_inertia(&mut self, body: BodyId, inertia: f64) {
        if inertia.is_finite() && inertia > 0.0 {
            self.inertias.insert(body, inertia);
        } else {
            self.inertias.remove(&body);
        }
    }

    /// Scalar inertia used for `body`: registered value, else `m * r_g²`.
    pub fn inertia_of(&self, body: BodyId, mass: f64) -> f64 {
        if let Some(value) = self.inertias.get(&body)
            && value.is_finite()
            && *value > 0.0
        {
            return *value;
        }
        let radius = if self.radius_of_gyration.is_finite() {
            self.radius_of_gyration.max(0.0)
        } else {
            DEFAULT_RADIUS_OF_GYRATION
        };
        if mass.is_finite() && mass > 0.0 {
            mass * radius * radius
        } else {
            0.0
        }
    }

    /// Drop every cached impulse. The next solve starts from zero, i.e. cold.
    pub fn clear_warm_start(&mut self) {
        self.warm_impulses.clear();
        self.warm_specs.clear();
    }

    /// Drop the cached impulse and the remembered spec of one constraint.
    ///
    /// [`Assembly::detach`](crate::Assembly::detach) calls this automatically.
    /// Call it yourself if you mutate a constraint in place under an id that
    /// must not keep the old impulse.
    pub fn forget_constraint(&mut self, id: ConstraintId) {
        self.warm_impulses
            .retain(|((constraint, _), _)| *constraint != id);
        self.warm_specs.retain(|(constraint, _)| *constraint != id);
    }

    /// Cached impulses from the previous solve, sorted by constraint id and row
    /// slot. Zero impulses are omitted. The `u16` is a diagnostic row code, not
    /// a persistence format; the cache itself is never serialized.
    #[must_use]
    pub fn warm_start_snapshot(&self) -> Vec<(ConstraintId, u16, f64)> {
        self.warm_impulses
            .iter()
            .map(|((id, slot), value)| (*id, slot.code(), *value))
            .collect()
    }

    /// Solve `constraints` and apply the resulting forces to `world`.
    ///
    /// The sink is only read once per body (at the start of the step) and never
    /// stepped; callers run this before the backend integration so the impulses
    /// belong to the same fixed step. Constraints referencing a body the sink
    /// does not know are skipped. A body reported as
    /// [`BodyKind::Static`](cogtopia_physics_api::BodyKind::Static) or
    /// [`BodyKind::Kinematic`](cogtopia_physics_api::BodyKind::Kinematic) by
    /// [`ForceSink::body_kind`] is treated as infinite mass and infinite
    /// inertia: it receives no impulse or torque and the whole constraint force
    /// goes to the dynamic side. Sinks that keep the default `body_kind` fall
    /// back to the mass rule, where a zero or non-finite mass is static.
    /// Constraint ids are expected to be unique, as
    /// [`Assembly::attach`](crate::Assembly::attach) enforces: the warm-start
    /// cache is keyed by id and row slot.
    pub fn solve(
        &mut self,
        constraints: &[ConstraintSpec],
        world: &mut dyn ForceSink,
        dt: f64,
    ) -> SolveStats {
        let mut stats = SolveStats {
            constraints: constraints.len(),
            ..SolveStats::default()
        };
        if constraints.is_empty() {
            // No constraint is left: nothing may survive in the cache.
            self.clear_warm_start();
            return stats;
        }
        if !dt.is_finite() || dt <= 0.0 {
            // A degenerate step did not advance time: keep the previous memory.
            return stats;
        }
        let slop = if self.position_slop.is_finite() {
            self.position_slop.max(0.0)
        } else {
            0.0
        };
        let max_velocity = if self.max_correction_velocity.is_finite() {
            self.max_correction_velocity.abs()
        } else {
            MAX_CORRECTION_VELOCITY
        };

        let mut work: Vec<&ConstraintSpec> =
            constraints.iter().filter(|spec| spec.is_valid()).collect();
        // Deterministic order, independent of insertion order.
        work.sort_by_key(|spec| (spec.id, spec.body_a, spec.body_b));
        if work.is_empty() {
            self.clear_warm_start();
            return stats;
        }

        // A disabled or fresh solver starts cold. A changed spec must not
        // inherit the impulse of the old anchors, kind, stiffness or damping.
        if self.warm_start && !self.warm_specs.is_empty() {
            let mut changed: Vec<ConstraintId> = Vec::new();
            for spec in work.iter().copied() {
                let known = self
                    .warm_specs
                    .binary_search_by_key(&spec.id, |(id, _)| *id)
                    .ok()
                    .map(|index| self.warm_specs[index].1);
                if known != Some(*spec) {
                    changed.push(spec.id);
                }
            }
            for id in changed {
                self.forget_constraint(id);
            }
        } else {
            self.clear_warm_start();
        }

        let mut ids: BTreeSet<BodyId> = BTreeSet::new();
        for spec in &work {
            ids.insert(spec.body_a);
            ids.insert(spec.body_b);
        }
        let mut caches: Vec<BodyCache> = Vec::with_capacity(ids.len());
        let mut index: BTreeMap<BodyId, usize> = BTreeMap::new();
        for id in ids {
            let state = world.state(id);
            let mass = state.map(|s| s.mass).unwrap_or(0.0);
            let inertia = self.inertia_of(id, mass);
            let com = world.centre_of_mass(id);
            // A static or kinematic body is immovable whatever its descriptor
            // mass says. `body_kind` defaults to `Dynamic` for sinks that do
            // not distinguish kinds, so a state mass of zero is still the
            // fallback rule there.
            let movable = !matches!(
                world.body_kind(id),
                Some(BodyKind::Static | BodyKind::Kinematic)
            );
            index.insert(id, caches.len());
            caches.push(BodyCache::new(state, inertia, com, movable));
        }

        let iterations = self.max_iterations.max(1);
        let mut rows: Vec<Row> = Vec::with_capacity(work.len() * 6);
        for (ci, spec) in work.iter().enumerate() {
            let ia = index[&spec.body_a];
            let ib = index[&spec.body_b];
            let ca = caches[ia];
            let cb = caches[ib];
            if !ca.active || !cb.active {
                continue;
            }
            let offset_a = ca.rotation * spec.local_anchor_a;
            let offset_b = cb.rotation * spec.local_anchor_b;
            let pa = ca.translation + offset_a;
            let pb = cb.translation + offset_b;
            let err = pb - pa;
            let builder = RowBuilder {
                ci,
                a: ia,
                b: ib,
                ca,
                cb,
                arm_a: pa - ca.com,
                arm_b: pb - cb.com,
                pa,
                pb,
                spec,
                dt,
                slop,
                max_velocity,
                warm_decay: warm_start_decay(spec, dt),
            };
            let before = rows.len();
            match spec.kind {
                ConstraintKind::Fixed => {
                    for (slot, axis) in [
                        (RowSlot::LinearX, DVec3::X),
                        (RowSlot::LinearY, DVec3::Y),
                        (RowSlot::LinearZ, DVec3::Z),
                    ] {
                        builder.push_normal(&mut rows, slot, axis, false, err.dot(axis));
                    }
                    let theta = relative_rotation(ca.rotation, cb.rotation);
                    for (slot, axis) in [
                        (RowSlot::AngularX, DVec3::X),
                        (RowSlot::AngularY, DVec3::Y),
                        (RowSlot::AngularZ, DVec3::Z),
                    ] {
                        builder.push_normal(&mut rows, slot, axis, true, theta.dot(axis));
                    }
                }
                ConstraintKind::Hinge { axis, limits } => {
                    let Some(world_axis) = (ca.rotation * axis).try_normalize() else {
                        continue;
                    };
                    for (slot, world) in [
                        (RowSlot::LinearX, DVec3::X),
                        (RowSlot::LinearY, DVec3::Y),
                        (RowSlot::LinearZ, DVec3::Z),
                    ] {
                        builder.push_normal(&mut rows, slot, world, false, err.dot(world));
                    }
                    let theta = relative_rotation(ca.rotation, cb.rotation);
                    let swing = theta - world_axis * theta.dot(world_axis);
                    let (u, v) = world_axis.any_orthonormal_pair();
                    builder.push_normal(&mut rows, RowSlot::SwingU, u, true, swing.dot(u));
                    builder.push_normal(&mut rows, RowSlot::SwingV, v, true, swing.dot(v));
                    if let Some((min, max)) = limits {
                        let angle = twist_angle(ca.rotation.inverse() * cb.rotation, axis);
                        let axial_speed = (cb.ang_vel - ca.ang_vel).dot(world_axis);
                        let predicted = angle + axial_speed * dt;
                        if predicted < min - slop || angle < min {
                            builder.push_limit(
                                &mut rows,
                                RowSlot::LimitMin,
                                world_axis,
                                true,
                                (min - angle).max(0.0),
                                (min - angle) / dt,
                            );
                        }
                        if predicted > max + slop || angle > max {
                            builder.push_limit(
                                &mut rows,
                                RowSlot::LimitMax,
                                world_axis,
                                true,
                                (angle - max).max(0.0),
                                (max - angle) / dt,
                            );
                        }
                    }
                }
                ConstraintKind::Slider { axis, limits } => {
                    let Some(world_axis) = (ca.rotation * axis).try_normalize() else {
                        continue;
                    };
                    let (u, v) = world_axis.any_orthonormal_pair();
                    builder.push_normal(&mut rows, RowSlot::RadialU, u, false, err.dot(u));
                    builder.push_normal(&mut rows, RowSlot::RadialV, v, false, err.dot(v));
                    if let Some((min, max)) = limits {
                        let s = err.dot(world_axis);
                        let axial_speed = builder.velocity(world_axis, false);
                        let predicted = s + axial_speed * dt;
                        if predicted < min - slop || s < min {
                            builder.push_limit(
                                &mut rows,
                                RowSlot::LimitMin,
                                world_axis,
                                false,
                                (min - s).max(0.0),
                                (min - s) / dt,
                            );
                        }
                        if predicted > max + slop || s > max {
                            builder.push_limit(
                                &mut rows,
                                RowSlot::LimitMax,
                                world_axis,
                                false,
                                (s - max).max(0.0),
                                (max - s) / dt,
                            );
                        }
                    }
                    let theta = relative_rotation(ca.rotation, cb.rotation);
                    for (slot, world) in [
                        (RowSlot::AngularX, DVec3::X),
                        (RowSlot::AngularY, DVec3::Y),
                        (RowSlot::AngularZ, DVec3::Z),
                    ] {
                        builder.push_normal(&mut rows, slot, world, true, theta.dot(world));
                    }
                }
            }
            if rows.len() > before {
                for row in &rows[before..] {
                    stats.max_error = stats.max_error.max(row.error.abs());
                }
            }
        }

        // Seed every row with the decayed impulse of the previous step. The
        // seed is a feed-forward term: it is *not* written into the scratch
        // velocities, so the Gauss-Seidel pass below is the same cold problem
        // evaluated on the sink's current state. The seed is clamped to the
        // row's legal range (relevant for one-sided limit rows, which carry a
        // zero decay and therefore always start cold).
        if self.warm_start && !self.warm_impulses.is_empty() {
            // Rows and the cache are both sorted by `(constraint, slot)`, so a
            // single merge walk is enough; no per-row search or map allocation.
            let cached = &self.warm_impulses;
            let mut cursor = 0;
            for row in rows.iter_mut() {
                let key = (work[row.ci].id, row.slot);
                while cursor < cached.len() && cached[cursor].0 < key {
                    cursor += 1;
                }
                let previous = if cursor < cached.len() && cached[cursor].0 == key {
                    cached[cursor].1
                } else {
                    0.0
                };
                let mut seed = previous * row.warm_decay;
                if !seed.is_finite() {
                    seed = 0.0;
                }
                row.acc = seed.clamp(row.lo, row.hi);
            }
        }

        for _ in 0..iterations {
            for row in rows.iter_mut() {
                // BodyCache is Copy: take both bodies and write them back so the
                // borrow checker sees two independent values.
                let mut ca = caches[row.a];
                let mut cb = caches[row.b];
                let velocity = if row.angular {
                    (cb.ang_vel - ca.ang_vel).dot(row.axis)
                } else {
                    (cb.lin_vel - ca.lin_vel).dot(row.axis) + cb.ang_vel.dot(row.arm_b_cross_axis)
                        - ca.ang_vel.dot(row.arm_a_cross_axis)
                };
                let delta = -row.mass * (velocity - row.target);
                let mut accumulated = row.acc + delta;
                if accumulated < row.lo {
                    accumulated = row.lo;
                }
                if accumulated > row.hi {
                    accumulated = row.hi;
                }
                let lambda = accumulated - row.acc;
                row.acc = accumulated;
                if lambda == 0.0 {
                    continue;
                }
                if row.angular {
                    cb.ang_vel += row.axis * (lambda * cb.inv_inertia);
                    ca.ang_vel -= row.axis * (lambda * ca.inv_inertia);
                } else {
                    cb.lin_vel += row.axis * (lambda * cb.inv_mass);
                    cb.ang_vel += row.arm_b_cross_axis * (lambda * cb.inv_inertia);
                    ca.lin_vel -= row.axis * (lambda * ca.inv_mass);
                    ca.ang_vel -= row.arm_a_cross_axis * (lambda * ca.inv_inertia);
                }
                caches[row.a] = ca;
                caches[row.b] = cb;
            }
        }

        // Convert accumulated impulses to forces, one application per body and
        // component so the sink's additive contract does not multiply rows.
        let mut cursor = 0;
        while cursor < rows.len() {
            let ci = rows[cursor].ci;
            let mut linear = DVec3::ZERO;
            let mut angular = DVec3::ZERO;
            let (mut pa, mut pb) = (rows[cursor].pa, rows[cursor].pb);
            while cursor < rows.len() && rows[cursor].ci == ci {
                let row = &rows[cursor];
                if row.angular {
                    angular += row.axis * row.acc;
                } else {
                    linear += row.axis * row.acc;
                    pa = row.pa;
                    pb = row.pb;
                }
                cursor += 1;
            }
            let spec = work[ci];
            let ca = caches[index[&spec.body_a]];
            let cb = caches[index[&spec.body_b]];
            if linear.length_squared() > 0.0 {
                let force = linear / dt;
                if cb.inv_mass > 0.0 || cb.inv_inertia > 0.0 {
                    world.apply_force_at(spec.body_b, force, pb);
                }
                if ca.inv_mass > 0.0 || ca.inv_inertia > 0.0 {
                    world.apply_force_at(spec.body_a, -force, pa);
                }
            }
            if angular.length_squared() > 0.0 {
                let torque = angular / dt;
                if cb.inv_inertia > 0.0 {
                    world.apply_torque(spec.body_b, torque);
                }
                if ca.inv_inertia > 0.0 {
                    world.apply_torque(spec.body_a, -torque);
                }
            }
        }

        stats.rows = rows.len();
        stats.iterations = iterations;
        // The cache is exactly the nonzero rows that existed in this step.
        // Rebuilding it in place prunes detached constraints, removed limit
        // rows and constraints whose bodies were missing. Zero is the same as
        // absent: an unloaded row has no memory to carry.
        let mut total_impulse = 0.0;
        let mut any_impulse = false;
        for row in &rows {
            total_impulse += row.acc.abs();
            any_impulse |= row.acc != 0.0;
        }
        if self.warm_start {
            self.warm_impulses.clear();
            self.warm_specs.clear();
            if any_impulse {
                for row in &rows {
                    if row.acc != 0.0 {
                        self.warm_impulses
                            .push(((work[row.ci].id, row.slot), row.acc));
                    }
                }
                debug_assert!(
                    self.warm_impulses
                        .windows(2)
                        .all(|pair| pair[0].0 <= pair[1].0)
                );
                self.warm_specs
                    .extend(work.iter().map(|spec| (spec.id, **spec)));
                debug_assert!(
                    self.warm_specs
                        .windows(2)
                        .all(|pair| pair[0].0 <= pair[1].0)
                );
            }
        } else {
            self.clear_warm_start();
        }
        stats.impulse = total_impulse;
        stats
    }
}

/// Serialise the inertia map as a list of pairs so JSON does not need a
/// `BodyId` map key (JSON object keys must be strings).
mod inertia_map {
    use std::collections::BTreeMap;

    use cogtopia_physics_api::BodyId;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(
        map: &BTreeMap<BodyId, f64>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let entries: Vec<(BodyId, f64)> = map.iter().map(|(body, value)| (*body, *value)).collect();
        entries.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<BodyId, f64>, D::Error> {
        let entries = Vec::<(BodyId, f64)>::deserialize(deserializer)?;
        Ok(entries.into_iter().collect())
    }
}

#[derive(Debug, Clone, Copy)]
struct BodyCache {
    active: bool,
    inv_mass: f64,
    inv_inertia: f64,
    /// Body frame origin, as reported by `BodyState::translation`.
    translation: DVec3,
    /// World centre of mass, from `ForceSink::centre_of_mass`.
    com: DVec3,
    rotation: DQuat,
    lin_vel: DVec3,
    ang_vel: DVec3,
}

impl BodyCache {
    fn new(state: Option<BodyState>, inertia: f64, com: Option<DVec3>, movable: bool) -> Self {
        let Some(state) = state else {
            return Self {
                active: false,
                inv_mass: 0.0,
                inv_inertia: 0.0,
                translation: DVec3::ZERO,
                com: DVec3::ZERO,
                rotation: DQuat::IDENTITY,
                lin_vel: DVec3::ZERO,
                ang_vel: DVec3::ZERO,
            };
        };
        let inv_mass = if movable && state.mass.is_finite() && state.mass > 0.0 {
            1.0 / state.mass
        } else {
            0.0
        };
        // A body with zero mass is static: it must not receive torque either.
        // A static/kinematic kind is immovable even when its state mass is real.
        let inv_inertia = if inv_mass > 0.0 && inertia.is_finite() && inertia > 0.0 {
            1.0 / inertia
        } else {
            0.0
        };
        Self {
            active: true,
            inv_mass,
            inv_inertia,
            translation: state.translation,
            com: com.unwrap_or(state.translation),
            rotation: state.rotation,
            lin_vel: state.linear_velocity,
            ang_vel: state.angular_velocity,
        }
    }
}

/// Stable identity of a scalar row inside one constraint.
///
/// The slot, not the row index, is the warm-start key: a conditional hinge or
/// slider limit row can appear and disappear between steps, and a later row
/// must not inherit the impulse of the vanished limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RowSlot {
    LinearX,
    LinearY,
    LinearZ,
    RadialU,
    RadialV,
    SwingU,
    SwingV,
    LimitMin,
    LimitMax,
    AngularX,
    AngularY,
    AngularZ,
}

impl RowSlot {
    /// Diagnostic code used by [`ConstraintSolver::warm_start_snapshot`]. The
    /// values are stable inside this crate but are not a persistence format.
    fn code(self) -> u16 {
        match self {
            Self::LinearX => 0,
            Self::LinearY => 1,
            Self::LinearZ => 2,
            Self::RadialU => 3,
            Self::RadialV => 4,
            Self::SwingU => 5,
            Self::SwingV => 6,
            Self::LimitMin => 7,
            Self::LimitMax => 8,
            Self::AngularX => 9,
            Self::AngularY => 10,
            Self::AngularZ => 11,
        }
    }
}

/// Per-step decay applied to a cached impulse.
///
/// A pure integral accumulator (`decay = 1`) is unstable with the
/// solver-before-gravity ordering of the backends. The leak keeps the extra
/// pole inside the unit circle; it grows with `dt²·k` so stiffer constraints
/// forget faster. Underdamped constraints and pure dampers stay cold because
/// they have no phase margin for a second integrator.
fn warm_start_decay(spec: &ConstraintSpec, dt: f64) -> f64 {
    let stiffness = spec.stiffness;
    if stiffness <= 0.0 || spec.damping + 1e-9 < 2.0 * stiffness.sqrt() {
        return 0.0;
    }
    let gain = WARM_START_LEAK_GAIN * dt * dt * stiffness;
    1.0 / (1.0 + gain.max(WARM_START_LEAK_FLOOR))
}

#[derive(Debug, Clone, Copy)]
struct Row {
    ci: usize,
    a: usize,
    b: usize,
    /// Stable row identity inside the constraint, used as the cache key.
    slot: RowSlot,
    /// Decay of the cached impulse; `0` means this row always starts cold.
    warm_decay: f64,
    axis: DVec3,
    angular: bool,
    /// `arm_a × axis` and `arm_b × axis`, precomputed for the iteration loop.
    arm_a_cross_axis: DVec3,
    arm_b_cross_axis: DVec3,
    pa: DVec3,
    pb: DVec3,
    /// Effective mass of the row, in kg or kg·m².
    mass: f64,
    /// Desired relative velocity along `axis`.
    target: f64,
    /// Lower bound on the accumulated impulse.
    lo: f64,
    /// Upper bound on the accumulated impulse.
    hi: f64,
    acc: f64,
    error: f64,
}

struct RowBuilder<'a> {
    ci: usize,
    a: usize,
    b: usize,
    ca: BodyCache,
    cb: BodyCache,
    arm_a: DVec3,
    arm_b: DVec3,
    pa: DVec3,
    pb: DVec3,
    spec: &'a ConstraintSpec,
    dt: f64,
    slop: f64,
    max_velocity: f64,
    warm_decay: f64,
}

impl RowBuilder<'_> {
    fn velocity(&self, axis: DVec3, angular: bool) -> f64 {
        if angular {
            (self.cb.ang_vel - self.ca.ang_vel).dot(axis)
        } else {
            let va = self.ca.lin_vel + self.ca.ang_vel.cross(self.arm_a);
            let vb = self.cb.lin_vel + self.cb.ang_vel.cross(self.arm_b);
            (vb - va).dot(axis)
        }
    }

    fn effective_mass(&self, axis: DVec3, angular: bool) -> Option<f64> {
        let inverse = if angular {
            self.ca.inv_inertia + self.cb.inv_inertia
        } else {
            self.ca.inv_mass
                + self.cb.inv_mass
                + self.ca.inv_inertia * self.arm_a.cross(axis).length_squared()
                + self.cb.inv_inertia * self.arm_b.cross(axis).length_squared()
        };
        (inverse.is_finite() && inverse > 0.0).then(|| 1.0 / inverse)
    }

    fn push_normal(
        &self,
        rows: &mut Vec<Row>,
        slot: RowSlot,
        axis: DVec3,
        angular: bool,
        error: f64,
    ) {
        let Some(mass) = self.effective_mass(axis, angular) else {
            return;
        };
        let velocity = self.velocity(axis, angular);
        let stiffness = self.spec.stiffness;
        let damping = self.spec.damping;
        // Backward Euler on `a = -(k·C + d·v)`:
        //   v_new = (v - dt·k·C) / (1 + dt·d + dt²·k)
        // The damping lives in the denominator; it damps the *new* velocity,
        // so the row cannot reverse the approach velocity like an explicit
        // `-d·v` term would.
        let denominator = 1.0 + self.dt * damping + self.dt * self.dt * stiffness;
        let error = if error.abs() <= self.slop { 0.0 } else { error };
        let target = ((velocity - self.dt * stiffness * error) / denominator)
            .clamp(-self.max_velocity, self.max_velocity);
        rows.push(Row {
            ci: self.ci,
            a: self.a,
            b: self.b,
            slot,
            warm_decay: self.warm_decay,
            axis,
            angular,
            arm_a_cross_axis: self.arm_a.cross(axis),
            arm_b_cross_axis: self.arm_b.cross(axis),
            pa: self.pa,
            pb: self.pb,
            mass,
            target,
            lo: f64::NEG_INFINITY,
            hi: f64::INFINITY,
            acc: 0.0,
            error,
        });
    }

    fn push_limit(
        &self,
        rows: &mut Vec<Row>,
        slot: RowSlot,
        axis: DVec3,
        angular: bool,
        error: f64,
        target: f64,
    ) {
        let Some(mass) = self.effective_mass(axis, angular) else {
            return;
        };
        let is_min = slot == RowSlot::LimitMin;
        rows.push(Row {
            ci: self.ci,
            a: self.a,
            b: self.b,
            slot,
            // Limits are contacts: replaying the previous push-back before the
            // body has left the limit overshoots it. They always start cold.
            warm_decay: 0.0,
            axis,
            angular,
            arm_a_cross_axis: self.arm_a.cross(axis),
            arm_b_cross_axis: self.arm_b.cross(axis),
            pa: self.pa,
            pb: self.pb,
            mass,
            target: target.clamp(-self.max_velocity, self.max_velocity),
            lo: if is_min { 0.0 } else { f64::NEG_INFINITY },
            hi: if is_min { f64::INFINITY } else { 0.0 },
            acc: 0.0,
            error,
        });
    }
}

/// Shortest-arc rotation vector of `q_b * q_a⁻¹`, in world axes.
fn relative_rotation(rotation_a: DQuat, rotation_b: DQuat) -> DVec3 {
    rotation_a * rotation_vector(rotation_a.inverse() * rotation_b)
}

/// Rotation vector of a unit quaternion, in radians.
fn rotation_vector(quaternion: DQuat) -> DVec3 {
    let q = if quaternion.w < 0.0 {
        -quaternion
    } else {
        quaternion
    };
    let vector = q.xyz();
    let sine = vector.length();
    if sine < 1e-12 {
        vector * 2.0
    } else {
        let angle = 2.0 * sine.atan2(q.w);
        vector * (angle / sine)
    }
}

/// Signed twist angle of `quaternion` about a body-local `axis`, in radians.
fn twist_angle(quaternion: DQuat, axis: DVec3) -> f64 {
    let q = if quaternion.w < 0.0 {
        -quaternion
    } else {
        quaternion
    };
    let projected = q.xyz().dot(axis);
    2.0 * projected.atan2(q.w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_has_no_rotation_error() {
        let theta = relative_rotation(DQuat::IDENTITY, DQuat::IDENTITY);
        assert!(theta.length() < 1e-12);
    }

    #[test]
    fn rotation_error_is_the_shortest_arc() {
        let theta = relative_rotation(DQuat::IDENTITY, DQuat::from_rotation_z(0.5));
        assert!((theta - DVec3::Z * 0.5).length() < 1e-12);
    }

    #[test]
    fn twist_angle_only_counts_the_axis_component() {
        let q = DQuat::from_rotation_z(0.75) * DQuat::from_rotation_x(0.4);
        let angle = twist_angle(q, DVec3::Z);
        assert!((angle - 0.75).abs() < 1e-9);
    }

    #[test]
    fn solver_config_round_trips_through_json() {
        let mut solver = ConstraintSolver::new();
        solver.set_inertia(BodyId(7), 12.5);
        let encoded = serde_json::to_string(&solver).expect("solver json");
        let decoded: ConstraintSolver = serde_json::from_str(&encoded).expect("solver decode");
        assert_eq!(solver, decoded);
        assert_eq!(decoded.inertias.get(&BodyId(7)), Some(&12.5));
    }

    fn hanging_sink() -> cogtopia_physics_api::RecordingSink {
        let static_state = BodyState {
            translation: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: 0.0,
            asleep: false,
        };
        let dynamic_state = BodyState {
            translation: DVec3::new(0.0, -0.5, 0.0),
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: 1.0,
            asleep: false,
        };
        cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), static_state)
            .with_body(BodyId(1), dynamic_state)
    }

    /// A zero-velocity body state at `translation` with `mass`.
    fn body_state(translation: DVec3, mass: f64) -> BodyState {
        BodyState {
            translation,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass,
            asleep: false,
        }
    }

    #[test]
    fn static_and_kinematic_bodies_receive_no_constraint_force() {
        for kind in [BodyKind::Static, BodyKind::Kinematic] {
            let mut sink = cogtopia_physics_api::RecordingSink::default()
                .with_body(BodyId(0), body_state(DVec3::ZERO, 18_000.0))
                .with_kind(BodyId(0), kind)
                .with_body(BodyId(1), body_state(DVec3::new(0.0, -0.5, 0.0), 2_000.0));
            let mut solver = ConstraintSolver::new();
            let stats = solver.solve(
                &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
                &mut sink,
                cogtopia_physics_api::DEFAULT_DT,
            );

            assert!(stats.rows > 0, "{kind:?} constraint must build rows");
            assert_eq!(
                sink.force(BodyId(0)),
                DVec3::ZERO,
                "{kind:?} body must not take translational force"
            );
            assert_eq!(
                sink.torque(BodyId(0)),
                DVec3::ZERO,
                "{kind:?} body must not take torque"
            );
            assert!(
                sink.force(BodyId(1)).length() > 1.0,
                "{kind:?} side must take the whole constraint force"
            );
        }
    }

    #[test]
    fn two_non_dynamic_bodies_produce_no_force() {
        let mut sink = cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), body_state(DVec3::ZERO, 18_000.0))
            .with_kind(BodyId(0), BodyKind::Static)
            .with_body(BodyId(1), body_state(DVec3::new(0.0, -0.5, 0.0), 18_000.0))
            .with_kind(BodyId(1), BodyKind::Static);
        let mut solver = ConstraintSolver::new();
        let stats = solver.solve(
            &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
            &mut sink,
            cogtopia_physics_api::DEFAULT_DT,
        );
        assert_eq!(stats.rows, 0, "an infinite-mass pair has no solvable row");
        assert!(sink.forces.is_empty());
        assert!(sink.torques.is_empty());
    }

    #[test]
    fn dynamic_pairs_still_split_the_impulse() {
        let mut sink = cogtopia_physics_api::RecordingSink::default()
            .with_body(BodyId(0), body_state(DVec3::ZERO, 1_000.0))
            .with_body(BodyId(1), body_state(DVec3::new(0.0, -0.5, 0.0), 1_000.0));
        let mut solver = ConstraintSolver::new();
        solver.solve(
            &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
            &mut sink,
            cogtopia_physics_api::DEFAULT_DT,
        );
        let a = sink.force(BodyId(0));
        let b = sink.force(BodyId(1));
        assert!(a.length() > 1.0 && b.length() > 1.0);
        assert!((a + b).length() < 1e-9, "equal and opposite");
        assert!(
            (a.length() - b.length()).abs() < 1e-9,
            "symmetric equal masses"
        );
    }

    #[test]
    fn warm_start_cache_is_not_serialized() {
        let mut solver = ConstraintSolver::new();
        let mut sink = hanging_sink();
        solver.solve(
            &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
            &mut sink,
            cogtopia_physics_api::DEFAULT_DT,
        );
        assert!(!solver.warm_start_snapshot().is_empty());
        let encoded = serde_json::to_string(&solver).expect("solver json");
        let decoded: ConstraintSolver = serde_json::from_str(&encoded).expect("solver decode");
        assert!(decoded.warm_start_snapshot().is_empty());
        assert_eq!(solver, decoded, "configuration equality ignores the cache");
        assert!(encoded.contains("warm_start"));
    }

    #[test]
    fn underdamped_constraints_stay_cold() {
        let spec = ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))
            .with_stiffness(400.0)
            .with_damping(0.0);
        let mut solver = ConstraintSolver::new();
        let mut sink = hanging_sink();
        solver.solve(&[spec], &mut sink, cogtopia_physics_api::DEFAULT_DT);
        let first = sink.force(BodyId(1));
        assert!(first.length() > 1.0, "expected a real correction force");
        sink.forces.clear();
        sink.torques.clear();
        solver.solve(&[spec], &mut sink, cogtopia_physics_api::DEFAULT_DT);
        assert_eq!(
            sink.force(BodyId(1)),
            first,
            "an underdamped constraint must not carry a warm impulse"
        );
    }

    #[test]
    fn missing_body_is_skipped() {
        let mut solver = ConstraintSolver::new();
        let mut sink = cogtopia_physics_api::RecordingSink::default();
        let stats = solver.solve(
            &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
            &mut sink,
            cogtopia_physics_api::DEFAULT_DT,
        );
        assert_eq!(stats.constraints, 1);
        assert_eq!(stats.rows, 0);
        assert!(sink.forces.is_empty());
    }

    #[test]
    fn rest_pose_applies_no_force() {
        let state = BodyState {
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
        let mut solver = ConstraintSolver::new();
        let stats = solver.solve(
            &[ConstraintSpec::fixed(ConstraintId(1), BodyId(0), BodyId(1))],
            &mut sink,
            cogtopia_physics_api::DEFAULT_DT,
        );
        assert!(stats.rows > 0);
        assert_eq!(sink.force(BodyId(0)), DVec3::ZERO);
        assert_eq!(sink.force(BodyId(1)), DVec3::ZERO);
        assert_eq!(stats.impulse, 0.0);
    }
}
