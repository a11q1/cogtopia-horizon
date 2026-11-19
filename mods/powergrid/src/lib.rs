//! `powergrid` P0: a persistent connector block entity.
//!
//! This mod owns exactly one block and one block entity type, both named
//! `powergrid:connector`. The block entity keeps a small, validated payload in
//! its saved NBT and exposes it through `/powergrid info` and `/powergrid set`.
//! It deliberately does not call the DC solver, draw wires or spawn an entity:
//! those layers are later phases (see `README.md`).
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `network_id` | `Long` | u64 network id; `0` means unassigned |
//! | `node_id` | `Long` | u64 node id; `0` means unassigned |
//! | `voltage` | `Double` | finite, within ±1 000 000 V |
//! | `resistance` | `Double` | finite, `0.0 ..= 1 000 000 000.0` Ω |
//! | `connections` | `List<Long>` | u64 neighbour node ids, at most 64 |
//! | `name` | `String` | connector name, empty by default, 128 chars max |
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityRef, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, Flow, Hooks, Host, LevelRef,
    RegisterCommandsEvent, Registrar, RegistrationContext, RunModCommandEvent, ServerHost, Tag,
    Text,
};

/// The block and block entity type id. The manifest owns the `powergrid` namespace.
const CONNECTOR_ID: &str = "powergrid:connector";
/// The type path passed to `Registrar::block_entity_type`; the namespace comes from the manifest.
const CONNECTOR_PATH: &str = "connector";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// P0 bound for `connections`. Real wire networks refine this later.
const MAX_CONNECTIONS: usize = 64;
/// P0 bound for `name`, in Unicode scalar values.
const MAX_NAME_CHARS: usize = 128;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;
/// P0 voltage bound: 1 MV. The sign is meaningful (Power Grid source conventions).
const MAX_VOLTAGE: f64 = 1_000_000.0;
/// P0 resistance bound: 1 GΩ. Zero is an ideal connector, not a missing value.
const MAX_RESISTANCE: f64 = 1_000_000_000.0;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static CONNECTOR_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

#[derive(Default)]
struct Mod;

/// The payload of one connector, decoded from its saved NBT.
#[derive(Clone, Debug, PartialEq)]
struct Connector {
    network_id: u64,
    node_id: u64,
    voltage: f64,
    resistance: f64,
    connections: Vec<u64>,
    name: String,
}

impl Connector {
    /// A fresh connector: no network, no node, 0 V, 0 Ω, no connections and no
    /// name. `network_id = 0` and `node_id = 0` mean "unassigned"; they are not
    /// claimed ids.
    fn marker() -> Self {
        Self {
            network_id: 0,
            node_id: 0,
            voltage: 0.0,
            resistance: 0.0,
            connections: Vec::new(),
            name: String::new(),
        }
    }

    /// Encode the payload in the documented schema. Every value that reaches
    /// `encode` has already been validated by `decode` or by `read_set_values`.
    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("network_id".into(), Tag::Long(self.network_id as i64));
        nbt.insert("node_id".into(), Tag::Long(self.node_id as i64));
        nbt.insert("voltage".into(), Tag::Double(self.voltage.to_bits()));
        nbt.insert("resistance".into(), Tag::Double(self.resistance.to_bits()));
        let connections = self
            .connections
            .iter()
            .map(|id| Tag::Long(*id as i64))
            .collect();
        nbt.insert("connections".into(), Tag::List(connections));
        nbt.insert("name".into(), Tag::String(self.name.as_str().into()));
        nbt
    }

    /// Decode and validate a saved payload. Every failure is a typed message;
    /// no field is indexed before its length or type is checked.
    fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = match field(nbt, "version") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err("version must be an int".to_owned()),
            None => return Err("missing version".to_owned()),
        };
        if version != SCHEMA_VERSION {
            return Err(format!("unsupported version {version}"));
        }

        let network_id = read_u64(nbt, "network_id")?;
        let node_id = read_u64(nbt, "node_id")?;
        let voltage = read_double(nbt, "voltage")?;
        let resistance = read_double(nbt, "resistance")?;

        let connections = match field(nbt, "connections") {
            Some(Tag::List(entries)) => {
                if entries.len() > MAX_CONNECTIONS {
                    return Err(format!(
                        "connections holds {} entries; the P0 limit is {MAX_CONNECTIONS}",
                        entries.len()
                    ));
                }
                let mut ids = Vec::with_capacity(entries.len());
                for (index, entry) in entries.iter().enumerate() {
                    match entry {
                        Tag::Long(value) => ids.push(*value as u64),
                        _ => {
                            return Err(format!("connections[{index}] must be a long"));
                        }
                    }
                }
                ids
            }
            Some(_) => return Err("connections must be a list".to_owned()),
            None => return Err("missing connections".to_owned()),
        };

        let name = match field(nbt, "name") {
            Some(Tag::String(value)) => value
                .to_string()
                .map_err(|_| "name is not valid UTF-16".to_owned())?,
            Some(_) => return Err("name must be a string".to_owned()),
            None => return Err("missing name".to_owned()),
        };

        let connector = Self {
            network_id,
            node_id,
            voltage: normalise_zero(voltage),
            resistance: normalise_zero(resistance),
            connections,
            name,
        };
        connector.validate()?;
        Ok(connector)
    }

    /// The shared value checks. Used by `decode` and by `/powergrid set` before
    /// anything is written, so invalid values never reach a saved compound.
    fn validate(&self) -> Result<(), String> {
        check_voltage(self.voltage)?;
        check_resistance(self.resistance)?;
        if self.name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }
        Ok(())
    }

    /// The payload in SNBT-like form, for `/powergrid info` and command feedback.
    fn snbt(&self) -> String {
        let connections = self
            .connections
            .iter()
            .map(|id| format!("{id}L"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{version:{SCHEMA_VERSION},network_id:{}L,node_id:{}L,voltage:{:?}d,resistance:{:?}d,connections:[{}],name:{:?}}}",
            self.network_id, self.node_id, self.voltage, self.resistance, connections, self.name,
        )
    }
}

