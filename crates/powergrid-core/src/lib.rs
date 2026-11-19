// Copyright (c) 2026 Cogtopia contributors
// SPDX-License-Identifier: MIT

//! Power Grid DC circuit core for Horizon.
//!
//! Extracted from `create-horizon`'s
//! `mixins/create/engine/src/core/power_grid.rs` (MIT, same copyright holder).
//! This is the game-independent electrical layer: world topology, block entities,
//! persistence and rendering remain adapters, starting with the not-yet-extracted
//! `power_grid_world.rs`.
//!
//! # Model
//!
//! [`Circuit`] is a deterministic modified-nodal-analysis (MNA) solver for a
//! linear DC network. The unknowns are the voltage of every non-ground node
//! followed by one current per voltage source. Node [`NodeId::GROUND`] (index 0)
//! is the reference and is always present, so a fresh [`Circuit`] has one node.
//! Branches are stamped in insertion order and the linear system is solved by
//! Gaussian elimination with partial pivoting; the pivot search uses
//! [`f64::total_cmp`], so ties resolve the same way on every run and platform.
//!
//! Resistors are ideal conductances. A current source injects into its positive
//! terminal. A voltage source is an ideal source in series with an optional
//! resistance, which is the same MNA stamp as Power Grid's
//! `VoltageSourceCoupling`; [`Circuit::add_generator`] is the named adapter for a
//! generator's open-circuit voltage and winding resistance.
//!
//! # Sign conventions
//!
//! These follow Power Grid 0.5.5.x and are the part callers get wrong most
//! often:
//!
//! - [`Branch::CurrentSource`] `current` flows from `negative` to `positive`,
//!   i.e. a positive value **injects** current into the positive terminal.
//!   [`Solution::branch_current`] therefore reports `-current` for such a
//!   branch, because it is defined positive from positive to negative.
//! - A voltage-source solution current is positive from its positive terminal
//!   to its negative terminal *inside* the source. A generator delivering power
//!   usually has a negative value; [`Solution::delivered_current`] flips the sign
//!   for that reading.
//! - [`Solution::branch_power`] is the power absorbed by the branch. Negative
//!   values are delivered to the rest of the network.
//! - A node voltage is always relative to [`NodeId::GROUND`].
//!
//! # Bounds and failure modes
//!
//! [`MAX_NODES`] is a hard ceiling ([`CircuitError::TooManyNodes`]) so a
//! malformed save cannot request an unbounded matrix. Resistances must be finite
//! and greater than zero; series resistances must be finite and non-negative;
//! source values must be finite. A network without a unique solution — an
//! unanchored floating island, a current source with no return path, two ideal
//! sources fixing one node to different voltages — returns
//! [`CircuitError::SingularMatrix`] with the failing pivot instead of producing a
//! plausible-looking wrong answer.
//!
//! [`Circuit::with_g_min`] adds a small conductance from every non-ground node to
//! ground, the reference mod's `G_MIN` anchor for otherwise floating networks.
//! The core default is `0.0` (exact, no leakage); the world adapter uses
//! `1.0e-8`.
//!
//! # Transactional, repeatable solves
//!
//! All mutating calls validate their arguments *before* touching the circuit, so
//! a rejected branch leaves the network exactly as it was. [`Circuit::solve`]
//! borrows the circuit immutably, builds a private matrix and returns a new
//! [`Solution`]; a failed solve discards all partial work and does not mutate
//! anything. Solving the same circuit twice returns bit-identical values, which
//! is the property a world adapter's island rebuild and snapshot comparison
//! depend on.
//!
//! # Example
//!
//! ```
//! use powergrid_core::{Circuit, NodeId};
//!
//! let mut circuit = Circuit::new();
//! let supply = circuit.add_node()?;
//! let middle = circuit.add_node()?;
//! let source = circuit.add_voltage_source(supply, NodeId::GROUND, 5.0, 0.0)?;
//! circuit.add_resistor(supply, middle, 10.0)?;
//! circuit.add_resistor(middle, NodeId::GROUND, 20.0)?;
//!
//! let solved = circuit.solve()?;
//! // 5 V across 30 Ω draws 1/6 A; the middle tap sits at 5 · 20/30 V.
//! assert!((solved.delivered_current(source).unwrap() - 5.0 / 30.0).abs() < 1.0e-9);
//! assert!((solved.voltage(middle).unwrap() - 10.0 / 3.0).abs() < 1.0e-9);
//! # Ok::<(), powergrid_core::CircuitError>(())
//! ```

