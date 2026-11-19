//! Shared contract between the four vehicle systems of the Cogtopia Horizon port.
//!
//! The Java pack chains **Sable** (sub-worlds and rigid bodies), **Simulated**
//! (assemblies and constraints), **Aeronautics** (flight) and **Offroad**
//! (wheels). Each Horizon module owns one layer, but they must agree on units,
//! identifiers and the force interface. This crate is that agreement.
//!
//! # Scope
//!
//! This is an engine contract, not a playable mod. It carries no block, item,
//! entity or network registration. A module that only depends on this crate
//! cannot be announced as ported: see `docs/PORTING_PLAN.md` §2.
//!
//! # Units and frames
//!
//! * One Minecraft block is one metre.
//! * Every body-local position uses the canonical frame **+X forward, +Y up,
//!   +Z starboard** ([`BODY_FORWARD`], [`BODY_UP`], [`BODY_RIGHT`]). Modules
//!   must not re-map axes silently when they exchange local positions.
//! * World positions are `f64` and unbounded (Earth coordinates are large).
//! * Body-local positions are `f64` in the sub-world frame. Sable converts to
//!   the physics backend's precision at the boundary, never the other way
//!   around.
//! * Gravity is a vector, defaulting to [`MC_GRAVITY`] downward. Minecraft's
//!   player gravity is about 32 m/s², not 9.81.
//! * Time is seconds. A physics step is fixed; callers accumulate.
//!
//! # Determinism
//!
//! Every type here is plain data with deterministic ordering. Iteration over
//! bodies must be sorted by [`BodyId`]. The Sable backend enables Rapier's
//! `enhanced-determinism` feature and runs a fixed step; tests replay the same
//! input trace in two worlds and compare snapshots exactly.

use glam::{DMat3, DQuat, DVec3, IVec3};
use serde::{Deserialize, Serialize};

/// One Minecraft block, in metres.
pub const BLOCK_SIZE: f64 = 1.0;

/// Canonical body-local forward axis for every vehicle module.
///
/// Sable, Simulated, Aeronautics and Offroad must all use the same frame:
/// **+X forward, +Y up, +Z starboard**, right-handed. A module that consumes
/// another's local positions must not re-map axes silently.
pub const BODY_FORWARD: DVec3 = DVec3::X;

/// Canonical body-local up axis.
pub const BODY_UP: DVec3 = DVec3::Y;

/// Canonical body-local starboard (right) axis.
pub const BODY_RIGHT: DVec3 = DVec3::Z;

/// Minecraft-like gravity magnitude, in m/s².
pub const MC_GRAVITY: f64 = 32.0;

/// Default fixed physics step (60 Hz).
pub const DEFAULT_DT: f64 = 1.0 / 60.0;

/// Identifier of a rigid body, stable for the lifetime of a world snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BodyId(pub u32);

/// Identifier of a Sable sub-world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SubworldId(pub u64);

/// How a body participates in the simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyKind {
    /// Moved by forces and collisions.
    Dynamic,
    /// Never moves; used for terrain, anchors and world blocks.
    Static,
    /// Moved by code, pushes dynamics, ignores forces.
    Kinematic,
}

/// One block-shaped collider, in body-local space.
///
/// `min` and `max` are the block's corners after the assembly transform, not
/// the block's integer position. Sable builds these from the assembled block
/// list; Simulated only counts them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockCollider {
    /// World block this collider came from. Kept for drops, damage and debug.
    pub block: IVec3,
    /// Local minimum corner.
    pub min: DVec3,
    /// Local maximum corner.
    pub max: DVec3,
    /// Coulomb friction coefficient.
    pub friction: f64,
    /// Bounciness, 0..=1.
    pub restitution: f64,
    /// Density in kg/m³ used when `BodyDesc::mass_override` is absent.
    pub density: f64,
}

impl BlockCollider {
    /// A full block at `block`, with the body origin at the assembly centre.
    pub fn cube(block: IVec3, origin: IVec3, density: f64) -> Self {
        let min = (block - origin).as_dvec3();
        Self {
            block,
            min,
            max: min + DVec3::splat(BLOCK_SIZE),
            friction: 0.6,
            restitution: 0.0,
            density,
        }
    }

