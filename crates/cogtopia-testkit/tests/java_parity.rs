//! `java_parity` scenario tests.
//!
//! The oracle JSON is re-read from `tests/java-oracles/sable_runtime.json` and
//! compared bit for bit with the table embedded in the crate, so the replay
//! cannot drift from the Java measurements.

use std::sync::OnceLock;

use cogtopia_testkit::java_parity::{
    self, FREE_FALL_POSITION_TOLERANCE_M, FREE_FALL_VELOCITY_RELATIVE_TOLERANCE,
    JAVA_EXPLICIT_DAMPING, JAVA_FREE_FALL_SAMPLES, JAVA_FREE_FALL_SAMPLES_FNV1A64,
    JAVA_INTEGRATION_SUBSTEPS, JavaParityReport, LINEAR_IMPULSE_RELATIVE_TOLERANCE,
    RAPIER_MODEL_POSITION_TOLERANCE_M, REST_DRIFT_TOLERANCE_M, REST_POSITION_TOLERANCE_M,
};
use cogtopia_testkit::report;
use serde::Deserialize;

fn parity_report() -> &'static JavaParityReport {
    static CELL: OnceLock<JavaParityReport> = OnceLock::new();
    CELL.get_or_init(|| java_parity::build_report().expect("java parity report builds"))
}

#[derive(Deserialize)]
struct Oracle {
    scenarios: Scenarios,
}

#[derive(Deserialize)]
struct Scenarios {
    free_fall: FreeFall,
}

#[derive(Deserialize)]
struct FreeFall {
    samples: Vec<OracleSample>,
}

#[derive(Deserialize)]
struct OracleSample {
    tick2: u32,
    y: f64,
    vy: f64,
}

/// FNV-1a of the embedded samples, over `tick` (`u32` LE) then the `f64` bits
/// of `y` and `v_y` (`u64` LE) per sample.
fn embedded_free_fall_fnv1a64() -> u64 {
    let mut bytes = Vec::with_capacity(JAVA_FREE_FALL_SAMPLES.len() * 20);
    for sample in &JAVA_FREE_FALL_SAMPLES {
        bytes.extend_from_slice(&sample.tick.to_le_bytes());
        bytes.extend_from_slice(&sample.y_m.to_bits().to_le_bytes());
        bytes.extend_from_slice(&sample.vy_m_s.to_bits().to_le_bytes());
    }
    report::fnv1a64(&bytes)
}

#[test]
fn embedded_free_fall_samples_match_the_oracle_json() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/java-oracles/sable_runtime.json"
    );
    let json = match std::fs::read_to_string(path) {
        Ok(json) => json,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // The CT build node rsyncs only `crates/`, so the oracle file is
            // not there. The pinned checksum still catches a transcription
            // change to the embedded table.
            assert_eq!(
                embedded_free_fall_fnv1a64(),
                JAVA_FREE_FALL_SAMPLES_FNV1A64,
                "embedded free-fall table changed and no oracle JSON is available to verify it"
            );
            return;
        }
        Err(error) => panic!("read {path}: {error}"),
    };
    let oracle: Oracle = serde_json::from_str(&json).expect("parse sable_runtime.json");
    let samples = &oracle.scenarios.free_fall.samples;

    assert_eq!(
        samples.len(),
        JAVA_FREE_FALL_SAMPLES.len(),
        "oracle and embedded sample counts differ"
    );
    assert_eq!(
        embedded_free_fall_fnv1a64(),
        JAVA_FREE_FALL_SAMPLES_FNV1A64,
        "embedded table checksum is stale"
    );
    for (embedded, java) in JAVA_FREE_FALL_SAMPLES.iter().zip(samples) {
        assert_eq!(embedded.tick, java.tick2, "tick mismatch");
        assert_eq!(
            embedded.y_m.to_bits(),
            java.y.to_bits(),
            "y mismatch at tick {}: {} vs {}",
            java.tick2,
            embedded.y_m,
            java.y
        );
        assert_eq!(
            embedded.vy_m_s.to_bits(),
            java.vy.to_bits(),
            "vy mismatch at tick {}: {} vs {}",
            java.tick2,
            embedded.vy_m_s,
            java.vy
        );
    }
}

