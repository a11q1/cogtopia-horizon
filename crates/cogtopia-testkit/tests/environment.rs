//! The environment is part of the contract, not an implementation detail.

use cogtopia_physics_api::Environment;
use cogtopia_testkit::{TEST_AIR_DENSITY, TEST_GRAVITY, TestEnvironment};
use glam::DVec3;

#[test]
fn test_environment_matches_the_frozen_contract() {
    let environment = TestEnvironment;

    assert_eq!(environment.gravity(), DVec3::new(0.0, -32.0, 0.0));
    assert_eq!(environment.gravity(), TEST_GRAVITY);
    assert_eq!(environment.air_density(DVec3::ZERO), 1.225);
    assert_eq!(
        environment.air_density(DVec3::new(1.0e6, -2.0e5, 3.0e4)),
        TEST_AIR_DENSITY
    );
    assert_eq!(environment.fluid(DVec3::ZERO), None);
    assert_eq!(environment.fluid(DVec3::new(0.0, -10.0, 0.0)), None);
}
