//! `create` P0 vertical slice: a creative motor, a shaft, and a ticked
//! RPM/stress network.
//!
//! This mod owns two blocks and two block entity types, `create:creative_motor`
//! and `create:shaft`. A motor drives the shafts on its six faces; each shaft
//! continues the network along its own vanilla `axis` state. Once per level
//! tick, the motor walks its network, computes stress and RPM with
//! [`kinetic::Load`], and writes the result into every block entity. The values
//! are saved in NBT and published to clients, so a restart and a chunk reload
//! keep the state.
//!
//! NBT schema, version 1.
//!
//! Motor:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `rpm` | `Int` | requested RPM, `0 ..= 256` |
//! | `status` | `String` | `idle`, `running` or `overstressed` |
//! | `shafts` | `Int` | shafts in the network |
//! | `usage` | `Int` | stress used, in SU |
//! | `capacity` | `Int` | stress supplied, in SU |
//!
//! Shaft:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `axis` | `String` | `x`, `y`, `z`, or empty before the first tick |
//! | `status` | `String` | `idle`, `running` or `overstressed` |
//! | `rpm` | `Int` | delivered RPM, `0` when idle or overstressed |
//! | `usage` | `Int` | stress used by the network, in SU |
//! | `capacity` | `Int` | stress supplied by the motor, in SU |
//! | `source` | `IntArray[3]` | motor position, empty when no motor drives it |
//! | `distance` | `Int` | shafts between this one and the motor |
//!
//! Deliberately absent from this slice: cogs and gearboxes (a bend stops a
//! network), belts, contraptions, client animation and rendering of the shaft,
//! and client-side prediction. Those are the next Create phases.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use mod_api::{
    self, AttachmentType, BlockEntityPart, BlockEntityTickEvent, BlockEntityTicksEvent,
    BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command, CommandArgumentValue,
    CommandInvocation, CommandSource, Compound, Flow, Holder, Hooks, Host, HostSide, LevelRef,
    LevelTickPreEvent, RegisterCommandsEvent, Registrar, RegistrationContext, RunModCommandEvent,
    ServerHost, Tag, Text,
};

mod kinetic;

use kinetic::{Axis, Load, MAX_RPM};

/// The two blocks. The manifest owns the `create` namespace.
const MOTOR_ID: &str = "create:creative_motor";
const SHAFT_ID: &str = "create:shaft";
/// The type paths passed to `Registrar::block_entity_type`.
const MOTOR_PATH: &str = "creative_motor";
const SHAFT_PATH: &str = "shaft";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// Default RPM of a freshly placed motor.
const DEFAULT_RPM: i32 = 16;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The keys declared in `register`, kept so commands refuse block entities of
/// other types.
static MOTOR_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static SHAFT_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

/// The per-level session registry: which motors and shafts exist. It is not
/// saved; each block entity's NBT stays the persisted source of truth, and the
/// ticks rebuild this view. A codec-less `Holder::Level` attachment is one
/// value per level.
static KINETIC: AttachmentType<Registry> = AttachmentType {
    namespace: "create",
    name: "kinetics",
    default: Registry::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};

#[derive(Default)]
struct Mod;

/// The session-only position sets for one level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Registry {
    motors: BTreeSet<[i32; 3]>,
    shafts: BTreeSet<[i32; 3]>,
}

impl Registry {
    fn new() -> Self {
        Self::default()
    }
}

/// The network status, encoded as a stable string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Idle,
    Running,
    Overstressed,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Overstressed => "overstressed",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "running" => Some(Self::Running),
            "overstressed" => Some(Self::Overstressed),
            _ => None,
        }
    }
}

/// One motor's saved state.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Motor {
    rpm: i32,
    status: Status,
    shafts: u32,
    usage: u32,
    capacity: u32,
}

