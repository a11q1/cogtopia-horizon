//! Assembly geometry: deduplicated blocks, exposed faces and mass properties.

use std::collections::BTreeSet;

use cogtopia_physics_api::{
    BLOCK_SIZE, BlockCollider, BodyDesc, BodyKind, MassProperties, SubworldId,
};
use glam::{DQuat, DVec3, IVec3};
use serde::{Deserialize, Serialize};

use crate::source::ContraptionSource;

/// Density used when a plan does not override it, in kg/m³.
///
/// One full block therefore weighs 1000 kg. Sable uses the same default through
/// [`cogtopia_physics_api::BodyDesc::from_blocks`]; the value is repeated here
/// so a plan can be built without a body.
pub const DEFAULT_BLOCK_DENSITY: f64 = 1000.0;

/// The six face directions, in a fixed order.
///
/// The order is part of the contract: attachment points are emitted block by
/// block (sorted) and, inside a block, in this order. Tests and replays depend
/// on it.
pub const FACE_DIRECTIONS: [IVec3; 6] = [
    IVec3::new(1, 0, 0),
    IVec3::new(-1, 0, 0),
    IVec3::new(0, 1, 0),
    IVec3::new(0, -1, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(0, 0, -1),
];

/// A free block face, usable as an attachment point for a contraption part.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AttachmentPoint {
    /// World block this face belongs to.
    pub block: IVec3,
    /// Face centre, body-local (origin block at the body frame origin).
    pub centre: DVec3,
    /// Outward unit normal, body-local.
    pub normal: DVec3,
    /// Face area in m². One full face is 1 m².
    pub area: f64,
}

impl AttachmentPoint {
    /// World-space face centre for a body at `translation` / `rotation`.
    pub fn world_centre(&self, translation: DVec3, rotation: DQuat) -> DVec3 {
        translation + rotation * self.centre
    }

    /// World-space outward normal for a body at `rotation`.
    pub fn world_normal(&self, rotation: DQuat) -> DVec3 {
        rotation * self.normal
    }
}

/// Where the Create adapter says a block sits inside the body frame.
///
/// `BlockCollider` in the frozen API can only be an axis-aligned box, so the
/// colliders and the mass always come from the integer block list. A placement
/// records the finer transform for renderers and attachment maths; a rotated
/// placement does not currently change mass or inertia.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BlockPlacement {
    pub block: IVec3,
    /// Block centre, body-local.
    pub centre: DVec3,
    /// Block orientation, body-local.
    pub rotation: DQuat,
}

/// Immutable description of one assembly, independent of any physics backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssemblyPlan {
    /// Integer block used as the body frame origin.
    pub origin: IVec3,
    /// Sable sub-world the assembly belongs to, when known.
    pub subworld: Option<SubworldId>,
    /// Body translation in the sub-world frame, normally set at spawn time.
    pub translation: DVec3,
    /// Body rotation in the sub-world frame.
    pub rotation: DQuat,
    /// Unique blocks, sorted by `(x, y, z)`.
    pub blocks: Vec<IVec3>,
    /// One collider per unique block, in `blocks` order.
    pub block_colliders: Vec<BlockCollider>,
    /// One placement per unique block, in `blocks` order.
    pub placements: Vec<BlockPlacement>,
    /// Mass, centre of mass and inertia; `None` for an empty plan.
    pub mass: Option<MassProperties>,
    /// Exposed faces, in block then [`FACE_DIRECTIONS`] order.
    pub attachments: Vec<AttachmentPoint>,
}

impl AssemblyPlan {
    /// Build a plan from integer blocks.
    ///
    /// Blocks are deduplicated and sorted, so the result does not depend on the
    /// caller's order. Every block contributes one [`BlockCollider::cube`] with
    /// the default density and every face without a neighbour becomes an
    /// [`AttachmentPoint`].
    pub fn from_blocks(
        origin: IVec3,
        blocks: &[IVec3],
        subworld: Option<SubworldId>,
        translation: DVec3,
        rotation: DQuat,
    ) -> Self {
        Self::from_blocks_with_density(
            origin,
            blocks,
            subworld,
            translation,
            rotation,
            DEFAULT_BLOCK_DENSITY,
        )
    }

