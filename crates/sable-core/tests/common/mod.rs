#![allow(dead_code)]

//! Helpers shared by the `sable-core` integration tests.

use cogtopia_physics_api::{BodyDesc, BodyState, MassProperties, RayFilter};
use glam::{DQuat, DVec3, IVec3};
use sable_core::{RAY_FILTER_ALL, SableWorld};

/// The filter that includes terrain, statics and kinematics.
pub const ALL: RayFilter = RAY_FILTER_ALL;

/// An empty world with the contract's default 60 Hz step and 32 m/s² gravity.
pub fn world() -> SableWorld {
    SableWorld::new(Default::default())
}

/// Fills a rectangular slab of blocks whose top face is `y + 1`.
pub fn add_floor(
    world: &mut SableWorld,
    x: std::ops::Range<i32>,
    z: std::ops::Range<i32>,
    y: i32,
) -> usize {
    world.add_static_blocks((x).flat_map(move |x| (z.clone()).map(move |z| IVec3::new(x, y, z))))
}

/// A frictionless-to-damping-free single 1 m³ block descriptor.
///
/// The block-local frame is `[0,1]³`, so the body origin is the block's minimum
/// corner and the centre of mass sits at `(0.5, 0.5, 0.5)`.
pub fn single_block(translation: DVec3) -> BodyDesc {
    let mut desc = BodyDesc::from_blocks(
        None,
        translation,
        DQuat::IDENTITY,
        IVec3::ZERO,
        [IVec3::ZERO],
    );
    desc.linear_damping = 0.0;
    desc.angular_damping = 0.0;
    desc
}

/// Replaces a descriptor's mass with `mass`, scaling the block-derived inertia.
pub fn set_mass(desc: &mut BodyDesc, mass: f64) {
    let base = MassProperties::from_blocks(&desc.blocks).expect("test block has mass");
    let scale = mass / base.mass;
    desc.mass_override = Some(MassProperties {
        mass,
        centre_of_mass: base.centre_of_mass,
        inertia: base.inertia * scale,
    });
}

/// Asserts two body states agree component-wise.
pub fn assert_state_close(actual: &BodyState, expected: &BodyState, eps: f64) {
    approx::assert_relative_eq!(
        actual.translation.x,
        expected.translation.x,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.translation.y,
        expected.translation.y,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.translation.z,
        expected.translation.z,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.rotation.x,
        expected.rotation.x,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.rotation.y,
        expected.rotation.y,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.rotation.z,
        expected.rotation.z,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.rotation.w,
        expected.rotation.w,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.linear_velocity.x,
        expected.linear_velocity.x,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.linear_velocity.y,
        expected.linear_velocity.y,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.linear_velocity.z,
        expected.linear_velocity.z,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.angular_velocity.x,
        expected.angular_velocity.x,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.angular_velocity.y,
        expected.angular_velocity.y,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(
        actual.angular_velocity.z,
        expected.angular_velocity.z,
        epsilon = eps,
        max_relative = eps
    );
    approx::assert_relative_eq!(actual.mass, expected.mass, max_relative = 1e-6);
    assert_eq!(actual.asleep, expected.asleep);
}

/// Asserts two mass-property sets agree within `f32` relative tolerance.
pub fn assert_mass_close(actual: &MassProperties, expected: &MassProperties) {
    approx::assert_relative_eq!(actual.mass, expected.mass, max_relative = 1e-6);
    for (a, b) in actual
        .centre_of_mass
        .to_array()
        .iter()
        .zip(expected.centre_of_mass.to_array().iter())
    {
        approx::assert_relative_eq!(*a, *b, epsilon = 1e-6, max_relative = 1e-6);
    }
    for (a, b) in actual
        .inertia
        .to_cols_array()
        .iter()
        .zip(expected.inertia.to_cols_array().iter())
    {
        approx::assert_relative_eq!(*a, *b, epsilon = 1e-6, max_relative = 1e-6);
    }
}

/// A finite, three-component check used by the stability tests.
pub fn assert_finite(vector: DVec3) {
    assert!(vector.is_finite(), "non-finite vector: {vector:?}");
}
