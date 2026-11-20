//! `create` P0 kinetic slice: a creative motor, transmission parts, belts and
//! three terminal machines (press, mixer/basin, encased fan).
//!
//! - `create:creative_motor` drives the network;
//! - `create:shaft` transmits along its `axis`;
//! - `create:cogwheel` and `create:large_cogwheel` mesh with a cog of the same
//!   axis across it, at a 2:1 speed ratio when their sizes differ;
//! - `create:gearbox` couples any two of its faces at 1:1, turning a network
//!   through 90°;
//! - `create:mechanical_press` and `create:encased_fan` are terminal machines
//!   with one input and one output;
//! - `create:mechanical_mixer` above a `create:basin` drives six input slots.
//!
//! Once per level tick, each motor walks its network, computes stress and RPM
//! with [`kinetic`], and writes the result into every block entity. Values are
//! saved in NBT and published to clients, so a restart and a chunk reload keep
//! the state.
//!
//! NBT schema, version 2. Version 1 payloads from the first slice are still
//! read: a part without `kind` is a shaft, a motor without `cogs` or
//! `gearboxes` counts zero.
//!
//! Motor:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `2` |
//! | `rpm` | `Int` | requested RPM, `0 ..= 256` |
//! | `status` | `String` | `idle`, `running` or `overstressed` |
//! | `shafts` | `Int` | shafts in the network |
//! | `cogs` | `Int` | small and large cogs |
//! | `gearboxes` | `Int` | gearboxes |
//! | `presses` / `mixers` / `fans` | `Int` | terminal machines |
//! | `usage` | `Int` | stress used, in SU |
//! | `capacity` | `Int` | stress supplied, in SU |
//!
//! Part (shaft, either cog, gearbox):
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `2` |
//! | `kind` | `String` | `shaft`, `cog_small`, `cog_large`, `gearbox`, `press`, `mixer` or `fan` |
//! | `axis` | `String` | `x`, `y`, `z`, or empty (terminal machines) |
//! | `status` | `String` | `idle`, `running` or `overstressed` |
//! | `rpm` | `Int` | delivered RPM after the network's ratio |
//! | `ratio_num` / `ratio_den` | `Int` | the node's speed ratio |
//! | `usage` | `Int` | stress used by the network, in SU |
//! | `capacity` | `Int` | stress supplied by the motor, in SU |
//! | `source` | `IntArray[3]` | motor position, empty when no motor drives it |
//! | `distance` | `Int` | nodes between this one and the motor |
//!
//! A press and a fan add their machine fields to the same compound: `input`
//! and `output` stacks, `progress` and `crafted`; the fan also stores `mode`
//! (`wash`, `smoke` or `blast`) under `machine_version: 1`.
//!
//! Deliberately absent from this slice: contraptions, client animation and
//! rendering of the moving parts, and client-side prediction.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use mod_api::{
    self, AttachmentType, BlockEntityPart, BlockEntitySubmitEvent, BlockEntityTickEvent,
    BlockEntityTickReply, BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent,
    BlockPart, BlockSide, ChoiceArgument, ClientHost, Command, CommandArgumentValue,
    CommandInvocation, CommandSource, Compound, Flow, Holder, Hooks, Host, HostSide,
    HostTransaction, ITEMS, ItemPlace, ItemResource, ItemStack, LevelRef, LevelTickPreEvent,
    ModelBakingCompletedEvent, RegisterCommandsEvent, Registrar, RegistrationContext,
    ResourceHandler, RunModCommandEvent, ServerHost, StandaloneModelsEvent, Tag, Text, Transaction,
};

mod kinetic;
mod render;

use kinetic::{Axis, Load, MAX_RPM, Node, Ratio};

/// The motor block.
const MOTOR_ID: &str = "create:creative_motor";
/// The four driven blocks and their block entity types.
const SHAFT_ID: &str = "create:shaft";
const COG_ID: &str = "create:cogwheel";
const LARGE_COG_ID: &str = "create:large_cogwheel";
const GEARBOX_ID: &str = "create:gearbox";
const CLUTCH_ID: &str = "create:clutch";
const GEARSHIFT_ID: &str = "create:gearshift";
const PRESS_ID: &str = "create:mechanical_press";

const MOTOR_PATH: &str = "creative_motor";
const SHAFT_PATH: &str = "shaft";
const COG_PATH: &str = "cogwheel";
const LARGE_COG_PATH: &str = "large_cogwheel";
const GEARBOX_PATH: &str = "gearbox";
const CLUTCH_PATH: &str = "clutch";
const GEARSHIFT_PATH: &str = "gearshift";
const PRESS_PATH: &str = "mechanical_press";
const BELT_ID: &str = "create:belt";
const BELT_PATH: &str = "belt";
const MIXER_ID: &str = "create:mechanical_mixer";
const MIXER_PATH: &str = "mechanical_mixer";
const BASIN_ID: &str = "create:basin";
const BASIN_PATH: &str = "basin";
const FAN_ID: &str = "create:encased_fan";
const FAN_PATH: &str = "encased_fan";
const SAW_ID: &str = "create:mechanical_saw";
const SAW_PATH: &str = "mechanical_saw";

/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 2;
/// Default RPM of a freshly placed motor.
const DEFAULT_RPM: i32 = 16;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The block entity keys, kept so commands refuse block entities of other types.
static MOTOR_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static SHAFT_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static COG_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static LARGE_COG_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static GEARBOX_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static CLUTCH_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static GEARSHIFT_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static PRESS_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static BELT_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static MIXER_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static BASIN_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static FAN_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();
static SAW_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

/// The per-level session registry: which motors and driven nodes exist.
static KINETIC: AttachmentType<Registry> = AttachmentType {
    namespace: "create",
    name: "kinetics",
    default: Registry::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};

/// Which belt block entities exist in a level, registered by their ticks.
static BELTS: AttachmentType<BTreeSet<[i32; 3]>> = AttachmentType {
    namespace: "create",
    name: "belts",
    default: BTreeSet::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};

/// Belt step phase per position, session only: a belt advances one slot every
/// [`BELT_STEP_TICKS`] ticks without dirtying its chunk each tick.
static BELT_CLOCK: AttachmentType<BTreeMap<[i32; 3], u32>> = AttachmentType {
    namespace: "create",
    name: "belt_clock",
    default: BTreeMap::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};

#[derive(Default)]
struct Mod;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Registry {
    motors: BTreeSet<[i32; 3]>,
    nodes: BTreeSet<[i32; 3]>,
}

impl Registry {
    fn new() -> Self {
        Self::default()
    }
}

/// The status, encoded as a stable string.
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

/// Which driven block a payload belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartKind {
    Shaft,
    Clutch,
    Gearshift,
    Press,
    Mixer,
    Fan,
    Saw,
    SmallCog,
    LargeCog,
    Gearbox,
}

impl PartKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Shaft => "shaft",
            Self::Clutch => "clutch",
            Self::Gearshift => "gearshift",
            Self::Press => "press",
            Self::Mixer => "mixer",
            Self::Fan => "fan",
            Self::Saw => "saw",
            Self::SmallCog => "cog_small",
            Self::LargeCog => "cog_large",
            Self::Gearbox => "gearbox",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "shaft" => Some(Self::Shaft),
            "clutch" => Some(Self::Clutch),
            "gearshift" => Some(Self::Gearshift),
            "press" => Some(Self::Press),
            "mixer" => Some(Self::Mixer),
            "fan" => Some(Self::Fan),
            "saw" => Some(Self::Saw),
            "cog_small" => Some(Self::SmallCog),
            "cog_large" => Some(Self::LargeCog),
            "gearbox" => Some(Self::Gearbox),
            _ => None,
        }
    }

    fn from_node(node: Node) -> Self {
        match node.kind {
            kinetic::Kind::Shaft => Self::Shaft,
            kinetic::Kind::Clutch => Self::Clutch,
            kinetic::Kind::Gearshift => Self::Gearshift,
            kinetic::Kind::Press => Self::Press,
            kinetic::Kind::Mixer => Self::Mixer,
            kinetic::Kind::Fan => Self::Fan,
            kinetic::Kind::Saw => Self::Saw,
            kinetic::Kind::Gearbox => Self::Gearbox,
            kinetic::Kind::Cog { size: 1 } => Self::SmallCog,
            kinetic::Kind::Cog { .. } => Self::LargeCog,
        }
    }
}

/// One motor's saved state.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Motor {
    rpm: i32,
    status: Status,
    shafts: u32,
    cogs: u32,
    gearboxes: u32,
    presses: u32,
    mixers: u32,
    fans: u32,
    saws: u32,
    usage: u32,
    capacity: u32,
}

impl Motor {
    fn new() -> Self {
        Self {
            rpm: DEFAULT_RPM,
            status: Status::Idle,
            shafts: 0,
            cogs: 0,
            gearboxes: 0,
            presses: 0,
            mixers: 0,
            fans: 0,
            saws: 0,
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
        nbt.insert("cogs".into(), Tag::Int(count(self.cogs)));
        nbt.insert("gearboxes".into(), Tag::Int(count(self.gearboxes)));
        nbt.insert("presses".into(), Tag::Int(count(self.presses)));
        nbt.insert("mixers".into(), Tag::Int(count(self.mixers)));
        nbt.insert("fans".into(), Tag::Int(count(self.fans)));
        nbt.insert("saws".into(), Tag::Int(count(self.saws)));
        nbt.insert("usage".into(), Tag::Int(count(self.usage)));
        nbt.insert("capacity".into(), Tag::Int(count(self.capacity)));
        nbt
    }

    fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = read_version(nbt)?;
        if version > SCHEMA_VERSION {
            return Err(format!("unsupported version {version}"));
        }
        let rpm = read_int(nbt, "rpm")?;
        if !(-MAX_RPM..=MAX_RPM).contains(&rpm) {
            return Err(format!("rpm must be -{MAX_RPM}..={MAX_RPM}"));
        }
        // Version 1 had no cog or gearbox fields; a missing count is zero.
        let cogs = if version >= 2 {
            read_count(nbt, "cogs")?
        } else {
            0
        };
        let gearboxes = if version >= 2 {
            read_count(nbt, "gearboxes")?
        } else {
            0
        };
        let presses = match field(nbt, "presses") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "presses must not be negative".to_owned())?
            }
            Some(_) => return Err("presses must be an int".to_owned()),
            None => 0,
        };
        let mixers = match field(nbt, "mixers") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "mixers must not be negative".to_owned())?
            }
            Some(_) => return Err("mixers must be an int".to_owned()),
            None => 0,
        };
        let fans = match field(nbt, "fans") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "fans must not be negative".to_owned())?
            }
            Some(_) => return Err("fans must be an int".to_owned()),
            None => 0,
        };
        let saws = match field(nbt, "saws") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "saws must not be negative".to_owned())?
            }
            Some(_) => return Err("saws must be an int".to_owned()),
            None => 0,
        };
        Ok(Self {
            rpm,
            status: read_status(nbt)?,
            shafts: read_count(nbt, "shafts")?,
            cogs,
            gearboxes,
            presses,
            mixers,
            fans,
            saws,
            usage: read_count(nbt, "usage")?,
            capacity: read_count(nbt, "capacity")?,
        })
    }

    fn snbt(&self) -> String {
        format!(
            "{{version:{SCHEMA_VERSION},rpm:{},status:{:?},shafts:{},cogs:{},gearboxes:{},presses:{},mixers:{},fans:{},saws:{},usage:{},capacity:{}}}",
            self.rpm,
            self.status.as_str(),
            self.shafts,
            self.cogs,
            self.gearboxes,
            self.presses,
            self.mixers,
            self.fans,
            self.saws,
            self.usage,
            self.capacity
        )
    }
}

/// One driven node's saved state.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    kind: PartKind,
    axis: String,
    /// A clutch opens and a gearshift reverses when redstone powers them.
    powered: bool,
    /// `1`, `-1`, or `0` when idle.
    direction: i8,
    status: Status,
    rpm: i32,
    ratio: Ratio,
    usage: u32,
    capacity: u32,
    source: Option<[i32; 3]>,
    distance: i32,
}

impl Part {
    fn idle(kind: PartKind) -> Self {
        Self {
            kind,
            axis: String::new(),
            powered: false,
            direction: 0,
            status: Status::Idle,
            rpm: 0,
            ratio: Ratio::ONE,
            usage: 0,
            capacity: 0,
            source: None,
            distance: 0,
        }
    }

    fn driven(
        kind: PartKind,
        axis: Option<Axis>,
        ratio: Ratio,
        load: Load,
        source: [i32; 3],
        distance: i32,
        direction: i8,
    ) -> Self {
        Self {
            kind,
            axis: axis
                .map(|axis| axis.as_str().to_owned())
                .unwrap_or_default(),
            powered: false,
            direction,
            status: status_of(load),
            rpm: ratio.rpm(load.rpm).saturating_mul(i32::from(direction)),
            ratio,
            usage: load.usage,
            capacity: load.capacity,
            source: Some(source),
            distance,
        }
    }

    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("kind".into(), Tag::String(self.kind.as_str().into()));
        nbt.insert("axis".into(), Tag::String(self.axis.as_str().into()));
        nbt.insert("powered".into(), Tag::Int(i32::from(self.powered)));
        nbt.insert("direction".into(), Tag::Int(i32::from(self.direction)));
        nbt.insert("status".into(), Tag::String(self.status.as_str().into()));
        nbt.insert("rpm".into(), Tag::Int(self.rpm));
        nbt.insert("ratio_num".into(), Tag::Int(count(self.ratio.num)));
        nbt.insert("ratio_den".into(), Tag::Int(count(self.ratio.den)));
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
        let version = read_version(nbt)?;
        if version > SCHEMA_VERSION {
            return Err(format!("unsupported version {version}"));
        }
        let kind = if version >= 2 {
            let value = read_string(nbt, "kind")?;
            PartKind::parse(&value).ok_or_else(|| format!("unknown kind {value:?}"))?
        } else {
            PartKind::Shaft
        };
        let axis = read_string(nbt, "axis")?;
        if !axis.is_empty() && Axis::parse(&axis).is_none() {
            return Err("axis must be x, y, z or empty".to_owned());
        }
        let rpm = read_int(nbt, "rpm")?;
        if !(-MAX_RPM..=MAX_RPM).contains(&rpm) {
            return Err(format!("rpm must be -{MAX_RPM}..={MAX_RPM}"));
        }
        let ratio = if version >= 2 {
            let num = read_count(nbt, "ratio_num")?;
            let den = read_count(nbt, "ratio_den")?;
            if num == 0 || den == 0 {
                return Err("ratio terms must be positive".to_owned());
            }
            Ratio { num, den }
        } else {
            Ratio::ONE
        };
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
        let powered = match field(nbt, "powered") {
            Some(Tag::Int(value)) => *value != 0,
            Some(_) => return Err("powered must be an int".to_owned()),
            None => false,
        };
        let direction = match field(nbt, "direction") {
            Some(Tag::Int(value)) if (-1..=1).contains(value) => *value as i8,
            Some(Tag::Int(_)) => return Err("direction must be -1, 0 or 1".to_owned()),
            Some(_) => return Err("direction must be an int".to_owned()),
            None => 0,
        };
        Ok(Self {
            kind,
            axis,
            powered,
            direction,
            status: read_status(nbt)?,
            rpm,
            ratio,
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
            "{{version:{SCHEMA_VERSION},kind:{:?},axis:{:?},powered:{},direction:{},status:{:?},rpm:{},ratio:{}/{},usage:{},capacity:{},source:{},distance:{}}}",
            self.kind.as_str(),
            self.axis,
            self.powered,
            self.direction,
            self.status.as_str(),
            self.rpm,
            self.ratio.num,
            self.ratio.den,
            self.usage,
            self.capacity,
            source,
            self.distance
        )
    }
}

