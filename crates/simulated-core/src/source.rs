//! Adapter from a Create contraption to an [`crate::AssemblyPlan`].
//!
//! The Create layer knows how a contraption is stored: blocks relative to an
//! anchor, possibly rotated, possibly moved by a bearing or a piston. This
//! crate must not depend on Create types, so the layer implements
//! [`ContraptionSource`] and hands the core plain data.

use glam::{DQuat, DVec3, IVec3};

/// Everything the core needs to build an assembly plan from a contraption.
///
/// Implementations must be deterministic: the same contraption must return the
/// same blocks and transforms for a given game state. `local_transform` is
/// called once per unique block, in sorted block order.
pub trait ContraptionSource {
    /// Blocks in the contraption, in any order and possibly duplicated.
    fn blocks(&self) -> Vec<IVec3>;
    /// Integer block used as the body frame origin.
    fn origin(&self) -> IVec3;
    /// Block centre in body-local space and the block's body-local rotation.
    fn local_transform(&self, block: IVec3) -> (DVec3, DQuat);
}

/// In-memory contraption with integer, axis-aligned blocks.
///
/// Used by tests and by adapters that have no rotation to report yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleContraption {
    pub origin: IVec3,
    pub blocks: Vec<IVec3>,
}

impl SimpleContraption {
    pub fn new(origin: IVec3, blocks: Vec<IVec3>) -> Self {
        Self { origin, blocks }
    }
}

impl ContraptionSource for SimpleContraption {
    fn blocks(&self) -> Vec<IVec3> {
        self.blocks.clone()
    }

    fn origin(&self) -> IVec3 {
        self.origin
    }

    fn local_transform(&self, block: IVec3) -> (DVec3, DQuat) {
        (
            (block - self.origin).as_dvec3() + DVec3::splat(0.5),
            DQuat::IDENTITY,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_contraption_reports_block_centres() {
        let source = SimpleContraption::new(
            IVec3::new(4, 5, 6),
            vec![IVec3::new(5, 5, 6), IVec3::new(4, 5, 6)],
        );
        let (centre, rotation) = source.local_transform(IVec3::new(5, 5, 6));
        assert_eq!(centre, DVec3::new(1.5, 0.5, 0.5));
        assert_eq!(rotation, DQuat::IDENTITY);
        assert_eq!(source.origin(), IVec3::new(4, 5, 6));
        assert_eq!(source.blocks().len(), 2);
    }
}
