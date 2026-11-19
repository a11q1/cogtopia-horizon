//! Constraint descriptions shared by the assembly and the solver.

use cogtopia_physics_api::BodyId;
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// Stable identifier of a constraint inside one assembly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ConstraintId(pub u64);

/// Kind of link between two bodies.
///
/// Axes are body-A-local unit vectors; the solver rotates them with the current
/// state of body A. Limits for a hinge are twist angles in radians about the
/// axis, measured from the identity relative rotation. Limits for a slider are
/// anchor separations along the axis in metres, measured from coincident
/// anchors.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ConstraintKind {
    /// Fully rigid: three translation degrees of freedom and three rotations.
    Fixed,
    /// Point coincidence plus two locked rotations; free spin about `axis`.
    Hinge {
        axis: DVec3,
        limits: Option<(f64, f64)>,
    },
    /// Prismatic: two radial translations locked, axial translation free inside
    /// `limits`, all rotations locked.
    Slider {
        axis: DVec3,
        limits: Option<(f64, f64)>,
    },
}

/// A soft constraint between two bodies.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConstraintSpec {
    pub id: ConstraintId,
    pub body_a: BodyId,
    pub body_b: BodyId,
    /// Anchor on body A, body-local, in metres from the body frame origin.
    pub local_anchor_a: DVec3,
    /// Anchor on body B, body-local.
    pub local_anchor_b: DVec3,
    pub kind: ConstraintKind,
    /// Position stiffness in 1/s² (acceleration per metre of error).
    pub stiffness: f64,
    /// Velocity damping in 1/s.
    pub damping: f64,
}

impl ConstraintSpec {
    /// Rigid link between two anchors.
    pub fn fixed(id: ConstraintId, body_a: BodyId, body_b: BodyId) -> Self {
        Self::fixed_at(id, body_a, body_b, DVec3::ZERO, DVec3::ZERO)
    }

    /// Rigid link between two explicit body-local anchors.
    pub fn fixed_at(
        id: ConstraintId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: DVec3,
        local_anchor_b: DVec3,
    ) -> Self {
        Self::new(
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            ConstraintKind::Fixed,
        )
    }

    /// Hinge between two anchors, free rotation about `axis` (body-A-local).
    pub fn hinge(
        id: ConstraintId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: DVec3,
        local_anchor_b: DVec3,
        axis: DVec3,
        limits: Option<(f64, f64)>,
    ) -> Self {
        Self::new(
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            ConstraintKind::Hinge {
                axis: sanitize_axis(axis),
                limits: sanitize_limits(limits),
            },
        )
    }

    /// Prismatic joint along `axis` (body-A-local).
    pub fn slider(
        id: ConstraintId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: DVec3,
        local_anchor_b: DVec3,
        axis: DVec3,
        limits: Option<(f64, f64)>,
    ) -> Self {
        Self::new(
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            ConstraintKind::Slider {
                axis: sanitize_axis(axis),
                limits: sanitize_limits(limits),
            },
        )
    }

    fn new(
        id: ConstraintId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: DVec3,
        local_anchor_b: DVec3,
        kind: ConstraintKind,
    ) -> Self {
        Self {
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            kind,
            stiffness: crate::DEFAULT_STIFFNESS,
            damping: crate::DEFAULT_DAMPING,
        }
    }

    /// Override the position stiffness (1/s²).
    pub fn with_stiffness(mut self, stiffness: f64) -> Self {
        self.stiffness = stiffness;
        self
    }

    /// Override the velocity damping (1/s).
    pub fn with_damping(mut self, damping: f64) -> Self {
        self.damping = damping;
        self
    }

    /// Local axis for hinge and slider constraints, `None` for fixed links.
    pub fn axis(&self) -> Option<DVec3> {
        match self.kind {
            ConstraintKind::Fixed => None,
            ConstraintKind::Hinge { axis, .. } | ConstraintKind::Slider { axis, .. } => Some(axis),
        }
    }

    /// Limit range for hinge and slider constraints.
    pub fn limits(&self) -> Option<(f64, f64)> {
        match self.kind {
            ConstraintKind::Fixed => None,
            ConstraintKind::Hinge { limits, .. } | ConstraintKind::Slider { limits, .. } => limits,
        }
    }

    /// True when the constraint references `body` on either side.
    pub fn involves(&self, body: BodyId) -> bool {
        self.body_a == body || self.body_b == body
    }

    /// True when the constraint links exactly `a` and `b`, in either order.
    pub fn connects(&self, a: BodyId, b: BodyId) -> bool {
        (self.body_a == a && self.body_b == b) || (self.body_a == b && self.body_b == a)
    }

    /// Data usable by the solver: distinct finite bodies, finite anchors and
    /// non-negative finite stiffness/damping.
    pub fn is_valid(&self) -> bool {
        self.body_a != self.body_b
            && self.local_anchor_a.is_finite()
            && self.local_anchor_b.is_finite()
            && self.stiffness.is_finite()
            && self.stiffness >= 0.0
            && self.damping.is_finite()
            && self.damping >= 0.0
            && self
                .axis()
                .map(|axis| axis.is_finite() && axis.length_squared() > 0.0)
                .unwrap_or(true)
    }
}

fn sanitize_axis(axis: DVec3) -> DVec3 {
    if axis.is_finite() {
        axis.try_normalize().unwrap_or(DVec3::Z)
    } else {
        DVec3::Z
    }
}

fn sanitize_limits(limits: Option<(f64, f64)>) -> Option<(f64, f64)> {
    let (a, b) = limits?;
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    Some(if a <= b { (a, b) } else { (b, a) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_are_normalised_and_limits_sorted() {
        let spec = ConstraintSpec::hinge(
            ConstraintId(1),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::new(0.0, 0.0, 4.0),
            Some((2.0, -2.0)),
        );
        assert_eq!(spec.axis(), Some(DVec3::Z));
        assert_eq!(spec.limits(), Some((-2.0, 2.0)));
        assert!(spec.is_valid());
    }

    #[test]
    fn zero_axis_falls_back_to_z() {
        let spec = ConstraintSpec::slider(
            ConstraintId(2),
            BodyId(0),
            BodyId(1),
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::ZERO,
            None,
        );
        assert_eq!(spec.axis(), Some(DVec3::Z));
    }

    #[test]
    fn same_body_is_invalid() {
        let spec = ConstraintSpec::fixed(ConstraintId(3), BodyId(1), BodyId(1));
        assert!(!spec.is_valid());
        assert!(spec.connects(BodyId(1), BodyId(1)));
        assert!(spec.involves(BodyId(1)));
    }
}
