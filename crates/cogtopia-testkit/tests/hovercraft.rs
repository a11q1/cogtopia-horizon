//! `hovercraft` scenario tests.

use std::sync::OnceLock;

use cogtopia_physics_api::ForceSink;
use cogtopia_testkit::MAX_BODY_DISTANCE_M;
use cogtopia_testkit::hovercraft::{
    self, ALTITUDE_MIN_M, CARGO_GAP_MAX_M, CARGO_MASS_KG, CARGO_SIDE_M, CargoCollider,
    CargoColliderMeasurement, HovercraftRun, SAMPLE_EVERY_STEPS, SCENARIO_STEPS,
    VERTICAL_SPEED_MAX_M_S, evaluate,
};
use glam::DVec3;

fn cargo_collider_measurement() -> &'static CargoColliderMeasurement {
    static CELL: OnceLock<CargoColliderMeasurement> = OnceLock::new();
    CELL.get_or_init(|| {
        hovercraft::measure_cargo_collider_variants(SCENARIO_STEPS)
            .expect("cargo collider measurement runs")
    })
}

#[test]
fn hovercraft_reaches_and_holds_altitude() {
    let mut run = HovercraftRun::new().expect("spawn hovercraft");
    let result = run.run_profile(SCENARIO_STEPS, SAMPLE_EVERY_STEPS);

    let checks = evaluate(&result.summary);
    let failed: Vec<_> = checks.iter().filter(|check| !check.passed).collect();
    assert!(
        failed.is_empty(),
        "hovercraft failed contractual checks: {failed:?}\nsummary: {:?}",
        result.summary
    );

    assert!(
        result.summary.final_altitude_m > ALTITUDE_MIN_M,
        "final altitude {} m",
        result.summary.final_altitude_m
    );
    assert!(
        result.summary.max_abs_vertical_speed_last_window_m_s < VERTICAL_SPEED_MAX_M_S,
        "last-2s |v_y| {} m/s",
        result.summary.max_abs_vertical_speed_last_window_m_s
    );
    assert!(
        result.summary.max_cargo_gap_m < CARGO_GAP_MAX_M,
        "cargo gap {} m",
        result.summary.max_cargo_gap_m
    );
    assert_eq!(result.summary.non_finite_observations, 0);
    // Counter-rotating propellers cancel their reaction torque: the chassis
    // must stay level, not merely "close to level".
    assert_eq!(
        result.summary.max_tilt_deg, 0.0,
        "counter-rotation must cancel the reaction torque, max tilt {}°",
        result.summary.max_tilt_deg
    );
    assert!(
        result.samples.len() >= SCENARIO_STEPS / SAMPLE_EVERY_STEPS,
        "only {} samples",
        result.samples.len()
    );
}

