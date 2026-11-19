//! `SableWorld`: the Rapier-backed implementation of the frozen contract.
//!
//! # Frames
//!
//! Bodies live in one world-space Rapier scene. `BodyDesc::translation`,
//! `BodyState::translation`, forces and ray origins are all world-space, as the
//! contract requires. A [`Subworld`] is spawn metadata plus a world↔local
//! conversion helper; it does not create a second physics scene. This is a
//! deliberate simplification: it keeps one broad phase, one island manager and
//! one deterministic step order. The cost is that precision is `f32` over the
//! whole world (see [`crate::convert`]).
//!
//! # Body origin versus centre of mass
//!
//! `BodyState::translation` and [`SableWorld::body_world_transform`] are the
//! **body frame origin**, not the centre of mass. An assembly anchored on its
//! first block (`BlockCollider::cube`) therefore has its origin on that block's
//! corner and its centre of mass 0.5 m away on each axis. The centre of mass is
//! available through [`ForceSink::centre_of_mass`] and is what
//! [`ForceSink::apply_force_at`] uses to compute torque: the lever arm is
//! `point - COM`, never `point - translation`.
//!
//! # Determinism
//!
//! Bodies are stored in a [`BTreeMap`] keyed by [`BodyId`]. Every
//! physics-affecting loop walks that map (or the explicit spawn-order vector)
//! in a fixed order; no `HashMap` is used in this crate. Rapier itself is
//! compiled with `enhanced-determinism` and its internal hash maps use a fixed
//! hasher, so replaying the same spawn/force trace in two worlds yields the
//! same [`WorldSnapshot`].
//!
//! # Integration profile
//!
//! [`SableWorld::new`] always runs the shipped scheme: one Rapier step per
//! tick, Rapier's implicit damping. [`SableWorld::with_integration`] installs
//! an opt-in [`IntegrationProfile`] instead (extra internal steps and/or
//! explicit per-tick damping). The default profile is bit-identical to the
//! shipped scheme, and no other core, caller or `StepConfig` field changes.
//!
//! # Ordering and insertion
//!
//! [`SableWorld::snapshot`] lists bodies in spawn order (the order of the
//! `spawn`/`spawn_assembly` calls) and [`PhysicsWorld::restore`] rebuilds them
//! in that same order, so ids and insertion order survive a save/load. Id
//! lookup is always `BodyId`-ordered.

use std::collections::{BTreeMap, BTreeSet};

use cogtopia_physics_api::{
    BlockCollider, BodyDesc, BodyId, BodyKind, BodySnapshot, BodyState, CollisionGroups, ForceSink,
    MassProperties, PhysicsError, PhysicsWorld, RayFilter, RayHit, StepConfig, Subworld,
    SubworldId, WorldSnapshot,
};
use glam::{DQuat, DVec3, IVec3};
use rapier3d::pipeline::PhysicsWorld as RapierWorld;
use rapier3d::prelude::{
    ColliderBuilder, ColliderHandle, InteractionGroups, InteractionTestMode, QueryFilter,
    QueryFilterFlags, Ray, RigidBodyBuilder, RigidBodyHandle,
};

use crate::convert::{
    from_backend, from_backend_f64, pose_to_backend, rotation_from_backend, to_backend,
    to_backend_f64,
};
use crate::integration::IntegrationProfile;
use crate::mass;

/// Density used by [`SableWorld::spawn_assembly`], in kg/m³.
pub const DEFAULT_DENSITY: f64 = 1000.0;

/// Friction used by assembled bodies and terrain when none is given.
pub const DEFAULT_FRICTION: f64 = 0.6;

/// Width of a terrain batch section, in blocks.
pub const TERRAIN_SECTION: i32 = 16;

/// A filter that includes static and kinematic bodies, matching the contract's
/// documented `RayFilter` defaults.
///
/// The frozen contract derives `Default` for `RayFilter`, which makes both
/// booleans `false` even though its doc comments say "defaults to true". This
/// constant is the safe explicit value; see the workstream report.
pub const RAY_FILTER_ALL: RayFilter = RayFilter {
    exclude: None,
    include_static: true,
    include_kinematic: true,
};

/// Sentinel body id stored in terrain collider user data. Body ids never use
/// `u32::MAX`; allocation starts at 1 and refuses to hand out the sentinel.
const TERRAIN_USER_DATA: u32 = u32::MAX;

/// Colliders packed into 128 bits: low 32 bits hold the body id, the next
/// three 32-bit lanes hold the block position as raw `i32`.
fn pack_user_data(body: BodyId, block: IVec3) -> u128 {
    u128::from(body.0)
        | (u128::from(block.x as u32) << 32)
        | (u128::from(block.y as u32) << 64)
        | (u128::from(block.z as u32) << 96)
}

fn unpack_user_data(data: u128) -> (u32, IVec3) {
    let body = data as u32;
    let block = IVec3::new(
        (data >> 32) as u32 as i32,
        (data >> 64) as u32 as i32,
        (data >> 96) as u32 as i32,
    );
    (body, block)
}

/// Terrain chunk-section key, in 16-block units.
type SectionKey = (i64, i64, i64);

fn section_of(block: IVec3) -> SectionKey {
    (
        i64::from(block.x >> 4),
        i64::from(block.y >> 4),
        i64::from(block.z >> 4),
    )
}

fn section_origin(key: SectionKey) -> DVec3 {
    DVec3::new(
        key.0 as f64 * f64::from(TERRAIN_SECTION),
        key.1 as f64 * f64::from(TERRAIN_SECTION),
        key.2 as f64 * f64::from(TERRAIN_SECTION),
    )
}

/// One spawned body: its descriptor, its Rapier handle and its blocks.
#[derive(Debug, Clone)]
struct BodyRecord {
    desc: BodyDesc,
    handle: RigidBodyHandle,
    blocks: Vec<BlockCollider>,
}

/// Forces accumulated for the next fixed step.
#[derive(Debug, Clone, Default)]
struct PendingForces {
    force: DVec3,
    at_point: Vec<(DVec3, DVec3)>,
    torque: DVec3,
}

