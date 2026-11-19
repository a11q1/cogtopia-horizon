//! The per-level connector registry and the bridge from it to the DC solver.
//!
//! This module is deliberately free of SDK types: a [`GridRegistry`] is a plain
//! value that can be built, refreshed, solved and tested without a host. The
//! block entity hook and the commands in `lib.rs` are the only adapters; they
//! translate NBT and `Holder::Level` storage into calls here.
//!
//! # Network model
//!
//! A connector stores a `network_id`, a `node_id`, a `voltage`, a `resistance`
//! and a list of neighbour node ids. The bridge interprets them as:
//!
//! - node id `0` is ground, the solver reference; a **connection** to `0` is a
//!   resistor from that connector's node to ground;
//! - `network_id = 0` or `node_id = 0` means unassigned, so the connector is
//!   not part of any network;
//! - a non-zero `voltage` is an ideal voltage source from the node to ground.
//!   `0.0` means **no source on this node** — otherwise every default connector
//!   would short its node to 0 V and no divider could exist;
//! - each unordered connection pair becomes one resistor. The resistance comes
//!   from the lower node id when it declares the pair, otherwise from the higher
//!   one. A pair declared at both ends uses the lower id's value; that rule is
//!   deterministic and avoids counting one cable twice as two parallel resistors;
//! - a connection to a node id that is not in the network is skipped with
//!   [`BuildWarning::UnknownNeighbour`]; it is not silently treated as ground.
//!
//! Every map is a `BTreeMap`/`BTreeSet`, so a network is built and solved in a
//! deterministic order. The circuit uses the core's exact `g_min = 0.0`: a
//! floating island returns [`SolveError::Circuit`] with the solver's
//! `SingularMatrix` message, never a fabricated voltage.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::core::{BranchId, Circuit, CircuitError, MAX_NODES, NodeId};
use crate::{MAX_CONNECTIONS, MAX_RESISTANCE, MAX_VOLTAGE};

/// Hard ceiling for the whole per-level cache, matching the reference world
/// adapter's `MAX_WORLD_BRANCHES`. A malformed save cannot grow the cache
/// without bound.
pub(crate) const MAX_REGISTRY_NODES: usize = 16_384;

/// One circuit may hold `MAX_NODES` nodes including ground.
const MAX_NETWORK_NODES: usize = MAX_NODES - 1;

/// One connector as the solver sees it. The position is the block entity's
/// block position; it is not part of the electrical identity but lets the
/// registry drop a record when its block disappears.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ConnectorRecord {
    pub(crate) network_id: u64,
    pub(crate) node_id: u64,
    pub(crate) position: [i32; 3],
    pub(crate) voltage: f64,
    pub(crate) resistance: f64,
    /// Sorted and deduplicated, so a reordered NBT list does not dirty the
    /// registry every tick. `0` is ground.
    pub(crate) connections: Vec<u64>,
}

impl ConnectorRecord {
    /// Validate and normalise one record. Used by the tick and by the command
    /// refresh before anything enters the registry.
    pub(crate) fn new(
        network_id: u64,
        node_id: u64,
        position: [i32; 3],
        voltage: f64,
        resistance: f64,
        mut connections: Vec<u64>,
    ) -> Result<Self, RegistryError> {
        let record = Self {
            network_id,
            node_id,
            position,
            voltage: normalise_zero(voltage),
            resistance: normalise_zero(resistance),
            connections: Vec::new(),
        };
        record.validate()?;
        if connections.len() > MAX_CONNECTIONS {
            return Err(RegistryError::TooManyConnections {
                count: connections.len(),
                maximum: MAX_CONNECTIONS,
            });
        }
        connections.sort_unstable();
        connections.dedup();
        Ok(Self {
            connections,
            ..record
        })
    }