#[test]
fn free_fall_velocity_matches_java_and_position_residual_is_bounded() {
    let free_fall = java_parity::free_fall().expect("free fall runs");

    assert_eq!(free_fall.samples.len(), 25, "one sample per Java tick");
    assert_eq!(free_fall.position_tolerance_m, 0.005);
    assert_eq!(
        free_fall.velocity_relative_tolerance,
        FREE_FALL_VELOCITY_RELATIVE_TOLERANCE
    );

    // The mission's velocity criterion is met.
    assert!(
        free_fall.max_velocity_relative_error < FREE_FALL_VELOCITY_RELATIVE_TOLERANCE,
        "max velocity relative error {} > {}",
        free_fall.max_velocity_relative_error,
        FREE_FALL_VELOCITY_RELATIVE_TOLERANCE
    );
    for sample in &free_fall.samples {
        assert!(
            sample.position_error_m.is_finite() && sample.velocity_error_m_s.is_finite(),
            "non-finite error at tick {}",
            sample.java_tick
        );
    }

    // The mission's 5 mm position criterion is *not* met; the report says so
    // and the residual stays inside the documented integration budget.
    assert_eq!(
        free_fall.position_tolerance_m, FREE_FALL_POSITION_TOLERANCE_M,
        "the mission tolerance must not be loosened"
    );
    assert!(
        free_fall.max_position_error_m > FREE_FALL_POSITION_TOLERANCE_M,
        "residual unexpectedly below 5 mm: {} m; update the report and the workstream note",
        free_fall.max_position_error_m
    );
    assert!(
        free_fall.max_position_error_m < 0.15,
        "position residual {} m exceeds the documented 0.15 m budget",
        free_fall.max_position_error_m
    );
    assert!(
        free_fall.max_position_error_relative_to_drop < 0.005,
        "relative position residual {} exceeds 0.5 % of the drop",
        free_fall.max_position_error_relative_to_drop
    );

    // Our own trajectory is explained by the shipped recurrence.
    assert_eq!(free_fall.rapier_model.substeps_per_step, 4);
    assert_eq!(free_fall.integration.substeps, JAVA_INTEGRATION_SUBSTEPS);
    assert_eq!(
        free_fall.integration.explicit_damping,
        JAVA_EXPLICIT_DAMPING
    );
    assert_eq!(
        free_fall.rapier_model.outer_substeps,
        JAVA_INTEGRATION_SUBSTEPS
    );
    assert!(
        free_fall.rapier_model.max_position_error_m < RAPIER_MODEL_POSITION_TOLERANCE_M,
        "Rapier recurrence does not explain the Rust trajectory: {} m",
        free_fall.rapier_model.max_position_error_m
    );
    assert!(
        free_fall
            .rapier_model
            .checks
            .iter()
            .all(|check| check.passed),
        "Rapier recurrence checks failed: {:?}",
        free_fall.rapier_model.checks
    );
}

#[test]
fn linear_impulse_matches_the_java_delta_v() {
    let impulse = java_parity::linear_impulse().expect("linear impulse runs");

    assert_eq!(impulse.block_count, 49);
    assert!(
        (impulse.mass_units - 98.0).abs() < 1e-9,
        "mass units {}",
        impulse.mass_units
    );
    assert!(
        (impulse.mass_kg - 98.0).abs() < 1e-4,
        "platform mass {} kg",
        impulse.mass_kg
    );
    assert!(
        impulse.relative_error < LINEAR_IMPULSE_RELATIVE_TOLERANCE,
        "delta-v relative error {} > {}",
        impulse.relative_error,
        LINEAR_IMPULSE_RELATIVE_TOLERANCE
    );
    assert_eq!(
        impulse.damping_applied_to_impulse, !JAVA_EXPLICIT_DAMPING,
        "the damping order decides whether this tick's impulse is damped"
    );
    assert!(
        (impulse.measured_delta_v_m_s - impulse.expected_delta_v_m_s).abs() < 1e-6,
        "measured {} does not follow the profile expectation {}",
        impulse.measured_delta_v_m_s,
        impulse.expected_delta_v_m_s
    );
    assert!(impulse.checks.iter().all(|check| check.passed));
}