impl PendingForces {
    fn is_empty(&self) -> bool {
        self.force == DVec3::ZERO && self.at_point.is_empty() && self.torque == DVec3::ZERO
    }
}

/// A deterministic, fixed-step physics world over Rapier 0.36.
///
/// This is the Sable engine layer, not a playable mod: it has no blocks, items,
/// entities, rendering or network code. Those belong to `mods/sable`.
pub struct SableWorld {
    config: StepConfig,
    integration: IntegrationProfile,
    world: RapierWorld,
    bodies: BTreeMap<BodyId, BodyRecord>,
    order: Vec<BodyId>,
    subworlds: BTreeMap<SubworldId, Subworld>,
    forces: BTreeMap<BodyId, PendingForces>,
    terrain_sections: BTreeMap<SectionKey, RigidBodyHandle>,
    terrain_blocks: BTreeSet<(i32, i32, i32)>,
    next_id: u32,
    accumulator: f64,
    time: f64,
}

impl SableWorld {
    /// Creates an empty world with the given fixed-step configuration.
    ///
    /// The configuration is stored for [`Self::advance`]; the trait's
    /// [`PhysicsWorld::step`] overwrites it with the config it is given.
    pub fn new(config: StepConfig) -> Self {
        let mut world = RapierWorld {
            gravity: to_backend(config.gravity),
            ..RapierWorld::default()
        };
        world.integration_parameters.dt = to_backend_f64(config.dt);
        Self {
            config,
            integration: IntegrationProfile::default(),
            world,
            bodies: BTreeMap::new(),
            order: Vec::new(),
            subworlds: BTreeMap::new(),
            forces: BTreeMap::new(),
            terrain_sections: BTreeMap::new(),
            terrain_blocks: BTreeSet::new(),
            next_id: 1,
            accumulator: 0.0,
            time: 0.0,
        }
    }

    /// Returns this world with an opt-in [`IntegrationProfile`] installed.
    ///
    /// [`Self::new`] always starts on [`IntegrationProfile::default`], which is
    /// the shipped behaviour bit for bit. This builder is the only way to leave
    /// it, and it is intended for parity replays:
    ///
    /// ```
    /// use cogtopia_physics_api::StepConfig;
    /// use sable_core::{IntegrationProfile, SableWorld};
    ///
    /// let world = SableWorld::new(StepConfig::default())
    ///     .with_integration(IntegrationProfile::new(4, true));
    /// assert_eq!(world.integration().substeps, 4);
    /// ```
    ///
    /// The substep count is clamped to
    /// [`MIN_SUBSTEPS`](crate::MIN_SUBSTEPS)..=[`MAX_SUBSTEPS`](crate::MAX_SUBSTEPS).
    /// Bodies that already exist are re-tuned in place: explicit damping zeroes
    /// Rapier's copy of the damping and leaves `BodyDesc` untouched, so
    /// snapshots keep the coefficients.
    pub fn with_integration(mut self, profile: IntegrationProfile) -> Self {
        self.integration = profile.clamped();
        self.sync_backend_damping();
        self
    }

    /// The integration profile this world currently runs.
    pub fn integration(&self) -> IntegrationProfile {
        self.integration
    }

    /// The currently stored step configuration.
    pub fn config(&self) -> StepConfig {
        self.config
    }

    /// Simulated time in seconds since creation, or since the last restore.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Time currently held in the fixed-step accumulator, in seconds.
    pub fn accumulator(&self) -> f64 {
        self.accumulator
    }

    // ── Sub-worlds ──────────────────────────────────────────────────────

    /// Registers a sub-world. A duplicate [`SubworldId`] is rejected.
    ///
    /// Sub-worlds are metadata: they do not create a separate Rapier scene.
    pub fn add_subworld(&mut self, subworld: Subworld) -> Result<(), PhysicsError> {
        validate_subworld(&subworld)?;
        if self.subworlds.contains_key(&subworld.id) {
            return Err(PhysicsError::Backend(format!(
                "duplicate subworld {}",
                subworld.id.0
            )));
        }
        self.subworlds.insert(subworld.id, subworld);
        Ok(())
    }

    /// Looks up a registered sub-world. Iteration order is `SubworldId` order.
    pub fn subworld(&self, id: SubworldId) -> Option<&Subworld> {
        self.subworlds.get(&id)
    }

    /// All registered sub-worlds, sorted by [`SubworldId`].
    pub fn subworlds(&self) -> Vec<Subworld> {
        self.subworlds.values().copied().collect()
    }

    /// Converts a world point to a sub-world's local frame.
    pub fn world_to_subworld(&self, id: SubworldId, world: DVec3) -> Option<DVec3> {
        self.subworlds.get(&id).map(|sub| sub.world_to_local(world))
    }

    /// Converts a sub-world local point to world space.
    pub fn subworld_to_world(&self, id: SubworldId, local: DVec3) -> Option<DVec3> {
        self.subworlds.get(&id).map(|sub| sub.local_to_world(local))
    }

    /// A body's transform expressed in its sub-world's local frame.
    ///
    /// Returns `None` when the body has no sub-world or the sub-world is not
    /// registered. Rotation is conjugated by the sub-world rotation; the
    /// translation goes through [`Subworld::world_to_local`] (so a non-unit
    /// scale divides distances).
    pub fn body_transform_in_subworld(&self, body: BodyId) -> Option<(DVec3, DQuat)> {
        let record = self.bodies.get(&body)?;
        let subworld = self.subworlds.get(&record.desc.subworld?)?;
        let (translation, rotation) = self.body_world_transform(body)?;
        Some((
            subworld.world_to_local(translation),
            subworld.rotation.conjugate() * rotation,
        ))
    }

    // ── Spawning ────────────────────────────────────────────────────────