/// Ticks one pressing operation at any nonzero network speed.
const PRESS_TICKS: u32 = 40;
/// Largest stack a press input or output slot holds.
const PRESS_STACK: u32 = 64;

/// A mechanical press: network fields plus one input, one output and progress.
struct Press {
    net: Part,
    input: Option<ItemStack>,
    output: Option<ItemStack>,
    progress: u32,
    crafted: u32,
}

impl Press {
    fn new() -> Self {
        Self {
            net: Part::idle(PartKind::Press),
            input: None,
            output: None,
            progress: 0,
            crafted: 0,
        }
    }

    fn decode(host: &dyn Host, nbt: &Compound) -> Result<Self, String> {
        let net = Part::decode(nbt)?;
        if net.kind != PartKind::Press {
            return Err("kind is not press".to_owned());
        }
        // The motor may merge network fields into a fresh block entity before
        // this Part's first tick, so a payload without machine fields is a
        // press that has not run yet.
        let progress = match field(nbt, "progress") {
            Some(Tag::Int(value)) if *value >= 0 => (*value as u32).min(PRESS_TICKS),
            Some(Tag::Int(_)) => return Err("progress must not be negative".to_owned()),
            Some(_) => return Err("progress must be an int".to_owned()),
            None => 0,
        };
        let crafted = match field(nbt, "crafted") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "crafted must not be negative".to_owned())?
            }
            Some(_) => return Err("crafted must be an int".to_owned()),
            None => 0,
        };
        Ok(Self {
            net,
            input: decode_stack_field(host, nbt, "input")?,
            output: decode_stack_field(host, nbt, "output")?,
            progress,
            crafted,
        })
    }

    fn encode(&self, host: &dyn Host) -> Result<Compound, String> {
        let mut nbt = self.net.encode();
        nbt.insert(
            "input".into(),
            encode_stack_field(host, self.input.as_ref(), "input")?,
        );
        nbt.insert(
            "output".into(),
            encode_stack_field(host, self.output.as_ref(), "output")?,
        );
        nbt.insert("progress".into(), Tag::Int(count(self.progress)));
        nbt.insert("crafted".into(), Tag::Int(count(self.crafted)));
        Ok(nbt)
    }

    /// `true` when the payload changed and must be written back.
    fn tick(&mut self, host: &dyn Host, powered: bool) -> bool {
        if !powered {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        }
        let Some(input) = self.input.as_ref() else {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        };
        let Some(result) = press_result(host, input) else {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        };
        if !self.can_accept(&result) {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        }
        self.progress += 1;
        if self.progress < PRESS_TICKS {
            return true;
        }
        self.progress = 0;
        self.crafted = self.crafted.saturating_add(1);
        // Consume one input.
        match self.input.as_mut() {
            Some(stack) if stack.count() > 1 => {
                let _ = stack.set_count(stack.count() - 1);
            }
            _ => self.input = None,
        }
        // Merge the result into the output.
        match self.output.as_mut() {
            Some(stack) if stack.is_stackable_with(&result) => {
                let _ = stack.grow(result.count());
            }
            _ => self.output = Some(result),
        }
        true
    }

    /// Put up to `count` items in the input slot; returns how many went in.
    fn accept_input(&mut self, stack: &ItemStack, count: u32) -> u32 {
        match self.input.as_mut() {
            None => {
                let moved = count.min(PRESS_STACK);
                if let Some(made) = ItemStack::new(stack.item(), moved) {
                    self.input = Some(made);
                    moved
                } else {
                    0
                }
            }
            Some(current) if current.is_stackable_with(stack) => {
                let room = PRESS_STACK.saturating_sub(current.count());
                let moved = room.min(count);
                let _ = current.grow(moved);
                moved
            }
            Some(_) => 0,
        }
    }

    /// Take up to `count` of `stack` from the output slot.
    fn take_output(&mut self, stack: &ItemStack, count: u32) -> u32 {
        let Some(current) = self.output.as_ref() else {
            return 0;
        };
        if !current.is_stackable_with(stack) {
            return 0;
        }
        let moved = current.count().min(count);
        if moved == current.count() {
            self.output = None;
        } else if let Some(current) = self.output.as_mut() {
            let _ = current.set_count(current.count() - moved);
        }
        moved
    }

    fn can_accept(&self, result: &ItemStack) -> bool {
        match self.output.as_ref() {
            None => true,
            Some(stack) if !stack.is_stackable_with(result) => false,
            Some(stack) => stack.count().saturating_add(result.count()) <= PRESS_STACK,
        }
    }

    fn snbt(&self, host: &dyn Host) -> String {
        let show = |stack: &Option<ItemStack>| match stack {
            Some(stack) => format!("{}x{}", stack.item().id(host), stack.count()),
            None => "empty".to_owned(),
        };
        format!(
            "{},input:{},output:{},progress:{}/{},crafted:{}",
            self.net.snbt(),
            show(&self.input),
            show(&self.output),
            self.progress,
            PRESS_TICKS,
            self.crafted
        )
    }
}

/// The pressing table. One input item becomes one output item.
fn press_result(host: &dyn Host, input: &ItemStack) -> Option<ItemStack> {
    let id = input.item().id(host);
    let result = match id.as_str() {
        "minecraft:cobblestone" => "minecraft:stone",
        "minecraft:stone" => "minecraft:stone_bricks",
        "minecraft:iron_ingot" => "minecraft:iron_block",
        "minecraft:gold_ingot" => "minecraft:gold_block",
        "minecraft:sand" => "minecraft:sandstone",
        _ => return None,
    };
    let identifier = mod_api::Identifier::parse(result).ok()?;
    let key = host.item_key(&identifier)?;
    ItemStack::new(key, 1)
}

fn decode_stack_field(
    host: &dyn Host,
    nbt: &Compound,
    key: &str,
) -> Result<Option<ItemStack>, String> {
    match field(nbt, key) {
        Some(Tag::Compound(entry)) if entry.is_empty() => Ok(None),
        Some(Tag::Compound(entry)) => ItemStack::from_nbt(host, entry)
            .map(Some)
            .ok_or_else(|| format!("{key} is not a valid item stack")),
        Some(_) => Err(format!("{key} must be a compound")),
        None => Ok(None),
    }
}

fn encode_stack_field(
    host: &dyn Host,
    stack: Option<&ItemStack>,
    key: &str,
) -> Result<Tag, String> {
    match stack {
        None => Ok(Tag::Compound(Compound::new())),
        Some(stack) => stack
            .to_nbt(host)
            .map(Tag::Compound)
            .ok_or_else(|| format!("cannot encode {key}: the host cannot name its item")),
    }
}

/// The press's `horizon:items` capability: slot 0 is the input, slot 1 the output.
struct PressItems(BlockSide);

impl PressItems {
    fn load(&self, host: &dyn Host) -> Option<(mod_api::BlockEntityRef, Press)> {
        let entity = host.block_entity(self.0.level, self.0.pos)?;
        let nbt = entity.data(host)?;
        let press = if nbt.is_empty() {
            Press::new()
        } else {
            Press::decode(host, &nbt).ok()?
        };
        Some((entity, press))
    }
}

impl ResourceHandler<ItemResource> for PressItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        2
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (_, press) = self.load(host)?;
        let stack = match index {
            0 => press.input.as_ref(),
            1 => press.output.as_ref(),
            _ => None,
        }?;
        Some(ItemResource::of(stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((_, press)) = self.load(host) else {
            return 0;
        };
        match index {
            0 => press.input.as_ref().map_or(0, ItemStack::count),
            1 => press.output.as_ref().map_or(0, ItemStack::count),
            _ => 0,
        }
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((_, press)) = self.load(host) else {
            return 0;
        };
        match press.input.as_ref() {
            None => PRESS_STACK,
            Some(current) if current.is_stackable_with(resource.as_stack()) => {
                PRESS_STACK.saturating_sub(current.count())
            }
            Some(_) => 0,
        }
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> bool {
        index == 0 && self.capacity(host, index, resource) > 0
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((entity, mut press)) = self.load(&*host) else {
            return 0;
        };
        let moved = press.accept_input(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = press.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != 1 {
            return 0;
        }
        let Some((entity, mut press)) = self.load(&*host) else {
            return 0;
        };
        let moved = press.take_output(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = press.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }
}

/// The press's Part.
struct PressPart;

#[mod_api::horizon_part]
impl BlockPart for PressPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for PressPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            match Press::new().encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => {
                    eprintln!("create: cannot initialise the press: {error}");
                    *event.reply = BlockEntityTickReply::Unchanged;
                    return;
                }
            }
        }
        let mut press = match Press::decode(&*host, &event.entity.nbt) {
            Ok(press) => press,
            Err(error) => {
                eprintln!(
                    "create: invalid press NBT at {}: {error}",
                    format_pos(event.pos)
                );
                *event.reply = BlockEntityTickReply::Unchanged;
                return;
            }
        };
        let powered = press.net.status == Status::Running && press.net.rpm != 0;
        if press.tick(&*host, powered) {
            match press.encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => {
                    eprintln!("create: cannot encode the press: {error}");
                    *event.reply = BlockEntityTickReply::Unchanged;
                }
            }
        } else {
            *event.reply = BlockEntityTickReply::Unchanged;
        }
    }

    fn block_entity_update_tag(
        &self,
        _event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        // Item stacks need a host to name their items; the client does not
        // render the press's contents yet, so there is nothing to publish.
        None
    }
}

/// Machine-field schema version stored by the fan beside its network fields.
const FAN_MACHINE_VERSION: i32 = 1;
/// Ticks one fan processing operation at any nonzero network speed.
const FAN_TICKS: u32 = 40;
/// Largest stack a fan input or output slot holds.
const FAN_STACK: u32 = 64;

/// What an encased fan does to the item in front of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FanMode {
    /// Washing: sand becomes clay.
    #[default]
    Wash,
    /// Smoking: raw meat becomes cooked meat.
    Smoke,
    /// Blasting: ores and cobblestone become their smelted forms.
    Blast,
}

impl FanMode {
    const CHOICES: [&'static str; 3] = ["wash", "smoke", "blast"];

    fn as_str(self) -> &'static str {
        match self {
            Self::Wash => "wash",
            Self::Smoke => "smoke",
            Self::Blast => "blast",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "wash" => Some(Self::Wash),
            "smoke" => Some(Self::Smoke),
            "blast" => Some(Self::Blast),
            _ => None,
        }
    }
}

/// An encased fan: network fields, a mode, one input, one output and progress.
struct Fan {
    net: Part,
    mode: FanMode,
    input: Option<ItemStack>,
    output: Option<ItemStack>,
    progress: u32,
    crafted: u32,
}

impl Fan {
    fn new() -> Self {
        Self {
            net: Part::idle(PartKind::Fan),
            mode: FanMode::default(),
            input: None,
            output: None,
            progress: 0,
            crafted: 0,
        }
    }

    fn decode(host: &dyn Host, nbt: &Compound) -> Result<Self, String> {
        let net = Part::decode(nbt)?;
        if net.kind != PartKind::Fan {
            return Err("kind is not fan".to_owned());
        }
        // The motor merges network fields into the fan's payload every tick, so
        // the machine fields stay optional and a missing version is the first.
        let machine_version = match field(nbt, "machine_version") {
            Some(Tag::Int(value)) if *value >= 1 => *value,
            Some(Tag::Int(value)) => {
                return Err(format!("unsupported fan machine version {value}"));
            }
            Some(_) => return Err("machine_version must be an int".to_owned()),
            None => FAN_MACHINE_VERSION,
        };
        if machine_version > FAN_MACHINE_VERSION {
            return Err(format!("unsupported fan machine version {machine_version}"));
        }
        let mode = match field(nbt, "mode") {
            Some(Tag::String(value)) => {
                let value = value
                    .to_string()
                    .map_err(|_| "mode is not valid UTF-16".to_owned())?;
                FanMode::parse(&value).ok_or_else(|| format!("unknown mode {value:?}"))?
            }
            Some(_) => return Err("mode must be a string".to_owned()),
            None => FanMode::default(),
        };
        let progress = match field(nbt, "progress") {
            Some(Tag::Int(value)) if *value >= 0 => (*value as u32).min(FAN_TICKS),
            Some(Tag::Int(_)) => return Err("progress must not be negative".to_owned()),
            Some(_) => return Err("progress must be an int".to_owned()),
            None => 0,
        };
        let crafted = match field(nbt, "crafted") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "crafted must not be negative".to_owned())?
            }
            Some(_) => return Err("crafted must be an int".to_owned()),
            None => 0,
        };
        Ok(Self {
            net,
            mode,
            input: decode_stack_field(host, nbt, "input")?,
            output: decode_stack_field(host, nbt, "output")?,
            progress,
            crafted,
        })
    }

    fn encode(&self, host: &dyn Host) -> Result<Compound, String> {
        let mut nbt = self.net.encode();
        nbt.insert("machine_version".into(), Tag::Int(FAN_MACHINE_VERSION));
        nbt.insert("mode".into(), Tag::String(self.mode.as_str().into()));
        nbt.insert(
            "input".into(),
            encode_stack_field(host, self.input.as_ref(), "input")?,
        );
        nbt.insert(
            "output".into(),
            encode_stack_field(host, self.output.as_ref(), "output")?,
        );
        nbt.insert("progress".into(), Tag::Int(count(self.progress)));
        nbt.insert("crafted".into(), Tag::Int(count(self.crafted)));
        Ok(nbt)
    }

    /// `true` when the payload changed and must be written back.
    fn tick(&mut self, host: &dyn Host, powered: bool) -> bool {
        if !powered {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        }
        let Some(input) = self.input.as_ref() else {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        };
        let Some(result) = fan_result(host, self.mode, input) else {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        };
        if !self.can_accept(&result) {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        }
        self.progress += 1;
        if self.progress < FAN_TICKS {
            return true;
        }
        self.progress = 0;
        self.crafted = self.crafted.saturating_add(1);
        match self.input.as_mut() {
            Some(stack) if stack.count() > 1 => {
                let _ = stack.set_count(stack.count() - 1);
            }
            _ => self.input = None,
        }
        match self.output.as_mut() {
            Some(stack) if stack.is_stackable_with(&result) => {
                let _ = stack.grow(result.count());
            }
            _ => self.output = Some(result),
        }
        true
    }

    /// Put up to `count` items in the input slot; returns how many went in.
    fn accept_input(&mut self, stack: &ItemStack, count: u32) -> u32 {
        match self.input.as_mut() {
            None => {
                let moved = count.min(FAN_STACK);
                if let Some(made) = ItemStack::new(stack.item(), moved) {
                    self.input = Some(made);
                    moved
                } else {
                    0
                }
            }
            Some(current) if current.is_stackable_with(stack) => {
                let room = FAN_STACK.saturating_sub(current.count());
                let moved = room.min(count);
                let _ = current.grow(moved);
                moved
            }
            Some(_) => 0,
        }
    }

    /// Take up to `count` of `stack` from the output slot.
    fn take_output(&mut self, stack: &ItemStack, count: u32) -> u32 {
        let Some(current) = self.output.as_ref() else {
            return 0;
        };
        if !current.is_stackable_with(stack) {
            return 0;
        }
        let moved = current.count().min(count);
        if moved == current.count() {
            self.output = None;
        } else if let Some(current) = self.output.as_mut() {
            let _ = current.set_count(current.count() - moved);
        }
        moved
    }

    fn can_accept(&self, result: &ItemStack) -> bool {
        match self.output.as_ref() {
            None => true,
            Some(stack) if !stack.is_stackable_with(result) => false,
            Some(stack) => stack.count().saturating_add(result.count()) <= FAN_STACK,
        }
    }

    fn snbt(&self, host: &dyn Host) -> String {
        let show = |stack: &Option<ItemStack>| match stack {
            Some(stack) => format!("{}x{}", stack.item().id(host), stack.count()),
            None => "empty".to_owned(),
        };
        format!(
            "{},mode:{},input:{},output:{},progress:{}/{},crafted:{}",
            self.net.snbt(),
            self.mode.as_str(),
            show(&self.input),
            show(&self.output),
            self.progress,
            FAN_TICKS,
            self.crafted
        )
    }
}

