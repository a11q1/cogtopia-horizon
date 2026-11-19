//! `goingnuclear` P0: a persistent reactor-controller block entity.
//!
//! This mod owns exactly one block and one block entity type, both named
//! `goingnuclear:reactor_controller`. The block entity keeps a small, validated
//! payload in its saved NBT and exposes it through `/goingnuclear`. It
//! deliberately does not run point kinetics, produce or move energy, emit
//! radiation, form a multiblock or render anything: those are later phases and
//! depend on systems that are not part of this package (see `README.md`).
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `reactor_id` | `Long` | local controller id, stored as unsigned bits |
//! | `neutron_flux` | `Double` | bounded flux value, `0..=1_000_000` |
//! | `fuel` | `Double` | fuel fraction, `0..=1` |
//! | `control_rod` | `Double` | rod insertion, `0` withdrawn, `1` inserted |
//! | `temperature` | `Double` | bounded temperature, `0..=5_000` |
//! | `mode` | `String` | `SIMPLE`, `REALISTIC` or `CHAOS` |
//! | `name` | `String` | controller name, empty by default, 64 characters max |
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityRef, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, Flow, Hooks, Host, LevelRef,
    RegisterCommandsEvent, Registrar, RegistrationContext, RunModCommandEvent, ServerHost, Tag,
    Text,
};

/// The block and block entity type id. The manifest owns the `goingnuclear` namespace.
const CONTROLLER_ID: &str = "goingnuclear:reactor_controller";
/// The type path passed to `Registrar::block_entity_type`; the namespace comes from the manifest.
const CONTROLLER_PATH: &str = "reactor_controller";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// Upper bound for `neutron_flux`. P0 units are display values, not a physical claim.
const MAX_FLUX: f64 = 1_000_000.0;
/// Upper bound for `temperature`, in degrees Celsius.
const MAX_TEMPERATURE: f64 = 5_000.0;
/// Upper bound for `name`, in Unicode scalar values.
const MAX_NAME_CHARS: usize = 64;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static CONTROLLER_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

#[derive(Default)]
struct Mod;

/// The physics style a controller stores. P0 only persists the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReactorMode {
    Simple,
    Realistic,
    Chaos,
}

impl ReactorMode {
    /// The canonical NBT spelling, in schema order.
    fn as_str(self) -> &'static str {
        match self {
            Self::Simple => "SIMPLE",
            Self::Realistic => "REALISTIC",
            Self::Chaos => "CHAOS",
        }
    }

    /// Strict decode for saved NBT: only the canonical uppercase spelling is valid.
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "SIMPLE" => Ok(Self::Simple),
            "REALISTIC" => Ok(Self::Realistic),
            "CHAOS" => Ok(Self::Chaos),
            other => Err(format!(
                "unknown mode {other:?}; expected SIMPLE, REALISTIC or CHAOS"
            )),
        }
    }
}

/// The payload of one controller, decoded from its saved NBT.
#[derive(Clone, Debug, PartialEq)]
struct Reactor {
    reactor_id: u64,
    neutron_flux: f64,
    fuel: f64,
    control_rod: f64,
    temperature: f64,
    mode: ReactorMode,
    name: String,
}

impl Reactor {
    /// A fresh marker at `pos`: rods fully inserted, full fuel, ambient
    /// temperature and no flux. The id is a local, deterministic marker, not a
    /// multiblock link; nothing in P0 claims or finds a reactor structure.
    fn marker(pos: [i32; 3]) -> Self {
        Self {
            reactor_id: marker_id(pos),
            neutron_flux: 0.0,
            fuel: 1.0,
            control_rod: 1.0,
            temperature: 20.0,
            mode: ReactorMode::Simple,
            name: String::new(),
        }
    }

    /// Encode the payload in the documented schema. Every value this build
    /// constructs is already valid; `decode` is the validating side.
    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("reactor_id".into(), Tag::Long(self.reactor_id as i64));
        nbt.insert(
            "neutron_flux".into(),
            Tag::Double(self.neutron_flux.to_bits()),
        );
        nbt.insert("fuel".into(), Tag::Double(self.fuel.to_bits()));
        nbt.insert(
            "control_rod".into(),
            Tag::Double(self.control_rod.to_bits()),
        );
        nbt.insert(
            "temperature".into(),
            Tag::Double(self.temperature.to_bits()),
        );
        nbt.insert("mode".into(), Tag::String(self.mode.as_str().into()));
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