    fn validate(&self) -> Result<(), RegistryError> {
        if self.network_id == 0 {
            return Err(RegistryError::UnassignedNetwork);
        }
        if self.node_id == 0 {
            return Err(RegistryError::UnassignedNode);
        }
        if !self.voltage.is_finite() {
            return Err(RegistryError::NonFinite {
                field: "voltage",
                value: self.voltage,
            });
        }
        if self.voltage.abs() > MAX_VOLTAGE {
            return Err(RegistryError::VoltageOutOfRange(self.voltage));
        }
        if !self.resistance.is_finite() {
            return Err(RegistryError::NonFinite {
                field: "resistance",
                value: self.resistance,
            });
        }
        if !(0.0..=MAX_RESISTANCE).contains(&self.resistance) {
            return Err(RegistryError::ResistanceOutOfRange(self.resistance));
        }
        if self.connections.len() > MAX_CONNECTIONS {
            return Err(RegistryError::TooManyConnections {
                count: self.connections.len(),
                maximum: MAX_CONNECTIONS,
            });
        }
        Ok(())
    }
}

/// A record was not admitted to the registry.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RegistryError {
    UnassignedNetwork,
    UnassignedNode,
    TooManyConnections { count: usize, maximum: usize },
    NonFinite { field: &'static str, value: f64 },
    VoltageOutOfRange(f64),
    ResistanceOutOfRange(f64),
    TooManyNodes { requested: usize, maximum: usize },
}

impl fmt::Display for RegistryError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnassignedNetwork => write!(output, "network_id is 0 (unassigned)"),
            Self::UnassignedNode => write!(output, "node_id is 0 (unassigned)"),
            Self::TooManyConnections { count, maximum } => {
                write!(
                    output,
                    "connector has {count} connections; maximum is {maximum}"
                )
            }
            Self::NonFinite { field, value } => {
                write!(output, "connector {field} is not finite: {value}")
            }
            Self::VoltageOutOfRange(value) => {
                write!(output, "voltage {value} is outside ±{MAX_VOLTAGE} V")
            }
            Self::ResistanceOutOfRange(value) => {
                write!(
                    output,
                    "resistance {value} is outside 0..={MAX_RESISTANCE} Ω"
                )
            }
            Self::TooManyNodes { requested, maximum } => {
                write!(
                    output,
                    "registry has {requested} nodes; maximum is {maximum}"
                )
            }
        }
    }
}

impl std::error::Error for RegistryError {}

/// All connectors of one level, grouped by network and then by node id.
///
/// The value is held in a codec-less `AttachmentType`, so it is a session cache:
/// the connector NBT is the only persisted source of truth and every tick (and
/// every solve) rebuilds this view from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridRegistry {
    networks: BTreeMap<u64, BTreeMap<u64, ConnectorRecord>>,
}

impl GridRegistry {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn network(&self, network_id: u64) -> Option<&BTreeMap<u64, ConnectorRecord>> {
        self.networks.get(&network_id)
    }

    pub(crate) fn network_count(&self) -> usize {
        self.networks.len()
    }

    /// Total registered nodes across every network.
    pub(crate) fn node_count(&self) -> usize {
        self.networks.values().map(BTreeMap::len).sum()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.networks.is_empty()
    }

    /// Every registered block position, in deterministic network/node order.
    pub(crate) fn positions(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.networks
            .values()
            .flat_map(BTreeMap::values)
            .map(|record| record.position)
    }

    /// The record whose block sits at `position`, if any. A position belongs to
    /// at most one record: `upsert` evicts any previous occupant.
    pub(crate) fn record_at(&self, position: [i32; 3]) -> Option<&ConnectorRecord> {
        self.networks
            .values()
            .flat_map(BTreeMap::values)
            .find(|record| record.position == position)
    }