/// The one block entity Part of `powergrid:connector`.
struct ConnectorPart;

#[mod_api::horizon_part]
impl BlockPart for ConnectorPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for ConnectorPart {
    /// Make the block entity tick. Asked once per block state when a world opens.
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// Read the saved payload every tick. An empty compound is the state the
    /// engine creates on placement, so the first tick writes the marker. Later
    /// ticks are read-only: an invalid tag is left untouched for
    /// `/powergrid info` to report, never repaired silently or allowed to panic.
    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Connector::marker().encode();
            return;
        }
        // Read-only validation. Answering Unchanged avoids dirtying the chunk
        // when nothing was edited. There is no solver and no per-tick write.
        let _ = Connector::decode(&event.entity.nbt);
        *event.reply = BlockEntityTickReply::Unchanged;
    }

    /// Publish the canonical payload to clients when the chunk is sent or the
    /// block changes. The client stores it in its copy of `nbt`; nothing draws it.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Connector::decode(&event.entity.nbt)
            .ok()
            .map(|connector| connector.encode())
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the block entity type and attach its Part. `.blocks` binds the
    /// type to the data-declared block `powergrid:connector`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r
            .block_entity_type(CONNECTOR_PATH)
            .blocks(&[CONNECTOR_ID])
            .build();
        let _ = CONNECTOR_KIND.set(kind);
        if let Err(error) = r.block_entity_part(&kind, ConnectorPart) {
            // Registration is once per process; a refused Part leaves the block
            // without behaviour, so surface it in the log instead of panicking.
            eprintln!("powergrid: cannot attach the connector block entity Part: {error}");
        }
    }

    /// `/powergrid info` reads, `/powergrid set` writes persistent world data.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("powergrid info"));
        event.commands.push(Command::new(
            "powergrid info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op(
            "powergrid set <network:integer> <node:integer> <voltage:number> <resistance:number>",
            2,
        ));
    }

    /// Execute an already parsed `/powergrid` usage. The server has checked
    /// permissions and resolved the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("powergrid") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("info") => info_connector(host, event),
            Some("set") => set_connector(host, event),
            _ => Err(
                "usage: /powergrid info [<x> <y> <z>] | /powergrid set <network> <node> <voltage> <resistance>"
                    .to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("powergrid: {error}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}

/// The four values `/powergrid set` writes, already range-checked.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SetValues {
    network_id: u64,
    node_id: u64,
    voltage: f64,
    resistance: f64,
}

impl SetValues {
    /// Apply the checked values while keeping the fields this command does not
    /// own: `connections` and `name` survive a `/powergrid set`.
    fn apply(self, mut connector: Connector) -> Connector {
        connector.network_id = self.network_id;
        connector.node_id = self.node_id;
        connector.voltage = self.voltage;
        connector.resistance = self.resistance;
        connector
    }
}

/// `/powergrid set`: validate every argument, then replace the four owned fields
/// of the connector under the player's feet. An invalid saved payload is refused
/// instead of being overwritten, and no value is written before all checks pass.
fn set_connector(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let values = read_set_values(event.command)?;
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_connector(host, level, pos)?;
    let connector = match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => Connector::decode(&nbt)
            .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?,
        _ => Connector::marker(),
    };
    let updated = values.apply(connector);
    updated
        .validate()
        .map_err(|error| format!("refusing to write {}: {error}", format_pos(pos)))?;
    let nbt = updated.encode();
    match entity.replace_data(host, nbt) {
        Ok(true) => Ok(format!("stored at {}: {}", format_pos(pos), updated.snbt())),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            updated.snbt()
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// Read and range-check `<network> <node> <voltage> <resistance>`. Integer
/// arguments arrive as `i32`; negative ids are refused because the stored ids
/// are unsigned. `voltage` and `resistance` arrive as finite doubles from the
/// dispatcher, but the checks are repeated here so the pure function is safe on
/// its own.
fn read_set_values(inv: &CommandInvocation) -> Result<SetValues, String> {
    let network = int_argument(inv, "network")
        .ok_or_else(|| "missing integer argument <network>".to_owned())?;
    let node =
        int_argument(inv, "node").ok_or_else(|| "missing integer argument <node>".to_owned())?;
    let voltage = number_argument(inv, "voltage")
        .ok_or_else(|| "missing number argument <voltage>".to_owned())?;
    let resistance = number_argument(inv, "resistance")
        .ok_or_else(|| "missing number argument <resistance>".to_owned())?;

    if network < 0 {
        return Err(format!(
            "network must be between 0 and {}, got {network}",
            i32::MAX
        ));
    }
    if node < 0 {
        return Err(format!(
            "node must be between 0 and {}, got {node}",
            i32::MAX
        ));
    }
    check_voltage(voltage)?;
    check_resistance(resistance)?;

    Ok(SetValues {
        network_id: network as u64,
        node_id: node as u64,
        voltage: normalise_zero(voltage),
        resistance: normalise_zero(resistance),
    })
}

/// `/powergrid info`: decode the saved payload and print it as SNBT.
fn info_connector(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_connector(host, level, pos)?;
    let Some(nbt) = entity.data(host) else {
        return Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        ));
    };
    let connector = Connector::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    Ok(format!("NBT at {}: {}", format_pos(pos), connector.snbt()))
}

