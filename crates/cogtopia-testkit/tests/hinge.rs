//! `hinge_servo` scenario tests.
//!
//! These tests are the acceptance criteria of the `HingeMotor` workstream on a
//! real Sable world: target tracking, static sag under gravity, torque
//! saturation, snapshot continuation and byte-for-byte determinism.

use cogtopia_testkit::MAX_BODY_DISTANCE_M;
use cogtopia_testkit::hinge::{
    ANGLE_TOLERANCE_RAD, CLAMP_MAX_ABS_ANGLE_RAD, CLAMP_MAX_TORQUE_NM,
    CLAMP_MIN_UNREACHED_ERROR_RAD, HingeRig, HingeSettings, SAG_SOFT_STIFFNESS_1_S2,
    SAG_STIFFNESS_1_S2, SCENARIO_STEPS, SETTLED_STEP_MAX, TARGET_ANGLE_RAD, build_report,
    clamp_measurement, determinism_entry, evaluate, sag_measurement, snapshot_continuation,
};

#[test]
fn hinge_arm_reaches_and_holds_the_target() {
    let mut rig = HingeRig::floating(HingeSettings::default()).expect("spawn hinge rig");
    let result = rig.run_steps(SCENARIO_STEPS, 10);
    let summary = &result.summary;

    assert!(
        summary.max_abs_error_last_window_rad < ANGLE_TOLERANCE_RAD,
        "last-120-step error {} rad, target {} rad",
        summary.max_abs_error_last_window_rad,
        TARGET_ANGLE_RAD
    );
    assert!(
        (summary.final_angle_rad - TARGET_ANGLE_RAD).abs() < ANGLE_TOLERANCE_RAD,
        "final angle {} rad",
        summary.final_angle_rad
    );
    assert!(
        summary.settled_step <= SETTLED_STEP_MAX,
        "settled at step {} (limit {})",
        summary.settled_step,
        SETTLED_STEP_MAX
    );
    assert!(
        summary.base_min_angle_rad < -0.05,
        "the 18 t base must take the motor reaction, minimum angle {} rad",
        summary.base_min_angle_rad
    );
    assert_eq!(summary.non_finite_observations, 0);
    assert!(summary.max_body_distance_m < MAX_BODY_DISTANCE_M);
    assert!(rig.all_states_finite());
    assert!(!result.samples.is_empty());

    for sample in &result.samples {
        assert!(
            sample.angle_rad.is_finite(),
            "angle at step {}",
            sample.step
        );
        assert!(
            sample.angular_speed_rad_s.is_finite(),
            "speed at step {}",
            sample.step
        );
        assert!(
            sample.base_angle_rad.is_finite(),
            "base angle at step {}",
            sample.step
        );
        assert!(
            sample.anchor_separation_m.is_finite(),
            "anchor separation at step {}",
            sample.step
        );
    }
}

#[test]
fn hinge_static_sag_shrinks_with_stiffness() {
    let stiff = sag_measurement(SAG_STIFFNESS_1_S2).expect("stiff sag run");
    let soft = sag_measurement(SAG_SOFT_STIFFNESS_1_S2).expect("soft sag run");

    assert!(
        stiff.measured_sag_rad.is_finite() && soft.measured_sag_rad.is_finite(),
        "non-finite sag: {} / {}",
        stiff.measured_sag_rad,
        soft.measured_sag_rad
    );
    assert!(
        stiff.measured_sag_rad > 0.0,
        "a hanging arm must have a positive sag, got {}",
        stiff.measured_sag_rad
    );
    assert!(
        stiff.measured_sag_rad < soft.measured_sag_rad,
        "sag at k=1600 ({}) must be below sag at k=400 ({})",
        stiff.measured_sag_rad,
        soft.measured_sag_rad
    );
    assert!(
        stiff.measured_sag_rad < 0.5 * soft.measured_sag_rad,
        "the 4x stiffness ratio must shrink the sag by more than 2x: {} vs {}",
        stiff.measured_sag_rad,
        soft.measured_sag_rad
    );
    // The model prediction is the acceptance reference, not a tuned constant.
    assert!(
        (stiff.measured_sag_rad - stiff.predicted_sag_rad).abs() < 0.01,
        "measured sag {} rad vs predicted {} rad",
        stiff.measured_sag_rad,
        stiff.predicted_sag_rad
    );
    assert_eq!(
        stiff.non_finite_observations + soft.non_finite_observations,
        0
    );
}