#![forbid(unsafe_code)]

pub mod world;

use std::fmt;

/// The reference mod bounds world networks before simulation. Keep a hard
/// ceiling here too so malformed saves cannot request an unbounded matrix.
pub const MAX_NODES: usize = 4096;
const DEFAULT_PIVOT_EPSILON: f64 = 1.0e-12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(usize);

impl NodeId {
    pub const GROUND: Self = Self(0);

    pub const fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BranchId(usize);

impl BranchId {
    pub const fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Branch {
    Resistor {
        positive: NodeId,
        negative: NodeId,
        resistance: f64,
    },
    /// `current` flows from `negative` to `positive`, matching
    /// Power Grid's `CurrentSourceWire` residual convention.
    CurrentSource {
        positive: NodeId,
        negative: NodeId,
        current: f64,
    },
    /// An ideal voltage source with an optional series resistance. `current`
    /// in a solution is oriented from `positive` to `negative`.
    VoltageSource {
        positive: NodeId,
        negative: NodeId,
        voltage: f64,
        series_resistance: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum CircuitError {
    InvalidNode(NodeId),
    TooManyNodes { requested: usize, maximum: usize },
    InvalidResistance(f64),
    NonFiniteValue(f64),
    SingularMatrix { pivot: usize },
}

impl fmt::Display for CircuitError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNode(node) => write!(output, "unknown circuit node {}", node.index()),
            Self::TooManyNodes { requested, maximum } => {
                write!(
                    output,
                    "circuit has {requested} nodes; maximum is {maximum}"
                )
            }
            Self::InvalidResistance(value) => {
                write!(
                    output,
                    "resistance must be finite and greater than zero, got {value}"
                )
            }
            Self::NonFiniteValue(value) => write!(output, "circuit value is not finite: {value}"),
            Self::SingularMatrix { pivot } => {
                write!(
                    output,
                    "circuit has no unique solution at matrix pivot {pivot}"
                )
            }
        }
    }
}

impl std::error::Error for CircuitError {}

#[derive(Clone, Debug)]
pub struct Circuit {
    node_count: usize,
    branches: Vec<Branch>,
    /// Small conductance from every non-ground node to ground. Power Grid uses
    /// this to anchor otherwise floating networks.
    g_min: f64,
    pivot_epsilon: f64,
}

impl Default for Circuit {
    fn default() -> Self {
        Self::new()
    }
}

impl Circuit {
    pub fn new() -> Self {
        Self {
            node_count: 1,
            branches: Vec::new(),
            g_min: 0.0,
            pivot_epsilon: DEFAULT_PIVOT_EPSILON,
        }
    }

    pub fn with_g_min(g_min: f64) -> Result<Self, CircuitError> {
        validate_non_negative(g_min)?;
        Ok(Self {
            g_min,
            ..Self::new()
        })
    }

    pub fn set_g_min(&mut self, g_min: f64) -> Result<(), CircuitError> {
        validate_non_negative(g_min)?;
        self.g_min = g_min;
        Ok(())
    }

    pub fn add_node(&mut self) -> Result<NodeId, CircuitError> {
        if self.node_count >= MAX_NODES {
            return Err(CircuitError::TooManyNodes {
                requested: self.node_count + 1,
                maximum: MAX_NODES,
            });
        }
        let node = NodeId(self.node_count);
        self.node_count += 1;
        Ok(node)
    }

    pub fn node_count(&self) -> usize {
        self.node_count
    }

    pub fn branches(&self) -> &[Branch] {
        &self.branches
    }

    pub fn add_resistor(
        &mut self,
        positive: NodeId,
        negative: NodeId,
        resistance: f64,
    ) -> Result<BranchId, CircuitError> {
        self.validate_pair(positive, negative)?;
        validate_resistance(resistance)?;
        Ok(self.push(Branch::Resistor {
            positive,
            negative,
            resistance,
        }))
    }

    pub fn add_current_source(
        &mut self,
        positive: NodeId,
        negative: NodeId,
        current: f64,
    ) -> Result<BranchId, CircuitError> {
        self.validate_pair(positive, negative)?;
        validate_finite(current)?;
        Ok(self.push(Branch::CurrentSource {
            positive,
            negative,
            current,
        }))
    }