    /// Spawns a body from a full descriptor.
    ///
    /// This is the full-control entry point: per-block density, friction,
    /// restitution, mass override, damping, gravity scale and CCD all come from
    /// `desc`. Every block becomes one cuboid collider in body-local space.
    ///
    /// Fails before touching the scene when the descriptor is invalid: a
    /// dynamic body needs a finite positive mass, colliders need positive
    /// extents, and numeric fields must be finite. A `desc.subworld` must have
    /// been registered with [`Self::add_subworld`].
    pub fn spawn_body(&mut self, desc: BodyDesc) -> Result<BodyId, PhysicsError> {
        validate_body_desc(&desc)?;
        if let Some(subworld) = desc.subworld
            && !self.subworlds.contains_key(&subworld)
        {
            return Err(PhysicsError::Backend(format!(
                "unknown subworld {}",
                subworld.0
            )));
        }
        let id = self.allocate_id()?;
        let handle = self.insert_rapier_body(id, &desc);
        self.bodies.insert(
            id,
            BodyRecord {
                blocks: desc.blocks.clone(),
                desc,
                handle,
            },
        );
        self.order.push(id);
        self.refresh_queries();
        Ok(id)
    }

    /// Spawns a dynamic assembly from full block positions.
    ///
    /// `origin` is the block the body-local frame is anchored at:
    /// `BlockCollider::cube(block, origin, 1000.0)` gives local corners. The
    /// `translation` and `rotation` are world-space (use
    /// [`Subworld::local_to_world`] to convert a sub-world pose first).
    /// Density is [`DEFAULT_DENSITY`] and friction is [`DEFAULT_FRICTION`];
    /// use [`Self::spawn_body`] for anything else.
    pub fn spawn_assembly(
        &mut self,
        subworld: Option<SubworldId>,
        origin: IVec3,
        blocks: &[IVec3],
        translation: DVec3,
        rotation: DQuat,
    ) -> Result<BodyId, PhysicsError> {
        self.spawn_assembly_with_friction(
            subworld,
            origin,
            blocks,
            translation,
            rotation,
            DEFAULT_FRICTION,
        )
    }

    /// [`Self::spawn_assembly`] with an explicit per-assembly friction.
    ///
    /// Per-block friction still requires [`Self::spawn_body`].
    pub fn spawn_assembly_with_friction(
        &mut self,
        subworld: Option<SubworldId>,
        origin: IVec3,
        blocks: &[IVec3],
        translation: DVec3,
        rotation: DQuat,
        friction: f64,
    ) -> Result<BodyId, PhysicsError> {
        if !friction.is_finite() || friction < 0.0 {
            return Err(PhysicsError::Backend(format!(
                "invalid assembly friction {friction}"
            )));
        }
        let mut desc = BodyDesc::from_blocks(
            subworld,
            translation,
            rotation,
            origin,
            blocks.iter().copied(),
        );
        for block in &mut desc.blocks {
            block.friction = friction;
        }
        self.spawn_body(desc)
    }

    // ── Static terrain ──────────────────────────────────────────────────

    /// Adds static terrain blocks, batched one fixed body per 16×16×16 chunk
    /// section, with [`DEFAULT_FRICTION`].
    ///
    /// Returns the number of blocks that were actually new. Duplicate positions
    /// are ignored, so calling this twice with the same input adds nothing.
    /// Each block is an exact 1 m cuboid; no mesh merging is performed.
    pub fn add_static_blocks(&mut self, blocks: impl IntoIterator<Item = IVec3>) -> usize {
        self.add_static_blocks_with_friction(blocks, DEFAULT_FRICTION)
    }

    /// [`Self::add_static_blocks`] with an explicit per-block friction.
    ///
    /// A non-finite or negative friction falls back to [`DEFAULT_FRICTION`].
    pub fn add_static_blocks_with_friction(
        &mut self,
        blocks: impl IntoIterator<Item = IVec3>,
        friction: f64,
    ) -> usize {
        let friction = if friction.is_finite() && friction >= 0.0 {
            friction
        } else {
            DEFAULT_FRICTION
        };

        let mut by_section: BTreeMap<SectionKey, Vec<IVec3>> = BTreeMap::new();
        let mut added = 0usize;
        for block in blocks {
            if self.terrain_blocks.insert((block.x, block.y, block.z)) {
                by_section.entry(section_of(block)).or_default().push(block);
                added += 1;
            }
        }
        if added == 0 {
            return 0;
        }

        for (key, section_blocks) in by_section {
            let handle = match self.terrain_sections.get(&key) {
                Some(handle) => *handle,
                None => {
                    let origin = section_origin(key);
                    let builder =
                        RigidBodyBuilder::fixed().pose(pose_to_backend(origin, DQuat::IDENTITY));
                    let handle = self.world.bodies.insert(builder);
                    self.terrain_sections.insert(key, handle);
                    handle
                }
            };
            let origin = section_origin(key);
            for block in section_blocks {
                let local_centre = block.as_dvec3() - origin + DVec3::splat(0.5);
                let collider = ColliderBuilder::cuboid(0.5, 0.5, 0.5)
                    .position(pose_to_backend(local_centre, DQuat::IDENTITY))
                    .friction(to_backend_f64(friction))
                    .restitution(0.0)
                    .density(0.0)
                    .user_data(pack_user_data(BodyId(TERRAIN_USER_DATA), block));
                self.world
                    .colliders
                    .insert_with_parent(collider, handle, &mut self.world.bodies);
            }
        }

        self.refresh_queries();
        added
    }

    /// Adds one static terrain block. Returns 1 when it was new, 0 when the
    /// position was already present.
    pub fn add_static_block(&mut self, block: IVec3) -> usize {
        self.add_static_blocks([block])
    }

    /// All terrain block positions, sorted by `(x, y, z)`.
    ///
    /// `WorldSnapshot` has no terrain field in the frozen contract, so this is
    /// the persistence escape hatch: save it next to a snapshot and replay it
    /// after [`PhysicsWorld::restore`].
    pub fn terrain_blocks(&self) -> Vec<IVec3> {
        self.terrain_blocks
            .iter()
            .map(|(x, y, z)| IVec3::new(*x, *y, *z))
            .collect()
    }

    /// Number of distinct terrain blocks.
    pub fn terrain_block_count(&self) -> usize {
        self.terrain_blocks.len()
    }

