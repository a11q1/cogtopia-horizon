// Copyright (c) 2026 Cogtopia contributors
// SPDX-License-Identifier: MIT

//! Stable world topology and persistence boundary for the Power Grid port.
//!
//! Horizon adapters own block/entity lookup and NBT encoding. This module owns
//! deterministic terminal identities, durable wires and electrical elements,
//! island discovery, validation and measurement-ready circuit solutions.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use crate::{BranchId, Circuit, CircuitError, NodeId};

pub const SNAPSHOT_FORMAT: u32 = 1;
pub const MAX_WORLD_BRANCHES: usize = 16_384;
pub const REFERENCE_G_MIN: f64 = 1.0e-8;

/// A terminal keeps the same identity while its chunk is unloaded. This is
/// the native equivalent of Power Grid's block position plus terminal index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Terminal {
    pub position: [i32; 3],
    pub index: u32,
}

impl Terminal {
    pub const fn new(position: [i32; 3], index: u32) -> Self {
        Self { position, index }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WireId(u64);

impl WireId {
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementId(u64);

impl ElementId {
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    pub id: WireId,
    pub first: Terminal,
    pub second: Terminal,
    pub resistance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ElementKind {
    Resistor {
        resistance: f64,
    },
    /// Current flows from negative to positive.
    CurrentSource {
        current: f64,
    },
    /// Current measurements use positive-to-negative orientation.
    VoltageSource {
        voltage: f64,
        series_resistance: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Element {
    pub id: ElementId,
    pub positive: Terminal,
    pub negative: Terminal,
    pub kind: ElementKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorldSnapshot {
    pub format: u32,
    pub next_wire_id: u64,
    pub next_element_id: u64,
    pub wires: Vec<Wire>,
    pub elements: Vec<Element>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridError {
    UnsupportedSnapshot(u32),
    TooManyBranches { requested: usize, maximum: usize },
    SameTerminal(Terminal),
    DuplicateWireId(WireId),
    DuplicateElementId(ElementId),
    InvalidNextId,
    IdentifierExhausted,
    InvalidResistance(f64),
    NonFiniteValue(f64),
    Circuit(CircuitError),
}

impl fmt::Display for GridError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSnapshot(format) => {
                write!(output, "unsupported Power Grid snapshot format {format}")
            }
            Self::TooManyBranches { requested, maximum } => {
                write!(
                    output,
                    "grid has {requested} branches; maximum is {maximum}"
                )
            }
            Self::SameTerminal(terminal) => write!(
                output,
                "branch connects terminal {} at {:?} to itself",
                terminal.index, terminal.position
            ),
            Self::DuplicateWireId(id) => write!(output, "duplicate wire id {}", id.raw()),
            Self::DuplicateElementId(id) => {
                write!(output, "duplicate element id {}", id.raw())
            }
            Self::InvalidNextId => write!(output, "snapshot next id overlaps an existing id"),
            Self::IdentifierExhausted => write!(output, "Power Grid identifier space exhausted"),
            Self::InvalidResistance(value) => write!(
                output,
                "resistance must be finite and greater than zero, got {value}"
            ),
            Self::NonFiniteValue(value) => write!(output, "grid value is not finite: {value}"),
            Self::Circuit(error) => error.fmt(output),
        }
    }
}

impl std::error::Error for GridError {}

impl From<CircuitError> for GridError {
    fn from(value: CircuitError) -> Self {
        Self::Circuit(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BranchReading {
    /// Potential at the first/positive terminal minus the second/negative one.
    pub voltage: f64,
    /// Current from the first/positive terminal to the second/negative one.
    pub current: f64,
    /// Signed absorbed power. A negative value means the branch supplies power.
    pub power: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldSolution {
    pub island_count: usize,
    pub terminal_voltages: BTreeMap<Terminal, f64>,
    pub wires: BTreeMap<WireId, BranchReading>,
    pub elements: BTreeMap<ElementId, BranchReading>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldGrid {
    wires: BTreeMap<WireId, Wire>,
    elements: BTreeMap<ElementId, Element>,
    next_wire_id: u64,
    next_element_id: u64,
}

impl WorldGrid {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn wires(&self) -> impl ExactSizeIterator<Item = &Wire> {
        self.wires.values()
    }

    pub fn elements(&self) -> impl ExactSizeIterator<Item = &Element> {
        self.elements.values()
    }

    pub fn add_wire(
        &mut self,
        first: Terminal,
        second: Terminal,
        resistance: f64,
    ) -> Result<WireId, GridError> {
        self.ensure_capacity(1)?;
        validate_pair(first, second)?;
        validate_resistance(resistance)?;
        let id = WireId(self.take_wire_id()?);
        self.wires.insert(
            id,
            Wire {
                id,
                first,
                second,
                resistance,
            },
        );
        Ok(id)
    }

    pub fn add_element(
        &mut self,
        positive: Terminal,
        negative: Terminal,
        kind: ElementKind,
    ) -> Result<ElementId, GridError> {
        self.ensure_capacity(1)?;
        validate_pair(positive, negative)?;
        validate_kind(kind)?;
        let id = ElementId(self.take_element_id()?);
        self.elements.insert(
            id,
            Element {
                id,
                positive,
                negative,
                kind,
            },
        );
        Ok(id)
    }

    pub fn set_element_kind(
        &mut self,
        id: ElementId,
        kind: ElementKind,
    ) -> Result<bool, GridError> {
        validate_kind(kind)?;
        let Some(element) = self.elements.get_mut(&id) else {
            return Ok(false);
        };
        element.kind = kind;
        Ok(true)
    }

    pub fn remove_wire(&mut self, id: WireId) -> Option<Wire> {
        self.wires.remove(&id)
    }

    pub fn remove_element(&mut self, id: ElementId) -> Option<Element> {
        self.elements.remove(&id)
    }

    pub fn snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            format: SNAPSHOT_FORMAT,
            next_wire_id: self.next_wire_id,
            next_element_id: self.next_element_id,
            wires: self.wires.values().copied().collect(),
            elements: self.elements.values().copied().collect(),
        }
    }

    /// Validate the complete save before exposing any of it to the live world.
    pub fn from_snapshot(snapshot: WorldSnapshot) -> Result<Self, GridError> {
        if snapshot.format != SNAPSHOT_FORMAT {
            return Err(GridError::UnsupportedSnapshot(snapshot.format));
        }
        let branch_count = snapshot.wires.len() + snapshot.elements.len();
        if branch_count > MAX_WORLD_BRANCHES {
            return Err(GridError::TooManyBranches {
                requested: branch_count,
                maximum: MAX_WORLD_BRANCHES,
            });
        }

        let mut grid = Self {
            wires: BTreeMap::new(),
            elements: BTreeMap::new(),
            next_wire_id: snapshot.next_wire_id,
            next_element_id: snapshot.next_element_id,
        };
        for wire in snapshot.wires {
            validate_pair(wire.first, wire.second)?;
            validate_resistance(wire.resistance)?;
            if grid.wires.insert(wire.id, wire).is_some() {
                return Err(GridError::DuplicateWireId(wire.id));
            }
        }
        for element in snapshot.elements {
            validate_pair(element.positive, element.negative)?;
            validate_kind(element.kind)?;
            if grid.elements.insert(element.id, element).is_some() {
                return Err(GridError::DuplicateElementId(element.id));
            }
        }
        if grid
            .wires
            .last_key_value()
            .is_some_and(|(id, _)| id.raw() >= grid.next_wire_id)
            || grid
                .elements
                .last_key_value()
                .is_some_and(|(id, _)| id.raw() >= grid.next_element_id)
        {
            return Err(GridError::InvalidNextId);
        }
        Ok(grid)
    }

    pub fn solve(&self) -> Result<WorldSolution, GridError> {
        let mut adjacency: BTreeMap<Terminal, Vec<Terminal>> = BTreeMap::new();
        for wire in self.wires.values() {
            connect(&mut adjacency, wire.first, wire.second);
        }
        for element in self.elements.values() {
            connect(&mut adjacency, element.positive, element.negative);
        }

        let mut remaining: BTreeSet<_> = adjacency.keys().copied().collect();
        let mut output = WorldSolution::default();
        while let Some(root) = remaining.pop_first() {
            let mut queue = VecDeque::from([root]);
            let mut terminals = BTreeSet::from([root]);
            while let Some(terminal) = queue.pop_front() {
                for &next in adjacency.get(&terminal).into_iter().flatten() {
                    if terminals.insert(next) {
                        remaining.remove(&next);
                        queue.push_back(next);
                    }
                }
            }
            self.solve_island(&terminals, &mut output)?;
            output.island_count += 1;
        }
        Ok(output)
    }

    fn solve_island(
        &self,
        terminals: &BTreeSet<Terminal>,
        output: &mut WorldSolution,
    ) -> Result<(), GridError> {
        let mut circuit = Circuit::with_g_min(REFERENCE_G_MIN)?;
        let mut nodes = BTreeMap::new();
        for &terminal in terminals {
            nodes.insert(terminal, circuit.add_node()?);
        }

        let mut wire_branches = Vec::new();
        for (&id, wire) in self
            .wires
            .iter()
            .filter(|(_, wire)| terminals.contains(&wire.first))
        {
            let branch =
                circuit.add_resistor(nodes[&wire.first], nodes[&wire.second], wire.resistance)?;
            wire_branches.push((id, wire.first, wire.second, branch));
        }
        let mut element_branches = Vec::new();
        for (&id, element) in self
            .elements
            .iter()
            .filter(|(_, element)| terminals.contains(&element.positive))
        {
            let branch = match element.kind {
                ElementKind::Resistor { resistance } => circuit.add_resistor(
                    nodes[&element.positive],
                    nodes[&element.negative],
                    resistance,
                )?,
                ElementKind::CurrentSource { current } => circuit.add_current_source(
                    nodes[&element.positive],
                    nodes[&element.negative],
                    current,
                )?,
                ElementKind::VoltageSource {
                    voltage,
                    series_resistance,
                } => circuit.add_voltage_source(
                    nodes[&element.positive],
                    nodes[&element.negative],
                    voltage,
                    series_resistance,
                )?,
            };
            element_branches.push((id, element.positive, element.negative, branch));
        }

        let solution = circuit.solve()?;
        for (&terminal, &node) in &nodes {
            output.terminal_voltages.insert(
                terminal,
                solution.voltage(node).expect("island node exists"),
            );
        }
        for (id, first, second, branch) in wire_branches {
            output.wires.insert(
                id,
                reading(&solution, nodes[&first], nodes[&second], branch),
            );
        }
        for (id, positive, negative, branch) in element_branches {
            output.elements.insert(
                id,
                reading(&solution, nodes[&positive], nodes[&negative], branch),
            );
        }
        Ok(())
    }

    fn ensure_capacity(&self, additional: usize) -> Result<(), GridError> {
        let requested = self
            .wires
            .len()
            .saturating_add(self.elements.len())
            .saturating_add(additional);
        if requested > MAX_WORLD_BRANCHES {
            Err(GridError::TooManyBranches {
                requested,
                maximum: MAX_WORLD_BRANCHES,
            })
        } else {
            Ok(())
        }
    }

    fn take_wire_id(&mut self) -> Result<u64, GridError> {
        let id = self.next_wire_id;
        self.next_wire_id = id.checked_add(1).ok_or(GridError::IdentifierExhausted)?;
        Ok(id)
    }

    fn take_element_id(&mut self) -> Result<u64, GridError> {
        let id = self.next_element_id;
        self.next_element_id = id.checked_add(1).ok_or(GridError::IdentifierExhausted)?;
        Ok(id)
    }
}

fn validate_pair(first: Terminal, second: Terminal) -> Result<(), GridError> {
    if first == second {
        Err(GridError::SameTerminal(first))
    } else {
        Ok(())
    }
}

fn validate_resistance(value: f64) -> Result<(), GridError> {
    if !value.is_finite() {
        Err(GridError::NonFiniteValue(value))
    } else if value <= 0.0 {
        Err(GridError::InvalidResistance(value))
    } else {
        Ok(())
    }
}

fn validate_non_negative(value: f64) -> Result<(), GridError> {
    if !value.is_finite() {
        Err(GridError::NonFiniteValue(value))
    } else if value < 0.0 {
        Err(GridError::InvalidResistance(value))
    } else {
        Ok(())
    }
}

fn validate_kind(kind: ElementKind) -> Result<(), GridError> {
    match kind {
        ElementKind::Resistor { resistance } => validate_resistance(resistance),
        ElementKind::CurrentSource { current } => {
            if current.is_finite() {
                Ok(())
            } else {
                Err(GridError::NonFiniteValue(current))
            }
        }
        ElementKind::VoltageSource {
            voltage,
            series_resistance,
        } => {
            if !voltage.is_finite() {
                return Err(GridError::NonFiniteValue(voltage));
            }
            validate_non_negative(series_resistance)
        }
    }
}

fn connect(adjacency: &mut BTreeMap<Terminal, Vec<Terminal>>, first: Terminal, second: Terminal) {
    adjacency.entry(first).or_default().push(second);
    adjacency.entry(second).or_default().push(first);
}

fn reading(
    solution: &crate::Solution,
    positive: NodeId,
    negative: NodeId,
    branch: BranchId,
) -> BranchReading {
    BranchReading {
        voltage: solution
            .potential_difference(positive, negative)
            .expect("island nodes exist"),
        current: solution.branch_current(branch).expect("branch exists"),
        power: solution.branch_power(branch).expect("branch exists"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(x: i32, index: u32) -> Terminal {
        Terminal::new([x, 64, 0], index)
    }

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1.0e-6,
            "{actual} != {expected}"
        );
    }

    #[test]
    fn durable_wire_loop_solves_and_reports_measurements() {
        let source_positive = terminal(0, 0);
        let source_negative = terminal(0, 1);
        let load_positive = terminal(3, 0);
        let load_negative = terminal(3, 1);
        let mut grid = WorldGrid::new();
        let first_wire = grid.add_wire(source_positive, load_positive, 0.1).unwrap();
        grid.add_wire(source_negative, load_negative, 0.1).unwrap();
        let source = grid
            .add_element(
                source_positive,
                source_negative,
                ElementKind::VoltageSource {
                    voltage: 10.0,
                    series_resistance: 0.2,
                },
            )
            .unwrap();
        let load = grid
            .add_element(
                load_positive,
                load_negative,
                ElementKind::Resistor { resistance: 9.6 },
            )
            .unwrap();

        let solved = grid.solve().unwrap();
        assert_eq!(solved.island_count, 1);
        close(solved.wires[&first_wire].current, 1.0);
        close(solved.elements[&load].current, 1.0);
        close(solved.elements[&load].power, 9.6);
        close(solved.elements[&source].power, -9.8);
    }

    #[test]
    fn removing_one_wire_splits_the_world_into_two_islands() {
        let a = terminal(0, 0);
        let b = terminal(0, 1);
        let c = terminal(2, 0);
        let d = terminal(2, 1);
        let mut grid = WorldGrid::new();
        let bridge = grid.add_wire(a, c, 1.0).unwrap();
        grid.add_element(
            a,
            b,
            ElementKind::VoltageSource {
                voltage: 5.0,
                series_resistance: 1.0,
            },
        )
        .unwrap();
        let load = grid
            .add_element(c, d, ElementKind::Resistor { resistance: 3.0 })
            .unwrap();
        assert_eq!(grid.solve().unwrap().island_count, 1);

        grid.remove_wire(bridge).unwrap();
        let split = grid.solve().unwrap();
        assert_eq!(split.island_count, 2);
        close(split.elements[&load].current, 0.0);
    }

    #[test]
    fn snapshot_round_trip_preserves_ids_and_next_ids() {
        let mut grid = WorldGrid::new();
        let first = grid.add_wire(terminal(0, 0), terminal(1, 0), 0.25).unwrap();
        let element = grid
            .add_element(
                terminal(1, 0),
                terminal(1, 1),
                ElementKind::CurrentSource { current: 0.5 },
            )
            .unwrap();
        let snapshot = grid.snapshot();
        let mut restored = WorldGrid::from_snapshot(snapshot.clone()).unwrap();
        assert_eq!(restored.snapshot(), snapshot);
        assert_eq!(first.raw(), 0);
        assert_eq!(element.raw(), 0);
        assert_eq!(
            restored
                .add_wire(terminal(2, 0), terminal(3, 0), 1.0)
                .unwrap()
                .raw(),
            1
        );
    }

    #[test]
    fn corrupt_snapshot_is_rejected_before_a_grid_is_returned() {
        let wire = Wire {
            id: WireId::from_raw(4),
            first: terminal(0, 0),
            second: terminal(1, 0),
            resistance: 1.0,
        };
        let snapshot = WorldSnapshot {
            format: SNAPSHOT_FORMAT,
            next_wire_id: 4,
            next_element_id: 0,
            wires: vec![wire],
            elements: Vec::new(),
        };
        assert_eq!(
            WorldGrid::from_snapshot(snapshot),
            Err(GridError::InvalidNextId)
        );
    }

    #[test]
    fn value_updates_are_validated_and_keep_identity() {
        let mut grid = WorldGrid::new();
        let id = grid
            .add_element(
                terminal(0, 0),
                terminal(0, 1),
                ElementKind::Resistor { resistance: 10.0 },
            )
            .unwrap();
        assert!(
            grid.set_element_kind(id, ElementKind::Resistor { resistance: 20.0 })
                .unwrap()
        );
        assert_eq!(grid.elements().next().unwrap().id, id);
        assert!(matches!(
            grid.set_element_kind(id, ElementKind::Resistor { resistance: 0.0 }),
            Err(GridError::InvalidResistance(0.0))
        ));
    }
}
