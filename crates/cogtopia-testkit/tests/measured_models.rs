//! Measured-model tests: sail-propeller thrust and viscous tyre drag on a real
//! `SableWorld` in the measured Sable 2.0.3 profile.

use std::sync::OnceLock;

use cogtopia_testkit::measured::{
    self, SAIL_ACCELERATION_TOLERANCE, SAIL_BODY_MASS_KG, SAIL_SCENARIO_STEPS, SailThrustReport,
    VISCOUS_FINAL_SPEED_TOLERANCE, VISCOUS_INITIAL_SPEED_M_S, VISCOUS_LATERAL_TOLERANCE_M_S,
    VISCOUS_SCENARIO_STEPS, ViscousRollReport,
};
use cogtopia_testkit::measured::{TyreModel, ViscousRollRun};
use cogtopia_testkit::report::{self, CheckOp};

fn sail_report() -> &'static SailThrustReport {
    static CELL: OnceLock<SailThrustReport> = OnceLock::new();
    CELL.get_or_init(|| measured::build_sail_thrust_report().expect("sail thrust report builds"))
}

fn viscous_report() -> &'static ViscousRollReport {
    static CELL: OnceLock<ViscousRollReport> = OnceLock::new();
    CELL.get_or_init(|| measured::build_viscous_roll_report().expect("viscous roll report builds"))
}

#[test]
fn sail_propellers_reach_the_measured_thrust() {
    let mut run = measured::SailThrustRun::new(measured::SAIL_RPM).expect("spawn sail rig");
    let result = run.run_profile();
    let summary = &result.summary;

    // 4 × 353.41 N at 64 RPM and 49 sails, from the measured law.
    assert!(
        (summary.total_thrust_n - 1_413.64).abs() < 0.5,
        "total sail thrust {} N, expected 1413.64 N",
        summary.total_thrust_n
    );
    assert!(
        summary.measured_vertical_accel_m_s2 > 0.0,
        "sail rig did not accelerate upward: {} m/s²",
        summary.measured_vertical_accel_m_s2
    );
    assert!(
        summary.relative_acceleration_error < SAIL_ACCELERATION_TOLERANCE,
        "vertical acceleration {} m/s² vs expected {} m/s² ({:.2}% > {:.0}%)",
        summary.measured_vertical_accel_m_s2,
        summary.expected_vertical_accel_m_s2,
        summary.relative_acceleration_error * 100.0,
        SAIL_ACCELERATION_TOLERANCE * 100.0
    );
    // `4T/m − g` itself, not just the relative error.
    assert!(
        (summary.expected_vertical_accel_m_s2
            - (4.0 * 353.411_048_880_214 / SAIL_BODY_MASS_KG - 10.951))
            .abs()
            < 1e-6,
        "expected acceleration {} m/s²",
        summary.expected_vertical_accel_m_s2
    );
    assert_eq!(summary.steps, SAIL_SCENARIO_STEPS);
    assert_eq!(result.samples.len(), 13);
    assert_eq!(result.samples.first().map(|sample| sample.step), Some(0));
    assert_eq!(result.samples.last().map(|sample| sample.step), Some(60));
}

#[test]
fn sail_zero_rpm_is_the_gravity_negative_control() {
    let mut run = measured::SailThrustRun::new(0.0).expect("spawn sail rig");
    let result = run.run_profile();
    let summary = &result.summary;

    assert_eq!(summary.total_thrust_n, 0.0);
    assert!(
        summary.measured_vertical_accel_m_s2 < 0.0,
        "zero RPM did not fall: {} m/s²",
        summary.measured_vertical_accel_m_s2
    );
    assert!(
        (summary.measured_vertical_accel_m_s2 + 10.951).abs() < 1e-4,
        "zero RPM fell at {} m/s², expected −10.951 m/s²",
        summary.measured_vertical_accel_m_s2
    );
    assert!(
        summary.relative_acceleration_error < measured::SAIL_CONTROL_TOLERANCE,
        "control error {:.3}%",
        summary.relative_acceleration_error * 100.0
    );
    assert_eq!(summary.non_finite_observations, 0);
}