    /// Volume in m³.
    pub fn volume(&self) -> f64 {
        let d = (self.max - self.min).max(DVec3::ZERO);
        d.x * d.y * d.z
    }

    /// Mass in kg from density.
    pub fn mass(&self) -> f64 {
        self.volume() * self.density
    }

    /// Centre of the collider in body-local space.
    pub fn centre(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }
}

/// Mass, centre of mass and inertia tensor about the body origin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MassProperties {
    /// Total mass in kg. Must be > 0 for a dynamic body.
    pub mass: f64,
    /// Centre of mass, body-local.
    pub centre_of_mass: DVec3,
    /// Inertia tensor about the body origin, body-local, kg·m².
    pub inertia: DMat3,
}

impl MassProperties {
    /// Deterministic sum of box colliders, with the parallel-axis theorem.
    ///
    /// Returns `None` when the total mass is not finite and positive. Sable
    /// treats that as a build error rather than silently making a feather.
    pub fn from_blocks(blocks: &[BlockCollider]) -> Option<Self> {
        let mut mass = 0.0;
        let mut first_moment = DVec3::ZERO;
        for block in blocks {
            let m = block.mass();
            if !m.is_finite() || m < 0.0 {
                return None;
            }
            mass += m;
            first_moment += block.centre() * m;
        }
        if !mass.is_finite() || mass <= f64::EPSILON {
            return None;
        }
        let com = first_moment / mass;
        let mut inertia = DMat3::ZERO;
        for block in blocks {
            let m = block.mass();
            if m == 0.0 {
                continue;
            }
            let extents = (block.max - block.min).max(DVec3::ZERO);
            let (w, h, d) = (extents.x, extents.y, extents.z);
            // Inertia of a solid box about its own centre.
            let local = DMat3::from_cols(
                DVec3::new(m * (h * h + d * d) / 12.0, 0.0, 0.0),
                DVec3::new(0.0, m * (w * w + d * d) / 12.0, 0.0),
                DVec3::new(0.0, 0.0, m * (w * w + h * h) / 12.0),
            );
            let r = block.centre() - com;
            // Parallel axis: I + m(|r|²E - r rᵀ), then shift to the origin.
            let shifted = local + m * (DMat3::IDENTITY * r.length_squared() - outer(r, r));
            inertia += shifted;
        }
        // `inertia` is currently about the centre of mass; move it to origin.
        let r = com;
        let origin_shift = mass * (DMat3::IDENTITY * r.length_squared() - outer(r, r));
        Some(Self {
            mass,
            centre_of_mass: com,
            inertia: inertia + origin_shift,
        })
    }

    /// Inertia about the centre of mass, used by impulse maths.
    pub fn inertia_about_com(&self) -> DMat3 {
        let r = self.centre_of_mass;
        self.inertia - self.mass * (DMat3::IDENTITY * r.length_squared() - outer(r, r))
    }
}

fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// Full state of a body after a step.
///
/// `translation` is the world position of the body frame's origin, **not** its
/// centre of mass. Use [`ForceSink::centre_of_mass`] for the latter; an
/// assembly anchored on its first block has a 0.5 m offset on each axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BodyState {
    pub translation: DVec3,
    pub rotation: DQuat,
    pub linear_velocity: DVec3,
    pub angular_velocity: DVec3,
    pub mass: f64,
    pub asleep: bool,
}

/// Which collision layers a body belongs to and which layers it collides with.
///
/// This is the contract's own representation of a collision filter: no Rapier
/// type leaks through it. Two bodies `a` and `b` interact only when both
/// directions agree:
///
/// ```text
/// (a.memberships & b.filter) != 0 && (b.memberships & a.filter) != 0
/// ```
///
/// The default for every body is [`CollisionGroups::ALL`], which collides with
/// everything, including static terrain. A body with `memberships == 0` or
/// `filter == 0` collides with nothing.
///
/// Groups are **runtime state**: a backend applies them to the body's current
/// colliders with [`PhysicsWorld::set_collision_groups`]. They are not stored
/// in [`BodyDesc`] or [`WorldSnapshot`], so a restored body is back to
/// [`CollisionGroups::ALL`] until the caller reapplies them. Colliders added
/// after the call keep the backend default as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionGroups {
    /// Layers this body is a member of, one bit per layer.
    pub memberships: u32,
    /// Layers this body will collide with, one bit per layer.
    pub filter: u32,
}

