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
//! Connections are **implicit wires**: a pair declared only through
//! `connections` becomes one resistor with the connector resistance rule above.
//! [`GridRegistry`] also stores **explicit wires** ([`WireRecord`]) added by the
//! `/powergrid wire` command. An explicit wire covers the same unordered pair as
//! a connection: the wire resistance is used and the connection is reported with
//! [`BuildWarning::SupersededConnection`], so a pair is still exactly one
//! branch. A network holds at most [`MAX_WIRES_PER_NETWORK`] explicit wires.
//!
//! Every map is a `BTreeMap`/`BTreeSet`, so a network is built and solved in a
//! deterministic order. The circuit uses the core's exact `g_min = 0.0`: a
//! floating island returns [`SolveError::Circuit`] with the solver's
//! `SingularMatrix` message, never a fabricated voltage.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::core::{BranchId, Circuit, CircuitError, MAX_NODES, NodeId};
use crate::{MAX_CONNECTIONS, MAX_RESISTANCE, MAX_VOLTAGE, MAX_WIRES_PER_NETWORK};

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

/// One explicit wire between two nodes of a network.
///
/// The endpoints are stored sorted (`a < b`), so `(1, 2)` and `(2, 1)` are the
/// same record and a pair can only be wired once per network. Node id `0` is
/// ground: it is a valid endpoint even though no connector owns it, exactly like
/// `0` in a connector's `connections`. At least one endpoint must be a
/// registered node; a wire between two unknown ids is refused at insertion.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WireRecord {
    pub(crate) network_id: u64,
    pub(crate) a: u64,
    pub(crate) b: u64,
    pub(crate) resistance: f64,
}

impl WireRecord {
    /// Validate one wire and normalise its endpoint order. The resistance is
    /// positive and finite: a wire is a resistor, not a short or a gap.
    pub(crate) fn new(network_id: u64, a: u64, b: u64, resistance: f64) -> Result<Self, WireError> {
        let (a, b) = ordered_pair(a, b);
        let record = Self {
            network_id,
            a,
            b,
            resistance: normalise_zero(resistance),
        };
        record.validate()?;
        Ok(record)
    }

    fn validate(&self) -> Result<(), WireError> {
        if self.network_id == 0 {
            return Err(WireError::UnassignedNetwork);
        }
        if self.a == self.b {
            return Err(WireError::SelfWire { node_id: self.a });
        }
        if !self.resistance.is_finite() {
            return Err(WireError::NonFiniteResistance {
                value: self.resistance,
            });
        }
        if self.resistance <= 0.0 || self.resistance > MAX_RESISTANCE {
            return Err(WireError::ResistanceOutOfRange(self.resistance));
        }
        Ok(())
    }

    /// The unordered pair key, always sorted.
    pub(crate) fn pair(&self) -> (u64, u64) {
        ordered_pair(self.a, self.b)
    }
}

/// An explicit wire was not admitted to the registry.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WireError {
    UnassignedNetwork,
    UnknownNetwork(u64),
    UnknownNode {
        network_id: u64,
        node_id: u64,
    },
    SelfWire {
        node_id: u64,
    },
    NonFiniteResistance {
        value: f64,
    },
    ResistanceOutOfRange(f64),
    DuplicatePair {
        network_id: u64,
        a: u64,
        b: u64,
        resistance: f64,
    },
    UnknownWire {
        network_id: u64,
        a: u64,
        b: u64,
    },
    TooManyWires {
        network_id: u64,
        count: usize,
        maximum: usize,
    },
    /// Defensive check for a raw record stored under the wrong network key.
    WrongNetwork {
        declared: u64,
        actual: u64,
    },
}

impl fmt::Display for WireError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnassignedNetwork => write!(output, "network_id is 0 (unassigned)"),
            Self::UnknownNetwork(network_id) => write!(
                output,
                "network {network_id} is not registered; place powergrid:connector blocks and assign them with /powergrid set"
            ),
            Self::UnknownNode {
                network_id,
                node_id,
            } => write!(
                output,
                "network {network_id} has no node {node_id}; assign it with /powergrid set"
            ),
            Self::SelfWire { node_id } => {
                write!(output, "node {node_id} cannot be wired to itself")
            }
            Self::NonFiniteResistance { value } => {
                write!(output, "wire resistance is not finite: {value}")
            }
            Self::ResistanceOutOfRange(value) => write!(
                output,
                "wire resistance must be greater than 0 and at most {MAX_RESISTANCE} Ω, got {value}"
            ),
            Self::DuplicatePair {
                network_id,
                a,
                b,
                resistance,
            } => write!(
                output,
                "network {network_id} already has a wire {} at {resistance:?} Ω; unwire it first",
                pair_label(*a, *b)
            ),
            Self::UnknownWire { network_id, a, b } => write!(
                output,
                "network {network_id} has no wire {}",
                pair_label(*a, *b)
            ),
            Self::TooManyWires {
                network_id,
                count,
                maximum,
            } => write!(
                output,
                "network {network_id} would have {count} wires; maximum is {maximum}"
            ),
            Self::WrongNetwork { declared, actual } => write!(
                output,
                "wire for network {declared} cannot be stored in network {actual}"
            ),
        }
    }
}

