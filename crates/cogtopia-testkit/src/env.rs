//! The single [`Environment`] used by both scenarios.

use cogtopia_physics_api::{Environment, FluidSample};
use glam::DVec3;

/// Contract gravity: 32 m/s² downward, not 9.81.
pub const TEST_GRAVITY: DVec3 = DVec3::new(0.0, -32.0, 0.0);

/// Sea-level air density used by the aerodynamic model, in kg/m³.
pub const TEST_AIR_DENSITY: f64 = 1.225;

/// Air with no wind and no fluid anywhere.
///
/// This is the exact environment the scenario contract specifies: gravity
/// `(0, -32, 0)`, density 1.225, `fluid()` always `None`. Aeronautics' wind
/// extension is intentionally not used, so both scenarios run in still air.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TestEnvironment;

impl Environment for TestEnvironment {
    fn gravity(&self) -> DVec3 {
        TEST_GRAVITY
    }

    fn air_density(&self, _point: DVec3) -> f64 {
        TEST_AIR_DENSITY
    }

    fn fluid(&self, _point: DVec3) -> Option<FluidSample> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_matches_the_contract_values() {
        let env = TestEnvironment;
        assert_eq!(env.gravity(), DVec3::new(0.0, -32.0, 0.0));
        assert_eq!(env.air_density(DVec3::new(123.0, 456.0, -789.0)), 1.225);
        assert_eq!(env.fluid(DVec3::ZERO), None);
    }
}
