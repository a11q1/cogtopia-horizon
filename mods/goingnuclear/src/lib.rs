//! `goingnuclear` P3: a persistent reactor controller that runs six-group
//! point kinetics, a thermal/steam stage and a numeric turbine/electric stage
//! on its server tick.
//!
//! This mod owns exactly one block and one block entity type, both named
//! `goingnuclear:reactor_controller`. The block entity keeps a small, validated
//! payload in its saved NBT, advances it once per server tick with the
//! six-group core in [`kinetics`], the thermal stage in [`thermal`] and the
//! turbine stage in [`turbine`], and exposes it through `/goingnuclear`.
//!
//! The thermal and turbine stages store steam, pressure, shaft speed and power
//! as numbers in the same block entity. They deliberately do not create a
//! fluid, a tank, a pipe, a turbine block, Create rotation, a Power Grid
//! connection, radiation, a multiblock, an entity or any rendering: those are
//! later phases and depend on systems that are not part of this package (see
//! `README.md`).
//!
//! NBT schema, version 4:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `4`; `1`, `2` and `3` migrate on load |
//! | `reactor_id` | `Long` | local controller id, stored as unsigned bits |
//! | `neutron_flux` | `Double` | normalized flux, `0..=1_000_000` |
//! | `precursors` | `List` of 6 `Double` | the six delayed groups, `BETA` order |
//! | `fuel` | `Double` | fuel fraction, `0..=1` |
//! | `control_rod` | `Double` | rod insertion, `0` withdrawn, `1` inserted |
//! | `temperature` | `Double` | bounded temperature, `0..=5_000` |
//! | `steam` | `Double` | stored steam, `0..=10_000` kg (lab units) |
//! | `pressure` | `Double` | steam pressure, `0..=300` bar |
//! | `coolant` | `Double` | coolant fraction, `0..=1` |
//! | `heat_rate` | `Double` | thermal power, `0..=1e9` W |
//! | `efficiency` | `Double` | computed thermal efficiency, `0..=0.35` |
//! | `turbine_rpm` | `Double` | shaft speed, `0..=3_600` rev/min |
//! | `shaft_power_kw` | `Double` | mechanical shaft power, `0..=1e6` kW |
//! | `electric_power_kw` | `Double` | electric power, `0..=1e6` kW |
//! | `turbine_load` | `Double` | commanded load fraction, `0..=1` |
//! | `turbine_efficiency` | `Double` | computed turbine efficiency, `0..=0.45` |
//! | `time` | `Double` | simulated seconds, `0..=1_000_000_000_000` |
//! | `mode` | `String` | `SIMPLE`, `REALISTIC` or `CHAOS` |
//! | `name` | `String` | controller name, empty by default, 64 characters max |
//!
//! A version 1 payload (P0, without `precursors`, `time` or thermal fields) is
//! decoded with the precursors seeded at equilibrium for its stored flux,
//! `time = 0` and the thermal fields at their safe defaults. A version 2
//! payload (P1) keeps its precursors and time and gains the same thermal
//! defaults. A version 3 payload (P2) keeps its thermal fields and gains a
//! stopped, unloaded turbine (`rpm = 0`, `shaft_power_kw = 0`,
//! `electric_power_kw = 0`, `turbine_load = 0`, `turbine_efficiency = 0`). No
//! field is lost. The next tick writes version 4.

mod kinetics;
mod thermal;
mod turbine;

use std::sync::OnceLock;

use kinetics::{DELAYED_GROUPS, Kinetics, Mode};
use thermal::{MAX_STEAM, Thermal};
use turbine::Turbine;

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
const SCHEMA_VERSION: i32 = 4;
/// The P0 schema, still accepted and migrated on read.
const LEGACY_SCHEMA_VERSION: i32 = 1;
/// The P1 schema, still accepted and migrated on read.
const P1_SCHEMA_VERSION: i32 = 2;
/// The P2 schema, still accepted and migrated on read.
const P2_SCHEMA_VERSION: i32 = 3;
/// Upper bound for `name`, in Unicode scalar values.
const MAX_NAME_CHARS: usize = 64;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;
/// The largest manual `/goingnuclear step` request.
const MAX_STEP_TICKS: u32 = 200;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static CONTROLLER_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

#[derive(Default)]
struct Mod;

/// The persisted payload of one controller: its local id, its kinetics state
/// and its display name. The name is the only non-physics field.
#[derive(Clone, Debug, PartialEq)]
struct Reactor {
    reactor_id: u64,
    kinetics: Kinetics,
    name: String,
}

impl Reactor {
    /// A fresh marker at `pos`: rods fully inserted, full fuel, ambient
    /// temperature and no flux. The id is a local, deterministic marker, not a
    /// multiblock link; nothing here claims or finds a reactor structure.
    fn marker(pos: [i32; 3]) -> Self {
        Self {
            reactor_id: marker_id(pos),
            kinetics: Kinetics::fresh(Mode::Simple),
            name: String::new(),
        }
    }