#[test]
fn sail_rig_stays_centred_level_and_finite() {
    let mut run = measured::SailThrustRun::new(measured::SAIL_RPM).expect("spawn sail rig");
    let result = run.run_profile();
    let summary = &result.summary;

    assert_eq!(summary.non_finite_observations, 0);
    assert!(
        summary.max_abs_x_m < measured::SAIL_MAX_HORIZONTAL_OFFSET_M,
        "x drifted to {} m",
        summary.max_abs_x_m
    );
    assert!(
        summary.max_abs_z_m < measured::SAIL_MAX_HORIZONTAL_OFFSET_M,
        "z drifted to {} m",
        summary.max_abs_z_m
    );
    assert!(
        summary.max_tilt_deg < measured::SAIL_MAX_TILT_DEG,
        "tilt reached {}°; the symmetric rig should not rotate",
        summary.max_tilt_deg
    );
    assert!(run.state_finite());
    for sample in &result.samples {
        assert!(sample.x_m.is_finite(), "x at step {}", sample.step);
        assert!(sample.altitude_m.is_finite(), "y at step {}", sample.step);
        assert!(sample.z_m.is_finite(), "z at step {}", sample.step);
        assert!(
            sample.vertical_speed_m_s.is_finite(),
            "v_y at step {}",
            sample.step
        );
        assert!(
            sample.upward_thrust_n.is_finite(),
            "thrust at step {}",
            sample.step
        );
    }
}

#[test]
fn sail_scenario_is_byte_identical_across_two_worlds() {
    let entry = measured::sail_determinism_entry().expect("sail determinism replay");

    assert!(
        entry.byte_identical,
        "sail snapshots differ: {} vs {} bytes, hashes {} vs {}",
        entry.first_bytes, entry.second_bytes, entry.first_fnv1a64, entry.second_fnv1a64
    );
    assert_eq!(entry.first_fnv1a64, entry.second_fnv1a64);
    assert_eq!(entry.first_steps, SAIL_SCENARIO_STEPS);
    assert_eq!(entry.second_steps, SAIL_SCENARIO_STEPS);
}

#[test]
fn viscous_tyres_match_the_measured_rolling_decay() {
    let mut run = ViscousRollRun::new().expect("spawn viscous rover");
    let result = run.run_profile(&TyreModel::measured());
    let summary = &result.summary;

    let exact = measured::viscous_exact_final_speed_m_s();
    let error = (summary.final_speed_m_s - exact).abs() / exact;
    assert!(
        error < VISCOUS_FINAL_SPEED_TOLERANCE,
        "final speed {} m/s vs exact {} m/s ({:.3}% > {:.0}%)",
        summary.final_speed_m_s,
        exact,
        error * 100.0,
        VISCOUS_FINAL_SPEED_TOLERANCE * 100.0
    );
    // The discrete 60-step prediction is `v₀·(1−λ·dt)^60`; the measured value
    // must sit on it, not merely inside the 2 % band.
    assert!(
        (summary.final_speed_m_s - measured::viscous_discrete_final_speed_m_s()).abs() < 1e-3,
        "final speed {} m/s vs discrete prediction {} m/s",
        summary.final_speed_m_s,
        measured::viscous_discrete_final_speed_m_s()
    );
    // The mission value for this scenario, after removing the bench.
    assert!(
        (summary.final_speed_m_s - 4.1209).abs() / 4.1209 < 0.02,
        "viscous final speed {} m/s is not 4.1209 ±2 %",
        summary.final_speed_m_s
    );
    assert!(
        summary.final_speed_m_s < 4.2,
        "viscous final speed {} m/s is not the measured decay",
        summary.final_speed_m_s
    );
    assert!(
        summary.initial_speed_m_s - summary.final_speed_m_s > 5.0,
        "speed dropped by only {} m/s",
        summary.initial_speed_m_s - summary.final_speed_m_s
    );
    assert_eq!(summary.steps, VISCOUS_SCENARIO_STEPS);
    assert_eq!(summary.non_finite_observations, 0);

    // No bench: the four measured springs carry the 98 kg platform. The final
    // mean compression must be the static sag m·g/(4k) = 0.0671 m.
    let static_compression = measured::viscous_static_compression_m();
    assert!(
        (static_compression - 0.0671).abs() < 1e-3,
        "static compression {static_compression} m, expected 0.0671 m"
    );
    let compression_error =
        (summary.mean_compression_m - static_compression).abs() / static_compression;
    assert!(
        compression_error < measured::VISCOUS_COMPRESSION_TOLERANCE,
        "run-mean compression {} m vs static {} m ({:.2}% > {:.0}%)",
        summary.mean_compression_m,
        static_compression,
        compression_error * 100.0,
        measured::VISCOUS_COMPRESSION_TOLERANCE * 100.0
    );

    assert_eq!(result.samples.len(), 13);
    assert_eq!(result.samples.first().map(|sample| sample.step), Some(0));
    assert_eq!(result.samples.last().map(|sample| sample.step), Some(60));
}

