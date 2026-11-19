//! Determinism: replay each scenario in two fresh worlds and compare the
//! serialised [`WorldSnapshot`](cogtopia_physics_api::WorldSnapshot) exactly.
//!
//! The comparison is on the **full JSON string**, not on a tolerance. Rapier is
//! compiled with `enhanced-determinism`, Sable keeps bodies in a `BTreeMap` and
//! every force in these scenarios is a pure function of the restored state and
//! the step index, so the two strings must match byte for byte.

use crate::TestkitError;
use crate::report::{DeterminismEntry, DeterminismReport, SCHEMA_VERSION};

/// Steps used by the hovercraft determinism replay: the full 10 s scenario.
pub const HOVERCRAFT_STEPS: usize = crate::hovercraft::SCENARIO_STEPS;

/// Builds the `determinism.json` report.
pub fn build_report() -> Result<DeterminismReport, TestkitError> {
    let scenarios = vec![
        crate::hovercraft::determinism_entry(HOVERCRAFT_STEPS)?,
        crate::rover::determinism_entry()?,
    ];
    let passed = scenarios.iter().all(|entry| entry.byte_identical);
    Ok(DeterminismReport {
        schema: SCHEMA_VERSION,
        scenarios,
        passed,
    })
}

/// Convenience: the two determinism entries without the wrapper.
pub fn entries() -> Result<Vec<DeterminismEntry>, TestkitError> {
    Ok(vec![
        crate::hovercraft::determinism_entry(HOVERCRAFT_STEPS)?,
        crate::rover::determinism_entry()?,
    ])
}