    /// Insert or replace one connector.
    ///
    /// A node id is unique **per network**: upserting the same `(network, node)`
    /// from a new position moves the record and leaves no entry at the old
    /// position. Upserting a different node at a position evicts the old record
    /// there (a connector changed its node id). On a genuine duplicate claim the
    /// newest tick wins; the registry cannot arbitrate between two blocks that
    /// both claim one electrical identity, and `README.md` documents that.
    pub(crate) fn upsert(&mut self, record: ConnectorRecord) -> Result<(), RegistryError> {
        record.validate()?;
        let exists = self
            .networks
            .get(&record.network_id)
            .is_some_and(|nodes| nodes.contains_key(&record.node_id));
        if !exists {
            // Evicting a record at the same position frees its slot first.
            let freed = usize::from(self.record_at(record.position).is_some());
            let requested = self.node_count().saturating_add(1).saturating_sub(freed);
            if requested > MAX_REGISTRY_NODES {
                return Err(RegistryError::TooManyNodes {
                    requested,
                    maximum: MAX_REGISTRY_NODES,
                });
            }
        }
        self.remove_at(record.position);
        self.networks
            .entry(record.network_id)
            .or_default()
            .insert(record.node_id, record);
        Ok(())
    }

    /// Remove every record standing at `position`, across all networks. Returns
    /// how many records were dropped (normally zero or one).
    pub(crate) fn remove_at(&mut self, position: [i32; 3]) -> usize {
        let mut removed = 0;
        for nodes in self.networks.values_mut() {
            let before = nodes.len();
            nodes.retain(|_, record| record.position != position);
            removed += before - nodes.len();
        }
        self.networks.retain(|_, nodes| !nodes.is_empty());
        removed
    }

    /// Build the circuit of `network_id` without solving it.
    pub(crate) fn build(&self, network_id: u64) -> Result<BuiltNetwork, SolveError> {
        let Some(records) = self.networks.get(&network_id) else {
            return Err(SolveError::UnknownNetwork(network_id));
        };
        if records.is_empty() {
            return Err(SolveError::EmptyNetwork(network_id));
        }
        if records.len() > MAX_NETWORK_NODES {
            return Err(SolveError::TooManyNodes {
                network_id,
                requested: records.len(),
                maximum: MAX_NETWORK_NODES,
            });
        }
        for (&node_id, record) in records {
            if !record.voltage.is_finite() {
                return Err(SolveError::NonFinite {
                    node_id,
                    field: "voltage",
                    value: record.voltage,
                });
            }
            if !record.resistance.is_finite() {
                return Err(SolveError::NonFinite {
                    node_id,
                    field: "resistance",
                    value: record.resistance,
                });
            }
        }

        let mut circuit = Circuit::new();
        let mut nodes = BTreeMap::new();
        for &node_id in records.keys() {
            nodes.insert(node_id, circuit.add_node().map_err(SolveError::Circuit)?);
        }

        let mut pairs = BTreeSet::new();
        let mut warnings = Vec::new();
        for (&node_id, record) in records {
            for &neighbour in &record.connections {
                if neighbour == node_id {
                    return Err(SolveError::SelfConnection { node_id });
                }
                if neighbour != 0 && !records.contains_key(&neighbour) {
                    warnings.push(BuildWarning::UnknownNeighbour { node_id, neighbour });
                    continue;
                }
                // Deduplicate by unordered pair, but keep ground pairs oriented
                // node -> ground so the report reads 2-ground, not ground-2.
                let (low, high) = if node_id < neighbour {
                    (node_id, neighbour)
                } else {
                    (neighbour, node_id)
                };
                pairs.insert(if low == 0 { (high, 0) } else { (low, high) });
            }
        }

        let mut branches = Vec::with_capacity(pairs.len());
        for (from, to) in pairs {
            // Undo the display orientation to apply the lower-id resistance rule.
            let (low, high) = if to == 0 { (0, from) } else { (from, to) };
            let high_record = records
                .get(&high)
                .expect("a non-ground pair endpoint is registered");
            let resistance = if low == 0 {
                high_record.resistance
            } else {
                let low_record = records
                    .get(&low)
                    .expect("a non-ground pair endpoint is registered");
                if low_record.connections.contains(&high) {
                    low_record.resistance
                } else {
                    high_record.resistance
                }
            };

            let branch = circuit
                .add_resistor(node_of(&nodes, from), node_of(&nodes, to), resistance)
                .map_err(|error| SolveError::Branch {
                    from,
                    to,
                    resistance,
                    error,
                })?;
            branches.push(BranchPlan {
                from,
                to,
                resistance,
                branch,
            });
        }

        let mut sources = Vec::new();
        for (&node_id, record) in records {
            if record.voltage == 0.0 {
                continue;
            }
            let branch = circuit
                .add_voltage_source(nodes[&node_id], NodeId::GROUND, record.voltage, 0.0)
                .map_err(|error| SolveError::Source {
                    node_id,
                    voltage: record.voltage,
                    error,
                })?;
            sources.push(SourcePlan {
                node_id,
                voltage: record.voltage,
                branch,
            });
        }

        Ok(BuiltNetwork {
            circuit,
            nodes,
            branches,
            sources,
            warnings,
        })
    }

