//! Report schema round-trip and file output.

use std::sync::OnceLock;

use cogtopia_testkit::hinge::HingeReport;
use cogtopia_testkit::hovercraft::HovercraftReport;
use cogtopia_testkit::report::{self, SCHEMA_VERSION};
use cogtopia_testkit::rover::RoverReport;
use cogtopia_testkit::{determinism, hinge, hovercraft, rover};

fn hovercraft_report() -> &'static HovercraftReport {
    static CELL: OnceLock<HovercraftReport> = OnceLock::new();
    CELL.get_or_init(|| hovercraft::build_report().expect("hovercraft report builds"))
}

fn rover_report() -> &'static RoverReport {
    static CELL: OnceLock<RoverReport> = OnceLock::new();
    CELL.get_or_init(|| rover::build_report().expect("rover report builds"))
}

fn hinge_report() -> &'static HingeReport {
    static CELL: OnceLock<HingeReport> = OnceLock::new();
    CELL.get_or_init(|| hinge::build_report().expect("hinge report builds"))
}

fn determinism_report() -> &'static report::DeterminismReport {
    static CELL: OnceLock<report::DeterminismReport> = OnceLock::new();
    CELL.get_or_init(|| determinism::build_report().expect("determinism report builds"))
}

#[test]
fn report_schema_round_trips() {
    let hovercraft = hovercraft_report();
    let rover = rover_report();
    let hinge = hinge_report();
    let determinism = determinism_report();

    assert_eq!(hovercraft.schema, SCHEMA_VERSION);
    assert_eq!(hovercraft.scenario, "hovercraft");
    assert!(hovercraft.samples.len() >= 60);
    assert!(hovercraft.checks.len() >= 5);
    assert_eq!(
        hovercraft.verdict.passed,
        hovercraft.checks.iter().all(|c| c.passed)
    );
    assert_eq!(
        hovercraft.verdict.passed,
        hovercraft.snapshot.passed && hovercraft.verdict.failed.is_empty()
    );

    assert_eq!(rover.schema, SCHEMA_VERSION);
    assert_eq!(rover.scenario, "rover");
    assert!(rover.samples.len() >= 30);
    assert!(rover.checks.len() >= 6);
    assert_eq!(rover.verdict.passed, rover.checks.iter().all(|c| c.passed));

    assert_eq!(hinge.schema, SCHEMA_VERSION);
    assert_eq!(hinge.scenario, "hinge");
    assert!(hinge.samples.len() >= 60);
    assert!(hinge.checks.len() >= 15);
    assert_eq!(hinge.verdict.passed, hinge.checks.iter().all(|c| c.passed));
    assert!(
        hinge.verdict.passed,
        "hinge failed: {:?}",
        hinge.verdict.failed
    );

    assert_eq!(determinism.schema, SCHEMA_VERSION);
    assert_eq!(determinism.scenarios.len(), 2);
    assert!(determinism.passed);
    assert!(
        determinism
            .scenarios
            .iter()
            .all(|entry| entry.byte_identical)
    );

    for (name, json) in [
        (
            "hovercraft",
            serde_json::to_string(hovercraft).expect("hovercraft JSON"),
        ),
        ("rover", serde_json::to_string(rover).expect("rover JSON")),
        ("hinge", serde_json::to_string(hinge).expect("hinge JSON")),
        (
            "determinism",
            serde_json::to_string(determinism).expect("determinism JSON"),
        ),
    ] {
        assert!(!json.is_empty(), "{name} JSON is empty");
        assert!(
            json.len() < 2_000_000,
            "{name} report is not small: {} bytes",
            json.len()
        );
    }

    let hovercraft_json = serde_json::to_string(hovercraft).expect("hovercraft JSON");
    let decoded: HovercraftReport =
        serde_json::from_str(&hovercraft_json).expect("hovercraft round-trip");
    assert_eq!(&decoded, hovercraft);

    let rover_json = serde_json::to_string(rover).expect("rover JSON");
    let decoded: RoverReport = serde_json::from_str(&rover_json).expect("rover round-trip");
    assert_eq!(&decoded, rover);

    let hinge_json = serde_json::to_string(hinge).expect("hinge JSON");
    let decoded: HingeReport = serde_json::from_str(&hinge_json).expect("hinge round-trip");
    assert_eq!(&decoded, hinge);

    let determinism_json = serde_json::to_string(determinism).expect("determinism JSON");
    let decoded: report::DeterminismReport =
        serde_json::from_str(&determinism_json).expect("determinism round-trip");
    assert_eq!(&decoded, determinism);
}

#[test]
fn report_files_are_written_to_reports_testkit() {
    let hovercraft_path =
        report::write_json("hovercraft.json", hovercraft_report()).expect("write hovercraft.json");
    let rover_path = report::write_json("rover.json", rover_report()).expect("write rover.json");
    let hinge_path = report::write_json("hinge.json", hinge_report()).expect("write hinge.json");
    let determinism_path = report::write_json("determinism.json", determinism_report())
        .expect("write determinism.json");

    for path in [
        &hovercraft_path,
        &rover_path,
        &hinge_path,
        &determinism_path,
    ] {
        assert!(path.is_file(), "missing report {}", path.display());
        assert!(
            path.to_string_lossy().contains("reports/testkit"),
            "report {} is outside reports/testkit",
            path.display()
        );
    }

    let decoded: HovercraftReport = serde_json::from_str(
        &std::fs::read_to_string(&hovercraft_path).expect("read hovercraft.json"),
    )
    .expect("parse hovercraft.json");
    assert_eq!(&decoded, hovercraft_report());

    let decoded: RoverReport =
        serde_json::from_str(&std::fs::read_to_string(&rover_path).expect("read rover.json"))
            .expect("parse rover.json");
    assert_eq!(&decoded, rover_report());

    let decoded: HingeReport =
        serde_json::from_str(&std::fs::read_to_string(&hinge_path).expect("read hinge.json"))
            .expect("parse hinge.json");
    assert_eq!(&decoded, hinge_report());

    let decoded: report::DeterminismReport = serde_json::from_str(
        &std::fs::read_to_string(&determinism_path).expect("read determinism.json"),
    )
    .expect("parse determinism.json");
    assert_eq!(&decoded, determinism_report());
}