#[test]
fn inertia_and_centre_of_mass_match_the_cube_model() {
    let inertia = java_parity::inertia_and_com().expect("inertia runs");

    assert_eq!(inertia.block_count, 49);
    assert!(
        inertia.max_inertia_relative_error < 0.001,
        "inertia relative error {}",
        inertia.max_inertia_relative_error
    );
    assert!(
        inertia.com_error_m < 0.001,
        "platform COM error {} m",
        inertia.com_error_m
    );
    assert!(
        inertia.asymmetric_com_error_m < 0.001,
        "asymmetric COM error {} m",
        inertia.asymmetric_com_error_m
    );
    assert!(
        (inertia.asymmetric_mass_kg - 8.0).abs() < 0.01,
        "asymmetric mass {} kg",
        inertia.asymmetric_mass_kg
    );
    assert!(inertia.checks.iter().all(|check| check.passed));
}

#[test]
fn rest_on_terrain_matches_the_java_penetration_and_drift() {
    let rest = java_parity::rest_on_terrain().expect("rest runs");

    assert_eq!(rest.settled.java_tick, 20);
    assert_eq!(rest.after_600_ticks.java_tick, 600);
    assert_eq!(rest.non_finite_observations, 0, "non-finite rest state");
    assert!(
        rest.position_error_settled_m < REST_POSITION_TOLERANCE_M,
        "settled position error {} m",
        rest.position_error_settled_m
    );
    assert!(
        rest.position_error_600_ticks_m < REST_POSITION_TOLERANCE_M,
        "600-tick position error {} m",
        rest.position_error_600_ticks_m
    );
    assert!(
        rest.drift_600_ticks_m < REST_DRIFT_TOLERANCE_M,
        "600-tick drift {} m",
        rest.drift_600_ticks_m
    );
    assert!(
        rest.penetration_delta_m < REST_POSITION_TOLERANCE_M,
        "penetration delta {} m",
        rest.penetration_delta_m
    );
    assert!(
        rest.settled.y_m.is_finite() && rest.after_600_ticks.y_m.is_finite(),
        "non-finite rest sample"
    );
    assert!(
        rest.after_600_ticks.asleep,
        "the platform must settle to sleep"
    );
    assert!(rest.checks.iter().all(|check| check.passed));
}

#[test]
fn shipped_integration_profile_is_the_measured_optimum() {
    let free_fall = &parity_report().free_fall;
    let sweep = &free_fall.integration.substep_sweep;

    // One baseline row (shipped default) plus one row per supported substep.
    assert_eq!(sweep.len(), 1 + sable_core::MAX_SUBSTEPS as usize);
    let baseline = &sweep[0];
    assert!(!baseline.explicit_damping, "the baseline is the default");
    assert_eq!(baseline.substeps, 1);
    assert!(
        (baseline.max_position_error_m - 0.113_77).abs() < 0.001,
        "the default baseline moved: {} m",
        baseline.max_position_error_m
    );

    let explicit: Vec<_> = sweep.iter().filter(|row| row.explicit_damping).collect();
    assert_eq!(explicit.len(), sable_core::MAX_SUBSTEPS as usize);
    let best = explicit
        .iter()
        .min_by(|a, b| a.max_position_error_m.total_cmp(&b.max_position_error_m))
        .expect("at least one explicit candidate");
    assert_eq!(
        best.substeps, JAVA_INTEGRATION_SUBSTEPS,
        "the shipped substep count is not the measured optimum"
    );

    // Every extra substep is much worse: Rapier's symplectic position rule
    // converges to the continuous solution while Java sits below it.
    for row in &explicit {
        if row.substeps != JAVA_INTEGRATION_SUBSTEPS {
            assert!(
                row.max_position_error_m > best.max_position_error_m + 0.02,
                "substeps {} ({:.2} mm) is not clearly worse than {} ({:.2} mm)",
                row.substeps,
                row.max_position_error_m * 1000.0,
                best.substeps,
                best.max_position_error_m * 1000.0
            );
        }
    }

    // The profile does what it was added for: it removes the implicit damping
    // bias and halves the velocity residual.
    assert!(
        best.max_velocity_relative_error < 0.5 * baseline.max_velocity_relative_error,
        "explicit velocity residual {:.5} did not halve the implicit one {:.5}",
        best.max_velocity_relative_error,
        baseline.max_velocity_relative_error
    );

    // It does not fix the absolute position: the remaining term is Java's
    // non-symplectic position rule. The mission check stays failed and is not
    // loosened.
    assert!(
        best.max_position_error_m > baseline.max_position_error_m,
        "position unexpectedly improved to {:.2} mm; update the report",
        best.max_position_error_m * 1000.0
    );
    assert_eq!(
        free_fall.max_position_error_m, best.max_position_error_m,
        "the report must measure the shipped profile"
    );
    assert!(free_fall.max_position_error_m > FREE_FALL_POSITION_TOLERANCE_M);
    assert_eq!(
        free_fall.position_tolerance_m, FREE_FALL_POSITION_TOLERANCE_M,
        "the mission tolerance must not be loosened"
    );
}

