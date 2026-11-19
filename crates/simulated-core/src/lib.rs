//! Simulated 1.3.0 engine core.
//!
//! Scope: assemblies, attachment points, constraints, control inputs and the
//! adapter from Create contraptions to Sable bodies. No gameplay registration,
//! no Rapier, no Create types.
//!
//! # What this crate is
//!
//! A contraption in Simulated is an assembly: a set of blocks carried by one
//! rigid body, plus soft constraints that tie that body to other bodies. Sable
//! owns the rigid-body integration and collisions; this crate owns the
//! geometry of the assembly (which block faces are free, where the attachment
//! points are, how much it weighs) and the constraint impulses that hold parts
//! together. Constraints are solved as forces through
//! [`cogtopia_physics_api::ForceSink`], so no physics backend joint API is
//! required and the solver can be replayed in tests without Rapier.
//!
//! # Units and frames
//!
//! One block is one metre, time is seconds, mass is kilograms. Body-local
//! anchors are expressed in the body frame defined by
//! [`BodyState::translation`] and [`BodyState::rotation`]. `translation` is the
//! frame origin, which need not be the centre of mass; the solver measures lever
//! arms from [`ForceSink::centre_of_mass`] and falls back to `translation` when
//! the sink does not distinguish them. The assembly plan is expressed relative to
//! an integer `origin` block so that large Earth coordinates stay exact until
//! the body is spawned.
//!
//! # Deliberate limits
//!
//! * No rigid-body integration: [`Assembly::step`] only calls the solver.
//! * No real solver joints: constraints are spring-damper impulses, documented
//!   in [`ConstraintSolver`].
//! * No persistence of bodies, only plans and constraints via serde.
//!
//! [`BodyState::translation`]: cogtopia_physics_api::BodyState::translation
//! [`BodyState::rotation`]: cogtopia_physics_api::BodyState::rotation
//! [`ForceSink::centre_of_mass`]: cogtopia_physics_api::ForceSink::centre_of_mass

#![forbid(unsafe_code)]

mod assembly;
mod constraint;
mod control;
mod motor;
mod plan;
mod solver;
mod source;

pub use assembly::Assembly;
pub use constraint::{ConstraintId, ConstraintKind, ConstraintSpec};
pub use control::{ControlState, clamp_signed, clamp_unit};
pub use motor::{DEFAULT_MOTOR_MAX_TORQUE, HingeMotor, signed_twist};
pub use plan::{
    AssemblyPlan, AttachmentPoint, BlockPlacement, DEFAULT_BLOCK_DENSITY, FACE_DIRECTIONS,
};
pub use solver::{
    ConstraintSolver, DEFAULT_DAMPING, DEFAULT_MAX_ITERATIONS, DEFAULT_RADIUS_OF_GYRATION,
    DEFAULT_STIFFNESS, MAX_CORRECTION_VELOCITY, POSITION_SLOP, SIMULATED_SWIVEL_DAMPING,
    SIMULATED_SWIVEL_STIFFNESS, SolveStats,
};
pub use source::{ContraptionSource, SimpleContraption};

/// Workstream marker kept for the workspace audit.
pub const WORKSTREAM: &str = "simulated";