    /// Encode the payload in the documented version 4 schema. Every value this
    /// build constructs is already valid; `decode` is the validating side.
    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("reactor_id".into(), Tag::Long(self.reactor_id as i64));
        nbt.insert(
            "neutron_flux".into(),
            Tag::Double(self.kinetics.neutron_flux.to_bits()),
        );
        nbt.insert(
            "precursors".into(),
            Tag::List(
                self.kinetics
                    .precursors
                    .iter()
                    .map(|value| Tag::Double(value.to_bits()))
                    .collect(),
            ),
        );
        nbt.insert("fuel".into(), Tag::Double(self.kinetics.fuel.to_bits()));
        nbt.insert(
            "control_rod".into(),
            Tag::Double(self.kinetics.control_rod.to_bits()),
        );
        nbt.insert(
            "temperature".into(),
            Tag::Double(self.kinetics.thermal.temperature.to_bits()),
        );
        nbt.insert(
            "steam".into(),
            Tag::Double(self.kinetics.thermal.steam.to_bits()),
        );
        nbt.insert(
            "pressure".into(),
            Tag::Double(self.kinetics.thermal.pressure.to_bits()),
        );
        nbt.insert(
            "coolant".into(),
            Tag::Double(self.kinetics.thermal.coolant.to_bits()),
        );
        nbt.insert(
            "heat_rate".into(),
            Tag::Double(self.kinetics.thermal.heat_rate.to_bits()),
        );
        nbt.insert(
            "efficiency".into(),
            Tag::Double(self.kinetics.thermal.efficiency.to_bits()),
        );
        nbt.insert(
            "turbine_rpm".into(),
            Tag::Double(self.kinetics.turbine.rpm.to_bits()),
        );
        nbt.insert(
            "shaft_power_kw".into(),
            Tag::Double(self.kinetics.turbine.shaft_power_kw.to_bits()),
        );
        nbt.insert(
            "electric_power_kw".into(),
            Tag::Double(self.kinetics.turbine.electric_power_kw.to_bits()),
        );
        nbt.insert(
            "turbine_load".into(),
            Tag::Double(self.kinetics.turbine.load.to_bits()),
        );
        nbt.insert(
            "turbine_efficiency".into(),
            Tag::Double(self.kinetics.turbine.efficiency.to_bits()),
        );
        nbt.insert("time".into(), Tag::Double(self.kinetics.time.to_bits()));
        nbt.insert(
            "mode".into(),
            Tag::String(self.kinetics.mode.as_str().into()),
        );
        nbt.insert("name".into(), Tag::String(self.name.as_str().into()));
        nbt
    }

    /// Decode and validate a saved payload. Versions 1, 2 and 3 are migrated
    /// to version 4 in memory. A version 1 payload keeps its name, flux, fuel,
    /// rod insertion, temperature, mode and id, seeds its precursors at
    /// equilibrium and sets `time` to zero. A version 2 payload additionally
    /// keeps its precursors and time. Both gain the safe thermal defaults:
    /// stored temperature preserved, `steam = 0`, `pressure = 0`,
    /// `heat_rate = 0`, `efficiency = 0`, `coolant = 1`. A version 3 payload
    /// keeps all thermal fields and gains a stopped, unloaded turbine. Every
    /// failure is a typed message; no field is indexed before its length or
    /// type is checked.
    fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = match field(nbt, "version") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err("version must be an int".to_owned()),
            None => return Err("missing version".to_owned()),
        };
        let common = Common::read(nbt)?;
        let kinetics = match version {
            LEGACY_SCHEMA_VERSION => Kinetics {
                neutron_flux: common.neutron_flux,
                precursors: Kinetics::equilibrium_precursors(common.neutron_flux),
                fuel: common.fuel,
                control_rod: common.control_rod,
                time: 0.0,
                mode: common.mode,
                thermal: Thermal::from_legacy(common.temperature),
                turbine: Turbine::fresh(),
            },
            P1_SCHEMA_VERSION => Kinetics {
                neutron_flux: common.neutron_flux,
                precursors: read_precursors(nbt)?,
                fuel: common.fuel,
                control_rod: common.control_rod,
                time: read_double(nbt, "time")?,
                mode: common.mode,
                thermal: Thermal::from_legacy(common.temperature),
                turbine: Turbine::fresh(),
            },
            P2_SCHEMA_VERSION => Kinetics {
                neutron_flux: common.neutron_flux,
                precursors: read_precursors(nbt)?,
                fuel: common.fuel,
                control_rod: common.control_rod,
                time: read_double(nbt, "time")?,
                mode: common.mode,
                thermal: read_thermal(nbt, common.temperature)?,
                turbine: Turbine::fresh(),
            },
            SCHEMA_VERSION => Kinetics {
                neutron_flux: common.neutron_flux,
                precursors: read_precursors(nbt)?,
                fuel: common.fuel,
                control_rod: common.control_rod,
                time: read_double(nbt, "time")?,
                mode: common.mode,
                thermal: read_thermal(nbt, common.temperature)?,
                turbine: read_turbine(nbt)?,
            },
            other => return Err(format!("unsupported version {other}")),
        };
        Self {
            reactor_id: common.reactor_id,
            kinetics,
            name: common.name,
        }
        .validated()
    }

    /// Check every stored value and normalise negative zero so equal contents
    /// have equal encodings. The command path uses the same checks before any
    /// world write, so a refused value never reaches the chunk.
    fn validated(mut self) -> Result<Self, String> {
        self.kinetics = self.kinetics.validated()?;
        if self.name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }
        Ok(self)
    }

    /// The payload in SNBT-like form, used by tests and diagnostics.
    #[cfg_attr(not(test), allow(dead_code))]
    fn snbt(&self) -> String {
        let precursors = self
            .kinetics
            .precursors
            .iter()
            .map(|value| format!("{value:?}d"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{version:{SCHEMA_VERSION},reactor_id:{}L,neutron_flux:{:?}d,precursors:[{}],fuel:{:?}d,control_rod:{:?}d,temperature:{:?}d,steam:{:?}d,pressure:{:?}d,coolant:{:?}d,heat_rate:{:?}d,efficiency:{:?}d,turbine_rpm:{:?}d,shaft_power_kw:{:?}d,electric_power_kw:{:?}d,turbine_load:{:?}d,turbine_efficiency:{:?}d,time:{:?}d,mode:{:?},name:{:?}}}",
            self.reactor_id,
            self.kinetics.neutron_flux,
            precursors,
            self.kinetics.fuel,
            self.kinetics.control_rod,
            self.kinetics.thermal.temperature,
            self.kinetics.thermal.steam,
            self.kinetics.thermal.pressure,
            self.kinetics.thermal.coolant,
            self.kinetics.thermal.heat_rate,
            self.kinetics.thermal.efficiency,
            self.kinetics.turbine.rpm,
            self.kinetics.turbine.shaft_power_kw,
            self.kinetics.turbine.electric_power_kw,
            self.kinetics.turbine.load,
            self.kinetics.turbine.efficiency,
            self.kinetics.time,
            self.kinetics.mode.as_str(),
            self.name,
        )
    }
}

/// The fields every schema version shares, validated as a group.
struct Common {
    reactor_id: u64,
    neutron_flux: f64,
    fuel: f64,
    control_rod: f64,
    temperature: f64,
    mode: Mode,
    name: String,
}

impl Common {
    fn read(nbt: &Compound) -> Result<Self, String> {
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
                Mode::parse(&text)?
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
        Ok(Self {
            reactor_id,
            neutron_flux,
            fuel,
            control_rod,
            temperature,
            mode,
            name,
        })
    }
}

/// Read the precursor list (version 2 and later): exactly six doubles, finite and
/// non-negative. A wrong length or element type is refused before indexing.
fn read_precursors(nbt: &Compound) -> Result<[f64; DELAYED_GROUPS], String> {
    match field(nbt, "precursors") {
        Some(Tag::List(values)) => {
            if values.len() != DELAYED_GROUPS {
                return Err(format!(
                    "precursors must have exactly {DELAYED_GROUPS} doubles, got {}",
                    values.len()
                ));
            }
            let mut candidates = [0.0; DELAYED_GROUPS];
            for (index, value) in values.iter().enumerate() {
                match value {
                    Tag::Double(bits) => candidates[index] = f64::from_bits(*bits),
                    _ => return Err(format!("precursors[{index}] must be a double")),
                }
            }
            Ok(candidates)
        }
        Some(_) => Err("precursors must be a list".to_owned()),
        None => Err("missing precursors".to_owned()),
    }
}

