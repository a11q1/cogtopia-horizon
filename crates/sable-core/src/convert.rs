//! The single `f64` → `f32` boundary of the crate.
//!
//! The shared contract is `f64`. Rapier 0.36 in this workspace is built with
//! its default `f32` precision, so every value that enters the backend goes
//! through [`to_backend_f64`] or one of the helpers below, which all call it.
//! Values leaving the backend are widened losslessly with
//! [`from_backend_f64`].

use glam::{DMat3, DQuat, DVec3};
use rapier3d::prelude::{Matrix, Pose, Rotation, Vector};

/// Converts one scalar from the contract's `f64` to Rapier's `f32`.
///
/// This is the only narrowing conversion in `sable-core`; the other helpers in
/// this module delegate to it.
///
/// # Precision
///
/// An IEEE-754 `f32` has a 24-bit significand. For a coordinate of magnitude
/// `|x|`, the worst-case rounding error is at most one half-ULP, which is
/// bounded by `|x| · 2⁻²⁴` and is exactly `2^(e-24)` for `2^e ≤ |x| < 2^(e+1)`.
/// In block units (1 block = 1 m):
///
/// * at `x = 10_000`, the error is at most 0.49 mm;
/// * below `65_536` blocks (≈ 64 km) from the origin, it stays below 1.96 mm;
/// * at `x = 100_000` it reaches 3.9 mm, and it doubles with each binade.
///
/// See [`PRECISION_LIMIT_BLOCKS`] and the `f32_conversion_at_ten_thousand_blocks`
/// test. Sub-worlds are metadata in this backend: they do **not** move the
/// Rapier scene, so authoring far from the origin eventually costs precision.
#[inline]
pub fn to_backend_f64(value: f64) -> f32 {
    value as f32
}

/// Widens a backend scalar back to the contract's `f64`. Lossless.
#[inline]
pub fn from_backend_f64(value: f32) -> f64 {
    f64::from(value)
}

/// Converts a world-space vector to the backend. Components go through
/// [`to_backend_f64`].
#[inline]
pub fn to_backend(value: DVec3) -> Vector {
    Vector::new(
        to_backend_f64(value.x),
        to_backend_f64(value.y),
        to_backend_f64(value.z),
    )
}

/// Converts a backend vector to world space. Lossless widening.
#[inline]
pub fn from_backend(value: Vector) -> DVec3 {
    DVec3::new(
        from_backend_f64(value.x),
        from_backend_f64(value.y),
        from_backend_f64(value.z),
    )
}

/// Converts a rotation to the backend. The input must already be a unit
/// quaternion; the contract's rotations are unit quaternions, and normalising
/// here would make snapshot round-trips inexact.
#[inline]
pub fn rotation_to_backend(value: DQuat) -> Rotation {
    Rotation::from_xyzw(
        to_backend_f64(value.x),
        to_backend_f64(value.y),
        to_backend_f64(value.z),
        to_backend_f64(value.w),
    )
}

/// Converts a backend rotation to a unit quaternion in the contract's `f64`.
#[inline]
pub fn rotation_from_backend(value: Rotation) -> DQuat {
    DQuat::from_xyzw(
        from_backend_f64(value.x),
        from_backend_f64(value.y),
        from_backend_f64(value.z),
        from_backend_f64(value.w),
    )
}

/// Builds a backend pose from a world-space translation and rotation.
#[inline]
pub fn pose_to_backend(translation: DVec3, rotation: DQuat) -> Pose {
    Pose::from_parts(to_backend(translation), rotation_to_backend(rotation))
}

/// Converts a 3×3 matrix (inertia tensor) to the backend. Columns go through
/// [`to_backend`].
#[inline]
pub fn matrix_to_backend(value: DMat3) -> Matrix {
    Matrix::from_cols(
        to_backend(value.x_axis),
        to_backend(value.y_axis),
        to_backend(value.z_axis),
    )
}

/// Converts a backend 3×3 matrix to the contract's `f64` matrix. Lossless
/// widening.
#[inline]
pub fn matrix_from_backend(value: Matrix) -> DMat3 {
    DMat3::from_cols(
        from_backend(value.x_axis),
        from_backend(value.y_axis),
        from_backend(value.z_axis),
    )
}

/// Largest coordinate magnitude, in blocks, for which this backend keeps the
/// conversion error below 2 mm.
///
/// This is a documented consequence of `f32`, not a tunable: see
/// [`to_backend_f64`].
pub const PRECISION_LIMIT_BLOCKS: f64 = 65_536.0;