        let reactor_id = match field(nbt, "reactor_id") {
            Some(Tag::Long(value)) => *value as u64,
            Some(_) => return Err("reactor_id must be a long".to_owned()),
            None => return Err("missing reactor_id".to_owned()),
        };

        let neutron_flux = read_double(nbt, "neutron_flux")?;
        let fuel = read_double(nbt, "fuel")?;
        let control_rod = read_double(nbt, "control_rod")?;
        let temperature = read_double(nbt, "temperature")?;

        let mode = match field(nbt, "mode") {
            Some(Tag::String(value)) => {
                let text = value
                    .to_string()
                    .map_err(|_| "mode is not valid UTF-16".to_owned())?;
                ReactorMode::parse(&text)?
            }
            Some(_) => return Err("mode must be a string".to_owned()),
            None => return Err("missing mode".to_owned()),
        };

        let name = match field(nbt, "name") {
            Some(Tag::String(value)) => value
                .to_string()
                .map_err(|_| "name is not valid UTF-16".to_owned())?,
            Some(_) => return Err("name must be a string".to_owned()),
            None => return Err("missing name".to_owned()),
        };

        Self {
            reactor_id,
            neutron_flux,
            fuel,
            control_rod,
            temperature,
            mode,
            name,
        }
        .validated()
    }

    /// Check every stored value and normalise negative zero so equal contents
    /// have equal encodings. The command path uses the same checks before any
    /// world write, so a refused value never reaches the chunk.
    fn validated(mut self) -> Result<Self, String> {
        check_finite("neutron_flux", self.neutron_flux)?;
        if !(0.0..=MAX_FLUX).contains(&self.neutron_flux) {
            return Err(format!(
                "neutron_flux must be between 0 and {MAX_FLUX}, got {}",
                self.neutron_flux
            ));
        }
        check_finite("fuel", self.fuel)?;
        if !(0.0..=1.0).contains(&self.fuel) {
            return Err(format!("fuel must be between 0 and 1, got {}", self.fuel));
        }
        check_finite("control_rod", self.control_rod)?;
        if !(0.0..=1.0).contains(&self.control_rod) {
            return Err(format!(
                "control_rod must be between 0 and 1, got {}",
                self.control_rod
            ));
        }
        check_finite("temperature", self.temperature)?;
        if !(0.0..=MAX_TEMPERATURE).contains(&self.temperature) {
            return Err(format!(
                "temperature must be between 0 and {MAX_TEMPERATURE}, got {}",
                self.temperature
            ));
        }
        if self.name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }

        self.neutron_flux = normalise_zero(self.neutron_flux);
        self.fuel = normalise_zero(self.fuel);
        self.control_rod = normalise_zero(self.control_rod);
        self.temperature = normalise_zero(self.temperature);
        Ok(self)
    }

    /// The payload in SNBT-like form, for `/goingnuclear info`.
    fn snbt(&self) -> String {
        format!(
            "{{version:{SCHEMA_VERSION},reactor_id:{}L,neutron_flux:{:?}d,fuel:{:?}d,control_rod:{:?}d,temperature:{:?}d,mode:{:?},name:{:?}}}",
            self.reactor_id,
            self.neutron_flux,
            self.fuel,
            self.control_rod,
            self.temperature,
            self.mode.as_str(),
            self.name,
        )
    }
}

fn check_finite(name: &str, value: f64) -> Result<(), String> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(format!("{name} must be finite"))
    }
}

fn normalise_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

/// A stable, non-zero marker id derived from the block position. It is only a
/// local identifier for this controller; it does not link to a structure.
fn marker_id([x, y, z]: [i32; 3]) -> u64 {
    // FNV-1a over the three little-endian coordinates.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for axis in [x, y, z] {
        for byte in axis.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    if hash == 0 { 1 } else { hash }
}

/// The one block entity Part of `goingnuclear:reactor_controller`.
struct ReactorPart;

