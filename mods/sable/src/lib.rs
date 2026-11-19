//! `sable` P0: a persistent sub-level anchor.
//!
//! This mod owns exactly one block and one block entity type, both named
//! `sable:subworld_anchor`. The block entity keeps a small, validated payload in
//! its saved NBT and exposes it through `/sable-anchor`. It deliberately does
//! not simulate physics, spawn a body entity or render the claimed blocks:
//! those need upstream APIs tracked as #18407, #18408 and #18409 (see
//! `README.md`).
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `origin` | `IntArray[3]` | anchor block position |
//! | `block_count` | `Int` | number of entries in `blocks` |
//! | `blocks` | `List<Compound{x,y,z}>` | blocks claimed by this sub-level |
//! | `body_id` | `Long` | body id; `0` means no body is assigned |
//! | `mass` | `Double` | finite and non-negative; `0` means unassigned |
//! | `name` | `String` | sub-level name, empty by default |
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityRef, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, Flow, Hooks, Host, LevelRef,
    RegisterCommandsEvent, Registrar, RegistrationContext, RunModCommandEvent, ServerHost, Tag,
    Text,
};

/// The block and block entity type id. The manifest owns the `sable` namespace.
const ANCHOR_ID: &str = "sable:subworld_anchor";
/// The type path passed to `Registrar::block_entity_type`; the namespace comes from the manifest.
const ANCHOR_PATH: &str = "subworld_anchor";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// P0 bound for `blocks`. A marker stores one block; a real assembly is a later phase.
const MAX_BLOCKS: usize = 4096;
/// P0 bound for `name`, in Unicode scalar values.
const MAX_NAME_CHARS: usize = 128;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static ANCHOR_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

#[derive(Default)]
struct Mod;

/// The payload of one anchor, decoded from its saved NBT.
#[derive(Clone, Debug, PartialEq)]
struct Anchor {
    origin: [i32; 3],
    blocks: Vec<[i32; 3]>,
    body_id: u64,
    mass: f64,
    name: String,
}

impl Anchor {
    /// A fresh marker at `pos`: one claimed block (the anchor itself), no body,
    /// no mass and no name. Those remain unassigned until a later phase.
    fn marker(pos: [i32; 3]) -> Self {
        Self {
            origin: pos,
            blocks: vec![pos],
            body_id: 0,
            mass: 0.0,
            name: String::new(),
        }
    }

    /// Encode the payload in the documented schema. Every value this build
    /// constructs is already valid; `decode` is the validating side.
    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("origin".into(), Tag::IntArray(self.origin.to_vec()));
        nbt.insert(
            "block_count".into(),
            Tag::Int(self.blocks.len().min(i32::MAX as usize) as i32),
        );
        let blocks = self
            .blocks
            .iter()
            .map(|position| {
                let [x, y, z] = *position;
                let mut block = Compound::new();
                block.insert("x".into(), Tag::Int(x));
                block.insert("y".into(), Tag::Int(y));
                block.insert("z".into(), Tag::Int(z));
                Tag::Compound(block)
            })
            .collect();
        nbt.insert("blocks".into(), Tag::List(blocks));
        nbt.insert("body_id".into(), Tag::Long(self.body_id as i64));
        nbt.insert("mass".into(), Tag::Double(self.mass.to_bits()));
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