/// Read the version 3 thermal group. The temperature is already in `Common`;
/// the five new quantities are required and validated as a group.
fn read_thermal(nbt: &Compound, temperature: f64) -> Result<Thermal, String> {
    Thermal {
        temperature,
        steam: read_double(nbt, "steam")?,
        pressure: read_double(nbt, "pressure")?,
        coolant: read_double(nbt, "coolant")?,
        heat_rate: read_double(nbt, "heat_rate")?,
        efficiency: read_double(nbt, "efficiency")?,
    }
    .validated()
}

/// Read the version 4 turbine group. All five quantities are required and
/// validated as a group; a missing or out-of-range field is refused.
fn read_turbine(nbt: &Compound) -> Result<Turbine, String> {
    Turbine {
        rpm: read_double(nbt, "turbine_rpm")?,
        shaft_power_kw: read_double(nbt, "shaft_power_kw")?,
        electric_power_kw: read_double(nbt, "electric_power_kw")?,
        load: read_double(nbt, "turbine_load")?,
        efficiency: read_double(nbt, "turbine_efficiency")?,
    }
    .validated()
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

    /// Advance the reactor by one server tick. An empty compound is the state
    /// the engine creates on placement, so the first tick writes the marker at
    /// the real block position. A valid payload is decoded, advanced by two or
    /// three fixed 20 ms substeps, and encoded back as version 4. An invalid tag
    /// is left untouched for `/goingnuclear info` to report: never repaired
    /// silently and never allowed to panic.
    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Reactor::marker(event.pos).encode();
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }
        let Ok(mut reactor) = Reactor::decode(&event.entity.nbt) else {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        reactor.kinetics.advance_tick();
        event.entity.nbt = reactor.encode();
        *event.reply = BlockEntityTickReply::Changed;
    }

    /// Publish the canonical version 4 payload to clients when the chunk is
    /// sent or the block changes. The client stores it in its copy of `nbt`;
    /// nothing draws it. The engine does not call this every tick, so a client
    /// only sees the state at chunk send or block change (documented limit).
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

    /// `/goingnuclear info`, `set`, `step`, `coolant`, `vent` and `turbine`.
    /// Every command except `info` changes persistent world data, so it needs
    /// gamemaster permission; `info` is readable by everyone.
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
        event
            .commands
            .push(Command::op("goingnuclear step <ticks:integer>", 2));
        event
            .commands
            .push(Command::op("goingnuclear coolant <fraction:number>", 2));
        event
            .commands
            .push(Command::op("goingnuclear vent <amount:number>", 2));
        event
            .commands
            .push(Command::op("goingnuclear turbine <load:number>", 2));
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
            Some("step") => step_reactor(host, event),
            Some("coolant") => coolant_reactor(host, event),
            Some("vent") => vent_reactor(host, event),
            Some("turbine") => turbine_reactor(host, event),
            _ => Err(
                "usage: /goingnuclear info [<x> <y> <z>] | /goingnuclear set <flux> <fuel> <rod> <temp> [SIMPLE|REALISTIC|CHAOS] | /goingnuclear step <1..=200> | /goingnuclear coolant <0..1> | /goingnuclear vent <0..=10000> | /goingnuclear turbine <0..1>"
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

/// `/goingnuclear info`: decode the saved payload and print the state that the
/// kinetics actually uses.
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
    Ok(format!(
        "reactor at {}: {}",
        format_pos(pos),
        describe(&reactor)
    ))
}

/// `/goingnuclear set`: validate every value first, then replace the payload of
/// the controller under the player's feet. A refused value never touches the
/// world. Setting the same flux keeps the stored precursors; changing it seeds
/// them at equilibrium for the new flux. Time, id and name are preserved.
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
            describe(&reactor)
        )),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// `/goingnuclear step`: advance the controller under the player's feet by