impl Motor {
    /// A fresh motor at `DEFAULT_RPM`, driving nothing yet.
    fn new() -> Self {
        Self {
            rpm: DEFAULT_RPM,
            status: Status::Idle,
            shafts: 0,
            usage: 0,
            capacity: 0,
        }
    }

    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("rpm".into(), Tag::Int(self.rpm));
        nbt.insert("status".into(), Tag::String(self.status.as_str().into()));
        nbt.insert("shafts".into(), Tag::Int(count(self.shafts)));
        nbt.insert("usage".into(), Tag::Int(count(self.usage)));
        nbt.insert("capacity".into(), Tag::Int(count(self.capacity)));
        nbt
    }

    fn decode(nbt: &Compound) -> Result<Self, String> {
        check_version(nbt)?;
        let rpm = read_int(nbt, "rpm")?;
        if !(0..=MAX_RPM).contains(&rpm) {
            return Err(format!("rpm must be 0..={MAX_RPM}"));
        }
        let status = read_status(nbt)?;
        Ok(Self {
            rpm,
            status,
            shafts: read_count(nbt, "shafts")?,
            usage: read_count(nbt, "usage")?,
            capacity: read_count(nbt, "capacity")?,
        })
    }

    fn snbt(&self) -> String {
        format!(
            "{{version:{SCHEMA_VERSION},rpm:{},status:{:?},shafts:{},usage:{},capacity:{}}}",
            self.rpm,
            self.status.as_str(),
            self.shafts,
            self.usage,
            self.capacity
        )
    }
}

/// One shaft's saved state.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shaft {
    axis: String,
    status: Status,
    rpm: i32,
    usage: u32,
    capacity: u32,
    source: Option<[i32; 3]>,
    distance: i32,
}

impl Shaft {
    /// A shaft with no motor yet; its axis is filled from the block state on
    /// the level tick.
    fn idle() -> Self {
        Self {
            axis: String::new(),
            status: Status::Idle,
            rpm: 0,
            usage: 0,
            capacity: 0,
            source: None,
            distance: 0,
        }
    }

    fn driven(axis: Axis, load: Load, source: [i32; 3], distance: i32) -> Self {
        Self {
            axis: axis.as_str().to_owned(),
            status: match load.status() {
                "overstressed" => Status::Overstressed,
                "running" => Status::Running,
                _ => Status::Idle,
            },
            rpm: load.rpm,
            usage: load.usage,
            capacity: load.capacity,
            source: Some(source),
            distance,
        }
    }

    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("axis".into(), Tag::String(self.axis.as_str().into()));
        nbt.insert("status".into(), Tag::String(self.status.as_str().into()));
        nbt.insert("rpm".into(), Tag::Int(self.rpm));
        nbt.insert("usage".into(), Tag::Int(count(self.usage)));
        nbt.insert("capacity".into(), Tag::Int(count(self.capacity)));
        nbt.insert(
            "source".into(),
            Tag::IntArray(self.source.map(|pos| pos.to_vec()).unwrap_or_default()),
        );
        nbt.insert("distance".into(), Tag::Int(self.distance));
        nbt
    }

    fn decode(nbt: &Compound) -> Result<Self, String> {
        check_version(nbt)?;
        let axis = read_string(nbt, "axis")?;
        if !axis.is_empty() && Axis::parse(&axis).is_none() {
            return Err("axis must be x, y, z or empty".to_owned());
        }
        let rpm = read_int(nbt, "rpm")?;
        if !(0..=MAX_RPM).contains(&rpm) {
            return Err(format!("rpm must be 0..={MAX_RPM}"));
        }
        let distance = read_int(nbt, "distance")?;
        if distance < 0 {
            return Err("distance must not be negative".to_owned());
        }
        let source = match field(nbt, "source") {
            Some(Tag::IntArray(values)) => match values.as_slice() {
                [] => None,
                [x, y, z] => {
                    let pos = [*x, *y, *z];
                    check_pos(pos)?;
                    Some(pos)
                }
                _ => return Err("source must hold zero or three ints".to_owned()),
            },
            Some(_) => return Err("source must be an int array".to_owned()),
            None => return Err("missing source".to_owned()),
        };
        Ok(Self {
            axis,
            status: read_status(nbt)?,
            rpm,
            usage: read_count(nbt, "usage")?,
            capacity: read_count(nbt, "capacity")?,
            source,
            distance,
        })
    }

    fn snbt(&self) -> String {
        let source = match self.source {
            Some([x, y, z]) => format!("[I;{x},{y},{z}]"),
            None => "none".to_owned(),
        };
        format!(
            "{{version:{SCHEMA_VERSION},axis:{:?},status:{:?},rpm:{},usage:{},capacity:{},source:{},distance:{}}}",
            self.axis,
            self.status.as_str(),
            self.rpm,
            self.usage,
            self.capacity,
            source,
            self.distance
        )
    }
}