impl std::error::Error for WireError {}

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
    /// Explicit wires, keyed by network and then by sorted endpoint pair. A
    /// pair appears at most once per network. A network entry with no node is
    /// kept while it still has wires, so a temporarily removed connector does
    /// not discard `/powergrid wire` records.
    wires: BTreeMap<u64, BTreeMap<(u64, u64), WireRecord>>,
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

    /// The explicit wires of `network_id`, or `None` when the network has no
    /// wire at all. An empty map is never stored.
    pub(crate) fn wires(&self, network_id: u64) -> Option<&BTreeMap<(u64, u64), WireRecord>> {
        self.wires.get(&network_id)
    }

    /// Total explicit wires across every network.
    pub(crate) fn wire_count(&self) -> usize {
        self.wires.values().map(BTreeMap::len).sum()
    }

    /// Insert one explicit wire. Both endpoints must already be registered
    /// nodes (ground `0` is always valid), the unordered pair must be new, and
    /// the network must stay under [`MAX_WIRES_PER_NETWORK`].
    pub(crate) fn add_wire(
        &mut self,
        network_id: u64,
        a: u64,
        b: u64,
        resistance: f64,
    ) -> Result<(), WireError> {
        let wire = WireRecord::new(network_id, a, b, resistance)?;
        let Some(nodes) = self.networks.get(&network_id) else {
            return Err(WireError::UnknownNetwork(network_id));
        };
        for node_id in [wire.a, wire.b] {
            if node_id != 0 && !nodes.contains_key(&node_id) {
                return Err(WireError::UnknownNode {
                    network_id,
                    node_id,
                });
            }
        }

        let entry = self.wires.entry(network_id).or_default();
        if let Some(existing) = entry.get(&wire.pair()) {
            return Err(WireError::DuplicatePair {
                network_id,
                a: wire.a,
                b: wire.b,
                resistance: existing.resistance,
            });
        }
        let requested = entry.len().saturating_add(1);
        if requested > MAX_WIRES_PER_NETWORK {
            return Err(WireError::TooManyWires {
                network_id,
                count: requested,
                maximum: MAX_WIRES_PER_NETWORK,
            });
        }
        entry.insert(wire.pair(), wire);
        Ok(())
    }

    /// Remove one explicit wire and return the record that was stored. Endpoint
    /// order does not matter. A wire keeps its network alive even when its last
    /// node record is gone, so it can still be removed.
    pub(crate) fn remove_wire(
        &mut self,
        network_id: u64,
        a: u64,
        b: u64,
    ) -> Result<WireRecord, WireError> {
        if !self.networks.contains_key(&network_id) {
            return Err(WireError::UnknownNetwork(network_id));
        }
        let pair = ordered_pair(a, b);
        let removed = self
            .wires
            .get_mut(&network_id)
            .and_then(|wires| wires.remove(&pair))
            .ok_or(WireError::UnknownWire {
                network_id,
                a: pair.0,
                b: pair.1,
            })?;
        self.wires.retain(|_, wires| !wires.is_empty());
        self.drop_empty_networks();
        Ok(removed)
    }

    /// Drop a network entry only when it has neither nodes nor wires. An empty
    /// entry with wires is a valid, temporarily node-less network.
    fn drop_empty_networks(&mut self) {
        let wires = &self.wires;
        self.networks.retain(|network_id, nodes| {
            !nodes.is_empty() || wires.get(network_id).is_some_and(|wires| !wires.is_empty())
        });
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
        self.drop_empty_networks();
        let networks = &self.networks;
        self.wires
            .retain(|network_id, wires| !wires.is_empty() && networks.contains_key(network_id));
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

        // Explicit wires first: they win over an implicit connection on the same
        // pair, so one unordered pair is still exactly one resistor. Ground pairs
        // are keyed node -> ground so the report keeps the P2 `2-ground` order.
        let mut branches_by_pair = BTreeMap::new();
        if let Some(wires) = self.wires.get(&network_id) {
            for wire in wires.values() {
                let (a, b) = wire.pair();
                wire.validate()
                    .map_err(|error| wire_solve_error(wire, error))?;
                if wire.network_id != network_id {
                    return Err(wire_solve_error(
                        wire,
                        WireError::WrongNetwork {
                            declared: wire.network_id,
                            actual: network_id,
                        },
                    ));
                }
                if let Some(node_id) = [a, b]
                    .into_iter()
                    .find(|node_id| *node_id != 0 && !records.contains_key(node_id))
                {
                    return Err(wire_solve_error(
                        wire,
                        WireError::UnknownNode {
                            network_id,
                            node_id,
                        },
                    ));
                }
                branches_by_pair.insert(display_pair(a, b), wire.resistance);
            }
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
                let (low, high) = ordered_pair(node_id, neighbour);
                pairs.insert(if low == 0 { (high, 0) } else { (low, high) });
            }
        }

        for (from, to) in pairs {
            if branches_by_pair.contains_key(&(from, to)) {
                warnings.push(BuildWarning::SupersededConnection { from, to });
                continue;
            }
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
            branches_by_pair.insert((from, to), resistance);
        }

        let mut branches = Vec::with_capacity(branches_by_pair.len());
        for ((from, to), resistance) in branches_by_pair {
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
    UnknownNeighbour {
        node_id: u64,
        neighbour: u64,
    },
    /// The same unordered pair is declared as a connection and as an explicit
    /// wire. The wire resistance is used and the implicit one is ignored, so the
    /// pair is not counted as two parallel resistors.
    SupersededConnection {
        from: u64,
        to: u64,
    },
}