/// Resolve the target level and block position for `info`. Explicit coordinates
/// use the execution dimension (so `execute in` is honoured); omitted
/// coordinates use the block directly under the player's feet.
fn target(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<(LevelRef, [i32; 3]), String> {
    let Some(explicit) = explicit_position(event.command)? else {
        // No coordinates: the player's own level and the block under their
        // feet. `execute in` deliberately does not move this target.
        return feet_target(host, event.source);
    };

    // Explicit coordinates use the execution dimension, so `execute in` is
    // honoured. A player already in that dimension skips the id lookup.
    let source_level = match event.source {
        CommandSource::Player { player, .. } => player.level(host),
        _ => None,
    };
    let level = match source_level {
        Some(level) if level.dimension() == event.command.dimension => level,
        _ => {
            let dimension = event
                .command
                .dimension
                .id(host)
                .ok_or_else(|| "the execution dimension has no id".to_owned())?;
            host.level(&dimension)
                .ok_or_else(|| format!("dimension {dimension} is not loaded"))?
        }
    };
    Ok((level, explicit))
}

/// The block under the source player's feet: `floor(x)`, `floor(y) - 1`,
/// `floor(z)` in the player's own level. Console and command blocks are refused
/// because there is no player to stand on a block.
fn feet_target(host: &dyn Host, source: &CommandSource) -> Result<(LevelRef, [i32; 3]), String> {
    let CommandSource::Player { player, .. } = source else {
        return Err("run this as a player; the connector is under your feet".to_owned());
    };
    let entity = player.entity();
    let level = entity
        .level(host)
        .ok_or_else(|| "the player's level is unavailable".to_owned())?;
    let [x, y, z] = entity
        .position(host)
        .ok_or_else(|| "the player's position is unavailable".to_owned())?;
    let x = floor_coord(x, "x")?;
    let y = floor_coord(y, "y")?
        .checked_sub(1)
        .ok_or_else(|| "the player's Y is out of range".to_owned())?;
    let z = floor_coord(z, "z")?;
    let pos = [x, y, z];
    // `y - 1` can step one block past the bound even when `y` is inside it.
    check_pos(pos)?;
    Ok((level, pos))
}

/// The three integer arguments, all present or all absent.
fn explicit_position(inv: &CommandInvocation) -> Result<Option<[i32; 3]>, String> {
    let x = int_argument(inv, "x");
    let y = int_argument(inv, "y");
    let z = int_argument(inv, "z");
    match (x, y, z) {
        (None, None, None) => Ok(None),
        (Some(x), Some(y), Some(z)) => {
            let pos = [x, y, z];
            check_pos(pos)?;
            Ok(Some(pos))
        }
        _ => Err("give all of x, y and z, or none".to_owned()),
    }
}

fn int_argument(inv: &CommandInvocation, name: &str) -> Option<i32> {
    match inv.argument(name) {
        Some(CommandArgumentValue::Integer(value)) => Some(*value),
        _ => None,
    }
}

/// `number` arguments arrive as `Number`; `Integer` is accepted too so tests and
/// future callers can hand an exact whole number to the same code path.
fn number_argument(inv: &CommandInvocation, name: &str) -> Option<f64> {
    match inv.argument(name) {
        Some(CommandArgumentValue::Number(value)) => Some(*value),
        Some(CommandArgumentValue::Integer(value)) => Some(*value as f64),
        _ => None,
    }
}

/// Convert a player coordinate to a block coordinate without saturating or
/// accepting NaN/infinity.
fn floor_coord(value: f64, axis: &str) -> Result<i32, String> {
    if !value.is_finite() {
        return Err(format!("the player's {axis} is not finite"));
    }
    let floored = value.floor();
    if floored < -(WORLD_LIMIT as f64) || floored > WORLD_LIMIT as f64 {
        return Err(format!("the player's {axis} is outside the world bound"));
    }
    Ok(floored as i32)
}

fn check_pos(pos: [i32; 3]) -> Result<(), String> {
    if pos
        .iter()
        .any(|value| *value < -WORLD_LIMIT || *value > WORLD_LIMIT)
    {
        return Err(format!("coordinates must be within ±{WORLD_LIMIT}"));
    }
    Ok(())
}

fn check_voltage(value: f64) -> Result<(), String> {
    if !value.is_finite() {
        return Err("voltage must be finite".to_owned());
    }
    if value.abs() > MAX_VOLTAGE {
        return Err(format!(
            "voltage must be within ±{MAX_VOLTAGE} V, got {value}"
        ));
    }
    Ok(())
}

fn check_resistance(value: f64) -> Result<(), String> {
    if !value.is_finite() {
        return Err("resistance must be finite".to_owned());
    }
    if !(0.0..=MAX_RESISTANCE).contains(&value) {
        return Err(format!(
            "resistance must be between 0 and {MAX_RESISTANCE} Ω, got {value}"
        ));
    }
    Ok(())
}

/// Normalise negative zero so equal contents have equal encodings.
fn normalise_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

fn find_connector(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Result<BlockEntityRef, String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a {CONNECTOR_ID} there",
            format_pos(pos)
        ));
    };
    if !is_connector(host, entity) {
        return Err(format!(
            "the block entity at {} is not {CONNECTOR_ID}",
            format_pos(pos)
        ));
    }
    Ok(entity)
}

