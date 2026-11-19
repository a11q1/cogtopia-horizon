//! Conversion between the contract's `MassProperties` and Rapier/parry's.
//!
//! Parry stores inertia about the centre of mass plus a principal-axis
//! decomposition. The contract stores the full inertia tensor about the body
//! origin. The parallel-axis theorem bridges the two.

use cogtopia_physics_api::MassProperties;
use glam::{DMat3, DVec3};
use rapier3d::prelude::{MassProperties as RapierMassProperties, RigidBody};

use crate::convert::{
    from_backend, matrix_from_backend, matrix_to_backend, to_backend, to_backend_f64,
};

/// `a bᵀ`, matching the contract's helper.
fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// Parallel-axis shift `m (|r|² E - r rᵀ)`.
fn parallel_axis(mass: f64, r: DVec3) -> DMat3 {
    mass * (DMat3::IDENTITY * r.length_squared() - outer(r, r))
}

/// Converts contract mass properties (inertia about the body origin) to
/// parry's representation (inertia about the centre of mass).
pub(crate) fn to_rapier(props: &MassProperties) -> RapierMassProperties {
    let com = to_backend(props.centre_of_mass);
    let inertia_about_com =
        matrix_to_backend(props.inertia) - to_parallel_axis_backend(props.mass, com);
    RapierMassProperties::with_inertia_matrix(com, to_backend_f64(props.mass), inertia_about_com)
}

/// `m (|r|² E - r rᵀ)` in backend (`f32`) arithmetic.
fn to_parallel_axis_backend(mass: f64, r: rapier3d::prelude::Vector) -> rapier3d::prelude::Matrix {
    let m = to_backend_f64(mass);
    let identity = rapier3d::prelude::Matrix::IDENTITY;
    let rr = rapier3d::prelude::Matrix::from_cols(r * r.x, r * r.y, r * r.z);
    m * (identity * r.length_squared() - rr)
}

/// Reads the mass properties Rapier computed for a body.
///
/// Returns `None` for fixed and kinematic bodies (Rapier reports an infinite
/// mass) and for a dynamic body that has no mass.
pub(crate) fn from_body(body: &RigidBody) -> Option<MassProperties> {
    let local = body.mass_properties().local_mprops;
    let mass = f64::from(local.mass());
    if !mass.is_finite() || mass <= 0.0 {
        return None;
    }
    let com = from_backend(local.local_com);
    let inertia_about_com = matrix_from_backend(local.reconstruct_inertia_matrix());
    Some(MassProperties {
        mass,
        centre_of_mass: com,
        inertia: inertia_about_com + parallel_axis(mass, com),
    })
}