    /// Removes every terrain body and block added by `add_static_*`.
    ///
    /// Spawned bodies are untouched.
    pub fn clear_terrain(&mut self) {
        let sections = std::mem::take(&mut self.terrain_sections);
        for (_, handle) in sections {
            self.world.remove_body(handle);
        }
        self.terrain_blocks.clear();
        self.refresh_queries();
    }

    // ── Stepping ────────────────────────────────────────────────────────

    /// Advances the world by `dt` seconds of fixed steps.
    ///
    /// Accumulates `dt`, runs `floor(accumulator / config.dt)` fixed steps and
    /// returns how many ran. At most `config.max_substeps` steps run in one
    /// call; when the cap is hit, the remaining accumulated time is dropped, as
    /// [`StepConfig::max_substeps`] specifies. A non-positive or non-finite
    /// `dt` is ignored and returns 0.
    ///
    /// The fixed step is Rapier's symplectic Euler: velocity is integrated
    /// first, then position with the new velocity. Free fall therefore lands at
    /// `½ g t (t + dt)` rather than exactly `½ g t²`; the offset shrinks with
    /// `dt` and is documented in the tests. An [`IntegrationProfile`] can split
    /// the same tick into smaller internal steps and/or damp explicitly; see
    /// [`Self::with_integration`].
    pub fn advance(&mut self, dt: f64) -> u32 {
        if !dt.is_finite() || dt <= 0.0 {
            return 0;
        }
        let config = self.config;
        if !config.dt.is_finite() || config.dt <= 0.0 || config.max_substeps == 0 {
            return 0;
        }

        self.accumulator += dt;
        // The epsilon absorbs the representation error of repeated additions
        // such as 3 × (1/60) being one ULP below 3 × dt.
        let wanted = (self.accumulator / config.dt + 1e-9).floor();
        let capped = wanted > f64::from(config.max_substeps);
        let steps = wanted.min(f64::from(config.max_substeps)) as u32;

        for _ in 0..steps {
            self.step_once(config.dt, config.gravity);
        }

        if capped {
            self.accumulator = 0.0;
        } else {
            self.accumulator = (self.accumulator - f64::from(steps) * config.dt).max(0.0);
        }
        steps
    }

    /// Runs exactly one fixed step with `dt` and `gravity`.
    ///
    /// Pending forces from [`ForceSink`] are applied to this step only, then
    /// cleared. Rapier's user forces persist across steps, so every dynamic
    /// body is reset first; this is what makes forces one-shot and additive.
    ///
    /// Under [`IntegrationProfile::default`] this is one Rapier step, exactly
    /// as before. With a profile installed the tick is:
    ///
    /// 1. one explicit damping pass over every awake dynamic body,
    ///    `v ← v·(1 − d·dt_tick)`, using the body's `BodyDesc` coefficients;
    /// 2. `substeps` Rapier steps of `dt_tick / substeps` seconds.
    ///
    /// The pending forces are added once, before the first internal step, so
    /// Rapier integrates `F·dt_tick` across the tick and the impulse measured in
    /// one `advance` call is unchanged by the profile.
    fn step_once(&mut self, dt: f64, gravity: DVec3) {
        if !dt.is_finite() || dt <= 0.0 || !gravity.is_finite() {
            return;
        }
        let profile = self.integration;
        let substeps = profile.substeps.max(1);
        // `dt / 1.0` is bit-identical to `dt`, so the default profile keeps the
        // exact f32 `dt` it has always used.
        let internal_dt = dt / f64::from(substeps);
        let dt_f32 = to_backend_f64(internal_dt);
        self.world.gravity = to_backend(gravity);
        self.world.integration_parameters.dt = dt_f32;
        self.world.integration_parameters.min_ccd_dt = dt_f32 / 100.0;

        if profile.explicit_damping {
            self.apply_explicit_damping(dt);
        }

        for record in self.bodies.values() {
            if let Some(body) = self.world.bodies.get_mut(record.handle)
                && body.is_dynamic()
            {
                body.reset_forces(false);
                body.reset_torques(false);
            }
        }

        let pending = std::mem::take(&mut self.forces);
        for (id, forces) in pending {
            let Some(record) = self.bodies.get(&id) else {
                continue;
            };
            let Some(body) = self.world.bodies.get_mut(record.handle) else {
                continue;
            };
            if !body.is_dynamic() || forces.is_empty() {
                continue;
            }
            if forces.force != DVec3::ZERO {
                body.add_force(to_backend(forces.force), true);
            }
            for (force, point) in &forces.at_point {
                body.add_force_at_point(to_backend(*force), to_backend(*point), true);
            }
            if forces.torque != DVec3::ZERO {
                body.add_torque(to_backend(forces.torque), true);
            }
        }

        for _ in 0..substeps {
            self.world.step_with_events(&(), &());
        }
        self.time += dt;
    }

    /// Applies the explicit damping recurrence to every awake dynamic body.
    ///
    /// Bodies are walked in [`BodyId`] order (the `BTreeMap`), so the pass is
    /// deterministic. Sleeping bodies are skipped: their velocity is zero and
    /// the profile must not wake them. Rapier's own damping is zero while this
    /// is active, so this is the only damping the body sees in a tick.
    fn apply_explicit_damping(&mut self, dt: f64) {
        let profile = self.integration;
        for record in self.bodies.values() {
            let linear = to_backend_f64(profile.damping_factor(record.desc.linear_damping, dt));
            let angular = to_backend_f64(profile.damping_factor(record.desc.angular_damping, dt));
            let Some(body) = self.world.bodies.get_mut(record.handle) else {
                continue;
            };
            if !body.is_dynamic() || body.is_sleeping() {
                continue;
            }
            let linvel = body.linvel() * linear;
            let angvel = body.angvel() * angular;
            body.set_linvel(linvel, false);
            body.set_angvel(angvel, false);
        }
    }

    /// Copies the documented damping decision onto the Rapier bodies.
    ///
    /// Under explicit damping Rapier must not damp at all; otherwise it must
    /// carry the `BodyDesc` coefficients. `BodyDesc` itself is never mutated.
    fn sync_backend_damping(&mut self) {
        let explicit = self.integration.explicit_damping;
        for record in self.bodies.values() {
            let (linear, angular) = if explicit {
                (0.0, 0.0)
            } else {
                (record.desc.linear_damping, record.desc.angular_damping)
            };
            if let Some(body) = self.world.bodies.get_mut(record.handle) {
                body.set_linear_damping(to_backend_f64(linear));
                body.set_angular_damping(to_backend_f64(angular));
            }
        }
    }

