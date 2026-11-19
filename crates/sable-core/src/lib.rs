//! Sable 2.0.3 engine core for Horizon.
//!
//! `sable-core` is the physics foundation of the Cogtopia vehicle stack: a
//! deterministic, fixed-step Rapier 0.36 world with block-derived colliders,
//! sub-world metadata, raycasts and snapshot persistence. It implements the
//! frozen [`cogtopia_physics_api`] contract so that Simulated, Aeronautics and
//! Offroad can be tested against it without a game client.
//!
//! # What this is not
//!
//! This crate is **not** a playable Sable port. It has no blocks, items,
//! entities, rendering, network codecs or Horizon manifests. Under
//! `PORTING_PLAN.md` §2 the mod layer still owes content registration, assets,
//! save migration, client/server sync and in-game validation.
//!
//! # Quick start
//!
//! ```
//! use cogtopia_physics_api::{PhysicsWorld, StepConfig};
//! use glam::{DQuat, DVec3, IVec3};
//! use sable_core::SableWorld;
//!
//! let mut world = SableWorld::new(StepConfig::default());
//! world.add_static_block(IVec3::new(0, -1, 0));
//! let body = world
//!     .spawn_assembly(
//!         None,
//!         IVec3::ZERO,
//!         &[IVec3::ZERO],
//!         DVec3::new(0.5, 4.5, 0.5),
//!         DQuat::IDENTITY,
//!     )
//!     .expect("a one-block assembly has mass");
//!
//! world.advance(1.0 / 60.0);
//! assert!(world.body_world_transform(body).is_some());
//! ```
//!
//! # Frames and precision
//!
//! All body transforms and forces are world-space. Rapier runs in `f32`;
//! [`convert::to_backend_f64`] is the single narrowing boundary and documents
//! the 2 mm guarantee below 65 536 blocks. Sub-worlds do not create a second
//! scene, so they cannot restore lost precision far from the origin.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod convert;
pub mod integration;
mod mass;
pub mod profiles;
mod world;

pub use convert::{
    PRECISION_LIMIT_BLOCKS, from_backend, from_backend_f64, matrix_from_backend, matrix_to_backend,
    pose_to_backend, rotation_from_backend, rotation_to_backend, to_backend, to_backend_f64,
};
pub use integration::{IntegrationProfile, MAX_SUBSTEPS, MIN_SUBSTEPS};
pub use profiles::{
    SABLE_ANGULAR_DAMPING_PER_S, SABLE_GRAVITY_M_S2, SABLE_IRON_BLOCK_MASS_PER_BLOCK,
    SABLE_LINEAR_DAMPING_PER_S, SABLE_MASS_UNIT_KG, SABLE_OAK_PLANKS_MASS_PER_BLOCK,
    SABLE_STONE_DENSITY_KG_M3, SABLE_STONE_MASS_PER_BLOCK, SABLE_STONE_SLAB_MASS_PER_BLOCK,
    SABLE_TERMINAL_VELOCITY_M_S, SABLE_WOOL_MASS_PER_BLOCK, block_density_kg_m3, mass_units_to_kg,
};
pub use world::{DEFAULT_DENSITY, DEFAULT_FRICTION, RAY_FILTER_ALL, SableWorld, TERRAIN_SECTION};

/// Workstream marker kept for the workspace dashboard.
pub const WORKSTREAM: &str = "sable";