        let origin = read_origin(nbt)?;
        let blocks = read_blocks(nbt)?;
        let declared_count = match field(nbt, "block_count") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err("block_count must be an int".to_owned()),
            None => return Err("missing block_count".to_owned()),
        };
        if declared_count < 0 || declared_count as usize != blocks.len() {
            return Err(format!(
                "block_count is {declared_count}, but blocks holds {} entries",
                blocks.len()
            ));
        }

        let body_id = match field(nbt, "body_id") {
            Some(Tag::Long(value)) => *value as u64,
            Some(_) => return Err("body_id must be a long".to_owned()),
            None => return Err("missing body_id".to_owned()),
        };

        let mass = match field(nbt, "mass") {
            Some(Tag::Double(bits)) => f64::from_bits(*bits),
            Some(_) => return Err("mass must be a double".to_owned()),
            None => return Err("missing mass".to_owned()),
        };
        if !mass.is_finite() {
            return Err("mass must be finite".to_owned());
        }
        if mass < 0.0 {
            return Err("mass must not be negative".to_owned());
        }
        // Normalise negative zero so equal contents have equal encodings.
        let mass = if mass == 0.0 { 0.0 } else { mass };

        let name = match field(nbt, "name") {
            Some(Tag::String(value)) => value
                .to_string()
                .map_err(|_| "name is not valid UTF-16".to_owned())?,
            Some(_) => return Err("name must be a string".to_owned()),
            None => return Err("missing name".to_owned()),
        };
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }

        Ok(Self {
            origin,
            blocks,
            body_id,
            mass,
            name,
        })
    }

    /// The payload in SNBT-like form, for `/sable-anchor get` and command feedback.
    fn snbt(&self) -> String {
        let blocks = self
            .blocks
            .iter()
            .map(|position| {
                let [x, y, z] = *position;
                format!("{{x:{x},y:{y},z:{z}}}")
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{version:{SCHEMA_VERSION},origin:[I;{},{},{}],block_count:{},blocks:[{}],body_id:{}L,mass:{:?}d,name:{:?}}}",
            self.origin[0],
            self.origin[1],
            self.origin[2],
            self.blocks.len(),
            blocks,
            self.body_id,
            self.mass,
            self.name,
        )
    }
}

/// The one block entity Part of `sable:subworld_anchor`.
struct AnchorPart;