    // ── Queries ─────────────────────────────────────────────────────────

    /// Casts a ray through the world and returns the closest hit.
    ///
    /// `direction` need not be normalised; `max_distance` is in metres and the
    /// returned `point` is `origin + direction.normalize() * distance`.
    /// `RayHit::body` is `None` for terrain (terrain has no [`BodyId`]), while
    /// `RayHit::block` is the source block for both terrain and assemblies.
    ///
    /// The query acceleration structure is refreshed after every spawn,
    /// despawn, terrain edit and fixed step, so a raycast is valid immediately
    /// after any of those calls.
    ///
    /// A ray that starts inside a solid shape follows Rapier's "solid" ray
    /// semantics: `distance` is 0 and `normal` may be zero.
    pub fn raycast_world(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
        filter: RayFilter,
    ) -> Option<RayHit> {
        if !origin.is_finite() || !direction.is_finite() {
            return None;
        }
        if !max_distance.is_finite() || max_distance <= 0.0 {
            return None;
        }
        let length = direction.length();
        if !length.is_finite() || length <= 0.0 {
            return None;
        }
        let direction = direction / length;
        let backend_direction = to_backend(direction);
        if backend_direction.length_squared() == 0.0 {
            return None;
        }
        let backend_direction = backend_direction.normalize();
        let hit_direction = from_backend(backend_direction);

        let mut query_filter = QueryFilter::default();
        if !filter.include_static {
            query_filter.flags |= QueryFilterFlags::EXCLUDE_FIXED;
        }
        if !filter.include_kinematic {
            query_filter.flags |= QueryFilterFlags::EXCLUDE_KINEMATIC;
        }
        if let Some(body) = filter.exclude
            && let Some(record) = self.bodies.get(&body)
        {
            query_filter.exclude_rigid_body = Some(record.handle);
        }

        let ray = Ray::new(to_backend(origin), backend_direction);
        let pipeline = self.world.query_pipeline_with_filter(query_filter);
        let (handle, intersection) =
            pipeline.cast_ray_and_get_normal(&ray, to_backend_f64(max_distance), true)?;

        let (body_tag, block) = unpack_user_data(self.world.colliders[handle].user_data);
        let body = if body_tag == TERRAIN_USER_DATA {
            None
        } else {
            Some(BodyId(body_tag))
        };
        let distance = from_backend_f64(intersection.time_of_impact);
        Some(RayHit {
            body,
            block: Some(block),
            distance,
            point: origin + hit_direction * distance,
            normal: from_backend(intersection.normal),
        })
    }

    /// Casts a ray expressed in a sub-world's local frame.
    ///
    /// The origin and direction are converted with the sub-world's rotation and
    /// origin; `max_distance` stays in world metres. The returned hit is in
    /// world space.
    pub fn raycast_from_subworld(
        &self,
        subworld: SubworldId,
        local_origin: DVec3,
        local_direction: DVec3,
        max_distance: f64,
        filter: RayFilter,
    ) -> Option<RayHit> {
        let sub = self.subworlds.get(&subworld)?;
        self.raycast_world(
            sub.local_to_world(local_origin),
            sub.rotation * local_direction,
            max_distance,
            filter,
        )
    }

    // ── Body accessors ──────────────────────────────────────────────────

    /// A body's current world transform, or `None` when the id is unknown.
    pub fn body_world_transform(&self, body: BodyId) -> Option<(DVec3, DQuat)> {
        let record = self.bodies.get(&body)?;
        let rigid_body = self.world.bodies.get(record.handle)?;
        Some((
            from_backend(rigid_body.translation()),
            rotation_from_backend(*rigid_body.rotation()),
        ))
    }

    /// The block colliders that make up a body, in spawn order.
    pub fn body_blocks(&self, body: BodyId) -> Option<&[BlockCollider]> {
        self.bodies
            .get(&body)
            .map(|record| record.blocks.as_slice())
    }

    /// The descriptor a body was spawned with.
    pub fn body_desc(&self, body: BodyId) -> Option<&BodyDesc> {
        self.bodies.get(&body).map(|record| &record.desc)
    }

    /// The mass properties Rapier computed from the body's collider densities.
    ///
    /// `None` for fixed/kinematic bodies (infinite mass) and unknown ids. For a
    /// dynamic body this is the ground truth used by the simulation; it should
    /// match [`BodyDesc::mass_properties`] within `f32` tolerance.
    pub fn body_mass_properties(&self, body: BodyId) -> Option<MassProperties> {
        let record = self.bodies.get(&body)?;
        let rigid_body = self.world.bodies.get(record.handle)?;
        if !rigid_body.is_dynamic() {
            return None;
        }
        mass::from_body(rigid_body)
    }

    /// Wakes a sleeping body so it is simulated on the next step.
    ///
    /// No-op for unknown ids and fixed bodies. `strong` keeps it awake for
    /// several steps instead of allowing an immediate sleep check.
    pub fn wake_body(&mut self, body: BodyId, strong: bool) {
        if let Some(record) = self.bodies.get(&body)
            && let Some(rigid_body) = self.world.bodies.get_mut(record.handle)
        {
            rigid_body.wake_up(strong);
        }
    }

    /// Whether a body is currently asleep. `None` for an unknown id.
    pub fn is_sleeping(&self, body: BodyId) -> Option<bool> {
        self.bodies
            .get(&body)
            .and_then(|record| self.world.bodies.get(record.handle))
            .map(rapier3d::prelude::RigidBody::is_sleeping)
    }

    // ── Internals ───────────────────────────────────────────────────────

    /// Updates both broad and narrow phases without advancing time, so that
    /// scene queries immediately see insertions/removals.
    fn refresh_queries(&mut self) {
        self.world.detect_collisions(&(), &());
    }