    /// Build and solve one network. Errors keep the solver's exact message.
    pub(crate) fn solve(&self, network_id: u64) -> Result<NetworkSolution, SolveError> {
        let built = self.build(network_id)?;
        let records = self
            .networks
            .get(&network_id)
            .expect("build proved the network exists");
        let BuiltNetwork {
            circuit,
            nodes,
            branches,
            sources,
            warnings,
        } = built;
        let solution = circuit.solve().map_err(SolveError::Circuit)?;

        let nodes = nodes
            .iter()
            .map(|(&node_id, &node)| NodeReading {
                node_id,
                position: records[&node_id].position,
                voltage: solution.voltage(node).expect("built node has a voltage"),
            })
            .collect();
        let branches = branches
            .iter()
            .map(|plan| BranchReading {
                from: plan.from,
                to: plan.to,
                resistance: plan.resistance,
                current: solution
                    .branch_current(plan.branch)
                    .expect("built branch has a current"),
                power: solution
                    .branch_power(plan.branch)
                    .expect("built branch has a power"),
            })
            .collect();
        let sources = sources
            .iter()
            .map(|plan| SourceReading {
                node_id: plan.node_id,
                voltage: plan.voltage,
                current: solution
                    .voltage_source_current(plan.branch)
                    .expect("built source has a current"),
                delivered_current: solution
                    .delivered_current(plan.branch)
                    .expect("built source has a delivered current"),
            })
            .collect();

        Ok(NetworkSolution {
            network_id,
            nodes,
            branches,
            sources,
            warnings,
        })
    }
}

/// The circuit built for one network, before solving.
pub(crate) struct BuiltNetwork {
    circuit: Circuit,
    nodes: BTreeMap<u64, NodeId>,
    branches: Vec<BranchPlan>,
    sources: Vec<SourcePlan>,
    warnings: Vec<BuildWarning>,
}

impl BuiltNetwork {
    #[cfg(test)]
    pub(crate) fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[cfg(test)]
    pub(crate) fn branch_count(&self) -> usize {
        self.branches.len()
    }

    #[cfg(test)]
    pub(crate) fn source_count(&self) -> usize {
        self.sources.len()
    }

    #[cfg(test)]
    pub(crate) fn warnings(&self) -> &[BuildWarning] {
        &self.warnings
    }

    /// The solver's node count, ground included.
    #[cfg(test)]
    pub(crate) fn circuit_node_count(&self) -> usize {
        self.circuit.node_count()
    }
}

struct BranchPlan {
    from: u64,
    to: u64,
    resistance: f64,
    branch: BranchId,
}

struct SourcePlan {
    node_id: u64,
    voltage: f64,
    branch: BranchId,
}

/// A topology detail the bridge had to choose or skip. Warnings never change an
/// error into a success silently: they are printed after the solution.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BuildWarning {
    UnknownNeighbour { node_id: u64, neighbour: u64 },
}

impl fmt::Display for BuildWarning {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNeighbour { node_id, neighbour } => write!(
                output,
                "connection {node_id}-{neighbour} skipped: node {neighbour} is not registered in this network"
            ),
        }
    }
}