/// `ticks` server ticks (1..=200), for tests and the lab. The write is one
/// `replace_data`, so a refused argument never touches the chunk.
fn step_reactor(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let ticks = step_ticks(event.command)?;
    let (level, pos) = player_feet(host, event)?;
    let entity = find_controller(host, level, pos)?;
    let Some(nbt) = entity.data(host) else {
        return Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        ));
    };
    if nbt.is_empty() {
        return Err(format!(
            "no payload at {} yet; it will be initialised on the next tick",
            format_pos(pos)
        ));
    }
    let mut reactor = Reactor::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    let substeps = reactor.kinetics.advance_ticks(ticks);
    let encoded = reactor.encode();
    match entity.replace_data(host, encoded) {
        Ok(true) => Ok(format!(
            "advanced {ticks} tick(s) ({substeps} substeps) at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// `/goingnuclear coolant`: set the coolant fraction of the controller under
/// the player's feet. The fraction is validated before the single write, so a
/// refused value never touches the chunk. Steam, pressure, temperature and the
/// kinetics are untouched; the next tick uses the new conductance.
fn coolant_reactor(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let coolant = coolant_fraction(event.command)?;
    let (level, pos) = player_feet(host, event)?;
    let entity = find_controller(host, level, pos)?;
    let mut reactor = read_payload(host, entity, pos)?;
    reactor.kinetics.thermal.set_coolant(coolant);
    let encoded = reactor.encode();
    match entity.replace_data(host, encoded) {
        Ok(true) => Ok(format!(
            "coolant set to {:.3} at {}: {}",
            coolant,
            format_pos(pos),
            describe(&reactor)
        )),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// `/goingnuclear vent`: release up to `amount` kilograms of steam from the
/// controller under the player's feet. The release is clamped to the stored
/// steam, so steam and pressure cannot go below zero. Pressure is recomputed
/// from the remaining steam and the current temperature.
fn vent_reactor(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let amount = vent_amount(event.command)?;
    let (level, pos) = player_feet(host, event)?;
    let entity = find_controller(host, level, pos)?;
    let mut reactor = read_payload(host, entity, pos)?;
    let (released, pressure_drop) = reactor.kinetics.thermal.vent(amount);
    let encoded = reactor.encode();
    match entity.replace_data(host, encoded) {
        Ok(true) => Ok(format!(
            "vented {released:.3} kg ({pressure_drop:.2} bar) at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// `/goingnuclear turbine`: set the commanded electrical load fraction of the
/// controller under the player's feet. The fraction is validated before the
/// single write, so a refused value never touches the chunk. Stored rpm, shaft
/// and electric power, steam and pressure are untouched; the next tick applies
/// the new load.
fn turbine_reactor(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let load = turbine_load(event.command)?;
    let (level, pos) = player_feet(host, event)?;
    let entity = find_controller(host, level, pos)?;
    let mut reactor = read_payload(host, entity, pos)?;
    reactor.kinetics.turbine.set_load(load);
    let encoded = reactor.encode();
    match entity.replace_data(host, encoded) {
        Ok(true) => Ok(format!(
            "turbine load set to {:.3} at {}: {}",
            load,
            format_pos(pos),
            describe(&reactor)
        )),
        Ok(false) => Ok(format!(
            "no change at {}: {}",
            format_pos(pos),
            describe(&reactor)
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// Load and decode the payload of a controller, refusing missing and empty
/// data with the same messages as `step`.
fn read_payload(host: &dyn Host, entity: BlockEntityRef, pos: [i32; 3]) -> Result<Reactor, String> {
    let Some(nbt) = entity.data(host) else {
        return Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        ));
    };
    if nbt.is_empty() {
        return Err(format!(
            "no payload at {} yet; it will be initialised on the next tick",
            format_pos(pos)
        ));
    }
    Reactor::decode(&nbt).map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))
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
        Some(CommandArgumentValue::String(value)) => Mode::parse(&value.to_ascii_uppercase())?,
        Some(_) => return Err("mode must be a word".to_owned()),
        None => base.kinetics.mode,
    };

    // A different flux is a new operating point; keeping the old precursors
    // would inject a spurious prompt transient. The same flux (including a
    // mode-only edit) leaves the six-group state untouched.
    let reseed = neutron_flux != base.kinetics.neutron_flux;
    base.kinetics.neutron_flux = neutron_flux;
    base.kinetics.fuel = fuel;
    base.kinetics.control_rod = control_rod;
    base.kinetics.thermal.temperature = temperature;
    base.kinetics.mode = mode;
    if reseed {
        base.kinetics.precursors = Kinetics::equilibrium_precursors(neutron_flux);
    }
    base.validated()
}

/// Read and bound the `step` argument. Values outside 1..=200 are refused with
/// the accepted range; they are not silently clamped.
fn step_ticks(invocation: &CommandInvocation) -> Result<u32, String> {
    match invocation.argument("ticks") {
        Some(CommandArgumentValue::Integer(value)) => {
            let ticks = u32::try_from(*value).map_err(|_| {
                format!("ticks must be between 1 and {MAX_STEP_TICKS}, got {value}")
            })?;
            if !(1..=MAX_STEP_TICKS).contains(&ticks) {
                return Err(format!(
                    "ticks must be between 1 and {MAX_STEP_TICKS}, got {ticks}"
                ));
            }
            Ok(ticks)
        }
        Some(_) => Err("ticks must be an integer".to_owned()),
        None => Err("missing ticks".to_owned()),
    }
}

/// The one-line state summary used by every command.
fn describe(reactor: &Reactor) -> String {
    let precursors = reactor
        .kinetics
        .precursors
        .iter()
        .map(|value| format!("{value:.6e}"))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "mode={} flux={:.3} rod={:.3} fuel={:.6} temp={:.2} steam={:.3} pressure={:.2} coolant={:.3} efficiency={:.3} turbine_rpm={:.1} shaft_kw={:.3} electric_kw={:.3} turbine_load={:.3} turbine_efficiency={:.3} time={:.2}s precursors=[{}]",
        reactor.kinetics.mode.as_str(),
        reactor.kinetics.neutron_flux,
        reactor.kinetics.control_rod,
        reactor.kinetics.fuel,
        reactor.kinetics.thermal.temperature,
        reactor.kinetics.thermal.steam,
        reactor.kinetics.thermal.pressure,
        reactor.kinetics.thermal.coolant,
        reactor.kinetics.thermal.efficiency,
        reactor.kinetics.turbine.rpm,
        reactor.kinetics.turbine.shaft_power_kw,
        reactor.kinetics.turbine.electric_power_kw,
        reactor.kinetics.turbine.load,
        reactor.kinetics.turbine.efficiency,
        reactor.kinetics.time,
        precursors,
    )
}

fn number_argument(invocation: &CommandInvocation, name: &str) -> Result<f64, String> {
    match invocation.argument(name) {
        Some(CommandArgumentValue::Number(value)) => Ok(*value),
        Some(_) => Err(format!("{name} must be a number")),
        None => Err(format!("missing {name}")),
    }
}

/// Read and bound the `coolant` fraction: finite and inside `0..=1`.
fn coolant_fraction(invocation: &CommandInvocation) -> Result<f64, String> {
    let value = number_argument(invocation, "fraction")?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(format!(
            "coolant fraction must be between 0 and 1, got {value}"
        ));
    }
    Ok(value)
}

/// Read and bound the `vent` amount: finite kilograms in `0..=MAX_STEAM`.
/// The release itself is clamped to the steam actually stored.
fn vent_amount(invocation: &CommandInvocation) -> Result<f64, String> {
    let value = number_argument(invocation, "amount")?;
    if !value.is_finite() || !(0.0..=MAX_STEAM).contains(&value) {
        return Err(format!(
            "vent amount must be between 0 and {MAX_STEAM} kg, got {value}"
        ));
    }
    Ok(value)
}

/// Read and bound the `turbine` load fraction: finite and inside `0..=1`.
fn turbine_load(invocation: &CommandInvocation) -> Result<f64, String> {
    let value = number_argument(invocation, "load")?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(format!("turbine load must be between 0 and 1, got {value}"));
    }
    Ok(value)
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
    use kinetics::{MAX_FLUX, MAX_TEMPERATURE};
    use mod_api::prelude::PlayersHost;
    use mod_api::testing::FakeHost;
    use mod_api::{
        BlockEntityUpdateTagEvent, CommandArgument, DimensionKey, ModBlockEntity,
        ModBlockEntityView, PermissionLevel,
    };
    use thermal::{MAX_EFFICIENCY, MAX_HEAT_RATE, MAX_PRESSURE, MAX_STEAM};
    use turbine::{
        MAX_ELECTRIC_POWER_KW, MAX_RPM, MAX_SHAFT_POWER_KW, MAX_TURBINE_EFFICIENCY, Turbine,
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

    fn with_precursors(mut nbt: Compound, values: &[f64]) -> Compound {
        nbt.insert(
            "precursors".into(),
            Tag::List(
                values
                    .iter()
                    .map(|value| Tag::Double(value.to_bits()))
                    .collect(),
            ),
        );
        nbt
    }

    fn without(mut nbt: Compound, key: &str) -> Compound {
        nbt.retain(|name, _| name.to_string().map(|text| text != key).unwrap_or(true));
        nbt
    }

    /// The exact P0 version 1 layout, for migration tests.
    fn v1_payload(reactor: &Reactor) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(1));
        nbt.insert("reactor_id".into(), Tag::Long(reactor.reactor_id as i64));
        nbt.insert(
            "neutron_flux".into(),
            Tag::Double(reactor.kinetics.neutron_flux.to_bits()),
        );
        nbt.insert("fuel".into(), Tag::Double(reactor.kinetics.fuel.to_bits()));
        nbt.insert(
            "control_rod".into(),
            Tag::Double(reactor.kinetics.control_rod.to_bits()),
        );
        nbt.insert(
            "temperature".into(),
            Tag::Double(reactor.kinetics.thermal.temperature.to_bits()),
        );
        nbt.insert(
            "mode".into(),
            Tag::String(reactor.kinetics.mode.as_str().into()),
        );
        nbt.insert("name".into(), Tag::String(reactor.name.as_str().into()));
        nbt
    }

    /// The exact P1 version 2 layout, for migration tests.
    fn v2_payload(reactor: &Reactor) -> Compound {
        let mut nbt = v1_payload(reactor);
        nbt.insert("version".into(), Tag::Int(2));
        nbt.insert(
            "precursors".into(),
            Tag::List(
                reactor
                    .kinetics
                    .precursors
                    .iter()
                    .map(|value| Tag::Double(value.to_bits()))
                    .collect(),
            ),
        );
        nbt.insert("time".into(), Tag::Double(reactor.kinetics.time.to_bits()));
        nbt
    }

    /// The exact P2 version 3 layout, for migration tests.
    fn v3_payload(reactor: &Reactor) -> Compound {
        let mut nbt = v2_payload(reactor);
        nbt.insert("version".into(), Tag::Int(3));
        nbt.insert(
            "steam".into(),
            Tag::Double(reactor.kinetics.thermal.steam.to_bits()),
        );
        nbt.insert(
            "pressure".into(),
            Tag::Double(reactor.kinetics.thermal.pressure.to_bits()),
        );
        nbt.insert(
            "coolant".into(),
            Tag::Double(reactor.kinetics.thermal.coolant.to_bits()),
        );
        nbt.insert(
            "heat_rate".into(),
            Tag::Double(reactor.kinetics.thermal.heat_rate.to_bits()),
        );
        nbt.insert(
            "efficiency".into(),
            Tag::Double(reactor.kinetics.thermal.efficiency.to_bits()),
        );
        nbt
    }

    fn sample_reactor() -> Reactor {
        Reactor {
            reactor_id: u64::MAX,
            kinetics: Kinetics {
                neutron_flux: 12.5,
                precursors: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
                fuel: 0.25,
                control_rod: 0.75,
                time: 12.25,
                mode: Mode::Chaos,
                thermal: Thermal {
                    temperature: 640.5,
                    steam: 12.5,
                    pressure: 3.25,
                    coolant: 0.5,
                    heat_rate: 1_250.0,
                    efficiency: 0.125,
                },
                turbine: Turbine {
                    rpm: 2_400.0,
                    shaft_power_kw: 12.5,
                    electric_power_kw: 9.5,
                    load: 0.75,
                    efficiency: 0.3,
                },
            },
            name: "core-a".to_owned(),
        }
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let reactor = sample_reactor();
        assert_eq!(Reactor::decode(&reactor.encode()), Ok(reactor.clone()));
        assert!(reactor.snbt().contains("version:4"));
        assert!(
            reactor
                .snbt()
                .contains("precursors:[1.0d,2.0d,3.0d,4.0d,5.0d,6.0d]")
        );
        assert!(reactor.snbt().contains("steam:12.5d"));
        assert!(reactor.snbt().contains("pressure:3.25d"));
        assert!(reactor.snbt().contains("coolant:0.5d"));
        assert!(reactor.snbt().contains("heat_rate:1250.0d"));
        assert!(reactor.snbt().contains("efficiency:0.125d"));
        assert!(reactor.snbt().contains("turbine_rpm:2400.0d"));
        assert!(reactor.snbt().contains("shaft_power_kw:12.5d"));
        assert!(reactor.snbt().contains("electric_power_kw:9.5d"));
        assert!(reactor.snbt().contains("turbine_load:0.75d"));
        assert!(reactor.snbt().contains("turbine_efficiency:0.3d"));
        assert!(reactor.snbt().contains("time:12.25d"));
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
        assert!(Reactor::decode(&with_double(base.clone(), "steam", f64::NAN)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "steam", -1.0)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "steam", MAX_STEAM + 1.0)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "pressure", f64::NAN)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "pressure", -1.0)).is_err());
        assert!(
            Reactor::decode(&with_double(base.clone(), "pressure", MAX_PRESSURE + 1.0)).is_err()
        );
        assert!(Reactor::decode(&with_double(base.clone(), "coolant", f64::NAN)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "coolant", -0.1)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "coolant", 1.1)).is_err());
        assert!(
            Reactor::decode(&with_double(base.clone(), "heat_rate", f64::NEG_INFINITY)).is_err()
        );
        assert!(
            Reactor::decode(&with_double(base.clone(), "heat_rate", MAX_HEAT_RATE + 1.0)).is_err()
        );
        assert!(Reactor::decode(&with_double(base.clone(), "efficiency", f64::NAN)).is_err());
        assert!(
            Reactor::decode(&with_double(
                base.clone(),
                "efficiency",
                MAX_EFFICIENCY + 1.0
            ))
            .is_err()
        );
        assert!(
            Reactor::decode(&with_double(
                base.clone(),
                "temperature",
                MAX_TEMPERATURE + 1.0
            ))
            .is_err()
        );
        assert!(Reactor::decode(&with_double(base.clone(), "time", -1.0)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "time", f64::NAN)).is_err());
        assert!(
            Reactor::decode(&with_double(base.clone(), "time", kinetics::MAX_TIME + 1.0)).is_err()
        );

        assert!(Reactor::decode(&with_double(base.clone(), "turbine_rpm", f64::NAN)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "turbine_rpm", MAX_RPM + 1.0)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "shaft_power_kw", -1.0)).is_err());
        assert!(
            Reactor::decode(&with_double(
                base.clone(),
                "electric_power_kw",
                MAX_ELECTRIC_POWER_KW + 1.0
            ))
            .is_err()
        );
        assert!(Reactor::decode(&with_double(base.clone(), "turbine_load", -0.1)).is_err());
        assert!(Reactor::decode(&with_double(base.clone(), "turbine_load", 1.1)).is_err());
        assert!(
            Reactor::decode(&with_double(
                base.clone(),
                "turbine_efficiency",
                MAX_TURBINE_EFFICIENCY + 1.0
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
        assert_eq!(decoded.kinetics.neutron_flux.to_bits(), 0.0f64.to_bits());

        let base = Reactor::marker([0, 64, 0]).encode();
        let decoded =
            Reactor::decode(&with_double(base, "time", -0.0)).expect("negative zero is in range");
        assert_eq!(decoded.kinetics.time.to_bits(), 0.0f64.to_bits());

        let base = Reactor::marker([0, 64, 0]).encode();
        let decoded =
            Reactor::decode(&with_double(base, "steam", -0.0)).expect("negative zero is in range");
        assert_eq!(decoded.kinetics.thermal.steam.to_bits(), 0.0f64.to_bits());

        let base = Reactor::marker([0, 64, 0]).encode();
        let decoded = Reactor::decode(&with_double(base, "coolant", -0.0))
            .expect("negative zero is in range");
        assert_eq!(decoded.kinetics.thermal.coolant.to_bits(), 0.0f64.to_bits());

        assert_eq!(marker_id([1, 2, 3]), marker_id([1, 2, 3]));
        assert_ne!(marker_id([1, 2, 3]), marker_id([1, 2, 4]));
        assert_ne!(marker_id([0, 0, 0]), 0);
    }

    #[test]
    fn first_tick_initialises_the_payload_and_later_ticks_advance_it() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(CONTROLLER_ID.to_owned(), Default::default());

        let mut reply = BlockEntityTickReply::Unchanged;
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
        let mut reply = BlockEntityTickReply::Unchanged;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [4, 70, -9],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ReactorPart.block_entity_tick(&mut host, &mut event);
        assert_eq!(reply, BlockEntityTickReply::Changed);
        assert_ne!(entity.nbt, snapshot);
        let advanced = Reactor::decode(&entity.nbt).expect("ticked payload is valid");
        assert_eq!(advanced.kinetics.time, kinetics::TICK_SECONDS);
        assert_eq!(advanced.reactor_id, marker_id([4, 70, -9]));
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
        assert_eq!(updated.kinetics.neutron_flux, 321.5);
        assert_eq!(updated.kinetics.fuel, 0.5);
        assert_eq!(updated.kinetics.control_rod, 0.25);
        assert_eq!(updated.kinetics.thermal.temperature, 450.0);
        assert_eq!(updated.kinetics.thermal.coolant, 1.0);
        assert_eq!(updated.kinetics.mode, Mode::Simple);
        assert_eq!(updated.reactor_id, base.reactor_id);
        assert_eq!(
            updated.kinetics.precursors,
            Kinetics::equilibrium_precursors(321.5)
        );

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
                .kinetics
                .mode,
            Mode::Chaos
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

        assert_eq!(commands.len(), 8);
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
        assert!(commands.iter().any(|command| {
            command.usage == "goingnuclear step <ticks:integer>" && command.level == 2
        }));
        assert!(commands.iter().any(|command| {
            command.usage == "goingnuclear coolant <fraction:number>" && command.level == 2
        }));
        assert!(commands.iter().any(|command| {
            command.usage == "goingnuclear vent <amount:number>" && command.level == 2
        }));
        assert!(commands.iter().any(|command| {
            command.usage == "goingnuclear turbine <load:number>" && command.level == 2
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

    #[test]
    fn nbt_v1_migrates_to_v4_through_the_chain() {
        let legacy = sample_reactor();
        let v1 = v1_payload(&legacy);

        let decoded = Reactor::decode(&v1).expect("version 1 is accepted");
        assert_eq!(decoded.reactor_id, legacy.reactor_id);
        assert_eq!(decoded.name, legacy.name);
        assert_eq!(decoded.kinetics.neutron_flux, legacy.kinetics.neutron_flux);
        assert_eq!(decoded.kinetics.fuel, legacy.kinetics.fuel);
        assert_eq!(decoded.kinetics.control_rod, legacy.kinetics.control_rod);
        assert_eq!(
            decoded.kinetics.thermal.temperature,
            legacy.kinetics.thermal.temperature
        );
        assert_eq!(decoded.kinetics.mode, legacy.kinetics.mode);
        assert_eq!(decoded.kinetics.time, 0.0);
        assert_eq!(decoded.kinetics.thermal.steam, 0.0);
        assert_eq!(decoded.kinetics.thermal.pressure, 0.0);
        assert_eq!(decoded.kinetics.thermal.coolant, 1.0);
        assert_eq!(decoded.kinetics.thermal.heat_rate, 0.0);
        assert_eq!(decoded.kinetics.thermal.efficiency, 0.0);
        assert_eq!(decoded.kinetics.turbine, Turbine::fresh());
        assert_eq!(
            decoded.kinetics.precursors,
            Kinetics::equilibrium_precursors(legacy.kinetics.neutron_flux)
        );

        let upgraded = decoded.encode();
        assert_eq!(field(&upgraded, "version"), Some(&Tag::Int(4)));
        assert_eq!(Reactor::decode(&upgraded), Ok(decoded));
    }

    #[test]
    fn nbt_v4_round_trip_keeps_precursors_time_thermal_and_turbine_fields() {
        let reactor = sample_reactor();
        let encoded = reactor.encode();
        let decoded = Reactor::decode(&encoded).expect("valid version 4");
        assert_eq!(decoded, reactor);
        for (left, right) in decoded
            .kinetics
            .precursors
            .iter()
            .zip(reactor.kinetics.precursors.iter())
        {
            assert_eq!(left.to_bits(), right.to_bits());
        }
        assert_eq!(
            decoded.kinetics.time.to_bits(),
            reactor.kinetics.time.to_bits()
        );
        assert_eq!(decoded.kinetics.turbine.rpm.to_bits(), 2_400.0f64.to_bits());
        assert_eq!(
            decoded.kinetics.turbine.electric_power_kw.to_bits(),
            9.5f64.to_bits()
        );
    }

    #[test]
    fn invalid_precursors_time_and_thermal_fields_are_refused() {
        let base = Reactor::marker([0, 64, 0]).encode();

        assert!(Reactor::decode(&with_precursors(base.clone(), &[1.0; 5])).is_err());
        assert!(Reactor::decode(&with_precursors(base.clone(), &[1.0; 7])).is_err());
        assert!(
            Reactor::decode(&with_precursors(
                base.clone(),
                &[-1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            ))
            .is_err()
        );
        assert!(
            Reactor::decode(&with_precursors(
                base.clone(),
                &[MAX_FLUX + 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            ))
            .is_err()
        );
        assert!(Reactor::decode(&without(base.clone(), "precursors")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "time")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "steam")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "pressure")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "coolant")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "heat_rate")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "efficiency")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "turbine_rpm")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "shaft_power_kw")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "electric_power_kw")).is_err());
        assert!(Reactor::decode(&without(base.clone(), "turbine_load")).is_err());
        assert!(Reactor::decode(&without(base, "turbine_efficiency")).is_err());

        let mut wrong_element = Reactor::marker([0, 64, 0]).encode();
        wrong_element.insert(
            "precursors".into(),
            Tag::List(vec![
                Tag::Double(0.0f64.to_bits()),
                Tag::Int(1),
                Tag::Double(0.0f64.to_bits()),
                Tag::Double(0.0f64.to_bits()),
                Tag::Double(0.0f64.to_bits()),
                Tag::Double(0.0f64.to_bits()),
            ]),
        );
        assert!(Reactor::decode(&wrong_element).is_err());
    }

    #[test]
    fn step_command_refuses_out_of_range_and_accepts_the_limits() {
        let one = invocation(&["goingnuclear", "step"], vec![int_arg("ticks", 1)]);
        assert_eq!(step_ticks(&one), Ok(1));
        let max = invocation(&["goingnuclear", "step"], vec![int_arg("ticks", 200)]);
        assert_eq!(step_ticks(&max), Ok(200));

        for value in [0, -1, 201, i32::MAX, i32::MIN] {
            let refused = invocation(&["goingnuclear", "step"], vec![int_arg("ticks", value)]);
            assert!(step_ticks(&refused).is_err(), "{value} was accepted");
        }

        let missing = invocation(&["goingnuclear", "step"], vec![]);
        assert!(step_ticks(&missing).is_err());

        let wrong_type = invocation(&["goingnuclear", "step"], vec![word_arg("ticks", "10")]);
        assert!(step_ticks(&wrong_type).is_err());
    }

    #[test]
    fn console_step_is_refused_without_touching_a_block_entity() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::Owners,
        };
        let command = invocation(&["goingnuclear", "step"], vec![int_arg("ticks", 10)]);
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
    fn tick_advances_kinetics_thermal_and_turbine_and_publishes_v4() {
        let mut reactor = Reactor::marker([2, 64, 5]);
        reactor.kinetics.seed_equilibrium(5_000.0);
        reactor.kinetics.fuel = 1.0;
        reactor.kinetics.control_rod = 0.0;
        reactor.kinetics.thermal.temperature = 300.0;

        let mut entity = ModBlockEntity::new(CONTROLLER_ID.to_owned(), Default::default());
        entity.nbt = reactor.encode();
        let mut host = FakeHost::new();
        let mut reply = BlockEntityTickReply::Unchanged;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos: [2, 64, 5],
            entity: ModBlockEntityView::new(&mut entity),
        };
        ReactorPart.block_entity_tick(&mut host, &mut event);

        assert_eq!(reply, BlockEntityTickReply::Changed);
        let advanced = Reactor::decode(&entity.nbt).expect("ticked payload is valid");
        assert_eq!(field(&entity.nbt, "version"), Some(&Tag::Int(4)));
        assert_eq!(advanced.kinetics.time, kinetics::TICK_SECONDS);
        assert!(advanced.kinetics.neutron_flux > 5_000.0);
        assert_ne!(advanced.kinetics.precursors, reactor.kinetics.precursors);
        assert!(advanced.kinetics.thermal.temperature > 300.0);
        assert!(advanced.kinetics.thermal.heat_rate > 0.0);
        assert!(advanced.kinetics.thermal.steam > 0.0);
        assert!(advanced.kinetics.thermal.pressure > 0.0);
        assert!(advanced.kinetics.thermal.efficiency > 0.0);
        assert!(advanced.kinetics.turbine.rpm.is_finite());
        assert!(advanced.kinetics.turbine.efficiency >= 0.0);
        assert!(advanced.kinetics.turbine.shaft_power_kw >= 0.0);

        let mut update = BlockEntityUpdateTagEvent {
            pos: [2, 64, 5],
            entity: &entity,
        };
        let tag = ReactorPart
            .block_entity_update_tag(&mut update)
            .expect("valid payload");
        assert_eq!(Reactor::decode(&tag), Ok(advanced));
    }

    #[test]
    fn set_with_same_flux_keeps_precursors_and_time() {
        let mut base = Reactor::marker([1, 64, 2]);
        base.kinetics.seed_equilibrium(500.0);
        base.kinetics.time = 12.5;
        let precursors = base.kinetics.precursors;

        let same_flux = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", 500.0),
                number_arg("fuel", 1.0),
                number_arg("rod", 0.5),
                number_arg("temp", 100.0),
                word_arg("mode", "realistic"),
            ],
        );
        let updated = with_set_arguments(base.clone(), &same_flux).expect("same flux is valid");
        assert_eq!(updated.kinetics.precursors, precursors);
        assert_eq!(updated.kinetics.time, 12.5);
        assert_eq!(updated.kinetics.mode, Mode::Realistic);

        let new_flux = invocation(
            &["goingnuclear", "set"],
            vec![
                number_arg("flux", 600.0),
                number_arg("fuel", 1.0),
                number_arg("rod", 0.5),
                number_arg("temp", 100.0),
            ],
        );
        let updated = with_set_arguments(base, &new_flux).expect("new flux is valid");
        assert_eq!(
            updated.kinetics.precursors,
            Kinetics::equilibrium_precursors(600.0)
        );
        assert_eq!(updated.kinetics.time, 12.5);
    }

    #[test]
    fn nbt_v2_migrates_to_v4_with_safe_thermal_and_turbine_defaults() {
        let legacy = sample_reactor();
        let v2 = v2_payload(&legacy);

        let decoded = Reactor::decode(&v2).expect("version 2 is accepted");
        assert_eq!(decoded.reactor_id, legacy.reactor_id);
        assert_eq!(decoded.name, legacy.name);
        assert_eq!(decoded.kinetics.neutron_flux, legacy.kinetics.neutron_flux);
        assert_eq!(decoded.kinetics.precursors, legacy.kinetics.precursors);
        assert_eq!(decoded.kinetics.fuel, legacy.kinetics.fuel);
        assert_eq!(decoded.kinetics.control_rod, legacy.kinetics.control_rod);
        assert_eq!(decoded.kinetics.time, legacy.kinetics.time);
        assert_eq!(decoded.kinetics.mode, legacy.kinetics.mode);
        assert_eq!(
            decoded.kinetics.thermal.temperature,
            legacy.kinetics.thermal.temperature
        );
        assert_eq!(decoded.kinetics.thermal.steam, 0.0);
        assert_eq!(decoded.kinetics.thermal.pressure, 0.0);
        assert_eq!(decoded.kinetics.thermal.coolant, 1.0);
        assert_eq!(decoded.kinetics.thermal.heat_rate, 0.0);
        assert_eq!(decoded.kinetics.thermal.efficiency, 0.0);
        assert_eq!(decoded.kinetics.turbine, Turbine::fresh());

        let upgraded = decoded.encode();
        assert_eq!(field(&upgraded, "version"), Some(&Tag::Int(4)));
        assert_eq!(Reactor::decode(&upgraded), Ok(decoded));
    }

    #[test]
    fn nbt_v3_migrates_to_v4_with_safe_turbine_defaults() {
        let legacy = sample_reactor();
        let v3 = v3_payload(&legacy);

        let decoded = Reactor::decode(&v3).expect("version 3 is accepted");
        assert_eq!(decoded.reactor_id, legacy.reactor_id);
        assert_eq!(decoded.name, legacy.name);
        assert_eq!(decoded.kinetics.neutron_flux, legacy.kinetics.neutron_flux);
        assert_eq!(decoded.kinetics.precursors, legacy.kinetics.precursors);
        assert_eq!(decoded.kinetics.fuel, legacy.kinetics.fuel);
        assert_eq!(decoded.kinetics.control_rod, legacy.kinetics.control_rod);
        assert_eq!(decoded.kinetics.time, legacy.kinetics.time);
        assert_eq!(decoded.kinetics.mode, legacy.kinetics.mode);
        assert_eq!(decoded.kinetics.thermal, legacy.kinetics.thermal);
        assert_eq!(decoded.kinetics.turbine, Turbine::fresh());

        let upgraded = decoded.encode();
        assert_eq!(field(&upgraded, "version"), Some(&Tag::Int(4)));
        assert_eq!(Reactor::decode(&upgraded), Ok(decoded));
    }

    #[test]
    fn coolant_and_vent_arguments_are_bounded() {
        let zero = invocation(
            &["goingnuclear", "coolant"],
            vec![number_arg("fraction", 0.0)],
        );
        assert_eq!(coolant_fraction(&zero), Ok(0.0));
        let one = invocation(
            &["goingnuclear", "coolant"],
            vec![number_arg("fraction", 1.0)],
        );
        assert_eq!(coolant_fraction(&one), Ok(1.0));
        for value in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
            let refused = invocation(
                &["goingnuclear", "coolant"],
                vec![number_arg("fraction", value)],
            );
            assert!(coolant_fraction(&refused).is_err(), "{value} was accepted");
        }
        let missing = invocation(&["goingnuclear", "coolant"], vec![]);
        assert!(coolant_fraction(&missing).is_err());
        let wrong_type = invocation(
            &["goingnuclear", "coolant"],
            vec![word_arg("fraction", "half")],
        );
        assert!(coolant_fraction(&wrong_type).is_err());

        let empty = invocation(&["goingnuclear", "vent"], vec![number_arg("amount", 0.0)]);
        assert_eq!(vent_amount(&empty), Ok(0.0));
        let full = invocation(
            &["goingnuclear", "vent"],
            vec![number_arg("amount", MAX_STEAM)],
        );
        assert_eq!(vent_amount(&full), Ok(MAX_STEAM));
        for value in [f64::NAN, f64::NEG_INFINITY, -1.0, MAX_STEAM + 1.0] {
            let refused = invocation(&["goingnuclear", "vent"], vec![number_arg("amount", value)]);
            assert!(vent_amount(&refused).is_err(), "{value} was accepted");
        }
        let missing = invocation(&["goingnuclear", "vent"], vec![]);
        assert!(vent_amount(&missing).is_err());
        let wrong_type = invocation(&["goingnuclear", "vent"], vec![word_arg("amount", "10")]);
        assert!(vent_amount(&wrong_type).is_err());
    }

    #[test]
    fn turbine_command_arguments_are_bounded() {
        let zero = invocation(&["goingnuclear", "turbine"], vec![number_arg("load", 0.0)]);
        assert_eq!(turbine_load(&zero), Ok(0.0));
        let half = invocation(&["goingnuclear", "turbine"], vec![number_arg("load", 0.5)]);
        assert_eq!(turbine_load(&half), Ok(0.5));
        let one = invocation(&["goingnuclear", "turbine"], vec![number_arg("load", 1.0)]);
        assert_eq!(turbine_load(&one), Ok(1.0));

        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.1, 1.1] {
            let refused = invocation(
                &["goingnuclear", "turbine"],
                vec![number_arg("load", value)],
            );
            assert!(turbine_load(&refused).is_err(), "{value} was accepted");
        }
        let missing = invocation(&["goingnuclear", "turbine"], vec![]);
        assert!(turbine_load(&missing).is_err());
        let wrong_type = invocation(&["goingnuclear", "turbine"], vec![word_arg("load", "full")]);
        assert!(turbine_load(&wrong_type).is_err());
    }

    #[test]
    fn describe_reports_the_turbine_values() {
        let reactor = sample_reactor();
        let line = describe(&reactor);
        assert!(line.contains("turbine_rpm=2400.0"), "{line}");
        assert!(line.contains("shaft_kw=12.500"), "{line}");
        assert!(line.contains("electric_kw=9.500"), "{line}");
        assert!(line.contains("turbine_load=0.750"), "{line}");
        assert!(line.contains("turbine_efficiency=0.300"), "{line}");
    }

    #[test]
    fn console_coolant_and_vent_are_refused() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::Owners,
        };

        let coolant = invocation(
            &["goingnuclear", "coolant"],
            vec![number_arg("fraction", 0.5)],
        );
        let mut event = RunModCommandEvent {
            source: &source,
            command: &coolant,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert_eq!(host.commands.feedback.len(), 1);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("run this as a player"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );

        let vent = invocation(&["goingnuclear", "vent"], vec![number_arg("amount", 10.0)]);
        let mut event = RunModCommandEvent {
            source: &source,
            command: &vent,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert_eq!(host.commands.feedback.len(), 2);
        assert!(
            format!("{:?}", host.commands.feedback[1]).contains("run this as a player"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }

    #[test]
    fn ten_thousand_substeps_on_the_controller_stay_finite() {
        let mut reactor = Reactor::marker([3, 64, 1]);
        reactor.kinetics.seed_equilibrium(MAX_FLUX);
        reactor.kinetics.fuel = 1.0;
        reactor.kinetics.control_rod = 0.0;
        reactor.kinetics.thermal.coolant = 0.0;
        reactor.kinetics.advance_substeps(10_000);

        assert!(reactor.kinetics.thermal.temperature.is_finite());
        assert!(reactor.kinetics.thermal.steam.is_finite());
        assert!(reactor.kinetics.thermal.pressure.is_finite());
        assert!(reactor.kinetics.thermal.heat_rate.is_finite());
        assert!(reactor.kinetics.thermal.efficiency.is_finite());
        assert!((0.0..=MAX_TEMPERATURE).contains(&reactor.kinetics.thermal.temperature));
        assert!((0.0..=MAX_STEAM).contains(&reactor.kinetics.thermal.steam));
        assert!((0.0..=MAX_PRESSURE).contains(&reactor.kinetics.thermal.pressure));
        assert!((0.0..=MAX_EFFICIENCY).contains(&reactor.kinetics.thermal.efficiency));
        assert!(reactor.kinetics.turbine.rpm.is_finite());
        assert!(reactor.kinetics.turbine.shaft_power_kw.is_finite());
        assert!(reactor.kinetics.turbine.electric_power_kw.is_finite());
        assert!(reactor.kinetics.turbine.efficiency.is_finite());
        assert!((0.0..=MAX_RPM).contains(&reactor.kinetics.turbine.rpm));
        assert!((0.0..=MAX_SHAFT_POWER_KW).contains(&reactor.kinetics.turbine.shaft_power_kw));
        assert!(
            (0.0..=MAX_ELECTRIC_POWER_KW).contains(&reactor.kinetics.turbine.electric_power_kw)
        );
        assert!((0.0..=MAX_TURBINE_EFFICIENCY).contains(&reactor.kinetics.turbine.efficiency));
        assert!(Reactor::decode(&reactor.encode()).is_ok());
    }
}