#[test]
fn explicit_profile_free_fall_is_deterministic() {
    let first = java_parity::free_fall_with(java_parity::JAVA_INTEGRATION).expect("first replay");
    let second = java_parity::free_fall_with(java_parity::JAVA_INTEGRATION).expect("second replay");
    assert_eq!(first.checks, second.checks);
    assert_eq!(first.samples.len(), second.samples.len());
    for (a, b) in first.samples.iter().zip(&second.samples) {
        assert_eq!(a.java_tick, b.java_tick);
        assert_eq!(a.rust_y_m.to_bits(), b.rust_y_m.to_bits());
        assert_eq!(a.rust_vy_m_s.to_bits(), b.rust_vy_m_s.to_bits());
    }
}

#[test]
fn report_round_trips_and_only_the_documented_check_may_fail() {
    let parity = parity_report();

    assert_eq!(parity.schema, report::SCHEMA_VERSION);
    assert_eq!(parity.scenario, "java_parity");
    assert_eq!(parity.free_fall.samples.len(), JAVA_FREE_FALL_SAMPLES.len());
    assert_eq!(parity.profiles.len(), 2);
    assert_eq!(
        parity.verdict.passed,
        parity.checks.iter().all(|check| check.passed)
    );
    assert_eq!(
        parity.verdict.passed,
        parity.verdict.failed.is_empty(),
        "verdict and failed list disagree"
    );

    // Only the absolute 5 mm free-fall position check may fail: every other
    // measurement reproduced the oracle. The residual is documented, not hidden.
    let unexpected: Vec<&String> = parity
        .verdict
        .failed
        .iter()
        .filter(|name| name.as_str() != "free_fall_position_max")
        .collect();
    assert!(
        unexpected.is_empty(),
        "unexpected failed checks: {unexpected:?}"
    );
    assert_eq!(
        parity.residual.position_check_passed,
        parity.free_fall.max_position_error_m < parity.free_fall.position_tolerance_m,
    );
    assert_eq!(
        parity.residual.velocity_check_passed,
        parity.free_fall.max_velocity_relative_error < parity.free_fall.velocity_relative_tolerance
    );

    let json = serde_json::to_string_pretty(parity).expect("serialize java-parity report");
    let decoded: JavaParityReport =
        serde_json::from_str(&json).expect("deserialize java-parity report");
    assert_eq!(&decoded, parity);

    let path = report::write_json(java_parity::REPORT_FILE, parity)
        .expect("write reports/testkit/java-parity.json");
    assert!(path.is_file(), "missing {}", path.display());
    assert!(
        path.to_string_lossy().contains("reports/testkit"),
        "report {} is outside reports/testkit",
        path.display()
    );
    let written: JavaParityReport =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read java-parity.json"))
            .expect("parse java-parity.json");
    assert_eq!(&written, parity);
}