#[test]
fn viscous_tyres_stay_lateral_free_loaded_and_inside_travel() {
    let mut run = ViscousRollRun::new().expect("spawn viscous rover");
    let result = run.run_profile(&TyreModel::measured());
    let summary = &result.summary;

    assert_eq!(summary.min_contacts, 4, "a wheel lost the ground");
    assert_eq!(summary.max_contacts, 4);
    assert!(
        summary.max_abs_lateral_speed_m_s < VISCOUS_LATERAL_TOLERANCE_M_S,
        "lateral speed {} m/s",
        summary.max_abs_lateral_speed_m_s
    );
    assert!(
        summary.final_lateral_speed_m_s.abs() < VISCOUS_LATERAL_TOLERANCE_M_S,
        "final lateral speed {} m/s",
        summary.final_lateral_speed_m_s
    );
    assert!(
        summary.max_abs_ride_height_drift_m < measured::VISCOUS_MAX_RIDE_DRIFT_M,
        "ride height drifted {} m",
        summary.max_abs_ride_height_drift_m
    );
    assert!(
        summary.max_tilt_deg < measured::VISCOUS_MAX_TILT_DEG,
        "tilt reached {}°",
        summary.max_tilt_deg
    );
    assert_eq!(summary.non_finite_observations, 0);
    for sample in &result.samples {
        assert!(sample.speed_m_s.is_finite(), "speed at {}", sample.step);
        assert!(
            sample.lateral_speed_m_s.is_finite(),
            "lateral at {}",
            sample.step
        );
        if sample.step > 0 {
            assert_eq!(sample.contacts, 4, "contacts at step {}", sample.step);
            assert!(
                sample.max_compression_m > 0.0,
                "no compression at step {}",
                sample.step
            );
            assert!(
                sample.max_compression_m <= measured::VISCOUS_MAX_COMPRESSION_M,
                "compression {} m past the {:.4} m suspension at step {}",
                sample.max_compression_m,
                measured::VISCOUS_MAX_COMPRESSION_M,
                sample.step
            );
            assert!(
                sample.mean_compression_m > 0.0,
                "no mean compression at step {}",
                sample.step
            );
        }
    }
}

