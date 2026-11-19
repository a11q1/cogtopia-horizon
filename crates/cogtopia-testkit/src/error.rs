//! Error type for the harness.
//!
//! Library code never unwraps on runtime input; spawn failures, invalid
//! vehicles, report I/O and JSON conversion all flow through this enum.

use cogtopia_physics_api::PhysicsError;
use offroad_core::VehicleError;

/// Anything the testkit can fail on while building or reporting a scenario.
#[derive(Debug)]
pub enum TestkitError {
    /// Sable rejected a body or a snapshot.
    Physics(PhysicsError),
    /// The Offroad vehicle description is invalid.
    Vehicle(VehicleError),
    /// A report could not be written.
    Io(std::io::Error),
    /// A report or snapshot could not be encoded.
    Json(serde_json::Error),
    /// An internal invariant of the harness was violated.
    Invariant(&'static str),
}

impl std::fmt::Display for TestkitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Physics(error) => write!(formatter, "physics error: {error}"),
            Self::Vehicle(error) => write!(formatter, "vehicle error: {error}"),
            Self::Io(error) => write!(formatter, "report I/O error: {error}"),
            Self::Json(error) => write!(formatter, "report JSON error: {error}"),
            Self::Invariant(reason) => write!(formatter, "testkit invariant: {reason}"),
        }
    }
}

impl std::error::Error for TestkitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Physics(error) => Some(error),
            Self::Vehicle(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Invariant(_) => None,
        }
    }
}

impl From<PhysicsError> for TestkitError {
    fn from(error: PhysicsError) -> Self {
        Self::Physics(error)
    }
}

impl From<VehicleError> for TestkitError {
    fn from(error: VehicleError) -> Self {
        Self::Vehicle(error)
    }
}

impl From<std::io::Error> for TestkitError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for TestkitError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