/// The fan processing table: one input item becomes one output item.
fn fan_result(host: &dyn Host, mode: FanMode, input: &ItemStack) -> Option<ItemStack> {
    let id = input.item().id(host);
    let result = match (mode, id.as_str()) {
        (FanMode::Wash, "minecraft:sand") => "minecraft:clay_ball",
        (FanMode::Smoke, "minecraft:beef") => "minecraft:cooked_beef",
        (FanMode::Smoke, "minecraft:porkchop") => "minecraft:cooked_porkchop",
        (FanMode::Blast, "minecraft:iron_ore") => "minecraft:iron_ingot",
        (FanMode::Blast, "minecraft:gold_ore") => "minecraft:gold_ingot",
        (FanMode::Blast, "minecraft:cobblestone") => "minecraft:stone",
        _ => return None,
    };
    let identifier = mod_api::Identifier::parse(result).ok()?;
    let key = host.item_key(&identifier)?;
    ItemStack::new(key, 1)
}

/// The fan's `horizon:items` capability: slot 0 is the input, slot 1 the output.
struct FanItems(BlockSide);

impl FanItems {
    fn load(&self, host: &dyn Host) -> Option<(mod_api::BlockEntityRef, Fan)> {
        let entity = host.block_entity(self.0.level, self.0.pos)?;
        let nbt = entity.data(host)?;
        let fan = if nbt.is_empty() {
            Fan::new()
        } else {
            Fan::decode(host, &nbt).ok()?
        };
        Some((entity, fan))
    }
}

impl ResourceHandler<ItemResource> for FanItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        2
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (_, fan) = self.load(host)?;
        let stack = match index {
            0 => fan.input.as_ref(),
            1 => fan.output.as_ref(),
            _ => None,
        }?;
        Some(ItemResource::of(stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((_, fan)) = self.load(host) else {
            return 0;
        };
        match index {
            0 => fan.input.as_ref().map_or(0, ItemStack::count),
            1 => fan.output.as_ref().map_or(0, ItemStack::count),
            _ => 0,
        }
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((_, fan)) = self.load(host) else {
            return 0;
        };
        match fan.input.as_ref() {
            None => FAN_STACK,
            Some(current) if current.is_stackable_with(resource.as_stack()) => {
                FAN_STACK.saturating_sub(current.count())
            }
            Some(_) => 0,
        }
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> bool {
        index == 0 && self.capacity(host, index, resource) > 0
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((entity, mut fan)) = self.load(&*host) else {
            return 0;
        };
        let moved = fan.accept_input(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = fan.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != 1 {
            return 0;
        }
        let Some((entity, mut fan)) = self.load(&*host) else {
            return 0;
        };
        let moved = fan.take_output(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = fan.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }
}

/// The fan's Part: initialise the payload, tick the machine and register it.
struct FanPart;

#[mod_api::horizon_part]
impl BlockPart for FanPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for FanPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            match Fan::new().encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => {
                    eprintln!("create: cannot initialise the fan: {error}");
                    *event.reply = BlockEntityTickReply::Unchanged;
                    return;
                }
            }
        }
        let mut fan = match Fan::decode(&*host, &event.entity.nbt) {
            Ok(fan) => fan,
            Err(error) => {
                eprintln!(
                    "create: invalid fan NBT at {}: {error}",
                    format_pos(event.pos)
                );
                *event.reply = BlockEntityTickReply::Unchanged;
                return;
            }
        };
        let powered = fan.net.status == Status::Running && fan.net.rpm != 0;
        if fan.tick(&*host, powered) {
            match fan.encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => {
                    eprintln!("create: cannot encode the fan: {error}");
                    *event.reply = BlockEntityTickReply::Unchanged;
                }
            }
        } else {
            *event.reply = BlockEntityTickReply::Unchanged;
        }
        register(host, event.pos, false);
    }

    fn block_entity_update_tag(
        &self,
        _event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        // Item stacks need a host to name their items; the client does not
        // render the fan's contents yet, so there is nothing to publish.
        None
    }
}

/// Slots along one belt block, input at 0 and output at 7.
const BELT_SLOTS: usize = 8;
/// Ticks between two belt steps.
const BELT_STEP_TICKS: u32 = 5;
/// Largest stack a belt slot holds.
const BELT_STACK: u32 = 64;

/// A belt: facing, slots and how many items it has delivered.
struct Belt {
    facing: String,
    slots: [Option<ItemStack>; BELT_SLOTS],
    moved: u32,
}

impl Belt {
    fn new() -> Self {
        Self {
            facing: "north".to_owned(),
            slots: std::array::from_fn(|_| None),
            moved: 0,
        }
    }

    fn decode(host: &dyn Host, nbt: &Compound) -> Result<Self, String> {
        let version = read_int(nbt, "version")?;
        if version != 1 {
            return Err(format!("unsupported version {version}"));
        }
        let facing = read_string(nbt, "facing")?;
        if !matches!(facing.as_str(), "north" | "south" | "east" | "west") {
            return Err("facing must be north, south, east or west".to_owned());
        }
        let moved = read_count(nbt, "moved")?;
        let mut slots: [Option<ItemStack>; BELT_SLOTS] = std::array::from_fn(|_| None);
        match field(nbt, "slots") {
            Some(Tag::List(entries)) => {
                if entries.len() > BELT_SLOTS {
                    return Err(format!(
                        "slots holds {} entries; the limit is {BELT_SLOTS}",
                        entries.len()
                    ));
                }
                for (index, entry) in entries.iter().enumerate() {
                    let Tag::Compound(entry) = entry else {
                        return Err(format!("slots[{index}] must be a compound"));
                    };
                    if entry.is_empty() {
                        continue;
                    }
                    let stack = ItemStack::from_nbt(host, entry)
                        .ok_or_else(|| format!("slots[{index}] is not a valid item stack"))?;
                    if stack.count() == 0 || stack.count() > BELT_STACK {
                        return Err(format!("slots[{index}] count is outside 1..={BELT_STACK}"));
                    }
                    slots[index] = Some(stack);
                }
            }
            Some(_) => return Err("slots must be a list".to_owned()),
            None => return Err("missing slots".to_owned()),
        }
        Ok(Self {
            facing,
            slots,
            moved,
        })
    }

    fn encode(&self, host: &dyn Host) -> Result<Compound, String> {
        let mut entries = Vec::with_capacity(BELT_SLOTS);
        for (index, slot) in self.slots.iter().enumerate() {
            let tag = match slot {
                None => Compound::new(),
                Some(stack) => stack.to_nbt(host).ok_or_else(|| {
                    format!("cannot encode slots[{index}]: the host cannot name its item")
                })?,
            };
            entries.push(Tag::Compound(tag));
        }
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(1));
        nbt.insert("facing".into(), Tag::String(self.facing.as_str().into()));
        nbt.insert("slots".into(), Tag::List(entries));
        nbt.insert("moved".into(), Tag::Int(count(self.moved)));
        Ok(nbt)
    }

    /// Insert up to `count` items from `stack`, input side first.
    fn insert(&mut self, stack: &ItemStack, count: u32) -> u32 {
        let mut left = count;
        for slot in &mut self.slots {
            if left == 0 {
                break;
            }
            match slot {
                Some(held) if held.is_stackable_with(stack) => {
                    let room = BELT_STACK.saturating_sub(held.count());
                    let moved = room.min(left);
                    if moved > 0 {
                        let _ = held.grow(moved);
                        left -= moved;
                    }
                }
                None => {
                    let moved = left.min(BELT_STACK);
                    if let Some(made) = ItemStack::new(stack.item(), moved) {
                        *slot = Some(made);
                        left -= moved;
                    }
                }
                Some(_) => {}
            }
        }
        count - left
    }

    /// Move each stack one slot toward the output when the next slot is free.
    fn shift(&mut self) -> bool {
        let mut changed = false;
        for index in (1..BELT_SLOTS).rev() {
            if self.slots[index].is_none()
                && let Some(stack) = self.slots[index - 1].take()
            {
                self.slots[index] = Some(stack);
                changed = true;
            }
        }
        changed
    }

    /// Advance the belt once and try to deliver the output slot.
    fn step(
        &mut self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
    ) -> Result<bool, String> {
        let mut changed = false;
        if let Some(facing) = level.block_property(&*host, pos, "facing")
            && facing != self.facing
        {
            self.facing = facing;
            changed = true;
        }
        if self.shift() {
            changed = true;
        }
        let Some(stack) = self.slots[BELT_SLOTS - 1].take() else {
            return Ok(changed);
        };
        let front = belt_front(pos, &self.facing);
        let front_is_belt = level
            .block(&*host, front)
            .map(|block| block.id(&*host) == BELT_ID)
            .unwrap_or(false);
        if front_is_belt {
            let Some(entity) = host.block_entity(level, front) else {
                self.slots[BELT_SLOTS - 1] = Some(stack);
                return Ok(changed);
            };
            let Some(nbt) = entity.data(&*host) else {
                self.slots[BELT_SLOTS - 1] = Some(stack);
                return Ok(changed);
            };
            let mut target = match Belt::decode(&*host, &nbt) {
                Ok(target) => target,
                Err(error) => {
                    eprintln!("create: invalid belt NBT at {}: {error}", format_pos(front));
                    self.slots[BELT_SLOTS - 1] = Some(stack);
                    return Ok(changed);
                }
            };
            let moved = target.insert(&stack, stack.count());
            if moved == 0 {
                self.slots[BELT_SLOTS - 1] = Some(stack);
                return Ok(changed);
            }
            let target_nbt = target.encode(&*host)?;
            entity.replace_data(host, target_nbt).map_err(|error| {
                format!("cannot write the belt at {}: {error:?}", format_pos(front))
            })?;
            let left = stack.count() - moved;
            if left > 0 {
                let mut rest = stack;
                let _ = rest.set_count(left);
                self.slots[BELT_SLOTS - 1] = Some(rest);
            }
            self.moved = self.moved.saturating_add(moved);
            return Ok(true);
        }

        let front_is_press = level
            .block(&*host, front)
            .map(|block| block.id(&*host) == PRESS_ID)
            .unwrap_or(false);
        if front_is_press {
            let Some(entity) = host.block_entity(level, front) else {
                self.slots[BELT_SLOTS - 1] = Some(stack);
                return Ok(changed);
            };
            let Some(nbt) = entity.data(&*host) else {
                self.slots[BELT_SLOTS - 1] = Some(stack);
                return Ok(changed);
            };
            let mut press = match Press::decode(&*host, &nbt) {
                Ok(press) => press,
                Err(error) => {
                    eprintln!(
                        "create: invalid press NBT at {}: {error}",
                        format_pos(front)
                    );
                    self.slots[BELT_SLOTS - 1] = Some(stack);
                    return Ok(changed);
                }
            };
            let moved = press.accept_input(&stack, 1);
            if moved == 0 {
                self.slots[BELT_SLOTS - 1] = Some(stack);
                return Ok(changed);
            }
            let press_nbt = press.encode(&*host)?;
            entity.replace_data(host, press_nbt).map_err(|error| {
                format!("cannot write the press at {}: {error:?}", format_pos(front))
            })?;
            let left = stack.count() - moved;
            if left > 0 {
                let mut rest = stack;
                let _ = rest.set_count(left);
                self.slots[BELT_SLOTS - 1] = Some(rest);
            }
            self.moved = self.moved.saturating_add(moved);
            return Ok(true);
        }

        let Some(capability) = level.capability(host, &ITEMS, front, None) else {
            self.slots[BELT_SLOTS - 1] = Some(stack);
            return Ok(changed);
        };
        let resource = ItemResource::of(&stack);
        // Move one item per step; a partial insert then leaves the rest in place.
        let mut rest = stack.clone();
        let remaining = rest.count() - 1;
        if remaining == 0 {
            self.slots[BELT_SLOTS - 1] = None;
        } else {
            let _ = rest.set_count(remaining);
            self.slots[BELT_SLOTS - 1] = Some(rest);
        }
        let nbt = self.encode(&*host)?;
        let moved = host.transaction(|host, tx| -> Result<u32, String> {
            let moved = capability.insert_any(host, tx, &resource, 1);
            if moved == 0 {
                return Ok(0);
            }
            entity_write_belt(host, level, pos, nbt.clone())?;
            Ok(moved)
        })?;
        if moved == 0 {
            self.slots[BELT_SLOTS - 1] = Some(stack);
        } else {
            self.moved = self.moved.saturating_add(moved);
        }
        Ok(true)
    }

    fn snbt(&self, host: &dyn Host) -> String {
        let slots = self
            .slots
            .iter()
            .map(|slot| match slot {
                Some(stack) => format!("{}x{}", stack.item().id(host), stack.count()),
                None => "empty".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{version:1,facing:{:?},moved:{},slots:[{}]}}",
            self.facing, self.moved, slots
        )
    }
}

fn entity_write_belt(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    nbt: Compound,
) -> Result<(), String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no belt block entity at {}", format_pos(pos)));
    };
    entity
        .replace_data(host, nbt)
        .map(|_| ())
        .map_err(|error| format!("cannot write the belt at {}: {error:?}", format_pos(pos)))
}

fn belt_front([x, y, z]: [i32; 3], facing: &str) -> [i32; 3] {
    match facing {
        "north" => [x, y, z - 1],
        "south" => [x, y, z + 1],
        "east" => [x + 1, y, z],
        _ => [x - 1, y, z],
    }
}

/// The belt's Part: initialise its payload and register it for the level tick.
struct BeltPart;

#[mod_api::horizon_part]
impl BlockPart for BeltPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for BeltPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            match Belt::new().encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => eprintln!("create: cannot initialise the belt: {error}"),
            }
        }
        let mut registry = match BELTS.get(host, Holder::Level) {
            Ok(registry) => registry,
            Err(error) => {
                eprintln!("create: cannot read the belt registry: {error:?}");
                return;
            }
        };
        if registry.insert(event.pos)
            && let Err(error) = BELTS.set(host, Holder::Level, registry)
        {
            eprintln!("create: cannot write the belt registry: {error:?}");
        }
    }

    fn block_entity_update_tag(
        &self,
        _event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        // Item stacks need a host to name their items, and the client does not
        // render belt contents yet.
        None
    }
}

/// The six neighbours a belt may take rotation from or share it with.
fn belt_neighbours([x, y, z]: [i32; 3]) -> [[i32; 3]; 6] {
    [
        [x - 1, y, z],
        [x + 1, y, z],
        [x, y - 1, z],
        [x, y + 1, z],
        [x, y, z - 1],
        [x, y, z + 1],
    ]
}

/// Whether the block at `pos` is a running kinetic source: a motor, or a
/// shaft/cog/gearbox/clutch/gearshift whose network delivers a nonzero RPM.
/// A press is a consumer, never a source.
fn kinetic_running_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let Some(block) = level.block(host, pos) else {
        return false;
    };
    let id = block.id(host);
    if id == MOTOR_ID {
        let Some(entity) = host.block_entity(level, pos) else {
            return false;
        };
        let Some(nbt) = entity.data(host) else {
            return false;
        };
        let motor = if nbt.is_empty() {
            Motor::new()
        } else {
            match Motor::decode(&nbt) {
                Ok(motor) => motor,
                Err(_) => return false,
            }
        };
        return motor.status == Status::Running && motor.rpm != 0;
    }
    if !matches!(
        id.as_str(),
        SHAFT_ID | COG_ID | LARGE_COG_ID | GEARBOX_ID | CLUTCH_ID | GEARSHIFT_ID
    ) {
        return false;
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return false;
    };
    let Some(nbt) = entity.data(host) else {
        return false;
    };
    match Part::decode(&nbt) {
        Ok(part) => part.status == Status::Running && part.rpm != 0,
        Err(_) => false,
    }
}