impl fmt::Display for BuildWarning {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNeighbour { node_id, neighbour } => write!(
                output,
                "connection {node_id}-{neighbour} skipped: node {neighbour} is not registered in this network"
            ),
            Self::SupersededConnection { from, to } => write!(
                output,
                "connection {}-{} is also an explicit wire; the wire resistance is used",
                endpoint(*from),
                endpoint(*to)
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
    Wire {
        a: u64,
        b: u64,
        resistance: f64,
        error: WireError,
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
            Self::Wire {
                a,
                b,
                resistance,
                error,
            } => write!(
                output,
                "wire {} at {resistance:?} Ω: {error}",
                pair_label(*a, *b)
            ),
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

/// Sort a wire endpoint pair so `(2, 1)` and `(1, 2)` are the same key. Ground
/// sorts first naturally because it is id `0`.
fn ordered_pair(a: u64, b: u64) -> (u64, u64) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Keep ground pairs oriented node -> ground in the solve report, matching the
/// P2 branch order and wording (`2-ground`, never `ground-2`).
fn display_pair(a: u64, b: u64) -> (u64, u64) {
    let (a, b) = ordered_pair(a, b);
    if a == 0 { (b, 0) } else { (a, b) }
}

fn wire_solve_error(wire: &WireRecord, error: WireError) -> SolveError {
    let (a, b) = wire.pair();
    SolveError::Wire {
        a,
        b,
        resistance: wire.resistance,
        error,
    }
}

fn normalise_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

fn format_position([x, y, z]: [i32; 3]) -> String {
    format!("{x} {y} {z}")
}

/// Render a wire pair with ground last, matching the branch report (`2-ground`,
/// never `ground-2`). Non-ground pairs keep their sorted order.
pub(crate) fn pair_label(a: u64, b: u64) -> String {
    let (a, b) = ordered_pair(a, b);
    let (from, to) = if a == 0 { (b, 0) } else { (a, b) };
    format!("{}-{}", endpoint(from), endpoint(to))
}

pub(crate) fn endpoint(node_id: u64) -> String {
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

    fn two_nodes(network_id: u64) -> GridRegistry {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(network_id, 1, [0, 64, 0], 5.0, 0.0, &[]))
            .unwrap();
        registry
            .upsert(record(network_id, 2, [2, 64, 0], 0.0, 0.0, &[]))
            .unwrap();
        registry
    }

    #[test]
    fn wire_add_and_remove_round_trip() {
        let mut registry = two_nodes(7);

        // Reversed order on purpose: the stored record and key are sorted.
        registry.add_wire(7, 2, 1, 10.0).unwrap();
        let expected = registry
            .wires(7)
            .expect("wire map")
            .get(&(1, 2))
            .expect("sorted pair")
            .clone();
        assert_eq!((expected.a, expected.b), (1, 2));
        assert_eq!(expected.resistance, 10.0);
        assert_eq!(registry.wire_count(), 1);

        assert_eq!(registry.remove_wire(7, 1, 2), Ok(expected));
        assert!(registry.wires(7).is_none());
        assert_eq!(registry.wire_count(), 0);
        // Unwiring never touches the connector records.
        assert_eq!(registry.node_count(), 2);
        assert_eq!(
            registry.remove_wire(7, 1, 2),
            Err(WireError::UnknownWire {
                network_id: 7,
                a: 1,
                b: 2,
            })
        );
    }

    #[test]
    fn wire_duplicate_pair_is_refused_in_both_orders() {
        let mut registry = two_nodes(7);
        registry.add_wire(7, 1, 2, 10.0).unwrap();

        assert_eq!(
            registry.add_wire(7, 2, 1, 20.0),
            Err(WireError::DuplicatePair {
                network_id: 7,
                a: 1,
                b: 2,
                resistance: 10.0,
            })
        );
        assert_eq!(registry.wires(7).expect("wire map").len(), 1);
        assert_eq!(registry.wires(7).unwrap()[&(1, 2)].resistance, 10.0);
    }

    #[test]
    fn wire_self_and_unknown_endpoints_are_refused() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 0.0, &[]))
            .unwrap();