    fn allocate_id(&mut self) -> Result<BodyId, PhysicsError> {
        let start = self.next_id;
        let mut candidate = start;
        for _ in 0..=u64::from(u32::MAX) {
            let id = BodyId(candidate);
            candidate = candidate.wrapping_add(1);
            if id.0 != TERRAIN_USER_DATA && !self.bodies.contains_key(&id) {
                self.next_id = candidate;
                return Ok(id);
            }
        }
        Err(PhysicsError::Backend("body id space exhausted".into()))
    }

    /// Inserts the Rapier body and one collider per block. The descriptor must
    /// have been validated and the id must be unused; this cannot fail.
    fn insert_rapier_body(&mut self, id: BodyId, desc: &BodyDesc) -> RigidBodyHandle {
        // Under explicit damping Rapier must not damp: the world applies the
        // Java recurrence once per tick. `desc` keeps the coefficients so
        // snapshots and restore stay faithful.
        let (linear_damping, angular_damping) = if self.integration.explicit_damping {
            (0.0, 0.0)
        } else {
            (desc.linear_damping, desc.angular_damping)
        };
        let mut builder = match desc.kind {
            BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
            BodyKind::Static => RigidBodyBuilder::fixed(),
            BodyKind::Kinematic => RigidBodyBuilder::kinematic_velocity_based(),
        }
        .pose(pose_to_backend(desc.translation, desc.rotation))
        .linvel(to_backend(desc.linear_velocity))
        .angvel(to_backend(desc.angular_velocity))
        .linear_damping(to_backend_f64(linear_damping))
        .angular_damping(to_backend_f64(angular_damping))
        .gravity_scale(to_backend_f64(desc.gravity_scale))
        .can_sleep(true)
        .ccd_enabled(desc.ccd && desc.kind == BodyKind::Dynamic);

        if let Some(override_props) = &desc.mass_override {
            builder = builder.additional_mass_properties(mass::to_rapier(override_props));
        }

        let handle = self.world.bodies.insert(builder);
        let bodies = &mut self.world.bodies;
        let colliders = &mut self.world.colliders;
        for block in &desc.blocks {
            let extents = block.max - block.min;
            let density = if desc.mass_override.is_some() {
                0.0
            } else {
                block.density
            };
            let collider = ColliderBuilder::cuboid(
                to_backend_f64(extents.x * 0.5),
                to_backend_f64(extents.y * 0.5),
                to_backend_f64(extents.z * 0.5),
            )
            .position(pose_to_backend(block.centre(), DQuat::IDENTITY))
            .friction(to_backend_f64(block.friction))
            .restitution(to_backend_f64(block.restitution.clamp(0.0, 1.0)))
            .density(to_backend_f64(density))
            .user_data(pack_user_data(id, block.block));
            colliders.insert_with_parent(collider, handle, bodies);
        }
        bodies[handle].recompute_mass_properties_from_colliders(colliders);
        handle
    }

    fn state_of(&self, body: BodyId) -> Option<BodyState> {
        let record = self.bodies.get(&body)?;
        let rigid_body = self.world.bodies.get(record.handle)?;
        let mass = if rigid_body.is_dynamic() {
            f64::from(rigid_body.mass())
        } else {
            // The descriptor's inertial mass, not zero: `body_kind` is the
            // immovability signal for a static/kinematic body with geometry.
            record
                .desc
                .mass_properties()
                .map(|props| props.mass)
                .unwrap_or(0.0)
        };
        Some(BodyState {
            translation: from_backend(rigid_body.translation()),
            rotation: rotation_from_backend(*rigid_body.rotation()),
            linear_velocity: from_backend(rigid_body.linvel()),
            angular_velocity: from_backend(rigid_body.angvel()),
            mass,
            asleep: rigid_body.is_sleeping(),
        })
    }

    fn apply_state(&mut self, handle: RigidBodyHandle, state: &BodyState) {
        let Some(rigid_body) = self.world.bodies.get_mut(handle) else {
            return;
        };
        rigid_body.set_position(pose_to_backend(state.translation, state.rotation), false);
        rigid_body.set_linvel(to_backend(state.linear_velocity), false);
        rigid_body.set_angvel(to_backend(state.angular_velocity), false);
        if state.asleep {
            rigid_body.sleep();
        }
    }
}

impl ForceSink for SableWorld {
    fn state(&self, body: BodyId) -> Option<BodyState> {
        self.state_of(body)
    }

    /// The kind the body was spawned with, read from its [`BodyDesc`].
    ///
    /// This is the authoritative immovability signal: [`BodyState::mass`] for a
    /// non-dynamic body is the descriptor's inertial mass, not zero, because a
    /// fixed 3 × 1 × 3 stone base really is 18 000 kg. Solvers must consult
    /// this method rather than infer "static" from the state mass.
    fn body_kind(&self, body: BodyId) -> Option<BodyKind> {
        self.bodies.get(&body).map(|record| record.desc.kind)
    }

    /// World-space centre of mass, read from Rapier's rigid body.
    ///
    /// This differs from [`ForceSink::state`]'s `translation`, which is the body
    /// frame origin. A Sable assembly anchored on its first block has a 0.5 m
    /// offset on every axis, so callers that need the balance point (flight
    /// surfaces, wheel mounts, torque maths) must use this method.
    fn centre_of_mass(&self, body: BodyId) -> Option<DVec3> {
        let record = self.bodies.get(&body)?;
        let rigid_body = self.world.bodies.get(record.handle)?;
        Some(from_backend(rigid_body.center_of_mass()))
    }

    /// Accumulates a force through the centre of mass for the next fixed step.
    ///
    /// Forces target dynamic bodies only; applying to a static or kinematic
    /// body is recorded but ignored at step time. Forces do not persist across
    /// steps: callers re-apply them every step, as the contract's
    /// "accumulated for the next fixed step" wording requires.
    fn apply_force(&mut self, body: BodyId, force: DVec3) {
        if !self.bodies.contains_key(&body) || !force.is_finite() {
            return;
        }
        self.forces.entry(body).or_default().force += force;
    }