/// Which belts run, given the belts and the ones that touch a running source:
/// power spreads along the whole connected belt line.
fn powered_belts(belts: &BTreeSet<[i32; 3]>, seeds: &BTreeSet<[i32; 3]>) -> BTreeSet<[i32; 3]> {
    let mut powered = seeds.clone();
    loop {
        let mut added = false;
        for pos in belts {
            if powered.contains(pos) {
                continue;
            }
            if belt_neighbours(*pos)
                .iter()
                .any(|neighbour| powered.contains(neighbour))
            {
                powered.insert(*pos);
                added = true;
            }
        }
        if !added {
            return powered;
        }
    }
}

/// Advance every powered belt of the level once per [`BELT_STEP_TICKS`] ticks.
fn tick_belts(host: &mut dyn ServerHost, level: LevelRef) {
    let mut belts = match BELTS.get(host, Holder::Level) {
        Ok(belts) => belts,
        Err(error) => {
            eprintln!("create: cannot read the belt registry: {error:?}");
            return;
        }
    };
    let live: Vec<[i32; 3]> = belts
        .iter()
        .copied()
        .filter(|pos| {
            level
                .block(&*host, *pos)
                .map(|block| block.id(&*host) == BELT_ID)
                .unwrap_or(false)
        })
        .collect();
    if live.len() != belts.len() {
        belts = live.iter().copied().collect();
        if let Err(error) = BELTS.set(host, Holder::Level, belts) {
            eprintln!("create: cannot write the belt registry: {error:?}");
        }
    }
    let belt_set: BTreeSet<[i32; 3]> = live.iter().copied().collect();
    let seeds: BTreeSet<[i32; 3]> = live
        .iter()
        .copied()
        .filter(|pos| {
            belt_neighbours(*pos)
                .iter()
                .any(|neighbour| kinetic_running_at(&*host, level, *neighbour))
        })
        .collect();
    let powered = powered_belts(&belt_set, &seeds);

    let mut clock = match BELT_CLOCK.get(host, Holder::Level) {
        Ok(clock) => clock,
        Err(error) => {
            eprintln!("create: cannot read the belt clock: {error:?}");
            return;
        }
    };
    for pos in live {
        if !powered.contains(&pos) {
            continue;
        }
        let phase = clock.entry(pos).or_insert(0);
        *phase += 1;
        if *phase < BELT_STEP_TICKS {
            continue;
        }
        *phase = 0;
        let Some(entity) = host.block_entity(level, pos) else {
            continue;
        };
        let Some(nbt) = entity.data(&*host) else {
            continue;
        };
        let mut belt = match Belt::decode(&*host, &nbt) {
            Ok(belt) => belt,
            Err(error) => {
                eprintln!("create: invalid belt NBT at {}: {error}", format_pos(pos));
                continue;
            }
        };
        match belt.step(host, level, pos) {
            Ok(true) => {
                if let Ok(nbt) = belt.encode(&*host) {
                    let _ = entity.replace_data(host, nbt);
                }
            }
            Ok(false) => {}
            Err(error) => eprintln!("create: belt at {}: {error}", format_pos(pos)),
        }
    }
    if let Err(error) = BELT_CLOCK.set(host, Holder::Level, clock) {
        eprintln!("create: cannot write the belt clock: {error:?}");
    }
}

/// Input slots in a basin.
const BASIN_SLOTS: usize = 6;
/// Ticks one mixing operation takes at any nonzero speed.
const BASIN_CRAFT_TICKS: u32 = 60;
/// Largest stack a basin slot holds.
const BASIN_STACK: u32 = 64;

/// One mixing recipe: ingredients as (item id, count), result id and count.
type MixRecipe = (&'static [(&'static str, u32)], &'static str, u32);

/// Unordered mixing recipes.
const MIX_RECIPES: &[MixRecipe] = &[
    (&[("minecraft:wheat", 3)], "minecraft:bread", 1),
    (
        &[
            ("minecraft:red_mushroom", 1),
            ("minecraft:brown_mushroom", 1),
            ("minecraft:bowl", 1),
        ],
        "minecraft:mushroom_stew",
        1,
    ),
    (
        &[("minecraft:gold_ingot", 1), ("minecraft:apple", 1)],
        "minecraft:golden_apple",
        1,
    ),
    (
        &[("minecraft:sand", 2), ("minecraft:gravel", 1)],
        "minecraft:sandstone",
        2,
    ),
    (
        &[("minecraft:cobblestone", 1), ("minecraft:gravel", 1)],
        "minecraft:stone",
        2,
    ),
];

/// Which basin block entities exist in a level.
static BASINS: AttachmentType<BTreeSet<[i32; 3]>> = AttachmentType {
    namespace: "create",
    name: "basins",
    default: BTreeSet::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};

/// Mixing phase per basin, session only.
static BASIN_CLOCK: AttachmentType<BTreeMap<[i32; 3], u32>> = AttachmentType {
    namespace: "create",
    name: "basin_clock",
    default: BTreeMap::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};

/// A basin: six input slots, one output and how many batches it made.
struct Basin {
    slots: [Option<ItemStack>; BASIN_SLOTS],
    output: Option<ItemStack>,
    crafted: u32,
}

impl Basin {
    fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            output: None,
            crafted: 0,
        }
    }

    fn decode(host: &dyn Host, nbt: &Compound) -> Result<Self, String> {
        let version = read_int(nbt, "version")?;
        if version != 1 {
            return Err(format!("unsupported version {version}"));
        }
        let mut slots: [Option<ItemStack>; BASIN_SLOTS] = std::array::from_fn(|_| None);
        match field(nbt, "slots") {
            Some(Tag::List(entries)) => {
                if entries.len() > BASIN_SLOTS {
                    return Err(format!(
                        "slots holds {} entries; the limit is {BASIN_SLOTS}",
                        entries.len()
                    ));
                }
                for (index, entry) in entries.iter().enumerate() {
                    let Tag::Compound(entry) = entry else {
                        return Err(format!("slots[{index}] must be a compound"));
                    };
                    if entry.is_empty() {
                        continue;
                    }
                    let stack = ItemStack::from_nbt(host, entry)
                        .ok_or_else(|| format!("slots[{index}] is not a valid item stack"))?;
                    if stack.count() == 0 || stack.count() > BASIN_STACK {
                        return Err(format!("slots[{index}] count is outside 1..={BASIN_STACK}"));
                    }
                    slots[index] = Some(stack);
                }
            }
            Some(_) => return Err("slots must be a list".to_owned()),
            None => return Err("missing slots".to_owned()),
        }
        let output = decode_stack_field(host, nbt, "output")?;
        let crafted = read_count(nbt, "crafted")?;
        Ok(Self {
            slots,
            output,
            crafted,
        })
    }

    fn encode(&self, host: &dyn Host) -> Result<Compound, String> {
        let mut entries = Vec::with_capacity(BASIN_SLOTS);
        for (index, slot) in self.slots.iter().enumerate() {
            let tag = match slot {
                None => Compound::new(),
                Some(stack) => stack.to_nbt(host).ok_or_else(|| {
                    format!("cannot encode slots[{index}]: the host cannot name its item")
                })?,
            };
            entries.push(Tag::Compound(tag));
        }
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(1));
        nbt.insert("slots".into(), Tag::List(entries));
        nbt.insert(
            "output".into(),
            encode_stack_field(host, self.output.as_ref(), "output")?,
        );
        nbt.insert("crafted".into(), Tag::Int(count(self.crafted)));
        Ok(nbt)
    }

    fn insert(&mut self, stack: &ItemStack, count: u32) -> u32 {
        let mut left = count;
        for slot in &mut self.slots {
            if left == 0 {
                break;
            }
            match slot {
                Some(held) if held.is_stackable_with(stack) => {
                    let room = BASIN_STACK.saturating_sub(held.count());
                    let moved = room.min(left);
                    if moved > 0 {
                        let _ = held.grow(moved);
                        left -= moved;
                    }
                }
                None => {
                    let moved = left.min(BASIN_STACK);
                    if let Some(made) = ItemStack::new(stack.item(), moved) {
                        *slot = Some(made);
                        left -= moved;
                    }
                }
                Some(_) => {}
            }
        }
        count - left
    }

    fn take_output(&mut self, stack: &ItemStack, count: u32) -> u32 {
        let Some(current) = self.output.as_ref() else {
            return 0;
        };
        if !current.is_stackable_with(stack) {
            return 0;
        }
        let moved = current.count().min(count);
        if moved == current.count() {
            self.output = None;
        } else if let Some(current) = self.output.as_mut() {
            let _ = current.set_count(current.count() - moved);
        }
        moved
    }

    fn can_accept(&self, result: &ItemStack) -> bool {
        match self.output.as_ref() {
            None => true,
            Some(stack) if !stack.is_stackable_with(result) => false,
            Some(stack) => stack.count().saturating_add(result.count()) <= BASIN_STACK,
        }
    }

    /// The first recipe whose ingredients the slots hold, and its result.
    fn match_recipe(&self, host: &dyn Host) -> Option<(usize, ItemStack)> {
        for (recipe_index, (ingredients, result, result_count)) in MIX_RECIPES.iter().enumerate() {
            if ingredients.iter().all(|(id, need)| {
                let held: u32 = self
                    .slots
                    .iter()
                    .flatten()
                    .filter(|stack| stack.item().id(host) == *id)
                    .map(ItemStack::count)
                    .sum();
                held >= *need
            }) {
                let identifier = mod_api::Identifier::parse(result).ok()?;
                let key = host.item_key(&identifier)?;
                let stack = ItemStack::new(key, *result_count)?;
                return Some((recipe_index, stack));
            }
        }
        None
    }

    /// Craft one batch if a recipe matches and the output has room.
    fn craft(&mut self, host: &dyn Host) -> bool {
        let Some((recipe_index, result)) = self.match_recipe(host) else {
            return false;
        };
        if !self.can_accept(&result) {
            return false;
        }
        let (ingredients, _, _) = MIX_RECIPES[recipe_index];
        for (id, need) in ingredients {
            let mut left = *need;
            for slot in &mut self.slots {
                if left == 0 {
                    break;
                }
                let Some(stack) = slot.as_mut() else {
                    continue;
                };
                if stack.item().id(host) != *id {
                    continue;
                }
                let taken = stack.count().min(left);
                left -= taken;
                if taken == stack.count() {
                    *slot = None;
                } else {
                    let _ = stack.set_count(stack.count() - taken);
                }
            }
        }
        match self.output.as_mut() {
            Some(stack) if stack.is_stackable_with(&result) => {
                let _ = stack.grow(result.count());
            }
            _ => self.output = Some(result),
        }
        self.crafted = self.crafted.saturating_add(1);
        true
    }

    fn snbt(&self, host: &dyn Host) -> String {
        let slots = self
            .slots
            .iter()
            .map(|slot| match slot {
                Some(stack) => format!("{}x{}", stack.item().id(host), stack.count()),
                None => "empty".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(",");
        let output = match self.output.as_ref() {
            Some(stack) => format!("{}x{}", stack.item().id(host), stack.count()),
            None => "empty".to_owned(),
        };
        format!(
            "{{version:1,crafted:{},slots:[{}],output:{}}}",
            self.crafted, slots, output
        )
    }
}

/// The basin's `horizon:items` capability: slots 0-5 are inputs, slot 6 the output.
struct BasinItems(BlockSide);

impl BasinItems {
    fn load(&self, host: &dyn Host) -> Option<(mod_api::BlockEntityRef, Basin)> {
        let entity = host.block_entity(self.0.level, self.0.pos)?;
        let nbt = entity.data(host)?;
        let basin = if nbt.is_empty() {
            Basin::new()
        } else {
            Basin::decode(host, &nbt).ok()?
        };
        Some((entity, basin))
    }
}

impl ResourceHandler<ItemResource> for BasinItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        BASIN_SLOTS + 1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (_, basin) = self.load(host)?;
        let stack = if index < BASIN_SLOTS {
            basin.slots.get(index)?.as_ref()
        } else if index == BASIN_SLOTS {
            basin.output.as_ref()
        } else {
            None
        }?;
        Some(ItemResource::of(stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((_, basin)) = self.load(host) else {
            return 0;
        };
        if index < BASIN_SLOTS {
            basin
                .slots
                .get(index)
                .and_then(Option::as_ref)
                .map_or(0, ItemStack::count)
        } else if index == BASIN_SLOTS {
            basin.output.as_ref().map_or(0, ItemStack::count)
        } else {
            0
        }
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if index >= BASIN_SLOTS {
            return 0;
        }
        let Some((_, basin)) = self.load(host) else {
            return 0;
        };
        match basin.slots.get(index).and_then(Option::as_ref) {
            None => BASIN_STACK,
            Some(current) if current.is_stackable_with(resource.as_stack()) => {
                BASIN_STACK.saturating_sub(current.count())
            }
            Some(_) => 0,
        }
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> bool {
        index < BASIN_SLOTS && self.capacity(host, index, resource) > 0
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index >= BASIN_SLOTS {
            return 0;
        }
        let Some((entity, mut basin)) = self.load(&*host) else {
            return 0;
        };
        let moved = basin.insert(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = basin.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != BASIN_SLOTS {
            return 0;
        }
        let Some((entity, mut basin)) = self.load(&*host) else {
            return 0;
        };
        let moved = basin.take_output(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = basin.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }
}

/// The basin's Part: initialise its payload and register it for the level tick.
struct BasinPart;

#[mod_api::horizon_part]
impl BlockPart for BasinPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for BasinPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            match Basin::new().encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => eprintln!("create: cannot initialise the basin: {error}"),
            }
        }
        let mut registry = match BASINS.get(host, Holder::Level) {
            Ok(registry) => registry,
            Err(error) => {
                eprintln!("create: cannot read the basin registry: {error:?}");
                return;
            }
        };
        if registry.insert(event.pos)
            && let Err(error) = BASINS.set(host, Holder::Level, registry)
        {
            eprintln!("create: cannot write the basin registry: {error:?}");
        }
    }

    fn block_entity_update_tag(
        &self,
        _event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        None
    }
}

/// Whether the block above a basin is a mixer whose network runs.
fn mixer_running_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    let Some(block) = level.block(host, pos) else {
        return false;
    };
    if block.id(host) != MIXER_ID {
        return false;
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return false;
    };
    let Some(nbt) = entity.data(host) else {
        return false;
    };
    match Part::decode(&nbt) {
        Ok(part) => part.status == Status::Running && part.rpm != 0,
        Err(_) => false,
    }
}