/// Why a network could not be built or solved. `Circuit` and the wrapped
/// `CircuitError`s display the solver's message verbatim.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SolveError {
    UnknownNetwork(u64),
    EmptyNetwork(u64),
    TooManyNodes {
        network_id: u64,
        requested: usize,
        maximum: usize,
    },
    NonFinite {
        node_id: u64,
        field: &'static str,
        value: f64,
    },
    SelfConnection {
        node_id: u64,
    },
    Branch {
        from: u64,
        to: u64,
        resistance: f64,
        error: CircuitError,
    },
    Source {
        node_id: u64,
        voltage: f64,
        error: CircuitError,
    },
    Circuit(CircuitError),
}

impl fmt::Display for SolveError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNetwork(network_id) => write!(
                output,
                "network {network_id} is not registered; place powergrid:connector blocks and assign them with /powergrid set"
            ),
            Self::EmptyNetwork(network_id) => {
                write!(output, "network {network_id} is registered but has no node")
            }
            Self::TooManyNodes {
                network_id,
                requested,
                maximum,
            } => write!(
                output,
                "network {network_id} has {requested} nodes; maximum is {maximum}"
            ),
            Self::NonFinite {
                node_id,
                field,
                value,
            } => write!(output, "node {node_id} {field} is not finite: {value}"),
            Self::SelfConnection { node_id } => write!(output, "node {node_id} connects to itself"),
            Self::Branch {
                from,
                to,
                resistance,
                error,
            } => write!(output, "branch {from}-{to} at {resistance:?} Ω: {error}"),
            Self::Source {
                node_id,
                voltage,
                error,
            } => write!(output, "source at node {node_id} ({voltage:?} V): {error}"),
            Self::Circuit(error) => error.fmt(output),
        }
    }
}

impl std::error::Error for SolveError {}

/// The solved network, in deterministic node/branch order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NetworkSolution {
    pub(crate) network_id: u64,
    pub(crate) nodes: Vec<NodeReading>,
    pub(crate) branches: Vec<BranchReading>,
    pub(crate) sources: Vec<SourceReading>,
    pub(crate) warnings: Vec<BuildWarning>,
}