    /// Same as [`Self::from_blocks`] with an explicit density in kg/m³.
    pub fn from_blocks_with_density(
        origin: IVec3,
        blocks: &[IVec3],
        subworld: Option<SubworldId>,
        translation: DVec3,
        rotation: DQuat,
        density: f64,
    ) -> Self {
        let unique = unique_blocks(blocks);
        let colliders: Vec<BlockCollider> = unique
            .iter()
            .map(|block| BlockCollider::cube(*block, origin, density))
            .collect();
        let placements = unique
            .iter()
            .map(|block| BlockPlacement {
                block: *block,
                centre: block_centre(*block, origin),
                rotation: DQuat::IDENTITY,
            })
            .collect();
        let attachments = exposed_faces(origin, &unique);
        let mass = MassProperties::from_blocks(&colliders);
        Self {
            origin,
            subworld,
            translation,
            rotation,
            blocks: unique,
            block_colliders: colliders,
            placements,
            mass,
            attachments,
        }
    }

    /// Build a plan from a [`ContraptionSource`].
    ///
    /// Blocks, deduplication, faces and mass come from the integer block list;
    /// `local_transform` is called once per unique block and its result is kept
    /// in [`Self::placements`]. Non-finite or degenerate transforms fall back to
    /// the identity placement instead of poisoning the plan.
    pub fn from_source<S: ContraptionSource + ?Sized>(
        source: &S,
        subworld: Option<SubworldId>,
    ) -> Self {
        let origin = source.origin();
        let blocks = source.blocks();
        let mut plan = Self::from_blocks(origin, &blocks, subworld, DVec3::ZERO, DQuat::IDENTITY);
        let mut placements = Vec::with_capacity(plan.blocks.len());
        for block in &plan.blocks {
            let fallback = block_centre(*block, origin);
            let (centre, rotation) = source.local_transform(*block);
            let usable = centre.is_finite()
                && rotation.is_finite()
                && rotation.length_squared() > f64::EPSILON;
            placements.push(BlockPlacement {
                block: *block,
                centre: if usable { centre } else { fallback },
                rotation: if usable {
                    rotation.normalize()
                } else {
                    DQuat::IDENTITY
                },
            });
        }
        plan.placements = placements;
        plan
    }

    /// Set the body pose of the plan.
    pub fn with_pose(mut self, translation: DVec3, rotation: DQuat) -> Self {
        self.translation = translation;
        self.rotation = rotation;
        self
    }

    /// Number of unique blocks.
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// True when the plan has at least one block and a usable mass.
    pub fn is_valid(&self) -> bool {
        !self.blocks.is_empty() && self.mass.is_some()
    }

    /// True when `block` is part of the assembly.
    pub fn contains(&self, block: IVec3) -> bool {
        self.blocks
            .binary_search_by_key(&key(block), |b| key(*b))
            .is_ok()
    }

    /// Total exposed face count.
    pub fn exposed_face_count(&self) -> usize {
        self.attachments.len()
    }

    /// Attachment points of one block, in face order.
    pub fn attachments_of(&self, block: IVec3) -> impl Iterator<Item = &AttachmentPoint> {
        self.attachments.iter().filter(move |a| a.block == block)
    }

    /// Total volume in m³.
    pub fn volume(&self) -> f64 {
        self.block_colliders.iter().map(BlockCollider::volume).sum()
    }

    /// Total mass in kg, or 0 for an empty plan.
    pub fn mass_kg(&self) -> f64 {
        self.mass.map(|m| m.mass).unwrap_or(0.0)
    }

    /// Spawn description for Sable, or `None` when the plan has no mass.
    pub fn to_body_desc(&self, kind: BodyKind) -> Option<BodyDesc> {
        let mass = self.mass?;
        Some(BodyDesc {
            kind,
            subworld: self.subworld,
            translation: self.translation,
            rotation: self.rotation,
            linear_velocity: DVec3::ZERO,
            angular_velocity: DVec3::ZERO,
            blocks: self.block_colliders.clone(),
            mass_override: Some(mass),
            linear_damping: 0.05,
            angular_damping: 0.05,
            gravity_scale: 1.0,
            ccd: true,
        })
    }

    /// Scalar inertia proxy about the centre of mass, used by the soft solver.
    ///
    /// The frozen [`cogtopia_physics_api::BodyState`] carries mass but no
    /// inertia tensor, so the solver works with one scalar per body. This helper
    /// averages the diagonal of the real tensor so a plan can register a
    /// meaningful value.
    pub fn mean_inertia_about_com(&self) -> Option<f64> {
        let inertia = self.mass?.inertia_about_com();
        let mean = (inertia.x_axis.x + inertia.y_axis.y + inertia.z_axis.z) / 3.0;
        (mean.is_finite() && mean > 0.0).then_some(mean)
    }
}