/// Advance every basin of the level once per [`BASIN_CRAFT_TICKS`] ticks.
fn tick_basins(host: &mut dyn ServerHost, level: LevelRef) {
    let mut basins = match BASINS.get(host, Holder::Level) {
        Ok(basins) => basins,
        Err(error) => {
            eprintln!("create: cannot read the basin registry: {error:?}");
            return;
        }
    };
    let live: Vec<[i32; 3]> = basins
        .iter()
        .copied()
        .filter(|pos| {
            level
                .block(&*host, *pos)
                .map(|block| block.id(&*host) == BASIN_ID)
                .unwrap_or(false)
        })
        .collect();
    if live.len() != basins.len() {
        basins = live.iter().copied().collect();
        if let Err(error) = BASINS.set(host, Holder::Level, basins) {
            eprintln!("create: cannot write the basin registry: {error:?}");
        }
    }
    let mut clock = match BASIN_CLOCK.get(host, Holder::Level) {
        Ok(clock) => clock,
        Err(error) => {
            eprintln!("create: cannot read the basin clock: {error:?}");
            return;
        }
    };
    for pos in live {
        if !mixer_running_at(&*host, level, [pos[0], pos[1] + 1, pos[2]]) {
            clock.insert(pos, 0);
            continue;
        }
        let phase = clock.entry(pos).or_insert(0);
        *phase += 1;
        if *phase < BASIN_CRAFT_TICKS {
            continue;
        }
        *phase = 0;
        let Some(entity) = host.block_entity(level, pos) else {
            continue;
        };
        let Some(nbt) = entity.data(&*host) else {
            continue;
        };
        let mut basin = match Basin::decode(&*host, &nbt) {
            Ok(basin) => basin,
            Err(error) => {
                eprintln!("create: invalid basin NBT at {}: {error}", format_pos(pos));
                continue;
            }
        };
        if basin.craft(&*host)
            && let Ok(nbt) = basin.encode(&*host)
        {
            let _ = entity.replace_data(host, nbt);
        }
    }
    if let Err(error) = BASIN_CLOCK.set(host, Holder::Level, clock) {
        eprintln!("create: cannot write the basin clock: {error:?}");
    }
}

/// Ticks one sawing operation at any nonzero network speed.
const SAW_TICKS: u32 = 30;
/// Largest stack a saw input or output slot holds.
const SAW_STACK: u32 = 64;

/// One sawing recipe: input item id, output item id and output count.
type SawRecipe = (&'static str, &'static str, u32);

/// Sawing recipes. A log becomes four planks; stone and cobblestone are cut.
const SAW_RECIPES: &[SawRecipe] = &[
    ("minecraft:oak_log", "minecraft:oak_planks", 4),
    ("minecraft:stone", "minecraft:stone_bricks", 1),
    ("minecraft:cobblestone", "minecraft:stone", 1),
];

/// The saw's output for an input item id, if a recipe exists.
fn saw_recipe(input: &str) -> Option<(&'static str, u32)> {
    SAW_RECIPES
        .iter()
        .find(|(id, _, _)| *id == input)
        .map(|(_, output, count)| (*output, *count))
}

/// A mechanical saw: network fields plus one input, one output and progress.
struct Saw {
    net: Part,
    input: Option<ItemStack>,
    output: Option<ItemStack>,
    progress: u32,
    crafted: u32,
}

impl Saw {
    fn new() -> Self {
        Self {
            net: Part::idle(PartKind::Saw),
            input: None,
            output: None,
            progress: 0,
            crafted: 0,
        }
    }

    fn decode(host: &dyn Host, nbt: &Compound) -> Result<Self, String> {
        // The motor may merge the network compound into a fresh block entity
        // before this machine's first tick, so a payload without the machine
        // version or fields is a saw that has not run yet.
        match field(nbt, "version") {
            Some(Tag::Int(1)) | None => {}
            Some(Tag::Int(version)) => return Err(format!("unsupported version {version}")),
            Some(_) => return Err("version must be an int".to_owned()),
        }
        let net = match field(nbt, "net") {
            Some(Tag::Compound(entry)) => Part::decode(entry)?,
            Some(_) => return Err("net must be a compound".to_owned()),
            None => Part::idle(PartKind::Saw),
        };
        if net.kind != PartKind::Saw {
            return Err("kind is not saw".to_owned());
        }
        let progress = match field(nbt, "progress") {
            Some(Tag::Int(value)) if *value >= 0 => (*value as u32).min(SAW_TICKS),
            Some(Tag::Int(_)) => return Err("progress must not be negative".to_owned()),
            Some(_) => return Err("progress must be an int".to_owned()),
            None => 0,
        };
        let crafted = match field(nbt, "crafted") {
            Some(Tag::Int(value)) => {
                u32::try_from(*value).map_err(|_| "crafted must not be negative".to_owned())?
            }
            Some(_) => return Err("crafted must be an int".to_owned()),
            None => 0,
        };
        Ok(Self {
            net,
            input: decode_stack_field(host, nbt, "input")?,
            output: decode_stack_field(host, nbt, "output")?,
            progress,
            crafted,
        })
    }

    fn encode(&self, host: &dyn Host) -> Result<Compound, String> {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(1));
        nbt.insert("net".into(), Tag::Compound(self.net.encode()));
        nbt.insert(
            "input".into(),
            encode_stack_field(host, self.input.as_ref(), "input")?,
        );
        nbt.insert(
            "output".into(),
            encode_stack_field(host, self.output.as_ref(), "output")?,
        );
        nbt.insert("progress".into(), Tag::Int(count(self.progress)));
        nbt.insert("crafted".into(), Tag::Int(count(self.crafted)));
        Ok(nbt)
    }

    /// `true` when the payload changed and must be written back.
    fn tick(&mut self, host: &dyn Host, powered: bool) -> bool {
        if !powered {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        }
        let Some(input) = self.input.as_ref() else {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        };
        let Some(result) = saw_result(host, input) else {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        };
        if !self.can_accept(&result) {
            if self.progress == 0 {
                return false;
            }
            self.progress = 0;
            return true;
        }
        self.progress += 1;
        if self.progress < SAW_TICKS {
            return true;
        }
        self.progress = 0;
        self.crafted = self.crafted.saturating_add(1);
        // Consume one input.
        match self.input.as_mut() {
            Some(stack) if stack.count() > 1 => {
                let _ = stack.set_count(stack.count() - 1);
            }
            _ => self.input = None,
        }
        // Merge the result into the output.
        match self.output.as_mut() {
            Some(stack) if stack.is_stackable_with(&result) => {
                let _ = stack.grow(result.count());
            }
            _ => self.output = Some(result),
        }
        true
    }

    /// Put up to `count` items in the input slot; returns how many went in.
    fn accept_input(&mut self, stack: &ItemStack, count: u32) -> u32 {
        match self.input.as_mut() {
            None => {
                let moved = count.min(SAW_STACK);
                if let Some(made) = ItemStack::new(stack.item(), moved) {
                    self.input = Some(made);
                    moved
                } else {
                    0
                }
            }
            Some(current) if current.is_stackable_with(stack) => {
                let room = SAW_STACK.saturating_sub(current.count());
                let moved = room.min(count);
                let _ = current.grow(moved);
                moved
            }
            Some(_) => 0,
        }
    }

    /// Take up to `count` of `stack` from the output slot.
    fn take_output(&mut self, stack: &ItemStack, count: u32) -> u32 {
        let Some(current) = self.output.as_ref() else {
            return 0;
        };
        if !current.is_stackable_with(stack) {
            return 0;
        }
        let moved = current.count().min(count);
        if moved == current.count() {
            self.output = None;
        } else if let Some(current) = self.output.as_mut() {
            let _ = current.set_count(current.count() - moved);
        }
        moved
    }

    fn can_accept(&self, result: &ItemStack) -> bool {
        match self.output.as_ref() {
            None => true,
            Some(stack) if !stack.is_stackable_with(result) => false,
            Some(stack) => stack.count().saturating_add(result.count()) <= SAW_STACK,
        }
    }

    fn snbt(&self, host: &dyn Host) -> String {
        let show = |stack: &Option<ItemStack>| match stack {
            Some(stack) => format!("{}x{}", stack.item().id(host), stack.count()),
            None => "empty".to_owned(),
        };
        format!(
            "{{version:1,net:{},input:{},output:{},progress:{}/{},crafted:{}}}",
            self.net.snbt(),
            show(&self.input),
            show(&self.output),
            self.progress,
            SAW_TICKS,
            self.crafted
        )
    }
}

/// The sawing table: input item becomes an output stack.
fn saw_result(host: &dyn Host, input: &ItemStack) -> Option<ItemStack> {
    let (result, count) = saw_recipe(&input.item().id(host))?;
    let identifier = mod_api::Identifier::parse(result).ok()?;
    let key = host.item_key(&identifier)?;
    ItemStack::new(key, count)
}

/// The saw's `horizon:items` capability: slot 0 is the input, slot 1 the output.
struct SawItems(BlockSide);

impl SawItems {
    fn load(&self, host: &dyn Host) -> Option<(mod_api::BlockEntityRef, Saw)> {
        let entity = host.block_entity(self.0.level, self.0.pos)?;
        let nbt = entity.data(host)?;
        let saw = if nbt.is_empty() {
            Saw::new()
        } else {
            Saw::decode(host, &nbt).ok()?
        };
        Some((entity, saw))
    }
}

impl ResourceHandler<ItemResource> for SawItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        2
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (_, saw) = self.load(host)?;
        let stack = match index {
            0 => saw.input.as_ref(),
            1 => saw.output.as_ref(),
            _ => None,
        }?;
        Some(ItemResource::of(stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((_, saw)) = self.load(host) else {
            return 0;
        };
        match index {
            0 => saw.input.as_ref().map_or(0, ItemStack::count),
            1 => saw.output.as_ref().map_or(0, ItemStack::count),
            _ => 0,
        }
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((_, saw)) = self.load(host) else {
            return 0;
        };
        match saw.input.as_ref() {
            None => SAW_STACK,
            Some(current) if current.is_stackable_with(resource.as_stack()) => {
                SAW_STACK.saturating_sub(current.count())
            }
            Some(_) => 0,
        }
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> bool {
        index == 0 && self.capacity(host, index, resource) > 0
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some((entity, mut saw)) = self.load(&*host) else {
            return 0;
        };
        let moved = saw.accept_input(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = saw.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index != 1 {
            return 0;
        }
        let Some((entity, mut saw)) = self.load(&*host) else {
            return 0;
        };
        let moved = saw.take_output(resource.as_stack(), amount);
        if moved == 0 {
            return 0;
        }
        if let Ok(nbt) = saw.encode(&*host) {
            let _ = entity.replace_data(host, nbt);
        }
        moved
    }
}

/// The saw's Part.
struct SawPart;

#[mod_api::horizon_part]
impl BlockPart for SawPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for SawPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            match Saw::new().encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => {
                    eprintln!("create: cannot initialise the saw: {error}");
                    *event.reply = BlockEntityTickReply::Unchanged;
                    return;
                }
            }
        }
        let mut saw = match Saw::decode(&*host, &event.entity.nbt) {
            Ok(saw) => saw,
            Err(error) => {
                eprintln!(
                    "create: invalid saw NBT at {}: {error}",
                    format_pos(event.pos)
                );
                *event.reply = BlockEntityTickReply::Unchanged;
                return;
            }
        };
        let powered = saw.net.status == Status::Running && saw.net.rpm != 0;
        if saw.tick(&*host, powered) {
            match saw.encode(&*host) {
                Ok(nbt) => event.entity.nbt = nbt,
                Err(error) => {
                    eprintln!("create: cannot encode the saw: {error}");
                    *event.reply = BlockEntityTickReply::Unchanged;
                }
            }
        } else {
            *event.reply = BlockEntityTickReply::Unchanged;
        }
    }

    fn block_entity_update_tag(
        &self,
        _event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        // Item stacks need a host to name their items; the client does not
        // render the saw's contents yet, so there is nothing to publish.
        None
    }
}

/// The motor's Part.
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
        if event.entity.nbt.is_empty() {
            return Some(Motor::new().encode());
        }
        Motor::decode(&event.entity.nbt)
            .ok()
            .map(|motor| motor.encode())
    }
}

/// A driven Part: the block's kind is fixed, so one type serves each block.
macro_rules! driven_part {
    ($name:ident, $kind:expr) => {
        struct $name;

        #[mod_api::horizon_part]
        impl BlockPart for $name {}

        #[mod_api::horizon_part]
        impl BlockEntityPart for $name {
            fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
                event.ticks = true;
            }

            fn block_entity_tick(
                &self,
                host: &mut dyn ServerHost,
                event: &mut BlockEntityTickEvent<'_>,
            ) {
                if event.entity.nbt.is_empty() {
                    event.entity.nbt = Part::idle($kind).encode();
                }
                register(host, event.pos, false);
            }

            fn block_entity_update_tag(
                &self,
                event: &mut BlockEntityUpdateTagEvent<'_>,
            ) -> Option<Compound> {
                if event.entity.nbt.is_empty() {
                    return Some(Part::idle($kind).encode());
                }
                Part::decode(&event.entity.nbt)
                    .ok()
                    .filter(|part| part.kind == $kind)
                    .map(|part| part.encode())
            }

            fn block_entity_submit(
                &self,
                _host: &dyn ClientHost,
                event: &mut BlockEntitySubmitEvent<'_>,
            ) {
                render::submit(event);
            }
        }
    };
}