#[test]
fn hinge_torque_clamp_keeps_the_arm_short_of_target() {
    let clamp = clamp_measurement().expect("clamp run");

    assert!(
        clamp.required_torque_nm > CLAMP_MAX_TORQUE_NM * 1000.0,
        "the unclamped demand {} N·m should saturate a {} N·m cap",
        clamp.required_torque_nm,
        CLAMP_MAX_TORQUE_NM
    );
    assert!(!clamp.reached, "a 1 N·m cap cannot reach 0.5 rad");
    assert!(
        (clamp.final_angle_rad - TARGET_ANGLE_RAD).abs() > CLAMP_MIN_UNREACHED_ERROR_RAD,
        "clamped final angle {} rad is too close to the target",
        clamp.final_angle_rad
    );
    assert!(
        clamp.max_abs_angle_rad < CLAMP_MAX_ABS_ANGLE_RAD,
        "clamped angle left the bound: {} rad",
        clamp.max_abs_angle_rad
    );
    assert!(
        clamp.final_relative_speed_rad_s.is_finite(),
        "clamped speed is not finite"
    );
    assert_eq!(clamp.non_finite_observations, 0);
}

#[test]
fn hinge_snapshot_continuation_stays_within_tolerance() {
    let report = snapshot_continuation().expect("snapshot continuation runs");

    assert!(
        report.passed,
        "snapshot checks failed: {:?} (bodies: {:?})",
        report.checks, report.bodies
    );
    assert_eq!(report.bodies.len(), 2);
    assert!(
        report.angle_error_rad < 0.05,
        "hinge angle error {} rad",
        report.angle_error_rad
    );
    for body in &report.bodies {
        assert!(
            body.position_error_m < 0.01,
            "{} position error {} m",
            body.body,
            body.position_error_m
        );
        assert!(
            body.velocity_error_m_s < 0.05,
            "{} velocity error {} m/s",
            body.body,
            body.velocity_error_m_s
        );
    }
}

#[test]
fn hinge_is_byte_identical_across_two_worlds() {
    let entry = determinism_entry().expect("determinism replay runs");

    assert!(
        entry.byte_identical,
        "hinge snapshots differ: {} vs {} bytes, hashes {} vs {}",
        entry.first_bytes, entry.second_bytes, entry.first_fnv1a64, entry.second_fnv1a64
    );
    assert_eq!(entry.first_fnv1a64, entry.second_fnv1a64);
    assert_eq!(entry.first_steps, entry.second_steps);
}

#[test]
fn hinge_report_passes_every_check() {
    let report = build_report().expect("hinge report builds");

    assert_eq!(report.scenario, "hinge");
    assert!(
        report.verdict.passed,
        "failed checks: {:?}",
        report.verdict.failed
    );
    assert_eq!(
        report.verdict.passed,
        report.checks.iter().all(|check| check.passed)
    );
    assert_eq!(report.samples.len(), SCENARIO_STEPS / 10 + 1);
    assert!(report.checks.len() >= 15, "{} checks", report.checks.len());
    assert!(report.sag.ratio > 3.0 && report.sag.ratio < 5.0);
    assert!(report.determinism.byte_identical);

    let json = serde_json::to_string(&report).expect("hinge JSON");
    let decoded: cogtopia_testkit::hinge::HingeReport =
        serde_json::from_str(&json).expect("hinge round-trip");
    assert_eq!(decoded, report);
}

#[test]
fn hinge_evaluate_flags_a_failed_servo() {
    let mut rig = HingeRig::floating(HingeSettings {
        target_angle_rad: TARGET_ANGLE_RAD,
        stiffness_1_s2: 0.0,
        damping_1_s: 0.0,
        max_torque_nm: 1.0,
    })
    .expect("spawn a disabled rig");
    let result = rig.run_steps(SCENARIO_STEPS, 0);
    let sag_stiff = sag_measurement(SAG_STIFFNESS_1_S2).expect("stiff sag");
    let sag_soft = sag_measurement(SAG_SOFT_STIFFNESS_1_S2).expect("soft sag");
    let sag = cogtopia_testkit::hinge::SagReport {
        stiff: sag_stiff,
        soft: sag_soft,
        ratio: 4.0,
    };
    let clamp = clamp_measurement().expect("clamp run");

    let checks = evaluate(&result.summary, &sag, &clamp);
    let failed: Vec<&str> = checks
        .iter()
        .filter(|check| !check.passed)
        .map(|check| check.name.as_str())
        .collect();
    assert!(
        failed.contains(&"angle_reaches_target"),
        "a zero-stiffness motor must fail target tracking, failed: {failed:?}"
    );
}
