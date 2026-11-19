//! JSON report schema, check helpers and file writers.
//!
//! Reports are deliberately small: samples every ten steps, scalar fields and
//! no embedded world snapshots. A scenario report carries its input constants,
//! thresholds, samples, measured summary and a per-check verdict.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use cogtopia_physics_api::Environment;
use glam::DVec3;

use crate::TestkitError;
use crate::env::{TEST_AIR_DENSITY, TestEnvironment};

/// Version of the report schema. Bumped when a field changes meaning.
pub const SCHEMA_VERSION: u32 = 1;

/// Comparison performed by a [`Check`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckOp {
    /// `measured > limit`
    Gt,
    /// `measured >= limit`
    Ge,
    /// `measured < limit`
    Lt,
    /// `measured <= limit`
    Le,
}

impl CheckOp {
    /// Evaluates `measured op limit`. A `NaN` measurement always fails.
    pub fn evaluate(self, measured: f64, limit: f64) -> bool {
        match self {
            Self::Gt => measured > limit,
            Self::Ge => measured >= limit,
            Self::Lt => measured < limit,
            Self::Le => measured <= limit,
        }
    }
}

/// One threshold check with its measured value and verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// Stable machine-readable name.
    pub name: String,
    /// Measured value, in the unit named by the threshold section.
    pub measured: f64,
    /// Comparison to apply.
    pub op: CheckOp,
    /// Contractual limit.
    pub limit: f64,
    /// Result of the comparison; stored so a reader does not re-implement it.
    pub passed: bool,
}

impl Check {
    /// Builds a check and evaluates it immediately.
    pub fn new(name: impl Into<String>, measured: f64, op: CheckOp, limit: f64) -> Self {
        Self {
            name: name.into(),
            measured,
            op,
            limit,
            passed: op.evaluate(measured, limit),
        }
    }
}

/// Aggregate verdict of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    /// True when every check passed.
    pub passed: bool,
    /// Names of the failed checks, in report order.
    pub failed: Vec<String>,
}

impl Verdict {
    /// Collects the failed checks.
    pub fn from_checks(checks: &[Check]) -> Self {
        let failed: Vec<String> = checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| check.name.clone())
            .collect();
        Self {
            passed: failed.is_empty(),
            failed,
        }
    }
}

/// The environment actually used by the scenarios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentReport {
    /// Gravity vector in m/s².
    pub gravity_m_s2: [f64; 3],
    /// Air density in kg/m³.
    pub air_density_kg_m3: f64,
    /// Whether any point reports a fluid. The contract requires `false`.
    pub fluid: bool,
}

impl EnvironmentReport {
    /// Samples the real [`TestEnvironment`].
    pub fn new() -> Self {
        let environment = TestEnvironment;
        Self {
            gravity_m_s2: environment.gravity().to_array(),
            air_density_kg_m3: TEST_AIR_DENSITY,
            fluid: environment.fluid(DVec3::ZERO).is_some(),
        }
    }
}

impl Default for EnvironmentReport {
    fn default() -> Self {
        Self::new()
    }
}

/// Position/velocity divergence of one body after a snapshot restore.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyDivergence {
    /// Body label used in the report (`chassis`, `cargo`).
    pub body: String,
    /// Distance between the uninterrupted and restored centres of mass, in m.
    pub position_error_m: f64,
    /// Norm of the linear-velocity difference, in m/s.
    pub velocity_error_m_s: f64,
}

/// Mid-run snapshot → JSON → restore → continue comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotCheckReport {
    /// Step at which the snapshot was taken.
    pub step: usize,
    /// Size of the serialised snapshot in bytes.
    pub json_bytes: usize,
    /// Per-body divergence after the same number of continuation steps.
    pub bodies: Vec<BodyDivergence>,
    /// Checks generated from the divergences.
    pub checks: Vec<Check>,
    /// True when every check passed.
    pub passed: bool,
    /// Why exact equality is not expected.
    pub note: String,
}

impl SnapshotCheckReport {
    /// Builds the position/velocity checks from `bodies`.
    ///
    /// The tolerance is passed in so the scenario threshold section and the
    /// checks cannot drift apart.
    pub fn new(
        step: usize,
        json_bytes: usize,
        bodies: Vec<BodyDivergence>,
        position_tolerance_m: f64,
        velocity_tolerance_m_s: f64,
        note: impl Into<String>,
    ) -> Self {
        let mut checks = Vec::with_capacity(bodies.len() * 2);
        for body in &bodies {
            checks.push(Check::new(
                format!("snapshot_position_{}", body.body),
                body.position_error_m,
                CheckOp::Lt,
                position_tolerance_m,
            ));
            checks.push(Check::new(
                format!("snapshot_velocity_{}", body.body),
                body.velocity_error_m_s,
                CheckOp::Lt,
                velocity_tolerance_m_s,
            ));
        }
        let passed = checks.iter().all(|check| check.passed);
        Self {
            step,
            json_bytes,
            bodies,
            checks,
            passed,
            note: note.into(),
        }
    }
}