driven_part!(ShaftPart, PartKind::Shaft);
driven_part!(CogPart, PartKind::SmallCog);
driven_part!(LargeCogPart, PartKind::LargeCog);
driven_part!(GearboxPart, PartKind::Gearbox);
driven_part!(ClutchPart, PartKind::Clutch);
driven_part!(GearshiftPart, PartKind::Gearshift);
driven_part!(MixerPart, PartKind::Mixer);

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
        registry.nodes.insert(pos)
    };
    if inserted && let Err(error) = KINETIC.set(host, Holder::Level, registry) {
        eprintln!("create: cannot write the kinetic registry: {error:?}");
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let motor = r.block_entity_type(MOTOR_PATH).blocks(&[MOTOR_ID]).build();
        let shaft = r.block_entity_type(SHAFT_PATH).blocks(&[SHAFT_ID]).build();
        let cog = r.block_entity_type(COG_PATH).blocks(&[COG_ID]).build();
        let large = r
            .block_entity_type(LARGE_COG_PATH)
            .blocks(&[LARGE_COG_ID])
            .build();
        let gearbox = r
            .block_entity_type(GEARBOX_PATH)
            .blocks(&[GEARBOX_ID])
            .build();
        let clutch = r
            .block_entity_type(CLUTCH_PATH)
            .blocks(&[CLUTCH_ID])
            .build();
        let gearshift = r
            .block_entity_type(GEARSHIFT_PATH)
            .blocks(&[GEARSHIFT_ID])
            .build();
        let press = r.block_entity_type(PRESS_PATH).blocks(&[PRESS_ID]).build();
        let belt = r.block_entity_type(BELT_PATH).blocks(&[BELT_ID]).build();
        let mixer = r.block_entity_type(MIXER_PATH).blocks(&[MIXER_ID]).build();
        let basin = r.block_entity_type(BASIN_PATH).blocks(&[BASIN_ID]).build();
        let fan = r.block_entity_type(FAN_PATH).blocks(&[FAN_ID]).build();
        let saw = r.block_entity_type(SAW_PATH).blocks(&[SAW_ID]).build();
        let _ = MOTOR_KIND.set(motor);
        let _ = SHAFT_KIND.set(shaft);
        let _ = COG_KIND.set(cog);
        let _ = LARGE_COG_KIND.set(large);
        let _ = GEARBOX_KIND.set(gearbox);
        let _ = CLUTCH_KIND.set(clutch);
        let _ = GEARSHIFT_KIND.set(gearshift);
        let _ = PRESS_KIND.set(press);
        let _ = BELT_KIND.set(belt);
        let _ = MIXER_KIND.set(mixer);
        let _ = BASIN_KIND.set(basin);
        let _ = FAN_KIND.set(fan);
        let _ = SAW_KIND.set(saw);
        if let Err(error) = r.block_entity_part(&motor, MotorPart) {
            eprintln!("create: cannot attach the motor Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&shaft, ShaftPart) {
            eprintln!("create: cannot attach the shaft Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&cog, CogPart) {
            eprintln!("create: cannot attach the cog Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&large, LargeCogPart) {
            eprintln!("create: cannot attach the large cog Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&gearbox, GearboxPart) {
            eprintln!("create: cannot attach the gearbox Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&clutch, ClutchPart) {
            eprintln!("create: cannot attach the clutch Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&gearshift, GearshiftPart) {
            eprintln!("create: cannot attach the gearshift Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&press, PressPart) {
            eprintln!("create: cannot attach the press Part: {error}");
        }
        r.block_entity_capability(&ITEMS, &press, |_, at| Some(Box::new(PressItems(at))));
        if let Err(error) = r.block_entity_part(&belt, BeltPart) {
            eprintln!("create: cannot attach the belt Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&mixer, MixerPart) {
            eprintln!("create: cannot attach the mixer Part: {error}");
        }
        if let Err(error) = r.block_entity_part(&basin, BasinPart) {
            eprintln!("create: cannot attach the basin Part: {error}");
        }
        r.block_entity_capability(&ITEMS, &basin, |_, at| Some(Box::new(BasinItems(at))));
        if let Err(error) = r.block_entity_part(&fan, FanPart) {
            eprintln!("create: cannot attach the fan Part: {error}");
        }
        r.block_entity_capability(&ITEMS, &fan, |_, at| Some(Box::new(FanItems(at))));
        if let Err(error) = r.block_entity_part(&saw, SawPart) {
            eprintln!("create: cannot attach the saw Part: {error}");
        }
        r.block_entity_capability(&ITEMS, &saw, |_, at| Some(Box::new(SawItems(at))));
        r.register_command_argument("mode", ChoiceArgument::new(FanMode::CHOICES));
    }

    fn level_tick_pre(&self, host: HostSide<'_>, event: &mut LevelTickPreEvent) {
        let HostSide::Server(host) = host else {
            return;
        };
        refresh(host, event.level);
        tick_belts(host, event.level);
        tick_basins(host, event.level);
    }

    /// Client only: the turned standalone models the rotor renderer draws.
    fn standalone_models(
        &self,
        _context: &RegistrationContext,
        event: &mut StandaloneModelsEvent<'_>,
    ) {
        render::register_models(event);
    }

    /// Client only: a successful resource load replaced the baked models, so
    /// the rotor handles kept since the last one are stale.
    fn model_baking_completed(
        &self,
        host: &mut dyn ClientHost,
        _event: &mut ModelBakingCompletedEvent,
    ) {
        render::resolve_models(host);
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
        event.commands.push(Command::op(
            "create saw insert <item:item> <count:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create saw insert <item:item> <count:integer> <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::new("create saw info"));
        event.commands.push(Command::new(
            "create saw info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op("create saw extract", 2));
        event.commands.push(Command::op(
            "create saw extract <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create press insert <item:item> <count:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create press insert <item:item> <count:integer> <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create belt insert <item:item> <count:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create belt insert <item:item> <count:integer> <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::new("create belt info"));
        event.commands.push(Command::new(
            "create belt info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op(
            "create basin insert <item:item> <count:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create basin insert <item:item> <count:integer> <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::new("create basin info"));
        event.commands.push(Command::new(
            "create basin info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op("create basin extract", 2));
        event.commands.push(Command::op(
            "create basin extract <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::op("create press extract", 2));
        event.commands.push(Command::op(
            "create press extract <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create fan insert <item:item> <count:integer>",
            2,
        ));
        event.commands.push(Command::op(
            "create fan insert <item:item> <count:integer> <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::new("create fan info"));
        event.commands.push(Command::new(
            "create fan info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op("create fan extract", 2));
        event.commands.push(Command::op(
            "create fan extract <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event
            .commands
            .push(Command::op("create fan mode <mode:create:mode>", 2));
        event.commands.push(Command::op(
            "create fan mode <mode:create:mode> <x:integer> <y:integer> <z:integer>",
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
            Some("basin") => match event.command.literals.get(2).map(String::as_str) {
                Some("insert") => basin_insert(host, event),
                Some("info") => basin_info(host, event),
                Some("extract") => basin_extract(host, event),
                _ => Err(
                    "usage: /create basin insert <item> <count> | /create basin info | /create basin extract"
                        .to_owned(),
                ),
            },
            Some("belt") => match event.command.literals.get(2).map(String::as_str) {
                Some("insert") => belt_insert(host, event),
                Some("info") => belt_info(host, event),
                _ => {
                    Err("usage: /create belt insert <item> <count> | /create belt info".to_owned())
                }
            },
            Some("press") => match event.command.literals.get(2).map(String::as_str) {
                Some("insert") => press_insert(host, event),
                Some("extract") => press_extract(host, event),
                _ => Err(
                    "usage: /create press insert <item> <count> | /create press extract".to_owned(),
                ),
            },
            Some("saw") => match event.command.literals.get(2).map(String::as_str) {
                Some("insert") => saw_insert(host, event),
                Some("info") => saw_info(host, event),
                Some("extract") => saw_extract(host, event),
                _ => Err(
                    "usage: /create saw insert <item> <count> | /create saw info | /create saw extract"
                        .to_owned(),
                ),
            },
            Some("fan") => match event.command.literals.get(2).map(String::as_str) {
                Some("insert") => fan_insert(host, event),
                Some("info") => fan_info(host, event),
                Some("extract") => fan_extract(host, event),
                Some("mode") => fan_mode(host, event),
                _ => Err("usage: /create fan insert <item> <count> | /create fan info | /create fan extract | /create fan mode <wash|smoke|blast>".to_owned()),
            },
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

    let motors = live_motors(&*host, level, registry.motors.iter().copied());
    let nodes = live_nodes(&*host, level, registry.nodes.iter().copied());
    let changed = motors.len() != registry.motors.len() || nodes.len() != registry.nodes.len();
    if changed {
        registry.motors = motors.iter().copied().collect();
        registry.nodes = nodes.iter().copied().collect();
    }

    let mut claimed: BTreeSet<[i32; 3]> = BTreeSet::new();
    for motor_pos in motors {
        let Some(motor) = read_motor(&*host, level, motor_pos) else {
            continue;
        };
        let network = kinetic::collect(motor_pos, |position| node_at(&*host, level, position));
        let mut parts: Vec<([i32; 3], Node, kinetic::Reach)> = Vec::new();
        for (position, reach) in &network {
            if claimed.contains(position) {
                continue;
            }
            let Some(node) = node_at(&*host, level, *position) else {
                continue;
            };
            parts.push((*position, node, *reach));
        }
        let usage = parts.iter().fold(0u32, |sum, (_, node, _)| {
            sum.saturating_add(node.kind.weight())
        });
        let load = Load::new(motor.rpm, usage);
        let mut shafts = 0;
        let mut cogs = 0;
        let mut gearboxes = 0;
        let mut presses = 0;
        let mut mixers = 0;
        let mut fans = 0;
        let mut saws = 0;
        for (_, node, _) in &parts {
            match node.kind {
                kinetic::Kind::Shaft | kinetic::Kind::Clutch | kinetic::Kind::Gearshift => {
                    shafts += 1
                }
                kinetic::Kind::Cog { .. } => cogs += 1,
                kinetic::Kind::Gearbox => gearboxes += 1,
                kinetic::Kind::Press => presses += 1,
                kinetic::Kind::Mixer => mixers += 1,
                kinetic::Kind::Fan => fans += 1,
                kinetic::Kind::Saw => saws += 1,
            }
        }
        let updated = Motor {
            rpm: motor.rpm,
            status: status_of(load),
            shafts,
            cogs,
            gearboxes,
            presses,
            mixers,
            fans,
            saws,
            usage: load.usage,
            capacity: load.capacity,
        };
        write_motor(host, level, motor_pos, &updated);
        for (position, node, reach) in parts {
            claimed.insert(position);
            let mut part = Part::driven(
                PartKind::from_node(node),
                node.axis,
                reach.ratio,
                load,
                motor_pos,
                reach.distance,
                reach.direction,
            );
            if matches!(node.kind, kinetic::Kind::Gearshift) {
                part.powered = node.reversed;
            }
            write_part(host, level, position, &part);
        }
    }

    for position in nodes {
        if claimed.contains(&position) {
            continue;
        }
        let Some(kind) = part_kind_at(&*host, level, position) else {
            continue;
        };
        let mut idle = Part::idle(kind);
        idle.axis = axis_at(&*host, level, position)
            .map(|axis| axis.as_str().to_owned())
            .unwrap_or_default();
        if matches!(kind, PartKind::Clutch | PartKind::Gearshift) {
            idle.powered = level.has_neighbor_signal(&*host, position);
        }
        write_part(host, level, position, &idle);
    }

    if changed && let Err(error) = KINETIC.set(host, Holder::Level, registry) {
        eprintln!("create: cannot write the kinetic registry: {error:?}");
    }
}

/// The node at a position, or `None` for anything not part of a network.
fn node_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Node> {
    let block = level.block(host, pos)?;
    match block.id(host).as_str() {
        SHAFT_ID => Some(Node::shaft(axis_at(host, level, pos)?)),
        COG_ID => Some(Node::cog(axis_at(host, level, pos)?, 1)),
        LARGE_COG_ID => Some(Node::cog(axis_at(host, level, pos)?, 2)),
        GEARBOX_ID => Some(Node::gearbox()),
        CLUTCH_ID => {
            // A powered clutch opens the network: the walk stops here.
            if level.has_neighbor_signal(host, pos) {
                None
            } else {
                Some(Node::clutch(axis_at(host, level, pos)?))
            }
        }
        GEARSHIFT_ID => Some(Node::gearshift(
            axis_at(host, level, pos)?,
            level.has_neighbor_signal(host, pos),
        )),
        PRESS_ID => Some(Node::press()),
        MIXER_ID => Some(Node::mixer()),
        FAN_ID => Some(Node::fan()),
        SAW_ID => Some(Node::saw()),
        _ => None,
    }
}

fn axis_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<Axis> {
    level
        .block_property(host, pos, "axis")
        .as_deref()
        .and_then(Axis::parse)
}

/// The block's part kind, independent of whether a clutch is currently open.
fn part_kind_at(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Option<PartKind> {
    let block = level.block(host, pos)?;
    match block.id(host).as_str() {
        SHAFT_ID => Some(PartKind::Shaft),
        CLUTCH_ID => Some(PartKind::Clutch),
        GEARSHIFT_ID => Some(PartKind::Gearshift),
        PRESS_ID => Some(PartKind::Press),
        MIXER_ID => Some(PartKind::Mixer),
        FAN_ID => Some(PartKind::Fan),
        SAW_ID => Some(PartKind::Saw),
        COG_ID => Some(PartKind::SmallCog),
        LARGE_COG_ID => Some(PartKind::LargeCog),
        GEARBOX_ID => Some(PartKind::Gearbox),
        _ => None,
    }
}

fn live_motors(
    host: &dyn Host,
    level: LevelRef,
    positions: impl Iterator<Item = [i32; 3]>,
) -> Vec<[i32; 3]> {
    positions
        .filter(|position| {
            level
                .block(host, *position)
                .map(|block| block.id(host) == MOTOR_ID)
                .unwrap_or(false)
        })
        .collect()
}

fn live_nodes(
    host: &dyn Host,
    level: LevelRef,
    positions: impl Iterator<Item = [i32; 3]>,
) -> Vec<[i32; 3]> {
    positions
        .filter(|position| part_kind_at(host, level, *position).is_some())
        .collect()
}

fn status_of(load: Load) -> Status {
    match load.status() {
        "overstressed" => Status::Overstressed,
        "running" => Status::Running,
        _ => Status::Idle,
    }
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
        .data(&*host)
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

fn write_part(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], part: &Part) {
    let Some(entity) = host.block_entity(level, pos) else {
        return;
    };
    // A press or a fan owns its input, output, progress and mode in the same
    // compound. The motor merges only the network fields so those survive
    // every tick.
    if matches!(part.kind, PartKind::Press | PartKind::Fan) {
        if let Err(error) = entity.merge_data(host, part.encode()) {
            eprintln!(
                "create: cannot merge the {} network at {}: {error:?}",
                part.kind.as_str(),
                format_pos(pos)
            );
        }
        return;
    }
    // A saw keeps its network in a versioned `net` compound, so only that
    // compound is merged.
    if part.kind == PartKind::Saw {
        let mut data = Compound::new();
        data.insert("version".into(), Tag::Int(1));
        data.insert("net".into(), Tag::Compound(part.encode()));
        if let Err(error) = entity.merge_data(host, data) {
            eprintln!(
                "create: cannot merge the saw network at {}: {error:?}",
                format_pos(pos)
            );
        }
        return;
    }
    let unchanged = entity
        .data(&*host)
        .and_then(|nbt| Part::decode(&nbt).ok())
        .as_ref()
        == Some(part);
    if unchanged {
        return;
    }
    if let Err(error) = entity.replace_data(host, part.encode()) {
        eprintln!(
            "create: cannot write the part at {}: {error:?}",
            format_pos(pos)
        );
        return;
    }
    // The rotor renderer reads `rpm`, `axis` and `direction` from the client
    // copy. A chunk send carries them once; every later change has to be sent
    // again. Only the blocks the renderer draws are synced, and only when the
    // payload above actually changed (the `unchanged` return). This sends data
    // the server already keeps; it changes no kinetic result.
    if matches!(
        part.kind,
        PartKind::Shaft | PartKind::SmallCog | PartKind::LargeCog
    ) {
        host.block_entity_sync(pos);
    }
}

fn info(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(&*host, event)?;
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a Create kinetic block there",
            format_pos(pos)
        ));
    };
    let Some(nbt) = entity.data(&*host) else {
        return Err(format!(
            "the block entity at {} has no data",
            format_pos(pos)
        ));
    };
    let block = level.block(&*host, pos).ok_or_else(|| {
        format!(
            "no loaded block at {}; place a Create kinetic block there",
            format_pos(pos)
        )
    })?;
    if block.id(&*host) == MOTOR_ID {
        let motor = if nbt.is_empty() {
            Motor::new()
        } else {
            Motor::decode(&nbt)
                .map_err(|error| format!("invalid motor NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!("motor at {}: {}", format_pos(pos), motor.snbt()));
    }
    if block.id(&*host) == BASIN_ID {
        let basin = if nbt.is_empty() {
            Basin::new()
        } else {
            Basin::decode(&*host, &nbt)
                .map_err(|error| format!("invalid basin NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!(
            "basin at {}: {}",
            format_pos(pos),
            basin.snbt(&*host)
        ));
    }
    let Some(kind) = part_kind_at(&*host, level, pos) else {
        return Err(format!(
            "the block entity at {} is not a Create kinetic block",
            format_pos(pos)
        ));
    };
    if kind == PartKind::Press {
        let press = if nbt.is_empty() {
            Press::new()
        } else {
            Press::decode(&*host, &nbt)
                .map_err(|error| format!("invalid press NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!(
            "press at {}: {}",
            format_pos(pos),
            press.snbt(&*host)
        ));
    }
    if block.id(&*host) == SAW_ID {
        let saw = if nbt.is_empty() {
            Saw::new()
        } else {
            Saw::decode(&*host, &nbt)
                .map_err(|error| format!("invalid saw NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!("saw at {}: {}", format_pos(pos), saw.snbt(&*host)));
    }
    if kind == PartKind::Fan {
        let fan = if nbt.is_empty() {
            Fan::new()
        } else {
            Fan::decode(&*host, &nbt)
                .map_err(|error| format!("invalid fan NBT at {}: {error}", format_pos(pos)))?
        };
        return Ok(format!("fan at {}: {}", format_pos(pos), fan.snbt(&*host)));
    }
    let part = if nbt.is_empty() {
        Part::idle(kind)
    } else {
        Part::decode(&nbt)
            .map_err(|error| format!("invalid part NBT at {}: {error}", format_pos(pos)))?
    };
    let powered = if matches!(kind, PartKind::Clutch | PartKind::Gearshift) {
        level.has_neighbor_signal(&*host, pos)
    } else {
        part.powered
    };
    Ok(format!(
        "{} at {}: {}{}",
        part.kind.as_str(),
        format_pos(pos),
        part.snbt(),
        if kind == PartKind::Clutch {
            if powered {
                " (redstone on)"
            } else {
                " (redstone off)"
            }
        } else {
            ""
        }
    ))
}

fn set_rpm(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let rpm = match event.command.argument("rpm") {
        Some(CommandArgumentValue::Integer(value)) => *value,
        _ => return Err("setrpm needs an integer <rpm>".to_owned()),
    };
    if !(-MAX_RPM..=MAX_RPM).contains(&rpm) {
        return Err(format!("rpm must be -{MAX_RPM}..={MAX_RPM}"));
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

/// `/create basin info`: print the basin's slots, output and batch count.
fn basin_info(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != BASIN_ID {
        return Err(format!(
            "{} is {}, not {BASIN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no basin block entity at {}", format_pos(pos)));
    };
    let basin = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Basin::decode(&*host, &nbt)
            .map_err(|error| format!("invalid basin NBT at {}: {error}", format_pos(pos)))?,
        _ => Basin::new(),
    };
    Ok(format!(
        "basin at {}: {}",
        format_pos(pos),
        basin.snbt(&*host)
    ))
}

/// `/create basin insert <item> <count>`: add ingredients to the basin.
fn basin_insert(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let stack = match event.command.argument("item") {
        Some(CommandArgumentValue::Item(stack)) => stack.clone(),
        _ => return Err("missing item argument <item>".to_owned()),
    };
    let count = match event.command.argument("count") {
        Some(CommandArgumentValue::Integer(value)) if *value >= 1 => *value as u32,
        _ => return Err("count must be at least 1".to_owned()),
    };
    if count > BASIN_STACK {
        return Err(format!("count must be at most {BASIN_STACK}"));
    }
    let item = stack.item().id(&*host);
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != BASIN_ID {
        return Err(format!(
            "{} is {}, not {BASIN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no basin block entity at {}", format_pos(pos)));
    };
    let mut basin = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Basin::decode(&*host, &nbt)
            .map_err(|error| format!("invalid basin NBT at {}: {error}", format_pos(pos)))?,
        _ => Basin::new(),
    };
    let moved = basin.insert(&stack, count);
    if moved == 0 {
        return Err("the basin inputs are full".to_owned());
    }
    let nbt = basin
        .encode(&*host)
        .map_err(|error| format!("cannot encode the basin at {}: {error}", format_pos(pos)))?;
    entity
        .replace_data(host, nbt)
        .map_err(|error| format!("cannot write the basin at {}: {error:?}", format_pos(pos)))?;
    Ok(format!(
        "basin at {}: inserted {moved} x {item}; {}",
        format_pos(pos),
        basin.snbt(&*host)
    ))
}

/// `/create basin extract`: move the basin's output into the player's inventory.
fn basin_extract(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let CommandSource::Player { player, .. } = event.source else {
        return Err("run this as a player; extracted items go to your inventory".to_owned());
    };
    let player = *player;
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != BASIN_ID {
        return Err(format!(
            "{} is {}, not {BASIN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no basin block entity at {}", format_pos(pos)));
    };
    let mut basin = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Basin::decode(&*host, &nbt)
            .map_err(|error| format!("invalid basin NBT at {}: {error}", format_pos(pos)))?,
        _ => Basin::new(),
    };
    let Some(output) = basin.output.clone() else {
        return Err("the basin has nothing to extract".to_owned());
    };
    let amount = output.count();
    let item = output.item().id(&*host);
    let resource = ItemResource::of(&output);
    basin.output = None;
    let nbt = basin
        .encode(&*host)
        .map_err(|error| format!("cannot encode the basin at {}: {error}", format_pos(pos)))?;
    host.transaction(|host, tx| -> Result<(), String> {
        let moved = ItemPlace::PlayerSlot {
            player: player.uuid(),
            slot: 0,
        }
        .insert(host, tx, &resource, amount);
        if moved < amount {
            return Err(format!(
                "your inventory took only {moved} of {amount}; nothing was extracted"
            ));
        }
        match entity.replace_data(host, nbt.clone()) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the basin refused the write; nothing was extracted".to_owned()),
            Err(error) => Err(format!("cannot write the basin: {error:?}")),
        }
    })?;
    Ok(format!(
        "basin at {}: extracted {amount} x {item}",
        format_pos(pos)
    ))
}

/// `/create belt info`: print the belt's slots and delivery count.
fn belt_info(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != BELT_ID {
        return Err(format!(
            "{} is {}, not {BELT_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no belt block entity at {}", format_pos(pos)));
    };
    let belt = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Belt::decode(&*host, &nbt)
            .map_err(|error| format!("invalid belt NBT at {}: {error}", format_pos(pos)))?,
        _ => Belt::new(),
    };
    Ok(format!(
        "belt at {}: {}",
        format_pos(pos),
        belt.snbt(&*host)
    ))
}

/// `/create belt insert <item> <count>`: put items at the belt's input side.
fn belt_insert(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let stack = match event.command.argument("item") {
        Some(CommandArgumentValue::Item(stack)) => stack.clone(),
        _ => return Err("missing item argument <item>".to_owned()),
    };
    let count = match event.command.argument("count") {
        Some(CommandArgumentValue::Integer(value)) if *value >= 1 => *value as u32,
        _ => return Err("count must be at least 1".to_owned()),
    };
    if count > BELT_STACK {
        return Err(format!("count must be at most {BELT_STACK}"));
    }
    let item = stack.item().id(&*host);
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != BELT_ID {
        return Err(format!(
            "{} is {}, not {BELT_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no belt block entity at {}", format_pos(pos)));
    };
    let mut belt = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Belt::decode(&*host, &nbt)
            .map_err(|error| format!("invalid belt NBT at {}: {error}", format_pos(pos)))?,
        _ => Belt::new(),
    };
    let moved = belt.insert(&stack, count);
    if moved == 0 {
        return Err("the belt input is full".to_owned());
    }
    let nbt = belt
        .encode(&*host)
        .map_err(|error| format!("cannot encode the belt at {}: {error}", format_pos(pos)))?;
    entity
        .replace_data(host, nbt)
        .map(|_| ())
        .map_err(|error| format!("cannot write the belt at {}: {error:?}", format_pos(pos)))?;
    Ok(format!(
        "belt at {}: inserted {moved} x {item}; {}",
        format_pos(pos),
        belt.snbt(&*host)
    ))
}

/// `/create press insert <item> <count>`: put items in the press's input slot.
fn press_insert(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let stack = match event.command.argument("item") {
        Some(CommandArgumentValue::Item(stack)) => stack.clone(),
        _ => return Err("missing item argument <item>".to_owned()),
    };
    let item_id = stack.item().id(&*host);
    let count = match event.command.argument("count") {
        Some(CommandArgumentValue::Integer(value)) if *value >= 1 => *value as u32,
        _ => return Err("count must be at least 1".to_owned()),
    };
    if count > PRESS_STACK {
        return Err(format!("count must be at most {PRESS_STACK}"));
    }
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != PRESS_ID {
        return Err(format!(
            "{} is {}, not {PRESS_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no press block entity at {}", format_pos(pos)));
    };
    let mut press = entity
        .data(&*host)
        .filter(|nbt| !nbt.is_empty())
        .map(|nbt| {
            Press::decode(&*host, &nbt)
                .map_err(|error| format!("invalid press NBT at {}: {error}", format_pos(pos)))
        })
        .transpose()?
        .unwrap_or_else(Press::new);
    let inserted = match press.input.as_mut() {
        None => {
            let mut stack = stack;
            let _ = stack.set_count(count);
            press.input = Some(stack);
            count
        }
        Some(current) if current.is_stackable_with(&stack) => {
            let room = PRESS_STACK.saturating_sub(current.count());
            let moved = room.min(count);
            let _ = current.grow(moved);
            moved
        }
        Some(_) => return Err("the press input already holds another item".to_owned()),
    };
    if inserted == 0 {
        return Err("the press input is full".to_owned());
    }
    let nbt = press
        .encode(&*host)
        .map_err(|error| format!("cannot encode the press at {}: {error}", format_pos(pos)))?;
    entity
        .replace_data(host, nbt)
        .map_err(|error| format!("cannot write the press at {}: {error:?}", format_pos(pos)))?;
    Ok(format!(
        "press at {}: inserted {inserted} x {item_id}; input {}",
        format_pos(pos),
        press.snbt(&*host)
    ))
}

/// `/create press extract`: move the press's output into the player's inventory.
fn press_extract(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let CommandSource::Player { player, .. } = event.source else {
        return Err("run this as a player; extracted items go to your inventory".to_owned());
    };
    let player = *player;
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != PRESS_ID {
        return Err(format!(
            "{} is {}, not {PRESS_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no press block entity at {}", format_pos(pos)));
    };
    let mut press = entity
        .data(&*host)
        .filter(|nbt| !nbt.is_empty())
        .map(|nbt| {
            Press::decode(&*host, &nbt)
                .map_err(|error| format!("invalid press NBT at {}: {error}", format_pos(pos)))
        })
        .transpose()?
        .unwrap_or_else(Press::new);
    let Some(output) = press.output.clone() else {
        return Err("the press has nothing to extract".to_owned());
    };
    let amount = output.count();
    let item = output.item().id(&*host);
    let resource = ItemResource::of(&output);
    press.output = None;
    let nbt = press
        .encode(&*host)
        .map_err(|error| format!("cannot encode the press at {}: {error}", format_pos(pos)))?;
    host.transaction(|host, tx| -> Result<(), String> {
        let moved = ItemPlace::PlayerSlot {
            player: player.uuid(),
            slot: 0,
        }
        .insert(host, tx, &resource, amount);
        if moved < amount {
            return Err(format!(
                "your inventory took only {moved} of {amount}; nothing was extracted"
            ));
        }
        match entity.replace_data(host, nbt.clone()) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the press refused the write; nothing was extracted".to_owned()),
            Err(error) => Err(format!("cannot write the press: {error:?}")),
        }
    })?;
    Ok(format!(
        "press at {}: extracted {amount} x {item}",
        format_pos(pos)
    ))
}

/// `/create fan info`: print the fan's mode, slots and batch count.
fn fan_info(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != FAN_ID {
        return Err(format!(
            "{} is {}, not {FAN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no fan block entity at {}", format_pos(pos)));
    };
    let fan = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Fan::decode(&*host, &nbt)
            .map_err(|error| format!("invalid fan NBT at {}: {error}", format_pos(pos)))?,
        _ => Fan::new(),
    };
    Ok(format!("fan at {}: {}", format_pos(pos), fan.snbt(&*host)))
}

/// `/create fan insert <item> <count>`: put items in the fan's input slot.
fn fan_insert(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let stack = match event.command.argument("item") {
        Some(CommandArgumentValue::Item(stack)) => stack.clone(),
        _ => return Err("missing item argument <item>".to_owned()),
    };
    let item = stack.item().id(&*host);
    let count = match event.command.argument("count") {
        Some(CommandArgumentValue::Integer(value)) if *value >= 1 => *value as u32,
        _ => return Err("count must be at least 1".to_owned()),
    };
    if count > FAN_STACK {
        return Err(format!("count must be at most {FAN_STACK}"));
    }
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != FAN_ID {
        return Err(format!(
            "{} is {}, not {FAN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no fan block entity at {}", format_pos(pos)));
    };
    let mut fan = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Fan::decode(&*host, &nbt)
            .map_err(|error| format!("invalid fan NBT at {}: {error}", format_pos(pos)))?,
        _ => Fan::new(),
    };
    let inserted = fan.accept_input(&stack, count);
    if inserted == 0 {
        return Err("the fan input is full".to_owned());
    }
    let nbt = fan
        .encode(&*host)
        .map_err(|error| format!("cannot encode the fan at {}: {error}", format_pos(pos)))?;
    entity
        .replace_data(host, nbt)
        .map_err(|error| format!("cannot write the fan at {}: {error:?}", format_pos(pos)))?;
    Ok(format!(
        "fan at {}: inserted {inserted} x {item}; {}",
        format_pos(pos),
        fan.snbt(&*host)
    ))
}

/// `/create fan extract`: move the fan's output into the player's inventory.
fn fan_extract(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let CommandSource::Player { player, .. } = event.source else {
        return Err("run this as a player; extracted items go to your inventory".to_owned());
    };
    let player = *player;
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != FAN_ID {
        return Err(format!(
            "{} is {}, not {FAN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no fan block entity at {}", format_pos(pos)));
    };
    let mut fan = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Fan::decode(&*host, &nbt)
            .map_err(|error| format!("invalid fan NBT at {}: {error}", format_pos(pos)))?,
        _ => Fan::new(),
    };
    let Some(output) = fan.output.clone() else {
        return Err("the fan has nothing to extract".to_owned());
    };
    let amount = output.count();
    let item = output.item().id(&*host);
    let resource = ItemResource::of(&output);
    fan.output = None;
    let nbt = fan
        .encode(&*host)
        .map_err(|error| format!("cannot encode the fan at {}: {error}", format_pos(pos)))?;
    host.transaction(|host, tx| -> Result<(), String> {
        let moved = ItemPlace::PlayerSlot {
            player: player.uuid(),
            slot: 0,
        }
        .insert(host, tx, &resource, amount);
        if moved < amount {
            return Err(format!(
                "your inventory took only {moved} of {amount}; nothing was extracted"
            ));
        }
        match entity.replace_data(host, nbt.clone()) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the fan refused the write; nothing was extracted".to_owned()),
            Err(error) => Err(format!("cannot write the fan: {error:?}")),
        }
    })?;
    Ok(format!(
        "fan at {}: extracted {amount} x {item}",
        format_pos(pos)
    ))
}

/// `/create fan mode <wash|smoke|blast>`: choose what the fan does; changing
/// the mode drops any partial progress.
fn fan_mode(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let mode = match event.command.argument("mode") {
        Some(CommandArgumentValue::Custom { value, .. }) => FanMode::parse(value),
        Some(CommandArgumentValue::String(value)) => FanMode::parse(value),
        _ => None,
    }
    .ok_or_else(|| "mode must be wash, smoke or blast".to_owned())?;
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != FAN_ID {
        return Err(format!(
            "{} is {}, not {FAN_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no fan block entity at {}", format_pos(pos)));
    };
    let mut fan = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Fan::decode(&*host, &nbt)
            .map_err(|error| format!("invalid fan NBT at {}: {error}", format_pos(pos)))?,
        _ => Fan::new(),
    };
    fan.mode = mode;
    fan.progress = 0;
    let nbt = fan
        .encode(&*host)
        .map_err(|error| format!("cannot encode the fan at {}: {error}", format_pos(pos)))?;
    let written = entity
        .replace_data(host, nbt)
        .map_err(|error| format!("cannot write the fan at {}: {error:?}", format_pos(pos)))?;
    let suffix = if written { "" } else { " (already set)" };
    Ok(format!(
        "fan at {}: mode {}{suffix}",
        format_pos(pos),
        mode.as_str()
    ))
}

/// `/create saw info`: print the saw's slots, progress and craft count.
fn saw_info(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != SAW_ID {
        return Err(format!(
            "{} is {}, not {SAW_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no saw block entity at {}", format_pos(pos)));
    };
    let saw = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Saw::decode(&*host, &nbt)
            .map_err(|error| format!("invalid saw NBT at {}: {error}", format_pos(pos)))?,
        _ => Saw::new(),
    };
    Ok(format!("saw at {}: {}", format_pos(pos), saw.snbt(&*host)))
}

/// `/create saw insert <item> <count>`: put items in the saw's input slot.
fn saw_insert(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let stack = match event.command.argument("item") {
        Some(CommandArgumentValue::Item(stack)) => stack.clone(),
        _ => return Err("missing item argument <item>".to_owned()),
    };
    let count = match event.command.argument("count") {
        Some(CommandArgumentValue::Integer(value)) if *value >= 1 => *value as u32,
        _ => return Err("count must be at least 1".to_owned()),
    };
    if count > SAW_STACK {
        return Err(format!("count must be at most {SAW_STACK}"));
    }
    let item = stack.item().id(&*host);
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != SAW_ID {
        return Err(format!(
            "{} is {}, not {SAW_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no saw block entity at {}", format_pos(pos)));
    };
    let mut saw = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Saw::decode(&*host, &nbt)
            .map_err(|error| format!("invalid saw NBT at {}: {error}", format_pos(pos)))?,
        _ => Saw::new(),
    };
    let moved = saw.accept_input(&stack, count);
    if moved == 0 {
        return Err("the saw input is full".to_owned());
    }
    let nbt = saw
        .encode(&*host)
        .map_err(|error| format!("cannot encode the saw at {}: {error}", format_pos(pos)))?;
    entity
        .replace_data(host, nbt)
        .map_err(|error| format!("cannot write the saw at {}: {error:?}", format_pos(pos)))?;
    Ok(format!(
        "saw at {}: inserted {moved} x {item}; {}",
        format_pos(pos),
        saw.snbt(&*host)
    ))
}

/// `/create saw extract`: move the saw's output into the player's inventory.
fn saw_extract(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let CommandSource::Player { player, .. } = event.source else {
        return Err("run this as a player; extracted items go to your inventory".to_owned());
    };
    let player = *player;
    let (level, pos) = target(&*host, event)?;
    let Some(block) = level.block(&*host, pos) else {
        return Err(format!("no loaded block at {}", format_pos(pos)));
    };
    if block.id(&*host) != SAW_ID {
        return Err(format!(
            "{} is {}, not {SAW_ID}",
            format_pos(pos),
            block.id(&*host)
        ));
    }
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!("no saw block entity at {}", format_pos(pos)));
    };
    let mut saw = match entity.data(&*host) {
        Some(nbt) if !nbt.is_empty() => Saw::decode(&*host, &nbt)
            .map_err(|error| format!("invalid saw NBT at {}: {error}", format_pos(pos)))?,
        _ => Saw::new(),
    };
    let Some(output) = saw.output.clone() else {
        return Err("the saw has nothing to extract".to_owned());
    };
    let amount = output.count();
    let item = output.item().id(&*host);
    let resource = ItemResource::of(&output);
    saw.output = None;
    let nbt = saw
        .encode(&*host)
        .map_err(|error| format!("cannot encode the saw at {}: {error}", format_pos(pos)))?;
    host.transaction(|host, tx| -> Result<(), String> {
        let moved = ItemPlace::PlayerSlot {
            player: player.uuid(),
            slot: 0,
        }
        .insert(host, tx, &resource, amount);
        if moved < amount {
            return Err(format!(
                "your inventory took only {moved} of {amount}; nothing was extracted"
            ));
        }
        match entity.replace_data(host, nbt.clone()) {
            Ok(true) => Ok(()),
            Ok(false) => Err("the saw refused the write; nothing was extracted".to_owned()),
            Err(error) => Err(format!("cannot write the saw: {error:?}")),
        }
    })?;
    Ok(format!(
        "saw at {}: extracted {amount} x {item}",
        format_pos(pos)
    ))
}

/// Resolve the target level and block position, as `/sable-anchor` does.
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

fn read_version(nbt: &Compound) -> Result<i32, String> {
    match field(nbt, "version") {
        Some(Tag::Int(version)) if *version >= 1 => Ok(*version),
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

fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::prelude::{ItemsHost, PlayersHost};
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
            shafts: 4,
            cogs: 2,
            gearboxes: 1,
            presses: 1,
            mixers: 1,
            fans: 1,
            saws: 1,
            usage: 88,
            capacity: 8192,
        };
        assert_eq!(Motor::decode(&motor.encode()), Ok(motor));
    }

    #[test]
    fn part_nbt_round_trips_for_every_kind() {
        for kind in [
            PartKind::Shaft,
            PartKind::Clutch,
            PartKind::Gearshift,
            PartKind::SmallCog,
            PartKind::LargeCog,
            PartKind::Gearbox,
            PartKind::Fan,
            PartKind::Saw,
        ] {
            let part = Part::driven(
                kind,
                Some(Axis::X),
                Ratio { num: 1, den: 2 },
                Load::new(32, 56),
                [10, 64, -4],
                3,
                -1,
            );
            assert_eq!(Part::decode(&part.encode()), Ok(part));
        }
    }

    #[test]
    fn belt_power_spreads_along_a_connected_line() {
        let belts: BTreeSet<[i32; 3]> = [[0, 0, 0], [1, 0, 0], [2, 0, 0], [5, 0, 0]]
            .into_iter()
            .collect();
        let seeds: BTreeSet<[i32; 3]> = [[0, 0, 0]].into_iter().collect();
        let powered = powered_belts(&belts, &seeds);
        assert!(powered.contains(&[0, 0, 0]));
        assert!(powered.contains(&[1, 0, 0]));
        assert!(powered.contains(&[2, 0, 0]));
        assert!(!powered.contains(&[5, 0, 0]));
    }

    #[test]
    fn basin_nbt_round_trips_when_empty() {
        let host = FakeHost::new();
        let basin = Basin::new();
        let nbt = basin.encode(&host).expect("empty basin encodes");
        let decoded = Basin::decode(&host, &nbt).expect("empty basin decodes");
        assert_eq!(decoded.crafted, 0);
        assert!(decoded.slots.iter().all(Option::is_none));
        assert!(decoded.output.is_none());
    }

    #[test]
    fn belt_nbt_round_trips_when_empty() {
        let host = FakeHost::new();
        let belt = Belt::new();
        let nbt = belt.encode(&host).expect("empty belt encodes");
        let decoded = Belt::decode(&host, &nbt).expect("empty belt decodes");
        assert_eq!(decoded.facing, "north");
        assert_eq!(decoded.moved, 0);
        assert!(decoded.slots.iter().all(Option::is_none));
    }

    #[test]
    fn press_nbt_round_trips_without_items() {
        let host = FakeHost::new();
        let press = Press::new();
        let nbt = press.encode(&host).expect("empty press encodes");
        let decoded = Press::decode(&host, &nbt).expect("empty press decodes");
        assert_eq!(decoded.net.kind, PartKind::Press);
        assert!(decoded.input.is_none());
        assert!(decoded.output.is_none());
        assert_eq!(decoded.progress, 0);
    }

    /// Items the fan tests need. Every fan test resolves the same table, so
    /// whichever fake load runs first publishes a complete one.
    const FAN_TEST_ITEMS: &[&str] = &[
        "minecraft:sand",
        "minecraft:clay_ball",
        "minecraft:beef",
        "minecraft:cooked_beef",
        "minecraft:porkchop",
        "minecraft:cooked_porkchop",
        "minecraft:iron_ore",
        "minecraft:iron_ingot",
        "minecraft:gold_ore",
        "minecraft:gold_ingot",
        "minecraft:cobblestone",
        "minecraft:stone",
    ];

    fn host_with_items() -> FakeHost {
        let mut host = FakeHost::new();
        host.registries
            .resolve_items(
                FAN_TEST_ITEMS
                    .iter()
                    .map(|id| mod_api::Identifier::parse(id).expect("valid item id")),
            )
            .expect("the fake registry accepts the items");
        host
    }

    fn item(host: &FakeHost, id: &str, count: u32) -> ItemStack {
        let identifier = mod_api::Identifier::parse(id).expect("valid item id");
        let key = host.item_key(&identifier).expect("known item");
        ItemStack::new(key, count).expect("a nonempty stack")
    }

    #[test]
    fn fan_nbt_round_trips_with_its_mode_and_items() {
        let host = host_with_items();
        let mut fan = Fan::new();
        fan.mode = FanMode::Smoke;
        fan.input = Some(item(&host, "minecraft:beef", 3));
        fan.output = Some(item(&host, "minecraft:cooked_beef", 2));
        fan.progress = 17;
        fan.crafted = 4;
        let nbt = fan.encode(&host).expect("fan encodes");
        assert_eq!(field(&nbt, "machine_version"), Some(&Tag::Int(1)));
        let decoded = Fan::decode(&host, &nbt).expect("fan decodes");
        assert_eq!(decoded.net.kind, PartKind::Fan);
        assert_eq!(decoded.mode, FanMode::Smoke);
        assert_eq!(decoded.progress, 17);
        assert_eq!(decoded.crafted, 4);
        assert_eq!(
            decoded.input.as_ref().map(ItemStack::count),
            Some(3),
            "input count survives"
        );
        assert_eq!(decoded.output.as_ref().map(ItemStack::count), Some(2));
    }

    #[test]
    fn fan_defaults_to_wash_when_the_mode_field_is_absent() {
        let host = FakeHost::new();
        let mut nbt = Fan::new().encode(&host).expect("fan encodes");
        nbt.remove(&"mode".into());
        let decoded = Fan::decode(&host, &nbt).expect("a merged payload decodes");
        assert_eq!(decoded.mode, FanMode::Wash);
    }

    #[test]
    fn an_unknown_fan_machine_version_is_refused() {
        let host = FakeHost::new();
        let mut nbt = Fan::new().encode(&host).expect("fan encodes");
        nbt.insert("machine_version".into(), Tag::Int(2));
        assert!(Fan::decode(&host, &nbt).is_err());
    }

    #[test]
    fn fan_processes_every_recipe_of_its_mode() {
        let host = host_with_items();
        let cases = [
            (FanMode::Wash, "minecraft:sand", "minecraft:clay_ball"),
            (FanMode::Smoke, "minecraft:beef", "minecraft:cooked_beef"),
            (
                FanMode::Smoke,
                "minecraft:porkchop",
                "minecraft:cooked_porkchop",
            ),
            (FanMode::Blast, "minecraft:iron_ore", "minecraft:iron_ingot"),
            (FanMode::Blast, "minecraft:gold_ore", "minecraft:gold_ingot"),
            (FanMode::Blast, "minecraft:cobblestone", "minecraft:stone"),
        ];
        for (mode, input, output) in cases {
            let mut fan = Fan::new();
            fan.mode = mode;
            fan.input = Some(item(&host, input, 1));
            for _ in 0..FAN_TICKS {
                assert!(fan.tick(&host, true), "{mode:?} should keep working");
            }
            let made = fan.output.as_ref().expect("one output item");
            assert_eq!(made.item().id(&host), output, "{mode:?} maps {input}");
            assert_eq!(made.count(), 1);
            assert!(fan.input.is_none(), "{mode:?} consumed its input");
            assert_eq!(fan.crafted, 1);
            assert_eq!(fan.progress, 0);
        }
    }

    #[test]
    fn a_stopped_fan_keeps_its_input_and_resets_progress() {
        let host = host_with_items();
        let mut fan = Fan::new();
        fan.input = Some(item(&host, "minecraft:sand", 2));
        for _ in 0..5 {
            assert!(fan.tick(&host, true));
        }
        assert_eq!(fan.progress, 5);
        assert!(fan.tick(&host, false), "stopping clears progress");
        assert_eq!(fan.progress, 0);
        assert_eq!(fan.crafted, 0);
        assert_eq!(fan.input.as_ref().map(ItemStack::count), Some(2));
        assert!(!fan.tick(&host, false), "idle is unchanged");
    }

    #[test]
    fn fan_results_depend_on_the_mode() {
        let host = host_with_items();
        let ore = item(&host, "minecraft:iron_ore", 1);
        assert!(fan_result(&host, FanMode::Wash, &ore).is_none());
        assert_eq!(
            fan_result(&host, FanMode::Blast, &ore)
                .expect("blast smelts iron ore")
                .item()
                .id(&host),
            "minecraft:iron_ingot"
        );
        assert_eq!(FanMode::parse("smoke"), Some(FanMode::Smoke));
        assert_eq!(FanMode::parse("grill"), None);
    }

    #[test]
    fn version_one_payloads_are_migrated() {
        let mut old_motor = Motor::new().encode();
        old_motor.insert("version".into(), Tag::Int(1));
        old_motor.remove(&"cogs".into());
        old_motor.remove(&"gearboxes".into());
        let motor = Motor::decode(&old_motor).expect("v1 motor");
        assert_eq!(motor.cogs, 0);
        assert_eq!(motor.gearboxes, 0);

        let mut old_shaft = Part::idle(PartKind::Shaft).encode();
        old_shaft.insert("version".into(), Tag::Int(1));
        old_shaft.remove(&"kind".into());
        old_shaft.remove(&"ratio_num".into());
        old_shaft.remove(&"ratio_den".into());
        let shaft = Part::decode(&old_shaft).expect("v1 shaft");
        assert_eq!(shaft.kind, PartKind::Shaft);
        assert_eq!(shaft.ratio, Ratio::ONE);
    }

    #[test]
    fn invalid_payloads_are_refused() {
        let mut future = Motor::new().encode();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Motor::decode(&future).is_err());

        let mut fast = Motor::new().encode();
        fast.insert("rpm".into(), Tag::Int(MAX_RPM + 1));
        assert!(Motor::decode(&fast).is_err());

        let mut bad_source = Part::idle(PartKind::Shaft).encode();
        bad_source.insert("source".into(), Tag::IntArray(vec![1, 2]));
        assert!(Part::decode(&bad_source).is_err());

        let mut bad_axis = Part::idle(PartKind::Shaft).encode();
        bad_axis.insert("axis".into(), Tag::String("diagonal".into()));
        assert!(Part::decode(&bad_axis).is_err());

        let mut zero_ratio = Part::idle(PartKind::Shaft).encode();
        zero_ratio.insert("ratio_num".into(), Tag::Int(0));
        assert!(Part::decode(&zero_ratio).is_err());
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
    fn saw_nbt_round_trips_without_items() {
        let host = FakeHost::new();
        let saw = Saw::new();
        let nbt = saw.encode(&host).expect("empty saw encodes");
        let decoded = Saw::decode(&host, &nbt).expect("empty saw decodes");
        assert_eq!(decoded.net.kind, PartKind::Saw);
        assert!(decoded.input.is_none());
        assert!(decoded.output.is_none());
        assert_eq!(decoded.progress, 0);
        assert_eq!(decoded.crafted, 0);
    }

    #[test]
    fn saw_payload_tolerates_a_merged_network_before_first_tick() {
        let host = FakeHost::new();
        let mut nbt = Compound::new();
        nbt.insert(
            "net".into(),
            Tag::Compound(Part::idle(PartKind::Saw).encode()),
        );
        let decoded = Saw::decode(&host, &nbt).expect("net-only saw decodes");
        assert_eq!(decoded.net.kind, PartKind::Saw);
        assert_eq!(decoded.progress, 0);
    }

    #[test]
    fn saw_recipes_are_exact() {
        assert_eq!(
            saw_recipe("minecraft:oak_log"),
            Some(("minecraft:oak_planks", 4))
        );
        assert_eq!(
            saw_recipe("minecraft:stone"),
            Some(("minecraft:stone_bricks", 1))
        );
        assert_eq!(
            saw_recipe("minecraft:cobblestone"),
            Some(("minecraft:stone", 1))
        );
        assert_eq!(saw_recipe("minecraft:oak_planks"), None);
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

    #[test]
    fn fan_mode_command_refuses_unknown_modes() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::Gamemasters,
        };

        let mut arguments = vec![CommandArgument::new(
            "mode".to_owned(),
            CommandArgumentValue::Custom {
                kind: "create:mode".to_owned(),
                value: "grill".to_owned(),
            },
        )];
        arguments.extend([int_arg("x", 0), int_arg("y", 64), int_arg("z", 0)]);
        let bad = invocation(&["create", "fan", "mode"], arguments);
        let mut event = RunModCommandEvent {
            source: &source,
            command: &bad,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("mode must be"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