#[mod_api::horizon_part]
impl BlockPart for ReactorPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for ReactorPart {
    /// Make the block entity tick. Asked once per block state when a world opens.
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// Read the saved payload every tick. An empty compound is the state the
    /// engine creates on placement, so the first tick writes the marker at the
    /// real block position. Existing data is only read and validated here: an
    /// invalid tag is left untouched for `/goingnuclear info` to report, never
    /// repaired silently or allowed to panic.
    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Reactor::marker(event.pos).encode();
            return;
        }
        // Read-only validation. No kinetics and no per-tick write: answering
        // Unchanged avoids dirtying the chunk when nothing was edited.
        let _ = Reactor::decode(&event.entity.nbt);
        *event.reply = BlockEntityTickReply::Unchanged;
    }

    /// Publish the canonical payload to clients when the chunk is sent or the
    /// block changes. The client stores it in its copy of `nbt`; nothing draws it.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Reactor::decode(&event.entity.nbt)
            .ok()
            .map(|reactor| reactor.encode())
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the block entity type and attach its Part. `.blocks` binds the
    /// type to the data-declared block `goingnuclear:reactor_controller`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r
            .block_entity_type(CONTROLLER_PATH)
            .blocks(&[CONTROLLER_ID])
            .build();
        let _ = CONTROLLER_KIND.set(kind);
        if let Err(error) = r.block_entity_part(&kind, ReactorPart) {
            // Registration is once per process; a refused Part leaves the block
            // without behaviour, so surface it in the log instead of panicking.
            eprintln!("goingnuclear: cannot attach the reactor controller Part: {error}");
        }
    }

    /// `/goingnuclear info` and `set`. `set` changes persistent world data, so it
    /// needs gamemaster permission; `info` is readable by everyone.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("goingnuclear info"));
        event.commands.push(Command::new(
            "goingnuclear info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op(
            "goingnuclear set <flux:number> <fuel:number> <rod:number> <temp:number> <mode:word>",
            2,
        ));
        event.commands.push(Command::op(
            "goingnuclear set <flux:number> <fuel:number> <rod:number> <temp:number>",
            2,
        ));
    }

    /// Execute an already parsed `/goingnuclear` usage. The server has checked
    /// permissions and resolved the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("goingnuclear") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("info") => info_reactor(host, event),
            Some("set") => set_reactor(host, event),
            _ => Err(
                "usage: /goingnuclear info [<x> <y> <z>] | /goingnuclear set <flux> <fuel> <rod> <temp> [SIMPLE|REALISTIC|CHAOS]"
                    .to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("goingnuclear: {error}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}

/// `/goingnuclear info`: decode the saved payload and print it as SNBT.
fn info_reactor(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_controller(host, level, pos)?;
    let Some(nbt) = entity.data(host) else {
        return Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        ));
    };
    if nbt.is_empty() {
        return Ok(format!(
            "no payload at {} yet; it will be initialised on the next tick",
            format_pos(pos)
        ));
    }
    let reactor = Reactor::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    Ok(format!("NBT at {}: {}", format_pos(pos), reactor.snbt()))
}

