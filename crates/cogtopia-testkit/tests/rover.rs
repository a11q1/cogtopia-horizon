//! `rover` scenario tests.

use cogtopia_testkit::MAX_BODY_DISTANCE_M;
use cogtopia_testkit::rover::{
    self, DISTANCE_MIN_M, DriveInput, FINAL_SPEED_MAX_M_S, RoverRun, SAMPLE_EVERY_STEPS,
    THROTTLE_STEPS, evaluate,
};

#[test]
fn rover_travels_and_stops() {
    let mut run = RoverRun::new().expect("spawn rover");
    let result = run.run_profile(SAMPLE_EVERY_STEPS);

    let checks = evaluate(&result.summary);
    let failed: Vec<_> = checks.iter().filter(|check| !check.passed).collect();
    assert!(
        failed.is_empty(),
        "rover failed contractual checks: {failed:?}\nsummary: {:?}",
        result.summary
    );

    assert!(
        result.summary.distance_m > DISTANCE_MIN_M,
        "distance {} m",
        result.summary.distance_m
    );
    assert!(
        result.summary.final_speed_m_s.abs() < FINAL_SPEED_MAX_M_S,
        "final speed {} m/s",
        result.summary.final_speed_m_s
    );
    assert!(
        result.summary.min_normal_force_n >= 0.0,
        "negative normal force {} N",
        result.summary.min_normal_force_n
    );
    assert_eq!(result.summary.non_finite_observations, 0);
    assert!(
        result.summary.max_normal_force_n > 0.0,
        "no wheel ever carried load"
    );
    assert!(
        result.summary.brake_steps > 0 && result.summary.brake_steps <= 600,
        "braking phase took {} steps",
        result.summary.brake_steps
    );
    assert!(result.summary.max_body_distance_m < MAX_BODY_DISTANCE_M);
    assert!(!result.samples.is_empty());
}

#[test]
fn rover_snapshot_continuation_stays_within_tolerance() {
    let report = rover::snapshot_continuation().expect("snapshot continuation runs");

    assert!(
        report.passed,
        "snapshot checks failed: {:?} (bodies: {:?})",
        report.checks, report.bodies
    );
    assert_eq!(report.bodies.len(), 1);
    let body = &report.bodies[0];
    assert!(
        body.position_error_m < 0.01,
        "chassis position error {} m",
        body.position_error_m
    );
    assert!(
        body.velocity_error_m_s < 0.05,
        "chassis velocity error {} m/s",
        body.velocity_error_m_s
    );
}

#[test]
fn rover_is_byte_identical_across_two_worlds() {
    let entry = rover::determinism_entry().expect("determinism replay runs");

    assert!(
        entry.byte_identical,
        "rover snapshots differ: {} vs {} bytes, hashes {} vs {}",
        entry.first_bytes, entry.second_bytes, entry.first_fnv1a64, entry.second_fnv1a64
    );
    assert_eq!(entry.first_fnv1a64, entry.second_fnv1a64);
    assert_eq!(entry.first_steps, entry.second_steps);
}

#[test]
fn rover_never_produces_nan() {
    let mut run = RoverRun::new().expect("spawn rover");
    let result = run.run_profile(SAMPLE_EVERY_STEPS);

    assert_eq!(
        result.summary.non_finite_observations, 0,
        "non-finite observation in the rover profile: {:?}",
        result.summary
    );
    assert!(run.all_states_finite(), "non-finite chassis state at rest");
    for sample in &result.samples {
        assert!(sample.x_m.is_finite(), "x at step {}", sample.step);
        assert!(sample.z_m.is_finite(), "z at step {}", sample.step);
        assert!(
            sample.distance_m.is_finite(),
            "distance at step {}",
            sample.step
        );
        assert!(
            sample.speed_m_s.is_finite(),
            "speed at step {}",
            sample.step
        );
        assert!(sample.engine_rpm.is_finite(), "rpm at step {}", sample.step);
        assert!(
            sample.min_normal_force_n.is_finite(),
            "normal force at step {}",
            sample.step
        );
    }
}

#[test]
fn rover_zero_throttle_fails_the_distance_threshold() {
    let mut run = RoverRun::new().expect("spawn rover");
    let idle = DriveInput {
        throttle: 0.0,
        gear: 1,
        ..DriveInput::default()
    };
    for _ in 0..THROTTLE_STEPS {
        assert_eq!(run.step_with(idle), 1);
    }

    assert!(run.all_states_finite(), "zero throttle produced NaN");
    assert!(
        run.distance_m() < DISTANCE_MIN_M,
        "zero throttle still travelled {} m; the threshold is not sensitive to drive torque",
        run.distance_m()
    );
}