impl NetworkSolution {
    /// Lines printed by `/powergrid solve`. The first line is a summary; each
    /// following line is one node, one branch, one source or one warning.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "network {}: {} node(s), {} branch(es)",
            self.network_id,
            self.nodes.len(),
            self.branches.len()
        )];
        for node in &self.nodes {
            lines.push(format!(
                "node {} at {}: {:?} V",
                node.node_id,
                format_position(node.position),
                node.voltage
            ));
        }
        for branch in &self.branches {
            lines.push(format!(
                "branch {}-{} ({:?} Ω): {:?} A, {:?} W",
                endpoint(branch.from),
                endpoint(branch.to),
                branch.resistance,
                branch.current,
                branch.power
            ));
        }
        for source in &self.sources {
            lines.push(format!(
                "source node {} -> ground ({:?} V): {:?} A (delivered {:?} A)",
                source.node_id, source.voltage, source.current, source.delivered_current
            ));
        }
        for warning in &self.warnings {
            lines.push(format!("warning: {warning}"));
        }
        lines
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NodeReading {
    pub(crate) node_id: u64,
    pub(crate) position: [i32; 3],
    pub(crate) voltage: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BranchReading {
    /// Positive current flows from `from` to `to`.
    pub(crate) from: u64,
    pub(crate) to: u64,
    pub(crate) resistance: f64,
    pub(crate) current: f64,
    pub(crate) power: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SourceReading {
    pub(crate) node_id: u64,
    pub(crate) voltage: f64,
    /// Positive from the node to ground inside the source; usually negative
    /// when the source delivers power.
    pub(crate) current: f64,
    pub(crate) delivered_current: f64,
}

fn node_of(nodes: &BTreeMap<u64, NodeId>, node_id: u64) -> NodeId {
    if node_id == 0 {
        NodeId::GROUND
    } else {
        nodes[&node_id]
    }
}

fn normalise_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

fn format_position([x, y, z]: [i32; 3]) -> String {
    format!("{x} {y} {z}")
}

fn endpoint(node_id: u64) -> String {
    if node_id == 0 {
        "ground".to_owned()
    } else {
        node_id.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(
        network_id: u64,
        node_id: u64,
        position: [i32; 3],
        voltage: f64,
        resistance: f64,
        connections: &[u64],
    ) -> ConnectorRecord {
        ConnectorRecord::new(
            network_id,
            node_id,
            position,
            voltage,
            resistance,
            connections.to_vec(),
        )
        .expect("test record is valid")
    }

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1.0e-9,
            "{actual} != {expected}"
        );
    }

    fn node_voltage(solution: &NetworkSolution, node_id: u64) -> f64 {
        solution
            .nodes
            .iter()
            .find(|node| node.node_id == node_id)
            .expect("solved node")
            .voltage
    }

    fn branch_current(solution: &NetworkSolution, from: u64, to: u64) -> f64 {
        solution
            .branches
            .iter()
            .find(|branch| branch.from == from && branch.to == to)
            .expect("solved branch")
            .current
    }

    /// node 1 --10 Ω-- node 2 --20 Ω-- ground, 5 V source on node 1.
    fn divider() -> GridRegistry {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [10, 64, 5], 5.0, 10.0, &[2]))
            .unwrap();
        registry
            .upsert(record(7, 2, [12, 64, 5], 0.0, 20.0, &[1, 0]))
            .unwrap();
        registry
    }

    #[test]
    fn upsert_inserts_then_updates_in_place() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[]))
            .unwrap();
        assert_eq!(registry.node_count(), 1);
        assert_eq!(registry.network_count(), 1);

        registry
            .upsert(record(7, 1, [0, 64, 0], 6.0, 11.0, &[2]))
            .unwrap();
        assert_eq!(registry.node_count(), 1);
        let stored = registry.record_at([0, 64, 0]).expect("stored record");
        assert_eq!(stored.voltage, 6.0);
        assert_eq!(stored.resistance, 11.0);
        assert_eq!(stored.connections, vec![2]);
    }

    #[test]
    fn upsert_moves_a_node_and_drops_the_old_position() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[]))
            .unwrap();
        registry
            .upsert(record(7, 1, [4, 64, 0], 5.0, 10.0, &[]))
            .unwrap();

        assert_eq!(registry.node_count(), 1);
        assert!(registry.record_at([0, 64, 0]).is_none());
        assert_eq!(registry.record_at([4, 64, 0]).unwrap().node_id, 1);
    }

    #[test]
    fn duplicate_node_claims_keep_the_newest_position() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 3, [0, 64, 0], 5.0, 10.0, &[0]))
            .unwrap();
        registry
            .upsert(record(7, 3, [9, 64, 0], 7.0, 12.0, &[0]))
            .unwrap();

        assert_eq!(registry.node_count(), 1);
        let stored = registry.record_at([9, 64, 0]).expect("newest record");
        assert_eq!(stored.voltage, 7.0);
        assert_eq!(stored.resistance, 12.0);
        assert!(registry.record_at([0, 64, 0]).is_none());
    }

    #[test]
    fn duplicate_connections_are_normalised_to_one_branch() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[2, 2, 2]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 20.0, &[1, 1, 0, 0]))
            .unwrap();

        assert_eq!(registry.network(7).unwrap()[&2].connections, vec![0, 1]);
        let built = registry.build(7).unwrap();
        assert_eq!(built.branch_count(), 2);
    }

    #[test]
    fn remove_at_clears_a_connector_from_every_network() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[]))
            .unwrap();
        // A stale raw record in another network at the same position must also go.
        registry
            .networks
            .entry(9)
            .or_default()
            .insert(1, record(9, 1, [0, 64, 0], 0.0, 1.0, &[]));
        assert_eq!(registry.node_count(), 2);

        assert_eq!(registry.remove_at([0, 64, 0]), 2);
        assert!(registry.is_empty());
        assert_eq!(registry.remove_at([0, 64, 0]), 0);
    }

    #[test]
    fn upsert_refuses_invalid_records() {
        assert!(matches!(
            ConnectorRecord::new(0, 1, [0, 0, 0], 0.0, 1.0, vec![]),
            Err(RegistryError::UnassignedNetwork)
        ));
        assert!(matches!(
            ConnectorRecord::new(1, 0, [0, 0, 0], 0.0, 1.0, vec![]),
            Err(RegistryError::UnassignedNode)
        ));
        assert!(matches!(
            ConnectorRecord::new(1, 1, [0, 0, 0], f64::NAN, 1.0, vec![]),
            Err(RegistryError::NonFinite {
                field: "voltage",
                ..
            })
        ));
        assert!(matches!(
            ConnectorRecord::new(1, 1, [0, 0, 0], 0.0, f64::INFINITY, vec![]),
            Err(RegistryError::NonFinite {
                field: "resistance",
                ..
            })
        ));
        assert!(matches!(
            ConnectorRecord::new(1, 1, [0, 0, 0], 0.0, -1.0, vec![]),
            Err(RegistryError::ResistanceOutOfRange(-1.0))
        ));
        assert!(matches!(
            ConnectorRecord::new(1, 1, [0, 0, 0], 0.0, 1.0, vec![0; MAX_CONNECTIONS + 1]),
            Err(RegistryError::TooManyConnections {
                count,
                maximum: MAX_CONNECTIONS,
            }) if count == MAX_CONNECTIONS + 1
        ));
    }

    #[test]
    fn two_and_three_node_networks_build_unique_circuits() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(1, 1, [0, 64, 0], 5.0, 10.0, &[2]))
            .unwrap();
        registry
            .upsert(record(1, 2, [2, 64, 0], 0.0, 10.0, &[1, 3]))
            .unwrap();
        registry
            .upsert(record(1, 3, [4, 64, 0], 0.0, 10.0, &[2, 0]))
            .unwrap();

        let built = registry.build(1).unwrap();
        assert_eq!(built.node_count(), 3);
        assert_eq!(built.circuit_node_count(), 4); // three nodes plus ground
        assert_eq!(built.branch_count(), 3);
        assert_eq!(built.source_count(), 1);
        assert!(built.warnings().is_empty());

        let solved = registry.solve(1).unwrap();
        close(node_voltage(&solved, 1), 5.0);
        close(branch_current(&solved, 1, 2), 5.0 / 30.0);
    }

    #[test]
    fn series_divider_solves_through_the_bridge() {
        let solved = divider().solve(7).unwrap();
        close(node_voltage(&solved, 1), 5.0);
        close(node_voltage(&solved, 2), 5.0 * 20.0 / 30.0);
        close(branch_current(&solved, 1, 2), 5.0 / 30.0);
        close(branch_current(&solved, 2, 0), 5.0 / 30.0);
        assert_eq!(solved.sources.len(), 1);
        close(solved.sources[0].delivered_current, 5.0 / 30.0);
        assert_eq!(solved.warnings.len(), 0);
    }

    #[test]
    fn parallel_split_solves_through_the_bridge() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 1.0, &[]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 10.0, &[1, 0]))
            .unwrap();
        registry
            .upsert(record(7, 3, [4, 64, 0], 0.0, 20.0, &[1, 0]))
            .unwrap();

        let solved = registry.solve(7).unwrap();
        close(node_voltage(&solved, 1), 5.0);
        close(node_voltage(&solved, 2), 2.5);
        close(node_voltage(&solved, 3), 2.5);
        close(branch_current(&solved, 1, 2), 0.25);
        close(branch_current(&solved, 2, 0), 0.25);
        close(branch_current(&solved, 1, 3), 0.125);
        close(branch_current(&solved, 3, 0), 0.125);
        close(solved.sources[0].delivered_current, 0.375);
    }

    #[test]
    fn unknown_and_empty_networks_are_refused() {
        let registry = GridRegistry::new();
        assert_eq!(registry.solve(7), Err(SolveError::UnknownNetwork(7)));

        // A raw empty map is the only way `build` can see a registered network
        // with no node: `remove_at` normally drops empty networks.
        let mut empty = GridRegistry::new();
        empty.networks.insert(9, BTreeMap::new());
        assert_eq!(empty.solve(9), Err(SolveError::EmptyNetwork(9)));
    }

    #[test]
    fn floating_network_returns_the_solver_error_verbatim() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 0.0, 10.0, &[2]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 10.0, &[1]))
            .unwrap();

        let error = registry.solve(7).unwrap_err();
        let SolveError::Circuit(CircuitError::SingularMatrix { pivot }) = &error else {
            panic!("expected a singular matrix, got {error:?}");
        };
        assert_eq!(
            error.to_string(),
            format!("circuit has no unique solution at matrix pivot {pivot}")
        );
    }

    #[test]
    fn non_finite_values_are_refused_before_the_circuit() {
        assert!(matches!(
            ConnectorRecord::new(1, 1, [0, 0, 0], f64::INFINITY, 1.0, vec![]),
            Err(RegistryError::NonFinite {
                field: "voltage",
                ..
            })
        ));

        // A record that bypassed `upsert` (only reachable from a test or a
        // future importer) is still checked by `build`.
        let mut registry = GridRegistry::new();
        registry.networks.insert(
            7,
            BTreeMap::from([(
                1,
                ConnectorRecord {
                    network_id: 7,
                    node_id: 1,
                    position: [0, 64, 0],
                    voltage: f64::NAN,
                    resistance: 10.0,
                    connections: Vec::new(),
                },
            )]),
        );
        assert!(matches!(
            registry.solve(7),
            Err(SolveError::NonFinite {
                node_id: 1,
                field: "voltage",
                ..
            })
        ));
    }

    #[test]
    fn zero_resistance_branch_keeps_the_solver_message() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 0.0, &[2]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 10.0, &[0]))
            .unwrap();

        // 0 Ω is a legal P0 connector value but not a legal resistor branch; the
        // bridge refuses instead of substituting a small resistance.
        let error = registry.solve(7).unwrap_err();
        assert!(
            matches!(
                error,
                SolveError::Branch {
                    from: 1,
                    to: 2,
                    resistance: 0.0,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(
            error
                .to_string()
                .contains("resistance must be finite and greater than zero, got 0")
        );
    }

    #[test]
    fn repeated_solves_are_bit_identical() {
        let registry = divider();
        let first = registry.solve(7).unwrap();
        let second = registry.solve(7).unwrap();
        assert_eq!(first, second);
        for (left, right) in first.nodes.iter().zip(&second.nodes) {
            assert_eq!(left.voltage.to_bits(), right.voltage.to_bits());
        }
        for (left, right) in first.branches.iter().zip(&second.branches) {
            assert_eq!(left.current.to_bits(), right.current.to_bits());
        }
        for (left, right) in first.sources.iter().zip(&second.sources) {
            assert_eq!(
                left.delivered_current.to_bits(),
                right.delivered_current.to_bits()
            );
        }
    }

    #[test]
    fn self_connection_is_refused() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[1]))
            .unwrap();
        assert_eq!(
            registry.solve(7),
            Err(SolveError::SelfConnection { node_id: 1 })
        );
    }

    #[test]
    fn unknown_neighbour_is_skipped_with_a_warning() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[2, 99]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 20.0, &[1, 0]))
            .unwrap();

        let solved = registry.solve(7).unwrap();
        close(node_voltage(&solved, 2), 5.0 * 20.0 / 30.0);
        assert_eq!(
            solved.warnings,
            vec![BuildWarning::UnknownNeighbour {
                node_id: 1,
                neighbour: 99,
            }]
        );
        assert!(
            solved.lines().iter().any(|line| {
                line.contains("connection 1-99 skipped: node 99 is not registered")
            })
        );
    }

    #[test]
    fn symmetric_connection_uses_the_lower_node_resistance() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[2]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 20.0, &[1, 0]))
            .unwrap();

        let solved = registry.solve(7).unwrap();
        // Both ends declare 1-2; node 1 is lower, so its 10 Ω is used. The pair
        // is one resistor, not two in parallel, and no warning is noise.
        close(branch_current(&solved, 1, 2), 5.0 / 30.0);
        assert_eq!(solved.warnings.len(), 0);
    }
}