#[test]
fn hovercraft_snapshot_continuation_stays_within_tolerance() {
    let report = hovercraft::snapshot_continuation().expect("snapshot continuation runs");

    assert!(
        report.passed,
        "snapshot checks failed: {:?} (bodies: {:?})",
        report.checks, report.bodies
    );
    assert_eq!(report.bodies.len(), 2, "chassis and cargo are compared");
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
fn hovercraft_is_byte_identical_across_two_worlds() {
    let entry = hovercraft::determinism_entry(SCENARIO_STEPS).expect("determinism replay runs");

    assert!(
        entry.byte_identical,
        "hovercraft snapshots differ: {} vs {} bytes, hashes {} vs {}",
        entry.first_bytes, entry.second_bytes, entry.first_fnv1a64, entry.second_fnv1a64
    );
    assert_eq!(entry.first_fnv1a64, entry.second_fnv1a64);
    assert_eq!(entry.first_steps, SCENARIO_STEPS);
    assert_eq!(entry.second_steps, SCENARIO_STEPS);
}

#[test]
fn hovercraft_never_produces_nan_or_escapes() {
    let mut run = HovercraftRun::new().expect("spawn hovercraft");

    for step in 0..SCENARIO_STEPS {
        assert_eq!(run.step(), 1, "step {step} must run one fixed step");
        assert!(run.all_states_finite(), "non-finite state at step {step}");
        assert!(
            run.max_body_distance_m() < MAX_BODY_DISTANCE_M,
            "body escaped at step {step}: {} m",
            run.max_body_distance_m()
        );

        let sample = run.sample();
        assert!(sample.altitude_m.is_finite(), "altitude at step {step}");
        assert!(
            sample.vertical_speed_m_s.is_finite(),
            "vertical speed at step {step}"
        );
        assert!(sample.cargo_gap_m.is_finite(), "cargo gap at step {step}");
        assert!(sample.tilt_deg.is_finite(), "tilt at step {step}");
    }
}

#[test]
fn hovercraft_zero_throttle_fails_the_altitude_threshold() {
    let mut run = HovercraftRun::new().expect("spawn hovercraft");
    for _ in 0..SCENARIO_STEPS {
        assert_eq!(run.step_with_throttle(0.0), 1);
    }

    assert!(run.all_states_finite(), "zero throttle produced NaN");
    assert!(
        run.chassis_altitude() < ALTITUDE_MIN_M,
        "zero throttle still reached {} m; the threshold is not sensitive to thrust",
        run.chassis_altitude()
    );
}

#[test]
fn hovercraft_inverted_propellers_fail_the_altitude_threshold() {
    // Wrong-axis negative control: the same controller and airframe, with the
    // propeller thrust axis pointing down instead of up.
    let mut run = HovercraftRun::new_with_axis(DVec3::NEG_Y).expect("spawn inverted hovercraft");
    run.run_steps(SCENARIO_STEPS);

    assert!(run.all_states_finite(), "inverted propellers produced NaN");
    assert!(
        run.chassis_altitude() < ALTITUDE_MIN_M,
        "downward thrust still reached {} m",
        run.chassis_altitude()
    );
    assert!(
        run.max_body_distance_m() < MAX_BODY_DISTANCE_M,
        "inverted hovercraft escaped to {} m",
        run.max_body_distance_m()
    );
}

#[test]
fn cargo_keeps_a_real_collider_on_a_filtered_layer() {
    let run = HovercraftRun::new().expect("spawn hovercraft");
    let blocks = run.world.body_blocks(run.cargo).expect("cargo blocks");
    assert_eq!(blocks.len(), 1, "the cargo collider is back");
    let block = &blocks[0];
    assert!(
        (block.volume() - CARGO_SIDE_M.powi(3)).abs() < 1e-12,
        "cargo collider volume {} m³",
        block.volume()
    );
    assert!(
        (block.mass() - CARGO_MASS_KG).abs() < 1e-9,
        "cargo collider mass {} kg",
        block.mass()
    );
    let state = run.world.state(run.cargo).expect("cargo state");
    assert!(
        (state.mass - CARGO_MASS_KG).abs() < 1e-6,
        "cargo body mass {} kg",
        state.mass
    );
    // The layer filter is the only reason this collider is harmless: it keeps
    // the collider but removes the pair.
    assert!(
        !hovercraft::chassis_groups().interacts_with(hovercraft::cargo_groups()),
        "chassis and cargo layers must not interact"
    );

    let colliderless =
        HovercraftRun::new_with_cargo(CargoCollider::None).expect("spawn colliderless hovercraft");
    assert!(
        colliderless
            .world
            .body_blocks(colliderless.cargo)
            .expect("cargo blocks")
            .is_empty(),
        "the regression variant must keep the v0.1 collider-less body"
    );
}

#[test]
fn filtered_cargo_collider_keeps_the_trajectory_within_one_millimetre() {
    let measurement = cargo_collider_measurement();
    eprintln!(
        "cargo collider: none {:.1} µs/step, filtered {:.1} µs/step, unfiltered {:.1} µs/step; \
         max COM delta {:.3e} m, max altitude delta {:.3e} m, max gap delta {:.3e} m",
        measurement.no_collider_step_us,
        measurement.filtered_step_us,
        measurement.unfiltered_step_us,
        measurement.max_com_delta_m,
        measurement.max_altitude_delta_m,
        measurement.max_cargo_gap_delta_m,
    );
    assert!(
        measurement.max_com_delta_m < 0.001,
        "the cargo collider moved the COM by {} m (budget 1 mm)",
        measurement.max_com_delta_m
    );
    assert!(
        measurement.max_altitude_delta_m < 0.001,
        "the cargo collider moved the altitude by {} m (budget 1 mm)",
        measurement.max_altitude_delta_m
    );
    assert!(
        measurement.max_cargo_gap_delta_m < 0.001,
        "the cargo collider changed the anchor gap by {} m (budget 1 mm)",
        measurement.max_cargo_gap_delta_m
    );
}

#[test]
fn filtered_cargo_collider_restores_the_no_collider_step_cost() {
    let measurement = cargo_collider_measurement();
    assert_eq!(measurement.steps, SCENARIO_STEPS);
    // Generous, machine-independent bound: the no-collider baseline is
    // ~0.2 ms/step in debug, the unfiltered pair ~3 ms/step. One millisecond
    // leaves a wide margin for a busy machine while still failing if the
    // speculative pair comes back.
    assert!(
        measurement.filtered_step_us < 1_000.0,
        "filtered cargo costs {} µs/step (budget 1000)",
        measurement.filtered_step_us
    );
    assert!(
        measurement.filtered_step_us < measurement.unfiltered_step_us,
        "filtered {} µs/step must beat unfiltered {} µs/step",
        measurement.filtered_step_us,
        measurement.unfiltered_step_us
    );
    assert!(
        measurement.unfiltered_step_us > 2.0 * measurement.filtered_step_us,
        "the removed contact pair must dominate: filtered {} µs, unfiltered {} µs",
        measurement.filtered_step_us,
        measurement.unfiltered_step_us
    );
    assert!(
        measurement.filtered_step_us <= 2.0 * measurement.no_collider_step_us + 250.0,
        "filtered {} µs/step must stay near the no-collider {} µs/step",
        measurement.filtered_step_us,
        measurement.no_collider_step_us
    );
}

#[test]
fn propeller_json_without_spin_still_deserialises() {
    // `Propeller` gained `spin`; old scenes must keep loading with +1.
    let legacy = r#"{
        "local_position": [0.0, 0.0, 0.0],
        "axis": [0.0, 1.0, 0.0],
        "radius": 0.75,
        "max_rpm": 6000.0,
        "thrust_coeff": 0.1,
        "torque_coeff": 0.002
    }"#;
    let propeller: aeronautics_core::Propeller =
        serde_json::from_str(legacy).expect("legacy propeller JSON");
    assert_eq!(propeller.spin, 1.0);
    let round_trip = serde_json::to_string(&propeller).expect("serialise propeller");
    let decoded: aeronautics_core::Propeller =
        serde_json::from_str(&round_trip).expect("round-trip propeller");
    assert_eq!(decoded, propeller);
}