    pub fn add_voltage_source(
        &mut self,
        positive: NodeId,
        negative: NodeId,
        voltage: f64,
        series_resistance: f64,
    ) -> Result<BranchId, CircuitError> {
        self.validate_pair(positive, negative)?;
        validate_finite(voltage)?;
        validate_non_negative(series_resistance)?;
        Ok(self.push(Branch::VoltageSource {
            positive,
            negative,
            voltage,
            series_resistance,
        }))
    }

    /// Explicit adapter entry for a Power Grid generator. Its open-circuit
    /// voltage and winding resistance use the same MNA stamp as the Java
    /// `VoltageSourceCoupling`.
    pub fn add_generator(
        &mut self,
        positive: NodeId,
        negative: NodeId,
        open_circuit_voltage: f64,
        winding_resistance: f64,
    ) -> Result<BranchId, CircuitError> {
        self.add_voltage_source(positive, negative, open_circuit_voltage, winding_resistance)
    }

    pub fn solve(&self) -> Result<Solution, CircuitError> {
        let voltage_sources = self
            .branches
            .iter()
            .filter(|branch| matches!(branch, Branch::VoltageSource { .. }))
            .count();
        let voltage_variables = self.node_count - 1;
        let size = voltage_variables + voltage_sources;
        if size == 0 {
            return Ok(Solution {
                node_voltages: vec![0.0],
                voltage_source_currents: Vec::new(),
                source_indices: vec![None; self.branches.len()],
                branches: self.branches.clone(),
            });
        }

        let mut matrix = vec![vec![0.0; size]; size];
        let mut rhs = vec![0.0; size];
        if self.g_min > 0.0 {
            for (index, row) in matrix.iter_mut().enumerate().take(voltage_variables) {
                row[index] += self.g_min;
            }
        }

        let mut source_indices = vec![None; self.branches.len()];
        let mut next_source = 0;
        for (branch_index, branch) in self.branches.iter().copied().enumerate() {
            match branch {
                Branch::Resistor {
                    positive,
                    negative,
                    resistance,
                } => stamp_conductance(&mut matrix, positive, negative, 1.0 / resistance),
                Branch::CurrentSource {
                    positive,
                    negative,
                    current,
                } => {
                    add_rhs(&mut rhs, positive, current);
                    add_rhs(&mut rhs, negative, -current);
                }
                Branch::VoltageSource {
                    positive,
                    negative,
                    voltage,
                    series_resistance,
                } => {
                    let source_index = next_source;
                    next_source += 1;
                    source_indices[branch_index] = Some(source_index);
                    let variable = voltage_variables + source_index;
                    stamp_incidence(&mut matrix, positive, variable, 1.0);
                    stamp_incidence(&mut matrix, negative, variable, -1.0);
                    if let Some(row) = node_variable(positive) {
                        matrix[variable][row] += 1.0;
                    }
                    if let Some(row) = node_variable(negative) {
                        matrix[variable][row] -= 1.0;
                    }
                    matrix[variable][variable] -= series_resistance;
                    rhs[variable] += voltage;
                }
            }
        }

        let state = solve_linear(matrix, rhs, self.pivot_epsilon)?;
        let mut node_voltages = Vec::with_capacity(self.node_count);
        node_voltages.push(0.0);
        node_voltages.extend_from_slice(&state[..voltage_variables]);
        Ok(Solution {
            node_voltages,
            voltage_source_currents: state[voltage_variables..].to_vec(),
            source_indices,
            branches: self.branches.clone(),
        })
    }

    fn validate_pair(&self, positive: NodeId, negative: NodeId) -> Result<(), CircuitError> {
        self.validate_node(positive)?;
        self.validate_node(negative)
    }

    fn validate_node(&self, node: NodeId) -> Result<(), CircuitError> {
        if node.index() < self.node_count {
            Ok(())
        } else {
            Err(CircuitError::InvalidNode(node))
        }
    }

    fn push(&mut self, branch: Branch) -> BranchId {
        let id = BranchId(self.branches.len());
        self.branches.push(branch);
        id
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    node_voltages: Vec<f64>,
    voltage_source_currents: Vec<f64>,
    source_indices: Vec<Option<usize>>,
    branches: Vec<Branch>,
}

impl Solution {
    pub fn voltage(&self, node: NodeId) -> Option<f64> {
        self.node_voltages.get(node.index()).copied()
    }