fn key(block: IVec3) -> (i32, i32, i32) {
    (block.x, block.y, block.z)
}

fn unique_blocks(blocks: &[IVec3]) -> Vec<IVec3> {
    let mut unique = blocks.to_vec();
    unique.sort_by_key(|block| key(*block));
    unique.dedup();
    unique
}

fn block_centre(block: IVec3, origin: IVec3) -> DVec3 {
    (block - origin).as_dvec3() + DVec3::splat(BLOCK_SIZE * 0.5)
}

fn exposed_faces(origin: IVec3, blocks: &[IVec3]) -> Vec<AttachmentPoint> {
    let occupied: BTreeSet<(i32, i32, i32)> = blocks.iter().map(|b| key(*b)).collect();
    let mut faces = Vec::new();
    for block in blocks {
        let centre = block_centre(*block, origin);
        for direction in FACE_DIRECTIONS {
            let neighbour = key(*block + direction);
            if occupied.contains(&neighbour) {
                continue;
            }
            let normal = direction.as_dvec3();
            faces.push(AttachmentPoint {
                block: *block,
                centre: centre + normal * (BLOCK_SIZE * 0.5),
                normal,
                area: BLOCK_SIZE * BLOCK_SIZE,
            });
        }
    }
    faces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_dedup_is_order_independent() {
        let a = AssemblyPlan::from_blocks(
            IVec3::ZERO,
            &[IVec3::new(1, 0, 0), IVec3::ZERO, IVec3::new(1, 0, 0)],
            None,
            DVec3::ZERO,
            DQuat::IDENTITY,
        );
        let b = AssemblyPlan::from_blocks(
            IVec3::ZERO,
            &[IVec3::ZERO, IVec3::new(1, 0, 0)],
            None,
            DVec3::ZERO,
            DQuat::IDENTITY,
        );
        assert_eq!(a, b);
        assert_eq!(a.blocks, vec![IVec3::ZERO, IVec3::new(1, 0, 0)]);
    }

    #[test]
    fn face_normals_are_outward_and_area_is_one_square_metre() {
        let plan = AssemblyPlan::from_blocks(
            IVec3::ZERO,
            &[IVec3::ZERO],
            None,
            DVec3::ZERO,
            DQuat::IDENTITY,
        );
        for face in &plan.attachments {
            assert!((face.normal.length() - 1.0).abs() < 1e-12);
            assert!((face.area - 1.0).abs() < 1e-12);
            let offset = face.centre - DVec3::splat(0.5);
            assert!((offset.dot(face.normal) - 0.5).abs() < 1e-12);
        }
    }

    #[test]
    fn empty_plan_has_no_mass() {
        let plan = AssemblyPlan::from_blocks(IVec3::ZERO, &[], None, DVec3::ZERO, DQuat::IDENTITY);
        assert!(!plan.is_valid());
        assert!(plan.mass.is_none());
        assert!(plan.to_body_desc(BodyKind::Dynamic).is_none());
    }

    #[test]
    fn body_desc_carries_the_plan_mass() {
        let plan = AssemblyPlan::from_blocks(
            IVec3::new(10, 0, 0),
            &[IVec3::new(10, 0, 0), IVec3::new(10, 1, 0)],
            Some(SubworldId(3)),
            DVec3::new(1.0, 2.0, 3.0),
            DQuat::IDENTITY,
        );
        let desc = plan.to_body_desc(BodyKind::Dynamic).expect("mass");
        assert_eq!(desc.subworld, Some(SubworldId(3)));
        assert_eq!(desc.blocks.len(), 2);
        assert_eq!(desc.mass_override.unwrap().mass, 2000.0);
        assert_eq!(desc.translation, DVec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn mean_inertia_is_positive() {
        let plan = AssemblyPlan::from_blocks(
            IVec3::ZERO,
            &[IVec3::new(0, 0, 0), IVec3::new(1, 0, 0)],
            None,
            DVec3::ZERO,
            DQuat::IDENTITY,
        );
        let inertia = plan.mean_inertia_about_com().unwrap();
        assert!(inertia > 0.0 && inertia.is_finite());
    }
}