#[test]
fn coulomb_control_does_not_reproduce_the_measured_decay() {
    let mut viscous_run = ViscousRollRun::new().expect("spawn viscous rover");
    let viscous = viscous_run.run_profile(&TyreModel::measured());
    let mut coulomb_run = ViscousRollRun::new().expect("spawn Coulomb rover");
    let coulomb = coulomb_run.run_profile(&TyreModel::Coulomb);

    assert!(
        coulomb.summary.final_speed_m_s > measured::VISCOUS_COULOMB_MIN_FINAL_SPEED_M_S,
        "Coulomb control final speed {} m/s",
        coulomb.summary.final_speed_m_s
    );
    assert!(
        coulomb.summary.final_speed_m_s > viscous.summary.final_speed_m_s + 5.0,
        "Coulomb {} m/s vs viscous {} m/s: the model switch is not visible",
        coulomb.summary.final_speed_m_s,
        viscous.summary.final_speed_m_s
    );
    assert_eq!(coulomb.summary.non_finite_observations, 0);
    // The wheel built from the measured law has no Coulomb coefficient, so the
    // default model can only brake through rolling resistance.
    assert_eq!(coulomb_run.vehicle.wheels[0].friction, 0.0);
    // With the full 98 kg load on the tyres, the Coulomb default only loses
    // `0.015·Fz/m ≈ 0.16 m/s²` to rolling resistance: still nowhere near the
    // measured 0.88 s⁻¹ decay.
    assert!(
        (coulomb.summary.final_speed_m_s - VISCOUS_INITIAL_SPEED_M_S).abs() < 0.2,
        "Coulomb control barely decelerated: {} m/s",
        coulomb.summary.final_speed_m_s
    );
}

#[test]
fn measured_reports_are_written_and_round_trip() {
    let sail = sail_report();
    let viscous = viscous_report();

    assert_eq!(sail.schema, report::SCHEMA_VERSION);
    assert_eq!(sail.scenario, "sail_thrust");
    assert_eq!(sail.samples.len(), 13);
    assert_eq!(sail.checks.len(), 10);
    assert!(
        sail.verdict.passed,
        "sail checks failed: {:?}",
        sail.verdict.failed
    );
    assert_eq!(
        sail.verdict.passed,
        sail.checks.iter().all(|check| check.passed)
    );
    assert!(
        sail.checks.iter().any(|check| {
            check.name == "sail_vertical_acceleration_error" && check.op == CheckOp::Lt
        }),
        "the 5 % sail check is missing"
    );

    assert_eq!(viscous.schema, report::SCHEMA_VERSION);
    assert_eq!(viscous.scenario, "viscous_roll");
    assert_eq!(viscous.samples.len(), 13);
    assert_eq!(viscous.checks.len(), 11);
    assert!(
        viscous.verdict.passed,
        "viscous checks failed: {:?}",
        viscous.verdict.failed
    );
    assert_eq!(
        viscous.verdict.passed,
        viscous.checks.iter().all(|check| check.passed)
    );

    let sail_path = report::write_json("sail_thrust.json", sail).expect("write sail_thrust.json");
    let viscous_path =
        report::write_json("viscous_roll.json", viscous).expect("write viscous_roll.json");
    for path in [&sail_path, &viscous_path] {
        assert!(path.is_file(), "missing report {}", path.display());
        assert!(
            path.to_string_lossy().contains("reports/testkit"),
            "report {} is outside reports/testkit",
            path.display()
        );
    }

    let sail_decoded: SailThrustReport =
        serde_json::from_str(&std::fs::read_to_string(&sail_path).expect("read sail_thrust.json"))
            .expect("parse sail_thrust.json");
    assert_eq!(&sail_decoded, sail);

    let viscous_decoded: ViscousRollReport = serde_json::from_str(
        &std::fs::read_to_string(&viscous_path).expect("read viscous_roll.json"),
    )
    .expect("parse viscous_roll.json");
    assert_eq!(&viscous_decoded, viscous);

    let sail_json = serde_json::to_string(sail).expect("sail JSON");
    let viscous_json = serde_json::to_string(viscous).expect("viscous JSON");
    assert!(sail_json.len() < 1_000_000, "sail report is too large");
    assert!(
        viscous_json.len() < 1_000_000,
        "viscous report is too large"
    );
}