        assert_eq!(
            registry.add_wire(7, 1, 1, 5.0),
            Err(WireError::SelfWire { node_id: 1 })
        );
        assert_eq!(
            registry.add_wire(7, 0, 0, 5.0),
            Err(WireError::SelfWire { node_id: 0 })
        );
        assert!(matches!(
            registry.add_wire(7, 1, 99, 5.0),
            Err(WireError::UnknownNode {
                network_id: 7,
                node_id: 99,
            })
        ));
        assert_eq!(
            registry.add_wire(8, 1, 0, 5.0),
            Err(WireError::UnknownNetwork(8))
        );
        // Ground is a valid endpoint even though no connector owns node 0.
        registry.add_wire(7, 0, 1, 5.0).unwrap();
    }

    #[test]
    fn wire_resistance_must_be_positive_and_finite() {
        let mut registry = two_nodes(7);

        for resistance in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(
                matches!(
                    registry.add_wire(7, 1, 2, resistance),
                    Err(WireError::NonFiniteResistance { .. })
                ),
                "resistance {resistance} should be refused"
            );
        }
        for resistance in [0.0, -0.0, -1.0, MAX_RESISTANCE + 1.0] {
            assert!(
                matches!(
                    registry.add_wire(7, 1, 2, resistance),
                    Err(WireError::ResistanceOutOfRange(_))
                ),
                "resistance {resistance} should be refused"
            );
        }
        assert!(registry.wires(7).is_none());
    }

    #[test]
    fn series_wires_solve_without_any_connection() {
        // Both connectors use 0 Ω and declare no connection: every branch of
        // this circuit is an explicit wire.
        let mut registry = two_nodes(7);
        registry.add_wire(7, 1, 2, 10.0).unwrap();
        registry.add_wire(7, 2, 0, 20.0).unwrap();

        let built = registry.build(7).unwrap();
        assert_eq!(built.branch_count(), 2);
        assert!(built.warnings().is_empty());

        let solved = registry.solve(7).unwrap();
        close(node_voltage(&solved, 1), 5.0);
        close(node_voltage(&solved, 2), 5.0 * 20.0 / 30.0);
        close(branch_current(&solved, 1, 2), 5.0 / 30.0);
        close(branch_current(&solved, 2, 0), 5.0 / 30.0);
        close(solved.sources[0].delivered_current, 5.0 / 30.0);
    }

    #[test]
    fn parallel_wires_solve_through_explicit_branches() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 0.0, &[]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 0.0, &[]))
            .unwrap();
        registry
            .upsert(record(7, 3, [4, 64, 0], 0.0, 0.0, &[]))
            .unwrap();
        registry.add_wire(7, 1, 2, 10.0).unwrap();
        registry.add_wire(7, 1, 3, 20.0).unwrap();
        registry.add_wire(7, 2, 0, 10.0).unwrap();
        registry.add_wire(7, 3, 0, 20.0).unwrap();

        let solved = registry.solve(7).unwrap();
        close(node_voltage(&solved, 1), 5.0);
        close(node_voltage(&solved, 2), 2.5);
        close(node_voltage(&solved, 3), 2.5);
        close(branch_current(&solved, 1, 2), 0.25);
        close(branch_current(&solved, 1, 3), 0.125);
        close(branch_current(&solved, 2, 0), 0.25);
        close(branch_current(&solved, 3, 0), 0.125);
        close(solved.sources[0].delivered_current, 0.375);
    }

    #[test]
    fn an_explicit_wire_supersedes_the_connection_on_the_same_pair() {
        let mut registry = GridRegistry::new();
        registry
            .upsert(record(7, 1, [0, 64, 0], 5.0, 10.0, &[2]))
            .unwrap();
        registry
            .upsert(record(7, 2, [2, 64, 0], 0.0, 20.0, &[1, 0]))
            .unwrap();
        registry.add_wire(7, 2, 1, 30.0).unwrap();

        let built = registry.build(7).unwrap();
        // 1-2 is one 30 Ω wire, not the 10 Ω connection in parallel with it.
        assert_eq!(built.branch_count(), 2);
        let solved = registry.solve(7).unwrap();
        close(node_voltage(&solved, 2), 5.0 * 20.0 / 50.0);
        close(branch_current(&solved, 1, 2), 5.0 / 50.0);
        close(branch_current(&solved, 2, 0), 5.0 / 50.0);
        assert_eq!(
            solved.warnings,
            vec![BuildWarning::SupersededConnection { from: 1, to: 2 }]
        );
        assert!(
            solved
                .lines()
                .iter()
                .any(|line| line.contains("is also an explicit wire"))
        );
    }

    #[test]
    fn wire_limit_is_enforced_per_network() {
        let mut registry = GridRegistry::new();
        for node_id in 1..=92u64 {
            registry
                .upsert(record(7, node_id, [node_id as i32, 64, 0], 0.0, 0.0, &[]))
                .unwrap();
        }

        let mut added = 0;
        'pairs: for a in 1..=92u64 {
            for b in (a + 1)..=92u64 {
                if added == MAX_WIRES_PER_NETWORK {
                    break 'pairs;
                }
                registry.add_wire(7, a, b, 1.0).unwrap();
                added += 1;
            }
        }
        assert_eq!(added, MAX_WIRES_PER_NETWORK);
        assert_eq!(
            registry.wires(7).expect("wire map").len(),
            MAX_WIRES_PER_NETWORK
        );
        assert_eq!(registry.wire_count(), MAX_WIRES_PER_NETWORK);

        // Node 91 and 92 have the very last pair in lexicographic order, so it
        // is certainly not among the first 4096 wires.
        assert_eq!(
            registry.add_wire(7, 91, 92, 1.0),
            Err(WireError::TooManyWires {
                network_id: 7,
                count: MAX_WIRES_PER_NETWORK + 1,
                maximum: MAX_WIRES_PER_NETWORK,
            })
        );
    }

    #[test]
    fn a_wire_whose_node_disappeared_refuses_the_solve() {
        let mut registry = two_nodes(7);
        registry.add_wire(7, 1, 2, 10.0).unwrap();

        registry.remove_at([2, 64, 0]);
        // The network keeps its wire (and node 1), so `/powergrid wires` can
        // still list and remove it.
        assert_eq!(registry.node_count(), 1);
        assert_eq!(registry.wires(7).expect("wire map").len(), 1);
        let error = registry.solve(7).unwrap_err();
        assert!(
            matches!(
                error,
                SolveError::Wire {
                    a: 1,
                    b: 2,
                    resistance: 10.0,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(error.to_string().contains("has no node 2"));

        // Removing the last node keeps a node-less network alive only while it
        // still has wires; solve then reports EmptyNetwork, not UnknownNetwork.
        registry.remove_at([0, 64, 0]);
        assert!(registry.network(7).expect("network entry").is_empty());
        assert_eq!(registry.solve(7), Err(SolveError::EmptyNetwork(7)));
        registry.remove_wire(7, 1, 2).unwrap();
        assert!(registry.network(7).is_none());
    }

    #[test]
    fn wired_solves_are_bit_identical() {
        let mut registry = two_nodes(7);
        registry.add_wire(7, 1, 2, 10.0).unwrap();
        registry.add_wire(7, 2, 0, 20.0).unwrap();

        let first = registry.solve(7).unwrap();
        let second = registry.solve(7).unwrap();
        assert_eq!(first, second);
        for (left, right) in first.branches.iter().zip(&second.branches) {
            assert_eq!(left.current.to_bits(), right.current.to_bits());
            assert_eq!(left.power.to_bits(), right.power.to_bits());
        }
        for (left, right) in first.nodes.iter().zip(&second.nodes) {
            assert_eq!(left.voltage.to_bits(), right.voltage.to_bits());
        }
    }
}