/// `/goingnuclear set`: validate every value first, then replace the payload of
/// the controller under the player's feet. A refused value never touches the
/// world.
fn set_reactor(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (level, pos) = player_feet(host, event)?;
    let entity = find_controller(host, level, pos)?;
    let base = match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => Reactor::decode(&nbt)
            .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?,
        _ => Reactor::marker(pos),
    };
    let reactor = with_set_arguments(base, event.command)?;
    let nbt = reactor.encode();
    match entity.replace_data(host, nbt) {
        Ok(true) => Ok(format!(
            "updated reactor at {}: {}",
            format_pos(pos),
            reactor.snbt()
        )),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            reactor.snbt()
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// Apply the four numeric arguments and the optional mode to `base`, then
/// validate the whole candidate. Omitted mode keeps the stored mode.
fn with_set_arguments(
    mut base: Reactor,
    invocation: &CommandInvocation,
) -> Result<Reactor, String> {
    let neutron_flux = number_argument(invocation, "flux")?;
    let fuel = number_argument(invocation, "fuel")?;
    let control_rod = number_argument(invocation, "rod")?;
    let temperature = number_argument(invocation, "temp")?;
    let mode = match invocation.argument("mode") {
        Some(CommandArgumentValue::String(value)) => {
            ReactorMode::parse(&value.to_ascii_uppercase())?
        }
        Some(_) => return Err("mode must be a word".to_owned()),
        None => base.mode,
    };

    base.neutron_flux = neutron_flux;
    base.fuel = fuel;
    base.control_rod = control_rod;
    base.temperature = temperature;
    base.mode = mode;
    base.validated()
}

fn number_argument(invocation: &CommandInvocation, name: &str) -> Result<f64, String> {
    match invocation.argument(name) {
        Some(CommandArgumentValue::Number(value)) => Ok(*value),
        Some(_) => Err(format!("{name} must be a number")),
        None => Err(format!("missing {name}")),
    }
}

/// Resolve the target level and block position for `info`. Explicit coordinates
/// use the execution dimension (so `execute in` is honoured); omitted
/// coordinates use the player's own level and the block under their feet.
fn target(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<(LevelRef, [i32; 3]), String> {
    match explicit_position(event.command)? {
        Some(pos) => Ok((execution_level(host, event)?, pos)),
        None => player_feet(host, event),
    }
}

/// The block under the player's feet: `floor(x)`, `floor(y) - 1`, `floor(z)` in
/// the player's own level. Requires a player source; no explicit coordinates.
fn player_feet(
    host: &dyn Host,
    event: &RunModCommandEvent<'_>,
) -> Result<(LevelRef, [i32; 3]), String> {
    let CommandSource::Player { player, .. } = event.source else {
        return Err(
            "run this as a player standing on a goingnuclear:reactor_controller".to_owned(),
        );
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

/// The level explicit coordinates run in.
fn execution_level(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<LevelRef, String> {
    let source_level = match event.source {
        CommandSource::Player { player, .. } => player.level(host),
        _ => None,
    };
    match source_level {
        Some(level) if level.dimension() == event.command.dimension => Ok(level),
        _ => {
            let dimension = event
                .command
                .dimension
                .id(host)
                .ok_or_else(|| "the execution dimension has no id".to_owned())?;
            host.level(&dimension)
                .ok_or_else(|| format!("dimension {dimension} is not loaded"))
        }
    }
}

/// The three integer arguments, all present or all absent.
fn explicit_position(invocation: &CommandInvocation) -> Result<Option<[i32; 3]>, String> {
    let x = int_argument(invocation, "x");
    let y = int_argument(invocation, "y");
    let z = int_argument(invocation, "z");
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

fn int_argument(invocation: &CommandInvocation, name: &str) -> Option<i32> {
    match invocation.argument(name) {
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

fn find_controller(
    host: &dyn Host,
    level: LevelRef,
    pos: [i32; 3],
) -> Result<BlockEntityRef, String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a {CONTROLLER_ID} there",
            format_pos(pos)
        ));
    };
    if !is_controller(host, entity) {
        return Err(format!(
            "the block entity at {} is not {CONTROLLER_ID}",
            format_pos(pos)
        ));
    }
    Ok(entity)
}

/// Whether the handle is the type this mod declared. The key is captured during
/// registration; if registration never ran, nothing is accepted.
fn is_controller(host: &dyn Host, entity: BlockEntityRef) -> bool {
    match CONTROLLER_KIND.get() {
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

    fn word_arg(name: &str, value: &str) -> CommandArgument {
        CommandArgument::new(
            name.to_owned(),
            CommandArgumentValue::String(value.to_owned()),
        )
    }

    fn with_double(mut nbt: Compound, key: &str, value: f64) -> Compound {
        nbt.insert(key.into(), Tag::Double(value.to_bits()));
        nbt
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let reactor = Reactor {
            reactor_id: u64::MAX,
            neutron_flux: 12.5,
            fuel: 0.25,
            control_rod: 0.75,
            temperature: 640.5,
            mode: ReactorMode::Chaos,
            name: "core-a".to_owned(),
        };
        assert_eq!(Reactor::decode(&reactor.encode()), Ok(reactor));
    }

    #[test]
    fn non_finite_and_out_of_range_values_are_refused() {
        let base = Reactor::marker([0, 64, 0]).encode();

        assert!(Reactor::decode(&with_double(base.clone(), "neutron_flux", f64::NAN)).is_err());
        assert!(
            Reactor::decode(&with_double(base.clone(), "neutron_flux", f64::INFINITY)).is_err()
        );
        assert!(
            Reactor::decode(&with_double(base.clone(), "neutron_flux", MAX_FLUX + 1.0)).is_err()
        );
        assert!(Reactor::decode(&with_double(base.clone(), "fuel", -0.1)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "fuel", 1.1)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "control_rod", -1.0)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "control_rod", 2.0)).is_err());
        assert!(
            Reactor::decode(&with_double(base.clone(), "temperature", f64::NEG_INFINITY)).is_err()
        );
        assert!(
            Reactor::decode(&with_double(
                base.clone(),
                "temperature",
                MAX_TEMPERATURE + 1.0
            ))
            .is_err()
        );

        let mut unknown_mode = base.clone();
        unknown_mode.insert("mode".into(), Tag::String("TURBO".into()));
        assert!(Reactor::decode(&unknown_mode).is_err());

        let mut long_name = base.clone();
        let overlong = "x".repeat(MAX_NAME_CHARS + 1);
        long_name.insert("name".into(), Tag::String(overlong.as_str().into()));
        assert!(Reactor::decode(&long_name).is_err());

        let mut future = base.clone();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Reactor::decode(&future).is_err());

        assert!(Reactor::decode(&Compound::new()).is_err());
    }

    #[test]
    fn negative_zero_is_normalised_and_marker_ids_are_stable() {
        let base = Reactor::marker([0, 64, 0]).encode();
        let decoded = Reactor::decode(&with_double(base, "neutron_flux", -0.0))
            .expect("negative zero is in range");
        assert_eq!(decoded.neutron_flux.to_bits(), 0.0f64.to_bits());

        assert_eq!(marker_id([1, 2, 3]), marker_id([1, 2, 3]));
        assert_ne!(marker_id([1, 2, 3]), marker_id([1, 2, 4]));
        assert_ne!(marker_id([0, 0, 0]), 0);
    }

    #[test]
    fn first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(CONTROLLER_ID.to_owned(), Default::default());

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ReactorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Changed);
        assert_eq!(
            Reactor::decode(&entity.nbt),
            Ok(Reactor::marker([4, 70, -9]))
        );

        let snapshot = entity.nbt.clone();
        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ReactorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Unchanged);
        assert_eq!(entity.nbt, snapshot);
    }

    #[test]
    fn invalid_nbt_survives_a_tick_untouched() {
        let mut host = FakeHost::new();
        let mut invalid = Compound::new();
        invalid.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        invalid.insert("junk".into(), Tag::Int(7));
        let mut entity = ModBlockEntity::new(CONTROLLER_ID.to_owned(), Default::default());
        entity.nbt = invalid.clone();

        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [0, 64, 0],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ReactorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Unchanged);
        assert_eq!(entity.nbt, invalid);
    }

    #[test]
    fn update_tag_publishes_the_canonical_payload() {
        let reactor = Reactor::marker([8, 65, -2]);
        let mut entity = ModBlockEntity::new(CONTROLLER_ID.to_owned(), Default::default());
        entity.nbt = reactor.encode();
        entity.nbt.insert("junk".into(), Tag::Int(7));
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        let tag = ReactorPart
            .block_entity_update_tag(&mut event)
            .expect("valid payload");
        assert_eq!(Reactor::decode(&tag), Ok(reactor));
        assert!(field(&tag, "junk").is_none());

        let mut invalid = ModBlockEntity::new(CONTROLLER_ID.to_owned(), Default::default());
        invalid
            .nbt
            .insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &invalid,
        };
        assert!(ReactorPart.block_entity_update_tag(&mut event).is_none());
    }

    #[test]
    fn set_arguments_update_values_and_keep_or_replace_the_mode() {
        let base = Reactor::marker([1, 64, 2]);
        let values = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", 321.5),
                number_arg("fuel", 0.5),
                number_arg("rod", 0.25),
                number_arg("temp", 450.0),
            ],
        );
        let updated = with_set_arguments(base.clone(), &values).expect("valid values");
        assert_eq!(updated.neutron_flux, 321.5);
        assert_eq!(updated.fuel, 0.5);
        assert_eq!(updated.control_rod, 0.25);
        assert_eq!(updated.temperature, 450.0);
        assert_eq!(updated.mode, ReactorMode::Simple);
        assert_eq!(updated.reactor_id, base.reactor_id);

        let mut with_mode = values.clone();
        with_mode.arguments.clear();
        with_mode.arguments.extend([
            number_arg("flux", 1.0),
            number_arg("fuel", 0.9),
            number_arg("rod", 0.1),
            number_arg("temp", 100.0),
            word_arg("mode", "chaos"),
        ]);
        assert_eq!(
            with_set_arguments(base.clone(), &with_mode)
                .expect("lowercase mode is accepted on the command")
                .mode,
            ReactorMode::Chaos
        );
    }

    #[test]
    fn set_refuses_non_finite_out_of_range_missing_and_unknown_values() {
        let base = Reactor::marker([1, 64, 2]);
        let mut nan = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", f64::NAN),
                number_arg("fuel", 0.5),
                number_arg("rod", 0.5),
                number_arg("temp", 20.0),
            ],
        );
        assert!(with_set_arguments(base.clone(), &nan).is_err());

        nan.arguments[0] = number_arg("flux", 0.0);
        nan.arguments[1] = number_arg("fuel", 1.5);
        assert!(with_set_arguments(base.clone(), &nan).is_err());

        nan.arguments[1] = number_arg("fuel", 1.0);
        nan.arguments[3] = number_arg("temp", MAX_TEMPERATURE + 1.0);
        assert!(with_set_arguments(base.clone(), &nan).is_err());

        let missing = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", 0.0),
                number_arg("fuel", 1.0),
                number_arg("rod", 1.0),
            ],
        );
        assert!(with_set_arguments(base.clone(), &missing).is_err());

        let unknown = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", 0.0),
                number_arg("fuel", 1.0),
                number_arg("rod", 1.0),
                number_arg("temp", 20.0),
                word_arg("mode", "turbo"),
            ],
        );
        assert!(with_set_arguments(base, &unknown).is_err());
    }

    #[test]
    fn command_usages_are_registered_with_the_documented_levels() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        let mut event = RegisterCommandsEvent {
            commands: &mut commands,
        };
        Mod.register_commands(&mut host, &mut event);

        assert_eq!(commands.len(), 4);
        assert!(
            commands
                .iter()
                .any(|command| { command.usage == "goingnuclear info" && command.level == 0 })
        );
        assert!(commands.iter().any(|command| {
            command.usage == "goingnuclear info <x:integer> <y:integer> <z:integer>"
                && command.level == 0
        }));
        assert!(commands.iter().any(|command| {
            command.usage
                == "goingnuclear set <flux:number> <fuel:number> <rod:number> <temp:number>"
                && command.level == 2
        }));
        assert!(commands.iter().any(|command| {
            command.usage
                == "goingnuclear set <flux:number> <fuel:number> <rod:number> <temp:number> <mode:word>"
                && command.level == 2
        }));
    }

    #[test]
    fn explicit_coordinates_are_all_or_nothing() {
        let none = invocation(&["goingnuclear", "info"], vec![]);
        assert_eq!(explicit_position(&none), Ok(None));

        let partial = invocation(&["goingnuclear", "info"], vec![int_arg("x", 1)]);
        assert!(explicit_position(&partial).is_err());

        let all = invocation(
            &["goingnuclear", "info"],
            vec![int_arg("x", 1), int_arg("y", 2), int_arg("z", 3)],
        );
        assert_eq!(explicit_position(&all), Ok(Some([1, 2, 3])));

        let outside = invocation(
            &["goingnuclear", "info"],
            vec![
                int_arg("x", WORLD_LIMIT + 1),
                int_arg("y", 2),
                int_arg("z", 3),
            ],
        );
        assert!(explicit_position(&outside).is_err());
    }

    #[test]
    fn console_set_is_refused_without_touching_a_block_entity() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::Owners,
        };
        let command = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", 1.0),
                number_arg("fuel", 0.5),
                number_arg("rod", 0.5),
                number_arg("temp", 100.0),
            ],
        );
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
            &["goingnuclear", "info"],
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
            format!("{:?}", host.commands.feedback[0])
                .contains("is not goingnuclear:reactor_controller"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