/// The motor's Part: initialise its NBT and register its position.
struct MotorPart;

#[mod_api::horizon_part]
impl BlockPart for MotorPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for MotorPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Motor::new().encode();
        }
        register(host, event.pos, true);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        publish::<Motor>(event, Motor::decode, Motor::new)
    }
}

/// The shaft's Part: initialise its NBT and register its position.
struct ShaftPart;

#[mod_api::horizon_part]
impl BlockPart for ShaftPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for ShaftPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Shaft::idle().encode();
        }
        register(host, event.pos, false);
    }

    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        publish::<Shaft>(event, Shaft::decode, Shaft::idle)
    }
}

/// The shared client publication: an empty payload becomes the default, an
/// invalid one publishes nothing rather than inventing a value.
fn publish<T>(
    event: &BlockEntityUpdateTagEvent<'_>,
    decode: impl Fn(&Compound) -> Result<T, String>,
    default: impl Fn() -> T,
) -> Option<Compound>
where
    T: Encode,
{
    if event.entity.nbt.is_empty() {
        return Some(default().encode());
    }
    decode(&event.entity.nbt).ok().map(|value| value.encode())
}

/// The two payloads share an encoder shape without exposing it in the API.
trait Encode {
    fn encode(&self) -> Compound;
}

impl Encode for Motor {
    fn encode(&self) -> Compound {
        Motor::encode(self)
    }
}

impl Encode for Shaft {
    fn encode(&self) -> Compound {
        Shaft::encode(self)
    }
}