    pub fn potential_difference(&self, positive: NodeId, negative: NodeId) -> Option<f64> {
        Some(self.voltage(positive)? - self.voltage(negative)?)
    }

    /// Current through a voltage source, positive from its positive terminal
    /// to its negative terminal. A generator delivering power usually returns
    /// a negative value here.
    pub fn voltage_source_current(&self, branch: BranchId) -> Option<f64> {
        let source = *self.source_indices.get(branch.index())?;
        self.voltage_source_currents.get(source?).copied()
    }

    pub fn delivered_current(&self, branch: BranchId) -> Option<f64> {
        self.voltage_source_current(branch).map(|current| -current)
    }

    /// Current from the branch's positive terminal to its negative terminal.
    /// A positive current source injects in the opposite direction, matching
    /// the reference mod's residual convention.
    pub fn branch_current(&self, branch: BranchId) -> Option<f64> {
        match *self.branches.get(branch.index())? {
            Branch::Resistor {
                positive,
                negative,
                resistance,
            } => Some(self.potential_difference(positive, negative)? / resistance),
            Branch::CurrentSource { current, .. } => Some(-current),
            Branch::VoltageSource { .. } => self.voltage_source_current(branch),
        }
    }

    /// Signed power absorbed by the branch. Negative values are delivered to
    /// the rest of the network.
    pub fn branch_power(&self, branch: BranchId) -> Option<f64> {
        let branch_data = *self.branches.get(branch.index())?;
        let (positive, negative) = match branch_data {
            Branch::Resistor {
                positive, negative, ..
            }
            | Branch::CurrentSource {
                positive, negative, ..
            }
            | Branch::VoltageSource {
                positive, negative, ..
            } => (positive, negative),
        };
        Some(self.potential_difference(positive, negative)? * self.branch_current(branch)?)
    }
}

fn validate_finite(value: f64) -> Result<(), CircuitError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(CircuitError::NonFiniteValue(value))
    }
}

fn validate_non_negative(value: f64) -> Result<(), CircuitError> {
    validate_finite(value)?;
    if value >= 0.0 {
        Ok(())
    } else {
        Err(CircuitError::InvalidResistance(value))
    }
}

fn validate_resistance(value: f64) -> Result<(), CircuitError> {
    validate_finite(value)?;
    if value > 0.0 {
        Ok(())
    } else {
        Err(CircuitError::InvalidResistance(value))
    }
}

fn node_variable(node: NodeId) -> Option<usize> {
    (node != NodeId::GROUND).then(|| node.index() - 1)
}

fn add_rhs(rhs: &mut [f64], node: NodeId, value: f64) {
    if let Some(index) = node_variable(node) {
        rhs[index] += value;
    }
}

fn stamp_incidence(matrix: &mut [Vec<f64>], node: NodeId, variable: usize, value: f64) {
    if let Some(index) = node_variable(node) {
        matrix[index][variable] += value;
    }
}

fn stamp_conductance(
    matrix: &mut [Vec<f64>],
    positive: NodeId,
    negative: NodeId,
    conductance: f64,
) {
    let positive = node_variable(positive);
    let negative = node_variable(negative);
    if let Some(index) = positive {
        matrix[index][index] += conductance;
    }
    if let Some(index) = negative {
        matrix[index][index] += conductance;
    }
    if let (Some(positive), Some(negative)) = (positive, negative) {
        matrix[positive][negative] -= conductance;
        matrix[negative][positive] -= conductance;
    }
}