impl CollisionGroups {
    /// Member of every layer and colliding with every layer.
    pub const ALL: Self = Self {
        memberships: u32::MAX,
        filter: u32::MAX,
    };

    /// Member of layer `bit` only, colliding with every layer.
    ///
    /// Only the low five bits of `bit` are used (`bit % 32`), so the
    /// constructor is total; bits above 31 are out of range for the format.
    pub const fn layer(bit: u8) -> Self {
        Self {
            memberships: 1u32 << (bit & 31),
            filter: u32::MAX,
        }
    }

    /// No memberships and no filter: this body collides with nothing.
    pub const fn none() -> Self {
        Self {
            memberships: 0,
            filter: 0,
        }
    }

    /// Replaces the filter mask, keeping the memberships.
    pub const fn with_filter(self, filter: u32) -> Self {
        Self {
            memberships: self.memberships,
            filter,
        }
    }

    /// Removes layer `bit` from the filter mask, keeping the memberships.
    pub const fn excluding_layer(self, bit: u8) -> Self {
        Self {
            memberships: self.memberships,
            filter: self.filter & !(1u32 << (bit & 31)),
        }
    }

    /// Whether two bodies with these groups may collide.
    ///
    /// This is the exact predicate documented on the type:
    /// `(self.memberships & other.filter) != 0 && (other.memberships & self.filter) != 0`.
    pub const fn interacts_with(self, other: Self) -> bool {
        (self.memberships & other.filter) != 0 && (other.memberships & self.filter) != 0
    }
}

/// Description used to spawn a body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyDesc {
    pub kind: BodyKind,
    /// Sub-world this body belongs to, if any.
    pub subworld: Option<SubworldId>,
    pub translation: DVec3,
    pub rotation: DQuat,
    pub linear_velocity: DVec3,
    pub angular_velocity: DVec3,
    pub blocks: Vec<BlockCollider>,
    /// Overrides the mass computed from block densities.
    pub mass_override: Option<MassProperties>,
    pub linear_damping: f64,
    pub angular_damping: f64,
    pub gravity_scale: f64,
    pub ccd: bool,
}

impl BodyDesc {
    /// A dynamic body made of full blocks, anchored at `origin`.
    pub fn from_blocks(
        subworld: Option<SubworldId>,
        translation: DVec3,
        rotation: DQuat,
        origin: IVec3,
        blocks: impl IntoIterator<Item = IVec3>,
    ) -> Self {
        let blocks: Vec<BlockCollider> = blocks
            .into_iter()
            .map(|b| BlockCollider::cube(b, origin, 1000.0))
            .collect();
        Self {
            kind: BodyKind::Dynamic,
            subworld,
            translation,
            rotation,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            blocks,
            mass_override: None,
            linear_damping: 0.05,
            angular_damping: 0.05,
            gravity_scale: 1.0,
            ccd: true,
        }
    }

    /// Effective mass properties, or `None` when the body has no mass and is
    /// not static/kinematic.
    pub fn mass_properties(&self) -> Option<MassProperties> {
        self.mass_override
            .or_else(|| MassProperties::from_blocks(&self.blocks))
    }
}

/// A sub-world: its anchor and orientation in the main world.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Subworld {
    pub id: SubworldId,
    /// World block position of the sub-world origin.
    pub origin: IVec3,
    /// World orientation of the sub-world frame.
    pub rotation: DQuat,
    /// Reserved for scaled sub-worlds; 1.0 in Sable 2.0.3.
    pub scale: f64,
}

impl Subworld {
    pub fn new(id: SubworldId, origin: IVec3) -> Self {
        Self {
            id,
            origin,
            rotation: DQuat::IDENTITY,
            scale: 1.0,
        }
    }