    /// Accumulates a force at a world-space point.
    ///
    /// At step time this calls Rapier's `add_force_at_point`, which computes the
    /// torque with lever arm `point - centre_of_mass`, not `point - translation`.
    /// Rapier's own documentation and implementation use the world centre of
    /// mass; `sable-core` does not reimplement that math.
    fn apply_force_at(&mut self, body: BodyId, force: DVec3, point: DVec3) {
        if !self.bodies.contains_key(&body) || !force.is_finite() || !point.is_finite() {
            return;
        }
        self.forces
            .entry(body)
            .or_default()
            .at_point
            .push((force, point));
    }

    /// Accumulates a pure torque for the next fixed step, in N·m.
    fn apply_torque(&mut self, body: BodyId, torque: DVec3) {
        if !self.bodies.contains_key(&body) || !torque.is_finite() {
            return;
        }
        self.forces.entry(body).or_default().torque += torque;
    }
}

impl PhysicsWorld for SableWorld {
    /// Runs **exactly one** fixed step using `config.dt` and `config.gravity`.
    ///
    /// This is the documented choice for the trait method: it never consumes or
    /// advances the accumulator (that is [`SableWorld::advance`]'s job). The
    /// config is stored, so a later `advance` uses the same dt and gravity.
    /// An invalid `dt` or gravity leaves the world untouched.
    fn step(&mut self, config: &StepConfig) {
        self.config = *config;
        self.step_once(config.dt, config.gravity);
    }

    fn spawn(&mut self, desc: BodyDesc) -> Result<BodyId, PhysicsError> {
        self.spawn_body(desc)
    }

    fn despawn(&mut self, body: BodyId) -> Option<BodySnapshot> {
        let record = self.bodies.get(&body)?;
        let state = self.state_of(body)?;
        let desc = record.desc.clone();
        let handle = record.handle;

        self.bodies.remove(&body);
        self.order.retain(|existing| *existing != body);
        self.forces.remove(&body);
        self.world.remove_body(handle);
        self.refresh_queries();
        Some(BodySnapshot {
            id: body,
            desc,
            state,
        })
    }

    fn raycast(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
        filter: RayFilter,
    ) -> Option<RayHit> {
        self.raycast_world(origin, direction, max_distance, filter)
    }

    fn body_ids(&self) -> Vec<BodyId> {
        self.bodies.keys().copied().collect()
    }

    /// Applies `groups` to every collider the body currently owns.
    ///
    /// Rapier's [`InteractionGroups`] stores exactly the contract's predicate:
    /// two colliders interact when each membership mask meets the other filter
    /// mask. The call is idempotent and never touches the body id, pose,
    /// velocity or sleep state.
    ///
    /// Returns `true` when the body exists and at least one collider was
    /// updated. An unknown id and a body without colliders (a mass-only body)
    /// both return `false`. Colliders spawned later keep `InteractionGroups`'
    /// default of "member of all layers, collides with all layers", so the
    /// filter is a property of the current collider set, not of the body.
    ///
    /// Groups are runtime state and are not part of `BodyDesc` or
    /// `WorldSnapshot`; after [`PhysicsWorld::restore`] every body is back to
    /// the default. A sleeping body is not woken: call [`SableWorld::wake_body`]
    /// if the new pair must be evaluated before the island would wake by
    /// itself.
    fn set_collision_groups(&mut self, body: BodyId, groups: CollisionGroups) -> bool {
        let handles: Vec<ColliderHandle> = {
            let Some(record) = self.bodies.get(&body) else {
                return false;
            };
            let Some(rigid_body) = self.world.bodies.get(record.handle) else {
                return false;
            };
            rigid_body.colliders().to_vec()
        };
        if handles.is_empty() {
            return false;
        }
        let interaction = InteractionGroups::new(
            groups.memberships.into(),
            groups.filter.into(),
            InteractionTestMode::And,
        );
        let mut updated = 0;
        for handle in handles {
            if let Some(collider) = self.world.colliders.get_mut(handle) {
                collider.set_collision_groups(interaction);
                updated += 1;
            }
        }
        updated > 0
    }

    fn snapshot(&self) -> WorldSnapshot {
        let bodies = self
            .order
            .iter()
            .filter_map(|id| {
                let record = self.bodies.get(id)?;
                let state = self.state_of(*id)?;
                Some(BodySnapshot {
                    id: *id,
                    desc: record.desc.clone(),
                    state,
                })
            })
            .collect();
        WorldSnapshot {
            subworlds: self.subworlds.values().copied().collect(),
            bodies,
            time: self.time,
        }
    }

    /// Rebuilds the whole body scene from `snapshot`.
    ///
    /// The snapshot is validated before anything is mutated, so an invalid
    /// snapshot leaves the current world intact. On success:
    ///
    /// * bodies are replaced (static terrain is **kept**, because the frozen
    ///   `WorldSnapshot` has no terrain field);
    /// * ids and spawn order come from the snapshot;
    /// * velocities, sleep state, sub-world registry and `time` are restored;
    /// * the accumulator is reset to zero;
    /// * the world's [`IntegrationProfile`] is kept (it is configuration, not
    ///   snapshot state) and re-applied to the rebuilt bodies, whose `BodyDesc`
    ///   damping coefficients come back unchanged.
    ///
    /// Duplicate ids are rejected with [`PhysicsError::DuplicateBody`].
    /// Rapier's internal contact/warm-start cache is not part of the contract,
    /// so a restored world is deterministic from its restored state but is not
    /// bit-identical to an uninterrupted run.
    fn restore(&mut self, snapshot: &WorldSnapshot) -> Result<(), PhysicsError> {
        validate_snapshot(snapshot)?;

        let handles: Vec<RigidBodyHandle> =
            self.bodies.values().map(|record| record.handle).collect();
        for handle in handles {
            self.world.remove_body(handle);
        }
        self.bodies.clear();
        self.order.clear();
        self.forces.clear();

        self.subworlds = snapshot
            .subworlds
            .iter()
            .map(|subworld| (subworld.id, *subworld))
            .collect();

        for body in &snapshot.bodies {
            let handle = self.insert_rapier_body(body.id, &body.desc);
            self.apply_state(handle, &body.state);
            self.bodies.insert(
                body.id,
                BodyRecord {
                    blocks: body.desc.blocks.clone(),
                    desc: body.desc.clone(),
                    handle,
                },
            );
            self.order.push(body.id);
        }

        self.time = snapshot.time;
        self.accumulator = 0.0;
        self.next_id = snapshot
            .bodies
            .iter()
            .map(|body| body.id.0)
            .max()
            .map_or(1, |max| max.saturating_add(1));

        self.refresh_queries();

        // Collision detection can wake freshly inserted bodies when it discovers
        // their contacts, so restore the requested sleep state last: the snapshot
        // must be reproducible immediately after `restore`, before another step.
        for body in &snapshot.bodies {
            if body.state.asleep
                && let Some(record) = self.bodies.get(&body.id)
                && let Some(rigid_body) = self.world.bodies.get_mut(record.handle)
            {
                rigid_body.sleep();
            }
        }
        Ok(())
    }
}