#[mod_api::horizon_part]
impl BlockPart for AnchorPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for AnchorPart {
    /// Make the block entity tick. Asked once per block state when a world opens.
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// Read the saved payload every tick. An empty compound is the state the
    /// engine creates on placement, so the first tick writes the marker at the
    /// real block position. Existing data is only read and validated here: an
    /// invalid tag is left untouched for `/sable-anchor get` to report, never
    /// repaired silently or allowed to panic.
    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Anchor::marker(event.pos).encode();
            return;
        }
        // Read-only validation. No physics and no per-tick write: answering
        // Unchanged avoids dirtying the chunk when nothing was edited.
        let _ = Anchor::decode(&event.entity.nbt);
        *event.reply = BlockEntityTickReply::Unchanged;
    }

    /// Publish the canonical payload to clients when the chunk is sent or the
    /// block changes. The client stores it in its copy of `nbt`; nothing draws it.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Anchor::decode(&event.entity.nbt)
            .ok()
            .map(|anchor| anchor.encode())
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the block entity type and attach its Part. `.blocks` binds the
    /// type to the data-declared block `sable:subworld_anchor`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r
            .block_entity_type(ANCHOR_PATH)
            .blocks(&[ANCHOR_ID])
            .build();
        let _ = ANCHOR_KIND.set(kind);
        if let Err(error) = r.block_entity_part(&kind, AnchorPart) {
            // Registration is once per process; a refused Part leaves the block
            // without behaviour, so surface it in the log instead of panicking.
            eprintln!("sable: cannot attach the anchor block entity Part: {error}");
        }
    }

    /// `/sable-anchor set` and `get`, each with optional explicit coordinates.
    /// `set` changes persistent world data, so it needs gamemaster permission;
    /// `get` is readable by everyone.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::op("sable-anchor set", 2));
        event.commands.push(Command::op(
            "sable-anchor set <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::new("sable-anchor get"));
        event.commands.push(Command::new(
            "sable-anchor get <x:integer> <y:integer> <z:integer>",
        ));
    }

    /// Execute an already parsed `/sable-anchor` usage. The server has checked
    /// permissions and resolved the integer arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("sable-anchor") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("set") => set_anchor(host, event),
            Some("get") => get_anchor(host, event),
            _ => Err(
                "usage: /sable-anchor set [<x> <y> <z>] | /sable-anchor get [<x> <y> <z>]"
                    .to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("sable-anchor: {error}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}

/// `/sable-anchor set`: replace the payload of the anchor at the target with a
/// fresh marker. `replace_data` retains the block entity's identity and
/// position metadata and sends the update to clients.
fn set_anchor(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_anchor(host, level, pos)?;
    let anchor = Anchor::marker(pos);
    let nbt = anchor.encode();
    match entity.replace_data(host, nbt) {
        Ok(true) => Ok(format!("stored at {}: {}", format_pos(pos), anchor.snbt())),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            anchor.snbt()
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// `/sable-anchor get`: decode the saved payload and print it as SNBT.
fn get_anchor(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_anchor(host, level, pos)?;
    let Some(nbt) = entity.data(host) else {
        return Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        ));
    };
    let anchor = Anchor::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    Ok(format!("NBT at {}: {}", format_pos(pos), anchor.snbt()))
}

/// Resolve the target level and block position. Explicit coordinates use the
/// execution dimension (so `execute in` is honoured); omitted coordinates use
/// the block directly under the player's feet: `floor(x)`, `floor(y) - 1`,
/// `floor(z)` in the player's own level.
fn target(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<(LevelRef, [i32; 3]), String> {
    let Some(explicit) = explicit_position(event.command)? else {
        // No coordinates: the player's own level and the block under their
        // feet. `execute in` deliberately does not move this target.
        let CommandSource::Player { player, .. } = event.source else {
            return Err("run this as a player or give <x> <y> <z>".to_owned());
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
        return Ok((level, pos));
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

fn find_anchor(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Result<BlockEntityRef, String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a {ANCHOR_ID} there",
            format_pos(pos)
        ));
    };
    if !is_anchor(host, entity) {
        return Err(format!(
            "the block entity at {} is not {ANCHOR_ID}",
            format_pos(pos)
        ));
    }
    Ok(entity)
}

/// Whether the handle is the type this mod declared. The key is captured during
/// registration; if registration never ran, nothing is accepted.
fn is_anchor(host: &dyn Host, entity: BlockEntityRef) -> bool {
    match ANCHOR_KIND.get() {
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

fn read_origin(nbt: &Compound) -> Result<[i32; 3], String> {
    let Some(tag) = field(nbt, "origin") else {
        return Err("missing origin".to_owned());
    };
    let Tag::IntArray(values) = tag else {
        return Err("origin must be an int array".to_owned());
    };
    let [x, y, z]: [i32; 3] = values
        .as_slice()
        .try_into()
        .map_err(|_| "origin must hold exactly three ints".to_owned())?;
    check_pos([x, y, z]).map_err(|error| format!("origin: {error}"))?;
    Ok([x, y, z])
}

fn read_blocks(nbt: &Compound) -> Result<Vec<[i32; 3]>, String> {
    let Some(tag) = field(nbt, "blocks") else {
        return Err("missing blocks".to_owned());
    };
    let Tag::List(entries) = tag else {
        return Err("blocks must be a list".to_owned());
    };
    if entries.is_empty() {
        return Err("blocks must not be empty".to_owned());
    }
    if entries.len() > MAX_BLOCKS {
        return Err(format!(
            "blocks holds {} entries; the P0 limit is {MAX_BLOCKS}",
            entries.len()
        ));
    }
    let mut blocks = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let Tag::Compound(compound) = entry else {
            return Err(format!("blocks[{index}] must be a compound"));
        };
        let x = read_int(compound, "x").map_err(|error| format!("blocks[{index}].x: {error}"))?;
        let y = read_int(compound, "y").map_err(|error| format!("blocks[{index}].y: {error}"))?;
        let z = read_int(compound, "z").map_err(|error| format!("blocks[{index}].z: {error}"))?;
        let pos = [x, y, z];
        check_pos(pos).map_err(|error| format!("blocks[{index}]: {error}"))?;
        blocks.push(pos);
    }
    Ok(blocks)
}

fn read_int(compound: &Compound, key: &str) -> Result<i32, String> {
    match field(compound, key) {
        Some(Tag::Int(value)) => Ok(*value),
        Some(_) => Err(format!("{key} must be an int")),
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

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let anchor = Anchor {
            origin: [10, -20, 30],
            blocks: vec![[10, -20, 30], [11, -20, 30]],
            body_id: u64::MAX,
            mass: 12.5,
            name: "rig".to_owned(),
        };
        assert_eq!(Anchor::decode(&anchor.encode()), Ok(anchor));
    }

    #[test]
    fn non_finite_and_negative_mass_are_refused() {
        let with_mass = |bits: u64| {
            let mut nbt = Anchor::marker([0, 64, 0]).encode();
            nbt.insert("mass".into(), Tag::Double(bits));
            nbt
        };
        assert!(Anchor::decode(&with_mass(f64::NAN.to_bits())).is_err());
        assert!(Anchor::decode(&with_mass(f64::INFINITY.to_bits())).is_err());
        assert!(Anchor::decode(&with_mass(f64::NEG_INFINITY.to_bits())).is_err());
        assert!(Anchor::decode(&with_mass((-1.0f64).to_bits())).is_err());
    }

    #[test]
    fn inconsistent_counts_versions_and_coordinates_are_refused() {
        let mut mismatched = Anchor::marker([1, 2, 3]).encode();
        mismatched.insert("block_count".into(), Tag::Int(2));
        assert!(Anchor::decode(&mismatched).is_err());

        let mut future = Anchor::marker([1, 2, 3]).encode();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Anchor::decode(&future).is_err());

        let mut outside = Anchor::marker([1, 2, 3]).encode();
        outside.insert("origin".into(), Tag::IntArray(vec![WORLD_LIMIT + 1, 0, 0]));
        assert!(Anchor::decode(&outside).is_err());

        assert!(Anchor::decode(&Compound::new()).is_err());
    }

    #[test]
    fn explicit_coordinates_are_all_or_nothing() {
        let none = invocation(&["sable-anchor", "set"], vec![]);
        assert_eq!(explicit_position(&none), Ok(None));

        let partial = invocation(&["sable-anchor", "set"], vec![int_arg("x", 1)]);
        assert!(explicit_position(&partial).is_err());

        let all = invocation(
            &["sable-anchor", "set"],
            vec![int_arg("x", 1), int_arg("y", 2), int_arg("z", 3)],
        );
        assert_eq!(explicit_position(&all), Ok(Some([1, 2, 3])));

        let outside = invocation(
            &["sable-anchor", "set"],
            vec![
                int_arg("x", WORLD_LIMIT + 1),
                int_arg("y", 2),
                int_arg("z", 3),
            ],
        );
        assert!(explicit_position(&outside).is_err());
    }

    #[test]
    fn first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(ANCHOR_ID.to_owned(), Default::default());

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        AnchorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Changed);
        assert_eq!(Anchor::decode(&entity.nbt), Ok(Anchor::marker([4, 70, -9])));

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        AnchorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Unchanged);
    }

    #[test]
    fn update_tag_publishes_the_canonical_payload() {
        let anchor = Anchor::marker([8, 65, -2]);
        let entity = ModBlockEntity::new(ANCHOR_ID.to_owned(), Default::default());
        let mut entity = entity;
        entity.nbt = anchor.encode();
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        let tag = AnchorPart
            .block_entity_update_tag(&mut event)
            .expect("valid payload");
        assert_eq!(Anchor::decode(&tag), Ok(anchor));
    }

    #[test]
    fn console_without_coordinates_is_refused_without_touching_a_block_entity() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::All,
        };
        let command = invocation(&["sable-anchor", "get"], vec![]);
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
            &["sable-anchor", "get"],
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
            format!("{:?}", host.commands.feedback[0]).contains("is not sable:subworld_anchor"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