/// Add `pos` to the level registry, writing only when it was absent.
fn register(host: &mut dyn ServerHost, pos: [i32; 3], motor: bool) {
    let mut registry = match KINETIC.get(host, Holder::Level) {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("create: cannot read the kinetic registry: {error:?}");
            return;
        }
    };
    let inserted = if motor {
        registry.motors.insert(pos)
    } else {
        registry.shafts.insert(pos)
    };
    if inserted && let Err(error) = KINETIC.set(host, Holder::Level, registry) {
        eprintln!("create: cannot write the kinetic registry: {error:?}");
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the two block entity types and attach their Parts.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let motor = r.block_entity_type(MOTOR_PATH).blocks(&[MOTOR_ID]).build();
        let shaft = r.block_entity_type(SHAFT_PATH).blocks(&[SHAFT_ID]).build();
        let _ = MOTOR_KIND.set(motor);
        let _ = SHAFT_KIND.set(shaft);
        if let Err(error) = r.block_entity_part(&motor, MotorPart) {
            eprintln!("create: cannot attach the motor Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&shaft, ShaftPart) {
            eprintln!("create: cannot attach the shaft Part: {error}");
        }
    }

    /// Recompute every motor's network before the level's block entities tick.
    fn level_tick_pre(&self, host: HostSide<'_>, event: &mut LevelTickPreEvent) {
        let HostSide::Server(host) = host else {
            return;
        };
        refresh(host, event.level);
    }

    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("create info"));
        event.commands.push(Command::new(
            "create info <x:integer> <y:integer> <z:integer>",
        ));
        event
            .commands
            .push(Command::op("create setrpm <rpm:integer>", 2));
        event.commands.push(Command::op(
            "create setrpm <rpm:integer> <x:integer> <y:integer> <z:integer>",
            2,
        ));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("create") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("info") => info(host, event),
            Some("setrpm") => set_rpm(host, event),
            _ => Err(
                "usage: /create info [<x> <y> <z>] | /create setrpm <rpm> [<x> <y> <z>]".to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("create: {error}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}

/// Rebuild every registered motor's network and write the results back.
fn refresh(host: &mut dyn ServerHost, level: LevelRef) {
    let mut registry = match KINETIC.get(host, Holder::Level) {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("create: cannot read the kinetic registry: {error:?}");
            return;
        }
    };

    let motors = live_positions(&*host, level, registry.motors.iter().copied(), MOTOR_ID);
    let shafts = live_positions(&*host, level, registry.shafts.iter().copied(), SHAFT_ID);
    let changed = motors.len() != registry.motors.len() || shafts.len() != registry.shafts.len();
    if changed {
        registry.motors = motors.iter().copied().collect();
        registry.shafts = shafts.iter().copied().collect();
    }

    let mut claimed: BTreeSet<[i32; 3]> = BTreeSet::new();
    for motor_pos in motors {
        let Some(motor) = read_motor(&*host, level, motor_pos) else {
            continue;
        };
        let network = kinetic::collect(motor_pos, |position| {
            if block_id(&*host, level, position).as_deref() != Some(SHAFT_ID) {
                return None;
            }
            level
                .block_property(&*host, position, "axis")
                .as_deref()
                .and_then(Axis::parse)
        });
        let positions: Vec<([i32; 3], i32, Axis)> = network
            .iter()
            .filter(|(position, _)| !claimed.contains(*position))
            .filter_map(|(position, distance)| {
                let axis = level
                    .block_property(&*host, *position, "axis")
                    .as_deref()
                    .and_then(Axis::parse)?;
                Some((*position, *distance, axis))
            })
            .collect();
        let load = Load::new(motor.rpm, positions.len());
        let updated = Motor {
            rpm: motor.rpm,
            status: status_of(load),
            shafts: u32::try_from(positions.len()).unwrap_or(u32::MAX),
            usage: load.usage,
            capacity: load.capacity,
        };
        write_motor(host, level, motor_pos, &updated);
        for (position, distance, axis) in positions {
            claimed.insert(position);
            let shaft = Shaft::driven(axis, load, motor_pos, distance);
            write_shaft(host, level, position, &shaft);
        }
    }

    // A shaft no motor reached this tick is idle. Writing only on change keeps
    // an idle line from dirtying its chunks every tick.
    for position in shafts {
        if claimed.contains(&position) {
            continue;
        }
        let mut idle = match host
            .block_entity(level, position)
            .and_then(|entity| entity.data(&*host))
            .and_then(|nbt| Shaft::decode(&nbt).ok())
        {
            Some(mut shaft) => {
                shaft.status = Status::Idle;
                shaft.rpm = 0;
                shaft.usage = 0;
                shaft.capacity = 0;
                shaft.source = None;
                shaft.distance = 0;
                shaft
            }
            None => Shaft::idle(),
        };
        if let Some(axis) = level
            .block_property(&*host, position, "axis")
            .as_deref()
            .and_then(Axis::parse)
        {
            idle.axis = axis.as_str().to_owned();
        }
        write_shaft(host, level, position, &idle);
    }

    if changed && let Err(error) = KINETIC.set(host, Holder::Level, registry) {
        eprintln!("create: cannot write the kinetic registry: {error:?}");
    }
}

fn live_positions(
    host: &dyn Host,
    level: LevelRef,
    positions: impl Iterator<Item = [i32; 3]>,
    expected: &str,
) -> Vec<[i32; 3]> {
    positions
        .filter(|position| block_id(host, level, *position).as_deref() == Some(expected))
        .collect()
}

fn status_of(load: Load) -> Status {
    match load.status() {
        "overstressed" => Status::Overstressed,
        "running" => Status::Running,
        _ => Status::Idle,
    }
}

fn block_id(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<String> {
    level.block(host, pos).map(|block| block.id(host))
}

fn read_motor(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Motor> {
    let entity = host.block_entity(level, pos)?;
    match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => Motor::decode(&nbt).ok(),
        _ => Some(Motor::new()),
    }
}

fn write_motor(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], motor: &Motor) {
    let Some(entity) = host.block_entity(level, pos) else {
        return;
    };
    let unchanged = entity
        .data(host)
        .and_then(|nbt| Motor::decode(&nbt).ok())
        .as_ref()
        == Some(motor);
    if unchanged {
        return;
    }
    if let Err(error) = entity.replace_data(host, motor.encode()) {
        eprintln!(
            "create: cannot write the motor at {}: {error:?}",
            format_pos(pos)
        );
    }
}

fn write_shaft(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], shaft: &Shaft) {
    let Some(entity) = host.block_entity(level, pos) else {
        return;
    };
    let unchanged = entity
        .data(host)
        .and_then(|nbt| Shaft::decode(&nbt).ok())
        .as_ref()
        == Some(shaft);
    if unchanged {
        return;
    }
    if let Err(error) = entity.replace_data(host, shaft.encode()) {
        eprintln!(
            "create: cannot write the shaft at {}: {error:?}",
            format_pos(pos)
        );
    }
}