    /// World point to sub-world local point, including block-centre offset.
    pub fn world_to_local(&self, world: DVec3) -> DVec3 {
        (self.rotation.conjugate() * (world - self.origin.as_dvec3())) / self.scale
    }

    /// Sub-world local point to world point.
    pub fn local_to_world(&self, local: DVec3) -> DVec3 {
        self.origin.as_dvec3() + self.rotation * (local * self.scale)
    }
}

/// One ray hit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RayHit {
    pub body: Option<BodyId>,
    pub block: Option<IVec3>,
    pub distance: f64,
    pub point: DVec3,
    pub normal: DVec3,
}

/// Filter for a ray cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RayFilter {
    /// Skip this body, normally the caster.
    pub exclude: Option<BodyId>,
    /// Include static bodies (terrain, anchors). Defaults to true.
    pub include_static: bool,
    /// Include kinematic bodies. Defaults to true.
    pub include_kinematic: bool,
}

impl Default for RayFilter {
    fn default() -> Self {
        Self {
            exclude: None,
            include_static: true,
            include_kinematic: true,
        }
    }
}

impl RayFilter {
    pub fn excluding(body: BodyId) -> Self {
        Self {
            exclude: Some(body),
            include_static: true,
            include_kinematic: true,
        }
    }
}

/// Fixed-step configuration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StepConfig {
    pub dt: f64,
    /// Maximum number of fixed steps in one call; extra time is dropped.
    pub max_substeps: u32,
    pub gravity: DVec3,
}

impl Default for StepConfig {
    fn default() -> Self {
        Self {
            dt: DEFAULT_DT,
            max_substeps: 4,
            gravity: DVec3::new(0.0, -MC_GRAVITY, 0.0),
        }
    }
}

/// Forces available to a body, in world space.
///
/// Aeronautics and Offroad only see this trait, which keeps them independent
/// from Rapier and from Sable's storage. Forces are accumulated for the next
/// fixed step; implementations must be additive and order-independent.
pub trait ForceSink {
    fn state(&self, body: BodyId) -> Option<BodyState>;
    /// How `body` participates in the simulation, when the backend knows.
    ///
    /// The default reports every body the sink can read as
    /// [`BodyKind::Dynamic`], which keeps existing implementors source
    /// compatible and preserves the mass-based rule: a sink that does not
    /// override this must report `mass <= 0` for an immovable body.
    ///
    /// Backends that spawn static or kinematic bodies **must** override it.
    /// [`BodyState::mass`] alone is not enough: a fixed body can carry real
    /// colliders and a real mass (a static 3 × 1 × 3 stone base weighs
    /// 18 000 kg), and a constraint solver that trusted that mass would send
    /// half of every impulse to a body the backend refuses to move.
    ///
    /// Returns `None` for an unknown id.
    fn body_kind(&self, body: BodyId) -> Option<BodyKind> {
        self.state(body).map(|_| BodyKind::Dynamic)
    }
    /// World position of the body's centre of mass.
    ///
    /// `BodyState::translation` is the body frame's origin, which need not be
    /// the centre of mass (a Sable assembly anchored on its first block has a
    /// 0.5 m offset on every axis). Backends that store a distinct centre of
    /// mass must override this. The default is correct for the test sinks and
    /// for backends whose body frame is the centre of mass.
    fn centre_of_mass(&self, body: BodyId) -> Option<DVec3> {
        self.state(body).map(|state| state.translation)
    }
    /// Force through the centre of mass, in newtons.
    fn apply_force(&mut self, body: BodyId, force: DVec3);
    /// Force at a world point; the backend computes torque about the centre of
    /// mass. Callers must pass world points, never body-local offsets.
    fn apply_force_at(&mut self, body: BodyId, force: DVec3, point: DVec3);
    /// Pure torque, in newton-metres.
    fn apply_torque(&mut self, body: BodyId, torque: DVec3);
}

/// Environmental queries used by flight and wheels.
pub trait Environment {
    fn gravity(&self) -> DVec3;
    /// Air density in kg/m³ at a world point.
    fn air_density(&self, point: DVec3) -> f64;
    /// Fluid at a world point, when submerged.
    fn fluid(&self, point: DVec3) -> Option<FluidSample>;
}