fn validate_subworld(subworld: &Subworld) -> Result<(), PhysicsError> {
    if !subworld.rotation.is_finite() || subworld.rotation.length_squared() <= 0.0 {
        return Err(PhysicsError::Backend("invalid subworld rotation".into()));
    }
    if !subworld.scale.is_finite() || subworld.scale <= 0.0 {
        return Err(PhysicsError::Backend("invalid subworld scale".into()));
    }
    Ok(())
}

fn validate_block(block: &BlockCollider) -> Result<(), PhysicsError> {
    let extents = block.max - block.min;
    if !extents.is_finite() || extents.min_element() <= 0.0 {
        return Err(PhysicsError::EmptyCollider { block: block.block });
    }
    if !block.density.is_finite() || block.density < 0.0 {
        return Err(PhysicsError::Backend(format!(
            "invalid density {} for block {:?}",
            block.density, block.block
        )));
    }
    if !block.friction.is_finite() || block.friction < 0.0 {
        return Err(PhysicsError::Backend(format!(
            "invalid friction {} for block {:?}",
            block.friction, block.block
        )));
    }
    if !block.restitution.is_finite() {
        return Err(PhysicsError::Backend(format!(
            "invalid restitution {} for block {:?}",
            block.restitution, block.block
        )));
    }
    Ok(())
}

fn validate_body_desc(desc: &BodyDesc) -> Result<(), PhysicsError> {
    if !desc.translation.is_finite()
        || !desc.linear_velocity.is_finite()
        || !desc.angular_velocity.is_finite()
    {
        return Err(PhysicsError::Backend(
            "non-finite body pose or velocity".into(),
        ));
    }
    if !desc.rotation.is_finite() || desc.rotation.length_squared() <= 0.0 {
        return Err(PhysicsError::Backend("invalid body rotation".into()));
    }
    if !desc.linear_damping.is_finite() || desc.linear_damping < 0.0 {
        return Err(PhysicsError::Backend("invalid linear damping".into()));
    }
    if !desc.angular_damping.is_finite() || desc.angular_damping < 0.0 {
        return Err(PhysicsError::Backend("invalid angular damping".into()));
    }
    if !desc.gravity_scale.is_finite() {
        return Err(PhysicsError::Backend("invalid gravity scale".into()));
    }
    for block in &desc.blocks {
        validate_block(block)?;
    }
    if let Some(props) = &desc.mass_override {
        if !props.mass.is_finite() || props.mass <= 0.0 {
            return Err(PhysicsError::MassRequired);
        }
        if !props.centre_of_mass.is_finite() || !props.inertia.is_finite() {
            return Err(PhysicsError::Backend(
                "non-finite mass override properties".into(),
            ));
        }
    }
    if desc.kind == BodyKind::Dynamic {
        let props = desc.mass_properties().ok_or(PhysicsError::MassRequired)?;
        if !props.mass.is_finite() || props.mass <= 0.0 {
            return Err(PhysicsError::MassRequired);
        }
    }
    Ok(())
}

fn validate_snapshot(snapshot: &WorldSnapshot) -> Result<(), PhysicsError> {
    if !snapshot.time.is_finite() || snapshot.time < 0.0 {
        return Err(PhysicsError::InvalidSnapshot(
            "time must be finite and non-negative".into(),
        ));
    }

    let mut subworld_ids = BTreeSet::new();
    for subworld in &snapshot.subworlds {
        validate_subworld(subworld)
            .map_err(|error| PhysicsError::InvalidSnapshot(error.to_string()))?;
        if !subworld_ids.insert(subworld.id) {
            return Err(PhysicsError::InvalidSnapshot(format!(
                "duplicate subworld {}",
                subworld.id.0
            )));
        }
    }

    let mut body_ids = BTreeSet::new();
    for body in &snapshot.bodies {
        if body.id.0 == TERRAIN_USER_DATA {
            return Err(PhysicsError::InvalidSnapshot(
                "body id collides with the terrain sentinel".into(),
            ));
        }
        if !body_ids.insert(body.id) {
            return Err(PhysicsError::DuplicateBody(body.id));
        }
        validate_body_desc(&body.desc)
            .map_err(|error| PhysicsError::InvalidSnapshot(error.to_string()))?;
        if let Some(subworld) = body.desc.subworld
            && !subworld_ids.contains(&subworld)
        {
            return Err(PhysicsError::InvalidSnapshot(format!(
                "body {} references unknown subworld {}",
                body.id.0, subworld.0
            )));
        }
        let state = &body.state;
        if !state.translation.is_finite()
            || !state.rotation.is_finite()
            || state.rotation.length_squared() <= 0.0
            || !state.linear_velocity.is_finite()
            || !state.angular_velocity.is_finite()
            || !state.mass.is_finite()
            || state.mass < 0.0
        {
            return Err(PhysicsError::InvalidSnapshot(format!(
                "non-finite state for body {}",
                body.id.0
            )));
        }
        if body.desc.kind == BodyKind::Dynamic && state.mass <= 0.0 {
            return Err(PhysicsError::InvalidSnapshot(format!(
                "dynamic body {} has no mass",
                body.id.0
            )));
        }
    }
    Ok(())
}