/// Configuration and observed range of the hovercraft altitude controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControllerReport {
    /// Target centre-of-mass altitude, in metres.
    pub target_altitude_m: f64,
    /// Proportional gain, in 1/s².
    pub kp_1_s2: f64,
    /// Derivative gain, in 1/s.
    pub kd_1_s: f64,
    /// Total suspended mass used by the feed-forward, in kg.
    pub total_mass_kg: f64,
    /// Lowest throttle commanded during the run.
    pub min_throttle: f64,
    /// Highest throttle commanded during the run.
    pub max_throttle: f64,
}

/// One scenario's byte-for-byte determinism result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeterminismEntry {
    /// Scenario name.
    pub scenario: String,
    /// Steps run by the first world.
    pub first_steps: usize,
    /// Steps run by the second world.
    pub second_steps: usize,
    /// FNV-1a 64-bit hash of the first serialised snapshot, hex.
    pub first_fnv1a64: String,
    /// FNV-1a 64-bit hash of the second serialised snapshot, hex.
    pub second_fnv1a64: String,
    /// Length of the first JSON string in bytes.
    pub first_bytes: usize,
    /// Length of the second JSON string in bytes.
    pub second_bytes: usize,
    /// Whether the two JSON strings are exactly equal.
    pub byte_identical: bool,
}

impl DeterminismEntry {
    /// Records a pair of serialised snapshots.
    pub fn new(
        scenario: impl Into<String>,
        first_steps: usize,
        second_steps: usize,
        first_json: &str,
        second_json: &str,
    ) -> Self {
        Self {
            scenario: scenario.into(),
            first_steps,
            second_steps,
            first_fnv1a64: format!("{:016x}", fnv1a64(first_json.as_bytes())),
            second_fnv1a64: format!("{:016x}", fnv1a64(second_json.as_bytes())),
            first_bytes: first_json.len(),
            second_bytes: second_json.len(),
            byte_identical: first_json == second_json,
        }
    }
}

/// Determinism report for both scenarios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeterminismReport {
    /// Report schema version.
    pub schema: u32,
    /// One entry per scenario.
    pub scenarios: Vec<DeterminismEntry>,
    /// True when every entry is byte-identical.
    pub passed: bool,
}

impl DeterminismReport {
    /// Builds the report and its aggregate verdict.
    pub fn new(scenarios: Vec<DeterminismEntry>) -> Self {
        let passed = scenarios.iter().all(|entry| entry.byte_identical);
        Self {
            schema: SCHEMA_VERSION,
            scenarios,
            passed,
        }
    }
}

/// FNV-1a 64-bit hash, used only to label a serialised snapshot in a report.
///
/// The actual verdict compares the full strings; the hash makes two long JSON
/// strings distinguishable in a one-line summary.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Directory the reports are written to: `reports/testkit/` relative to the
/// workspace root, computed from `CARGO_MANIFEST_DIR`.
///
/// A local Vault run therefore lands in
/// `<vault>/20-projects/cogtopia/horizon/reports/testkit/`.
pub fn reports_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reports/testkit")
}

/// Pretty-prints `report` as JSON and writes it to `reports/testkit/<file>`.
pub fn write_json<T: Serialize>(file: &str, report: &T) -> Result<PathBuf, TestkitError> {
    let directory = reports_dir();
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(file);
    let json = serde_json::to_string_pretty(report)?;
    std::fs::write(&path, json)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_follow_their_operator() {
        assert!(Check::new("a", 4.0, CheckOp::Gt, 3.0).passed);
        assert!(!Check::new("a", 3.0, CheckOp::Gt, 3.0).passed);
        assert!(Check::new("b", 3.0, CheckOp::Ge, 3.0).passed);
        assert!(Check::new("c", 2.0, CheckOp::Lt, 3.0).passed);
        assert!(!Check::new("d", f64::NAN, CheckOp::Lt, 3.0).passed);
    }

    #[test]
    fn verdict_lists_failed_checks() {
        let checks = vec![
            Check::new("passes", 1.0, CheckOp::Lt, 2.0),
            Check::new("fails", 3.0, CheckOp::Lt, 2.0),
        ];
        let verdict = Verdict::from_checks(&checks);
        assert!(!verdict.passed);
        assert_eq!(verdict.failed, vec!["fails"]);
    }

    #[test]
    fn fnv1a64_matches_the_reference_value() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