/// A fluid sample: density and bulk velocity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FluidSample {
    pub density: f64,
    pub velocity: DVec3,
}

/// Serializable body record, used for persistence and determinism tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodySnapshot {
    pub id: BodyId,
    pub desc: BodyDesc,
    pub state: BodyState,
}

/// Serializable whole-world snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub subworlds: Vec<Subworld>,
    pub bodies: Vec<BodySnapshot>,
    /// Simulated time in seconds since world creation.
    pub time: f64,
}

/// Physics backend errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhysicsError {
    /// A dynamic body needs a positive, finite mass.
    MassRequired,
    /// A collider has an inverted or empty extent.
    EmptyCollider { block: IVec3 },
    /// A snapshot references an id that is already used.
    DuplicateBody(BodyId),
    /// The snapshot is structurally invalid.
    InvalidSnapshot(String),
    /// The backend rejected the body.
    Backend(String),
}

impl std::fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MassRequired => write!(f, "dynamic body requires a positive mass"),
            Self::EmptyCollider { block } => write!(f, "empty collider for block {block:?}"),
            Self::DuplicateBody(id) => write!(f, "duplicate body {:?}", id),
            Self::InvalidSnapshot(reason) => write!(f, "invalid snapshot: {reason}"),
            Self::Backend(reason) => write!(f, "backend error: {reason}"),
        }
    }
}

impl std::error::Error for PhysicsError {}

/// The whole physics world, as the test kit needs it.
pub trait PhysicsWorld: ForceSink {
    fn step(&mut self, config: &StepConfig);
    fn spawn(&mut self, desc: BodyDesc) -> Result<BodyId, PhysicsError>;
    fn despawn(&mut self, body: BodyId) -> Option<BodySnapshot>;
    fn raycast(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
        filter: RayFilter,
    ) -> Option<RayHit>;
    fn body_ids(&self) -> Vec<BodyId>;
    fn snapshot(&self) -> WorldSnapshot;
    fn restore(&mut self, snapshot: &WorldSnapshot) -> Result<(), PhysicsError>;
    /// Applies `groups` to every collider the body owns right now.
    ///
    /// Returns `true` when the body exists and at least one collider was
    /// updated, `false` for an unknown id or a body with no collider (a
    /// mass-only body). The change applies to the colliders that exist at call
    /// time: colliders spawned later keep the backend default. Groups are not
    /// part of [`WorldSnapshot`], so a restore resets them to
    /// [`CollisionGroups::ALL`].
    ///
    /// The default implementation does nothing and returns `false`, so a
    /// backend without filtering support keeps compiling; callers must treat a
    /// `false` return as "the filter was not applied".
    fn set_collision_groups(&mut self, body: BodyId, groups: CollisionGroups) -> bool {
        let _ = (body, groups);
        false
    }
}

/// A [`ForceSink`] that only records forces. Used by unit tests for flight and
/// wheels without a physics backend.
///
/// Bodies are dynamic unless [`RecordingSink::with_kind`] says otherwise, which
/// lets a test model a static body that still reports a real inertial mass
/// exactly as a Sable static body does.
#[derive(Debug, Default, Clone)]
pub struct RecordingSink {
    pub bodies: std::collections::BTreeMap<BodyId, BodyState>,
    /// Explicit body kinds; a body absent from this map is dynamic.
    pub kinds: std::collections::BTreeMap<BodyId, BodyKind>,
    pub forces: std::collections::BTreeMap<BodyId, DVec3>,
    pub torques: std::collections::BTreeMap<BodyId, DVec3>,
}

impl RecordingSink {
    pub fn with_body(mut self, id: BodyId, state: BodyState) -> Self {
        self.bodies.insert(id, state);
        self
    }

    /// Marks `id` as static or kinematic. The state is left untouched, so the
    /// body can keep the descriptor mass a backend reports for it.
    pub fn with_kind(mut self, id: BodyId, kind: BodyKind) -> Self {
        self.kinds.insert(id, kind);
        self
    }

    pub fn force(&self, id: BodyId) -> DVec3 {
        self.forces.get(&id).copied().unwrap_or(DVec3::ZERO)
    }