fn solve_linear(
    mut matrix: Vec<Vec<f64>>,
    mut rhs: Vec<f64>,
    epsilon: f64,
) -> Result<Vec<f64>, CircuitError> {
    let size = rhs.len();
    for pivot in 0..size {
        let best = (pivot..size)
            .max_by(|left, right| {
                matrix[*left][pivot]
                    .abs()
                    .total_cmp(&matrix[*right][pivot].abs())
            })
            .expect("pivot range is non-empty");
        if matrix[best][pivot].abs() <= epsilon {
            return Err(CircuitError::SingularMatrix { pivot });
        }
        if best != pivot {
            matrix.swap(best, pivot);
            rhs.swap(best, pivot);
        }

        for row in pivot + 1..size {
            let factor = matrix[row][pivot] / matrix[pivot][pivot];
            if factor == 0.0 {
                continue;
            }
            let (before, after) = matrix.split_at_mut(row);
            let target = &mut after[0];
            let pivot_row = &before[pivot];
            target[pivot] = 0.0;
            for (value, pivot_value) in target[pivot + 1..].iter_mut().zip(&pivot_row[pivot + 1..])
            {
                *value -= factor * pivot_value;
            }
            rhs[row] -= factor * rhs[pivot];
        }
    }

    let mut state = vec![0.0; size];
    for row in (0..size).rev() {
        let remainder = (row + 1..size)
            .map(|column| matrix[row][column] * state[column])
            .sum::<f64>();
        let diagonal = matrix[row][row];
        if diagonal.abs() <= epsilon {
            return Err(CircuitError::SingularMatrix { pivot: row });
        }
        state[row] = (rhs[row] - remainder) / diagonal;
        validate_finite(state[row])?;
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1.0e-8,
            "{actual} != {expected}"
        );
    }

    #[test]
    fn resistor_divider_matches_power_grid_reference() {
        let mut circuit = Circuit::new();
        let supply = circuit.add_node().unwrap();
        let middle = circuit.add_node().unwrap();
        let source = circuit
            .add_voltage_source(supply, NodeId::GROUND, 5.0, 0.0)
            .unwrap();
        circuit.add_resistor(supply, middle, 10.0).unwrap();
        circuit.add_resistor(middle, NodeId::GROUND, 20.0).unwrap();

        let solved = circuit.solve().unwrap();
        close(solved.voltage(middle).unwrap(), 5.0 * 20.0 / 30.0);
        close(solved.delivered_current(source).unwrap(), 5.0 / 30.0);
    }

    #[test]
    fn floating_source_uses_the_reference_g_min_anchor() {
        let mut circuit = Circuit::with_g_min(1.0e-8).unwrap();
        let positive = circuit.add_node().unwrap();
        let negative = circuit.add_node().unwrap();
        let source = circuit
            .add_voltage_source(positive, negative, 5.0, 1.0)
            .unwrap();
        circuit.add_resistor(positive, negative, 1.0).unwrap();

        let solved = circuit.solve().unwrap();
        close(
            solved.potential_difference(positive, negative).unwrap(),
            2.5,
        );
        close(solved.voltage_source_current(source).unwrap(), -2.5);
    }

    #[test]
    fn current_source_follows_power_grid_positive_injection() {
        let mut circuit = Circuit::with_g_min(1.0e-8).unwrap();
        let positive = circuit.add_node().unwrap();
        let negative = circuit.add_node().unwrap();
        circuit.add_current_source(positive, negative, 0.5).unwrap();
        circuit.add_resistor(positive, negative, 2.0).unwrap();

        let solved = circuit.solve().unwrap();
        close(
            solved.potential_difference(positive, negative).unwrap(),
            1.0,
        );
    }

    #[test]
    fn generator_adapter_reports_terminal_voltage_and_delivered_power() {
        let mut circuit = Circuit::new();
        let terminal = circuit.add_node().unwrap();
        let generator = circuit
            .add_generator(terminal, NodeId::GROUND, 120.0, 0.5)
            .unwrap();
        circuit
            .add_resistor(terminal, NodeId::GROUND, 23.5)
            .unwrap();

        let solved = circuit.solve().unwrap();
        let current = solved.delivered_current(generator).unwrap();
        let voltage = solved.voltage(terminal).unwrap();
        close(current, 5.0);
        close(voltage, 117.5);
        close(current * voltage, 587.5);
        close(solved.branch_current(generator).unwrap(), -5.0);
        close(solved.branch_power(generator).unwrap(), -587.5);
    }

    #[test]
    fn refuses_invalid_values_and_unanchored_networks() {
        let mut circuit = Circuit::new();
        let first = circuit.add_node().unwrap();
        let second = circuit.add_node().unwrap();
        assert!(matches!(
            circuit.add_resistor(first, second, 0.0),
            Err(CircuitError::InvalidResistance(0.0))
        ));
        assert!(matches!(
            circuit.add_current_source(first, second, f64::NAN),
            Err(CircuitError::NonFiniteValue(value)) if value.is_nan()
        ));
        circuit.add_resistor(first, second, 4.0).unwrap();
        assert!(matches!(
            circuit.solve(),
            Err(CircuitError::SingularMatrix { .. })
        ));
    }

    #[test]
    fn parallel_branches_split_current_by_conductance() {
        let mut circuit = Circuit::new();
        let positive = circuit.add_node().unwrap();
        let source = circuit
            .add_voltage_source(positive, NodeId::GROUND, 12.0, 0.0)
            .unwrap();
        let ten = circuit
            .add_resistor(positive, NodeId::GROUND, 10.0)
            .unwrap();
        let fifteen = circuit
            .add_resistor(positive, NodeId::GROUND, 15.0)
            .unwrap();

        let solved = circuit.solve().unwrap();
        // 10 Ω ∥ 15 Ω = 6 Ω, so the source delivers 12 V / 6 Ω = 2 A.
        close(solved.branch_current(ten).unwrap(), 1.2);
        close(solved.branch_current(fifteen).unwrap(), 0.8);
        close(solved.delivered_current(source).unwrap(), 2.0);
        close(solved.branch_power(source).unwrap(), -24.0);
    }

    #[test]
    fn a_current_source_without_a_return_path_is_singular() {
        let mut circuit = Circuit::new();
        let supply = circuit.add_node().unwrap();
        let loaded = circuit.add_node().unwrap();
        let orphan = circuit.add_node().unwrap();
        circuit
            .add_voltage_source(supply, NodeId::GROUND, 5.0, 1.0)
            .unwrap();
        circuit.add_resistor(supply, loaded, 4.0).unwrap();
        circuit.add_current_source(orphan, loaded, 1.0).unwrap();

        // `orphan` has no conductance to ground, so it has no unique voltage.
        assert!(matches!(
            circuit.solve(),
            Err(CircuitError::SingularMatrix { .. })
        ));
        // A rejected solve is transactional: the circuit is untouched.
        assert_eq!(circuit.node_count(), 4);
        assert_eq!(circuit.branches().len(), 3);
    }

    #[test]
    fn repeated_solves_are_bit_identical_and_read_only() {
        let mut circuit = Circuit::with_g_min(1.0e-8).unwrap();
        let supply = circuit.add_node().unwrap();
        let middle = circuit.add_node().unwrap();
        let source = circuit
            .add_voltage_source(supply, NodeId::GROUND, 9.0, 0.5)
            .unwrap();
        circuit.add_resistor(supply, middle, 7.0).unwrap();
        circuit.add_resistor(middle, NodeId::GROUND, 11.0).unwrap();
        circuit
            .add_current_source(middle, NodeId::GROUND, 0.25)
            .unwrap();

        let first = circuit.solve().unwrap();
        let second = circuit.solve().unwrap();
        assert_eq!(first, second);
        assert_eq!(
            first.voltage(middle).unwrap().to_bits(),
            second.voltage(middle).unwrap().to_bits()
        );
        assert_eq!(
            first.voltage_source_current(source).unwrap().to_bits(),
            second.voltage_source_current(source).unwrap().to_bits()
        );
        assert_eq!(circuit.branches().len(), 4);
    }

    #[test]
    fn conflicting_ideal_sources_are_singular() {
        let mut circuit = Circuit::new();
        let bus = circuit.add_node().unwrap();
        circuit
            .add_voltage_source(bus, NodeId::GROUND, 5.0, 0.0)
            .unwrap();
        circuit
            .add_voltage_source(bus, NodeId::GROUND, 7.0, 0.0)
            .unwrap();

        // The KCL row and the two source rows cannot agree on one bus voltage.
        assert!(matches!(
            circuit.solve(),
            Err(CircuitError::SingularMatrix { .. })
        ));
    }

    #[test]
    fn node_cap_rejects_the_next_node() {
        let mut circuit = Circuit::new();
        while circuit.node_count() < MAX_NODES {
            circuit.add_node().unwrap();
        }
        assert_eq!(circuit.node_count(), MAX_NODES);
        assert!(matches!(
            circuit.add_node(),
            Err(CircuitError::TooManyNodes {
                requested,
                maximum,
            }) if requested == MAX_NODES + 1 && maximum == MAX_NODES
        ));
    }
}