/// `/create info`: print the motor or shaft payload at the target.
fn info(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(&*host, event)?;
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place {MOTOR_ID} or {SHAFT_ID}",
            format_pos(pos)
        ));
    };
    let Some(nbt) = entity.data(&*host) else {
        return Err(format!(
            "the block entity at {} has no data",
            format_pos(pos)
        ));
    };
    if entity.kind(&*host) == MOTOR_KIND.get().copied() {
        let motor = if nbt.is_empty() {
            Motor::new()
        } else {
            Motor::decode(&nbt)
                .map_err(|error| format!("invalid motor NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!("motor at {}: {}", format_pos(pos), motor.snbt()));
    }
    if entity.kind(&*host) == SHAFT_KIND.get().copied() {
        let shaft = if nbt.is_empty() {
            Shaft::idle()
        } else {
            Shaft::decode(&nbt)
                .map_err(|error| format!("invalid shaft NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!("shaft at {}: {}", format_pos(pos), shaft.snbt()));
    }
    Err(format!(
        "the block entity at {} is not a Create motor or shaft",
        format_pos(pos)
    ))
}

/// `/create setrpm <rpm>`: change a motor's requested RPM. The network picks
/// the value up on the next level tick.
fn set_rpm(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let rpm = match event.command.argument("rpm") {
        Some(CommandArgumentValue::Integer(value)) => *value,
        _ => return Err("setrpm needs an integer <rpm>".to_owned()),
    };
    if !(0..=MAX_RPM).contains(&rpm) {
        return Err(format!("rpm must be 0..={MAX_RPM}"));
    }
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != MOTOR_ID {
        return Err(format!(
            "{} is {}, not {MOTOR_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no motor block entity at {}", format_pos(pos)));
    };
    let mut motor = entity
        .data(&*host)
        .filter(|nbt| !nbt.is_empty())
        .map(|nbt| {
            Motor::decode(&nbt)
                .map_err(|error| format!("invalid motor NBT at {}: {error}", format_pos(pos)))
        })
        .transpose()?
        .unwrap_or_else(Motor::new);
    motor.rpm = rpm;
    let written = entity
        .replace_data(host, motor.encode())
        .map_err(|error| format!("cannot write the motor at {}: {error:?}", format_pos(pos)))?;
    let suffix = if written { "" } else { " (already set)" };
    Ok(format!(
        "motor at {}: rpm {rpm}{suffix}; the network updates on the next tick",
        format_pos(pos)
    ))
}

/// Resolve the target level and block position, as `/sable-anchor` does:
/// explicit coordinates use the execution dimension, omitted coordinates use
/// the block under the player's feet.
fn target(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<(LevelRef, [i32; 3]), String> {
    let Some(explicit) = explicit_position(event.command)? else {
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
        check_pos(pos)?;
        return Ok((level, pos));
    };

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

fn format_pos([x, y, z]: [i32; 3]) -> String {
    format!("{x} {y} {z}")
}

fn check_version(nbt: &Compound) -> Result<(), String> {
    match field(nbt, "version") {
        Some(Tag::Int(version)) if *version == SCHEMA_VERSION => Ok(()),
        Some(Tag::Int(version)) => Err(format!("unsupported version {version}")),
        Some(_) => Err("version must be an int".to_owned()),
        None => Err("missing version".to_owned()),
    }
}

fn read_status(nbt: &Compound) -> Result<Status, String> {
    let value = read_string(nbt, "status")?;
    Status::parse(&value).ok_or_else(|| format!("unknown status {value:?}"))
}

fn read_string(nbt: &Compound, key: &str) -> Result<String, String> {
    match field(nbt, key) {
        Some(Tag::String(value)) => value
            .to_string()
            .map_err(|_| format!("{key} is not valid UTF-16")),
        Some(_) => Err(format!("{key} must be a string")),
        None => Err(format!("missing {key}")),
    }
}

fn read_int(nbt: &Compound, key: &str) -> Result<i32, String> {
    match field(nbt, key) {
        Some(Tag::Int(value)) => Ok(*value),
        Some(_) => Err(format!("{key} must be an int")),
        None => Err(format!("missing {key}")),
    }
}

fn read_count(nbt: &Compound, key: &str) -> Result<u32, String> {
    let value = read_int(nbt, key)?;
    u32::try_from(value).map_err(|_| format!("{key} must not be negative"))
}

fn count(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Read a compound entry without allocating a UTF-16 key per lookup.
fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::prelude::PlayersHost;
    use mod_api::testing::FakeHost;
    use mod_api::{
        BlockEntityUpdateTagEvent, CommandArgument, DimensionKey, ModBlockEntity, PermissionLevel,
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
    fn motor_nbt_round_trips() {
        let motor = Motor {
            rpm: 128,
            status: Status::Running,
            shafts: 12,
            usage: 96,
            capacity: 8192,
        };
        assert_eq!(Motor::decode(&motor.encode()), Ok(motor));
    }

    #[test]
    fn shaft_nbt_round_trips_with_and_without_a_source() {
        let driven = Shaft::driven(Axis::Y, Load::new(32, 3), [10, 64, -4], 2);
        assert_eq!(Shaft::decode(&driven.encode()), Ok(driven));

        let idle = Shaft::idle();
        assert_eq!(Shaft::decode(&idle.encode()), Ok(idle));
    }

    #[test]
    fn invalid_payloads_are_refused() {
        let mut future = Motor::new().encode();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Motor::decode(&future).is_err());

        let mut fast = Motor::new().encode();
        fast.insert("rpm".into(), Tag::Int(MAX_RPM + 1));
        assert!(Motor::decode(&fast).is_err());

        let mut bad_source = Shaft::idle().encode();
        bad_source.insert("source".into(), Tag::IntArray(vec![1, 2]));
        assert!(Shaft::decode(&bad_source).is_err());

        let mut bad_axis = Shaft::idle().encode();
        bad_axis.insert("axis".into(), Tag::String("diagonal".into()));
        assert!(Shaft::decode(&bad_axis).is_err());
    }

    #[test]
    fn update_tag_publishes_a_canonical_payload() {
        let motor = Motor::new();
        let mut entity = ModBlockEntity::new(MOTOR_ID.to_owned(), Default::default());
        entity.nbt = motor.encode();
        let mut event = BlockEntityUpdateTagEvent {
            pos: [0, 64, 0],
            entity: &entity,
        };
        let tag = MotorPart
            .block_entity_update_tag(&mut event)
            .expect("valid payload");
        assert_eq!(Motor::decode(&tag), Ok(motor));
    }

    #[test]
    fn update_tag_publishes_nothing_for_invalid_data() {
        let mut entity = ModBlockEntity::new(MOTOR_ID.to_owned(), Default::default());
        entity.nbt.insert("version".into(), Tag::Int(99));
        let mut event = BlockEntityUpdateTagEvent {
            pos: [0, 64, 0],
            entity: &entity,
        };
        assert!(MotorPart.block_entity_update_tag(&mut event).is_none());
    }

    #[test]
    fn setrpm_refuses_out_of_range_and_other_commands_pass_through() {
        let mut host = FakeHost::new();
        let level = host.level.level();
        host.players.join(1, 100, level);
        let player = host.player(1).expect("joined player");
        let source = CommandSource::Player {
            player,
            permission: PermissionLevel::All,
        };

        let too_fast = invocation(&["create", "setrpm"], vec![int_arg("rpm", MAX_RPM + 1)]);
        let mut event = RunModCommandEvent {
            source: &source,
            command: &too_fast,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("rpm must be"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );

        let foreign = invocation(&["sable", "info"], vec![]);
        let mut event = RunModCommandEvent {
            source: &source,
            command: &foreign,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Continue);
    }
}