/// Whether the handle is the type this mod declared. The key is captured during
/// registration; if registration never ran, nothing is accepted.
fn is_connector(host: &dyn Host, entity: BlockEntityRef) -> bool {
    match CONNECTOR_KIND.get() {
        Some(expected) => entity.kind(host) == Some(*expected),
        None => false,
    }
}

fn format_pos([x, y, z]: [i32; 3]) -> String {
    format!("{x} {y} {z}")
}

/// Read a compound entry without allocating a UTF-16 key per lookup.
fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

fn read_u64(nbt: &Compound, key: &str) -> Result<u64, String> {
    match field(nbt, key) {
        Some(Tag::Long(value)) => Ok(*value as u64),
        Some(_) => Err(format!("{key} must be a long")),
        None => Err(format!("missing {key}")),
    }
}

fn read_double(nbt: &Compound, key: &str) -> Result<f64, String> {
    match field(nbt, key) {
        Some(Tag::Double(bits)) => Ok(f64::from_bits(*bits)),
        Some(_) => Err(format!("{key} must be a double")),
        None => Err(format!("missing {key}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::prelude::PlayersHost;
    use mod_api::testing::FakeHost;
    use mod_api::{
        BlockEntityUpdateTagEvent, CommandArgument, DimensionKey, ModBlockEntity,
        ModBlockEntityView, PermissionLevel,
    };

    fn invocation(literals: &[&str], arguments: Vec<CommandArgument>) -> CommandInvocation {
        CommandInvocation::new(
            literals.iter().map(|word| (*word).to_owned()).collect(),
            arguments,
            DimensionKey::OVERWORLD,
            [0.0, 64.0, 0.0],
        )
    }

    fn int_arg(name: &str, value: i32) -> CommandArgument {
        CommandArgument::new(name.to_owned(), CommandArgumentValue::Integer(value))
    }

    fn number_arg(name: &str, value: f64) -> CommandArgument {
        CommandArgument::new(name.to_owned(), CommandArgumentValue::Number(value))
    }

    fn set_invocation(arguments: Vec<CommandArgument>) -> CommandInvocation {
        invocation(&["powergrid", "set"], arguments)
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let connector = Connector {
            network_id: u64::MAX,
            node_id: 42,
            voltage: -12.5,
            resistance: 0.25,
            connections: vec![1, 2, u64::MAX],
            name: "main bus".to_owned(),
        };
        assert_eq!(Connector::decode(&connector.encode()), Ok(connector));
    }

    #[test]
    fn non_finite_and_out_of_range_values_are_refused() {
        let with_voltage = |value: f64| {
            let mut nbt = Connector::marker().encode();
            nbt.insert("voltage".into(), Tag::Double(value.to_bits()));
            nbt
        };
        assert!(Connector::decode(&with_voltage(f64::NAN)).is_err());
        assert!(Connector::decode(&with_voltage(f64::INFINITY)).is_err());
        assert!(Connector::decode(&with_voltage(f64::NEG_INFINITY)).is_err());
        assert!(Connector::decode(&with_voltage(MAX_VOLTAGE + 1.0)).is_err());

        let with_resistance = |value: f64| {
            let mut nbt = Connector::marker().encode();
            nbt.insert("resistance".into(), Tag::Double(value.to_bits()));
            nbt
        };
        assert!(Connector::decode(&with_resistance(f64::NAN)).is_err());
        assert!(Connector::decode(&with_resistance(-0.001)).is_err());
        assert!(Connector::decode(&with_resistance(MAX_RESISTANCE + 1.0)).is_err());
    }

    #[test]
    fn malformed_schemas_are_refused_without_panicking() {
        assert!(Connector::decode(&Compound::new()).is_err());

        let mut future = Connector::marker().encode();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Connector::decode(&future).is_err());

        let mut wrong_type = Connector::marker().encode();
        wrong_type.insert("network_id".into(), Tag::Int(1));
        assert!(Connector::decode(&wrong_type).is_err());

        let mut bad_entry = Connector::marker().encode();
        bad_entry.insert("connections".into(), Tag::List(vec![Tag::Int(1)]));
        assert!(Connector::decode(&bad_entry).is_err());

        assert!(
            Connector::decode(
                &Connector {
                    connections: vec![1; MAX_CONNECTIONS + 1],
                    ..Connector::marker()
                }
                .encode()
            )
            .is_err()
        );

        assert!(
            Connector::decode(
                &Connector {
                    name: "x".repeat(MAX_NAME_CHARS + 1),
                    ..Connector::marker()
                }
                .encode()
            )
            .is_err()
        );
    }

    #[test]
    fn first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(CONNECTOR_ID.to_owned(), Default::default());

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ConnectorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Changed);
        assert_eq!(Connector::decode(&entity.nbt), Ok(Connector::marker()));

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ConnectorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Unchanged);
    }

    #[test]
    fn invalid_nbt_is_left_untouched_by_the_tick() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(CONNECTOR_ID.to_owned(), Default::default());
        entity.nbt.insert("version".into(), Tag::Int(99));
        let before = entity.nbt.clone();

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [0, 64, 0],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ConnectorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Unchanged);
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn update_tag_publishes_the_canonical_payload() {
        let connector = Connector {
            network_id: 7,
            node_id: 9,
            voltage: 240.0,
            resistance: 0.5,
            connections: vec![11, 12],
            name: "bus".to_owned(),
        };
        let mut entity = ModBlockEntity::new(CONNECTOR_ID.to_owned(), Default::default());
        entity.nbt = connector.encode();
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        let tag = ConnectorPart
            .block_entity_update_tag(&mut event)
            .expect("valid payload");
        assert_eq!(Connector::decode(&tag), Ok(connector));
    }

    #[test]
    fn info_coordinates_are_all_or_nothing() {
        let none = invocation(&["powergrid", "info"], vec![]);
        assert_eq!(explicit_position(&none), Ok(None));

        let partial = invocation(&["powergrid", "info"], vec![int_arg("x", 1)]);
        assert!(explicit_position(&partial).is_err());

        let all = invocation(
            &["powergrid", "info"],
            vec![int_arg("x", 1), int_arg("y", 2), int_arg("z", 3)],
        );
        assert_eq!(explicit_position(&all), Ok(Some([1, 2, 3])));

        let outside = invocation(
            &["powergrid", "info"],
            vec![
                int_arg("x", WORLD_LIMIT + 1),
                int_arg("y", 2),
                int_arg("z", 3),
            ],
        );
        assert!(explicit_position(&outside).is_err());
    }

    #[test]
    fn set_arguments_refuse_negative_ids_and_bad_numbers() {
        let valid = set_invocation(vec![
            int_arg("network", 7),
            int_arg("node", 9),
            number_arg("voltage", 240.0),
            number_arg("resistance", 0.5),
        ]);
        assert_eq!(
            read_set_values(&valid),
            Ok(SetValues {
                network_id: 7,
                node_id: 9,
                voltage: 240.0,
                resistance: 0.5,
            })
        );

        let negative_network = set_invocation(vec![
            int_arg("network", -1),
            int_arg("node", 9),
            number_arg("voltage", 240.0),
            number_arg("resistance", 0.5),
        ]);
        assert!(read_set_values(&negative_network).is_err());

        let negative_node = set_invocation(vec![
            int_arg("network", 7),
            int_arg("node", -1),
            number_arg("voltage", 240.0),
            number_arg("resistance", 0.5),
        ]);
        assert!(read_set_values(&negative_node).is_err());

        for voltage in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            MAX_VOLTAGE + 1.0,
        ] {
            let command = set_invocation(vec![
                int_arg("network", 7),
                int_arg("node", 9),
                number_arg("voltage", voltage),
                number_arg("resistance", 0.5),
            ]);
            assert!(
                read_set_values(&command).is_err(),
                "voltage {voltage} should be refused"
            );
        }

        for resistance in [f64::NAN, f64::INFINITY, -1.0, MAX_RESISTANCE + 1.0] {
            let command = set_invocation(vec![
                int_arg("network", 7),
                int_arg("node", 9),
                number_arg("voltage", 240.0),
                number_arg("resistance", resistance),
            ]);
            assert!(
                read_set_values(&command).is_err(),
                "resistance {resistance} should be refused"
            );
        }
    }

    #[test]
    fn set_keeps_connections_and_name() {
        let existing = Connector {
            network_id: 1,
            node_id: 2,
            voltage: 3.0,
            resistance: 4.0,
            connections: vec![10, 11],
            name: "bus".to_owned(),
        };
        let values = SetValues {
            network_id: 7,
            node_id: 9,
            voltage: -240.0,
            resistance: 0.5,
        };
        let updated = values.apply(existing);
        assert_eq!(updated.network_id, 7);
        assert_eq!(updated.node_id, 9);
        assert_eq!(updated.voltage, -240.0);
        assert_eq!(updated.resistance, 0.5);
        assert_eq!(updated.connections, vec![10, 11]);
        assert_eq!(updated.name, "bus");
        assert_eq!(Connector::decode(&updated.encode()), Ok(updated));
    }

    #[test]
    fn console_without_coordinates_is_refused_without_touching_a_block_entity() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::All,
        };
        let command = invocation(&["powergrid", "info"], vec![]);
        let mut event = RunModCommandEvent {
            source: &source,
            command: &command,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert_eq!(host.commands.feedback.len(), 1);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("run this as a player"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }

    #[test]
    fn a_foreign_block_entity_is_refused_by_type() {
        let mut host = FakeHost::new();
        let level = host.level.level();
        host.players.join(1, 100, level);
        host.level.block_entity([3, 64, 2]);
        let player = host.player(1).expect("joined player");
        let source = CommandSource::Player {
            player,
            permission: PermissionLevel::All,
        };
        let command = invocation(
            &["powergrid", "info"],
            vec![int_arg("x", 3), int_arg("y", 64), int_arg("z", 2)],
        );
        let mut event = RunModCommandEvent {
            source: &source,
            command: &command,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert_eq!(host.commands.feedback.len(), 1);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("is not powergrid:connector"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