    pub fn torque(&self, id: BodyId) -> DVec3 {
        self.torques.get(&id).copied().unwrap_or(DVec3::ZERO)
    }
}

impl ForceSink for RecordingSink {
    fn state(&self, body: BodyId) -> Option<BodyState> {
        self.bodies.get(&body).copied()
    }

    fn body_kind(&self, body: BodyId) -> Option<BodyKind> {
        self.bodies
            .get(&body)
            .map(|_| self.kinds.get(&body).copied().unwrap_or(BodyKind::Dynamic))
    }

    fn apply_force(&mut self, body: BodyId, force: DVec3) {
        *self.forces.entry(body).or_insert(DVec3::ZERO) += force;
    }

    fn apply_force_at(&mut self, body: BodyId, force: DVec3, point: DVec3) {
        *self.forces.entry(body).or_insert(DVec3::ZERO) += force;
        if let Some(state) = self.bodies.get(&body).copied() {
            let r = point - state.translation;
            *self.torques.entry(body).or_insert(DVec3::ZERO) += r.cross(force);
        }
    }

    fn apply_torque(&mut self, body: BodyId, torque: DVec3) {
        *self.torques.entry(body).or_insert(DVec3::ZERO) += torque;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_block() -> BlockCollider {
        BlockCollider::cube(IVec3::new(2, 3, 4), IVec3::new(2, 3, 4), 1000.0)
    }

    #[test]
    fn single_cube_mass_matches_volume() {
        let block = single_block();
        assert_eq!(block.volume(), 1.0);
        assert_eq!(block.mass(), 1000.0);
    }

    #[test]
    fn centre_of_mass_of_one_cube_is_its_centre() {
        let props = MassProperties::from_blocks(&[single_block()]).unwrap();
        assert_eq!(props.mass, 1000.0);
        assert!((props.centre_of_mass - DVec3::splat(0.5)).length() < 1e-12);

        let expected = 1000.0 / 6.0;
        assert!((props.inertia_about_com().x_axis.x - expected).abs() < 1e-9);
    }

    #[test]
    fn two_symmetric_cubes_keep_the_com_in_the_middle() {
        let origin = IVec3::ZERO;
        let a = BlockCollider::cube(IVec3::new(0, 0, 0), origin, 500.0);
        let b = BlockCollider::cube(IVec3::new(1, 0, 0), origin, 500.0);
        let props = MassProperties::from_blocks(&[a, b]).unwrap();
        assert!((props.centre_of_mass - DVec3::new(1.0, 0.5, 0.5)).length() < 1e-12);
        assert_eq!(props.mass, 1000.0);
    }

    #[test]
    fn empty_body_has_no_mass() {
        assert!(MassProperties::from_blocks(&[]).is_none());
    }

    #[test]
    fn subworld_round_trip() {
        let sub = Subworld {
            id: SubworldId(1),
            origin: IVec3::new(1200, 64, -4000),
            rotation: DQuat::from_rotation_y(0.7),
            scale: 1.0,
        };
        let world = DVec3::new(1203.25, 70.5, -3998.0);
        let local = sub.world_to_local(world);
        let back = sub.local_to_world(local);
        assert!((back - world).length() < 1e-9);
    }

    #[test]
    fn ray_filter_default_includes_static_and_kinematic_bodies() {
        let filter = RayFilter::default();
        assert_eq!(filter.exclude, None);
        assert!(filter.include_static);
        assert!(filter.include_kinematic);
    }

    #[test]
    fn canonical_body_axes_are_right_handed() {
        assert_eq!(BODY_FORWARD, DVec3::X);
        assert_eq!(BODY_UP, DVec3::Y);
        assert_eq!(BODY_RIGHT, DVec3::Z);
        assert_eq!(BODY_FORWARD.cross(BODY_UP), BODY_RIGHT);
    }

    #[test]
    fn centre_of_mass_defaults_to_the_body_origin() {
        let id = BodyId(9);
        let state = BodyState {
            translation: DVec3::new(4.0, 5.0, 6.0),
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: 10.0,
            asleep: false,
        };
        let sink = RecordingSink::default().with_body(id, state);
        assert_eq!(sink.centre_of_mass(id), Some(state.translation));
        assert_eq!(sink.centre_of_mass(BodyId(99)), None);
    }

    #[test]
    fn body_kind_defaults_to_dynamic_for_readable_bodies() {
        let id = BodyId(9);
        let state = BodyState {
            translation: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: 1000.0,
            asleep: false,
        };
        let sink = RecordingSink::default().with_body(id, state);
        assert_eq!(sink.body_kind(id), Some(BodyKind::Dynamic));
        assert_eq!(sink.body_kind(BodyId(99)), None);

        let static_sink = sink
            .with_kind(id, BodyKind::Static)
            .with_kind(BodyId(99), BodyKind::Kinematic);
        assert_eq!(static_sink.body_kind(id), Some(BodyKind::Static));
        assert_eq!(
            static_sink.body_kind(BodyId(99)),
            None,
            "an unknown body is unknown whatever the kinds map says"
        );
    }

    #[test]
    fn recording_sink_is_additive() {
        let id = BodyId(7);
        let state = BodyState {
            translation: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            mass: 1.0,
            asleep: false,
        };
        let mut sink = RecordingSink::default().with_body(id, state);
        sink.apply_force(id, DVec3::X);
        sink.apply_force(id, DVec3::Y);
        assert_eq!(sink.force(id), DVec3::X + DVec3::Y);
        sink.apply_force_at(id, DVec3::Z, DVec3::new(0.0, 1.0, 0.0));
        assert_eq!(sink.torque(id), DVec3::X);
    }

    #[test]
    fn collision_groups_all_and_none_follow_the_pair_rule() {
        assert!(CollisionGroups::ALL.interacts_with(CollisionGroups::ALL));
        assert!(!CollisionGroups::none().interacts_with(CollisionGroups::ALL));
        assert!(!CollisionGroups::ALL.interacts_with(CollisionGroups::none()));
        assert!(!CollisionGroups::none().interacts_with(CollisionGroups::none()));
        assert_eq!(CollisionGroups::none().memberships, 0);
        assert_eq!(CollisionGroups::none().filter, 0);
    }

    #[test]
    fn collision_groups_layer_masks_and_exclusions_are_exact() {
        assert_eq!(CollisionGroups::layer(0).memberships, 1);
        assert_eq!(CollisionGroups::layer(1).memberships, 1 << 1);
        assert_eq!(CollisionGroups::layer(31).memberships, 1 << 31);
        assert_eq!(CollisionGroups::layer(1).filter, u32::MAX);
        // Only the low five bits are used, so an out-of-range bit wraps.
        assert_eq!(CollisionGroups::layer(32).memberships, 1);

        let a = CollisionGroups::layer(1).excluding_layer(2);
        let b = CollisionGroups::layer(2).excluding_layer(1);
        assert_eq!(a.memberships, 1 << 1);
        assert_eq!(a.filter, !(1 << 2));
        assert!(!a.interacts_with(b));
        assert!(!b.interacts_with(a));

        // Both bodies must agree: one side excluding the other is enough.
        assert!(!CollisionGroups::layer(1).interacts_with(b));
        assert!(!a.interacts_with(CollisionGroups::layer(2)));

        // Two explicit layers still collide when neither excludes the other.
        assert!(CollisionGroups::layer(1).interacts_with(CollisionGroups::layer(2)));

        // Filtered bodies still collide with the all-groups terrain.
        assert!(a.interacts_with(CollisionGroups::ALL));

        let custom = CollisionGroups::none().with_filter(1 << 1);
        assert_eq!(custom.memberships, 0);
        assert_eq!(custom.filter, 1 << 1);
        assert!(!custom.interacts_with(CollisionGroups::layer(1)));
    }

    #[test]
    fn collision_groups_json_round_trip() {
        let groups = CollisionGroups::layer(3).excluding_layer(7);
        let json = serde_json::to_string(&groups).expect("serialise groups");
        let decoded: CollisionGroups = serde_json::from_str(&json).expect("deserialise groups");
        assert_eq!(decoded, groups);
    }
}
