//! `storagedrawers` P0: a persistent drawer with a validated item inventory.
//!
//! This mod owns one block and one block entity type, both named
//! `storagedrawers:drawer`. The block entity keeps a versioned, validated
//! payload in its saved NBT, and `/drawers` reads and changes it:
//!
//! | Usage | Level | Effect |
//! | --- | --- | --- |
//! | `/drawers info [<x> <y> <z>]` | 0 | print settings, slots, counts and capacity |
//! | `/drawers insert <item> <count>` | 2 | insert at the player's feet block |
//! | `/drawers extract <slot> <count>` | 2 | take from the feet block into the player's inventory |
//! | `/drawers lock` | 2 | toggle the lock flag |
//! | `/drawers void` | 2 | toggle the void flag |
//!
//! There is no rendering, no upgrade item, no controller, no comparator and no
//! Create compatibility. The block entity persists only what `src/drawer.rs`
//! documents.
use std::sync::OnceLock;

use mod_api::{
    self, BlockEntityPart, BlockEntityRef, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, Flow, Hooks, Host,
    HostTransaction, ItemPlace, ItemResource, LevelRef, RegisterCommandsEvent, Registrar,
    RegistrationContext, RunModCommandEvent, ServerHost, Text,
};

mod drawer;

use drawer::{Drawer, MAX_CAPACITY as DRAWER_CAPACITY_MAX, SLOT_COUNT, format_pos};

#[cfg(test)]
mod test_support;

/// The block and block entity type id. The manifest owns the `storagedrawers` namespace.
const DRAWER_ID: &str = "storagedrawers:drawer";
/// The type path passed to `Registrar::block_entity_type`; the namespace comes from the manifest.
const DRAWER_PATH: &str = "drawer";
/// Largest count `/drawers insert` and `/drawers extract` accept: every slot at the maximum capacity.
const MAX_COMMAND_COUNT: u32 = SLOT_COUNT as u32 * DRAWER_CAPACITY_MAX;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static DRAWER_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

/// The one block entity Part of `storagedrawers:drawer`.
struct DrawerPart;

#[mod_api::horizon_part]
impl BlockPart for DrawerPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for DrawerPart {
    /// Make the block entity tick. Asked once per block state when a world opens.
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// Write the v1 marker on the first tick, then stay read-only.
    ///
    /// An empty compound is the state the engine creates on placement, so the
    /// first tick writes `version`, four empty slots, `capacity`, both flags and
    /// an empty name. Later ticks only validate the shape and answer `Unchanged`:
    /// no chunk dirt, no repair of a tag edited by `/data merge block`.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            match Drawer::marker().encode(host) {
                Ok(nbt) => {
                    event.entity.nbt = nbt;
                    *event.reply = BlockEntityTickReply::Changed;
                }
                Err(error) => {
                    note_init_error(&error);
                    *event.reply = BlockEntityTickReply::Unchanged;
                }
            }
            return;
        }
        // Read-only: an invalid payload stays exactly as saved, and
        // `/drawers info` reports the precise error.
        let _ = Drawer::validate_shape(&event.entity.nbt);
        *event.reply = BlockEntityTickReply::Unchanged;
    }

    /// Publish the saved payload to clients when the chunk is sent or the block
    /// changes. The client stores it in its copy of `nbt`; nothing draws it.
    ///
    /// This hook gets no host, so it cannot resolve item ids. It validates the
    /// schema shape and bounds only; registry identity is checked by the tick,
    /// `info`, `insert` and `extract`.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Drawer::validate_shape(&event.entity.nbt)
            .ok()
            .map(|()| event.entity.nbt.clone())
    }
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the block entity type and attach its Part. `.blocks` binds the
    /// type to the data-declared block `storagedrawers:drawer`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r
            .block_entity_type(DRAWER_PATH)
            .blocks(&[DRAWER_ID])
            .build();
        let _ = DRAWER_KIND.set(kind);
        if let Err(error) = r.block_entity_part(&kind, DrawerPart) {
            // Registration is once per process; a refused Part leaves the block
            // without behaviour, so surface it in the log instead of panicking.
            eprintln!("storagedrawers: cannot attach the drawer block entity Part: {error}");
        }
    }

    /// `/drawers info` reads, `insert`/`extract` change slots, and `lock`/`void`
    /// toggle the two flags.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("drawers info"));
        event.commands.push(Command::new(
            "drawers info <x:integer> <y:integer> <z:integer>",
        ));
        event
            .commands
            .push(Command::op("drawers insert <item:item> <count:integer>", 2));
        event.commands.push(Command::op(
            "drawers extract <slot:integer> <count:integer>",
            2,
        ));
        event.commands.push(Command::op("drawers lock", 2));
        event.commands.push(Command::op("drawers void", 2));
    }

    /// Execute an already parsed `/drawers` usage. The server has checked
    /// permissions and resolved the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("drawers") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("info") => info_drawer(host, event),
            Some("insert") => insert_item(host, event),
            Some("extract") => extract_item(host, event),
            Some("lock") => toggle_drawer_flag(host, event, Flag::Locked),
            Some("void") => toggle_drawer_flag(host, event, Flag::Void),
            _ => Err(
                "usage: /drawers info [<x> <y> <z>] | /drawers insert <item> <count> | /drawers extract <slot> <count> | /drawers lock | /drawers void"
                    .to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("storagedrawers: {error}"),
        };
        for line in line.split('\n') {
            let _ = host.commands().feedback(Text::literal(line));
        }
        Flow::Cancel
    }
}

/// One of the two drawer flags `/drawers lock` and `/drawers void` toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flag {
    Locked,
    Void,
}

impl Flag {
    fn label(self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::Void => "void",
        }
    }

    fn toggle(self, drawer: &mut Drawer) -> bool {
        match self {
            Self::Locked => {
                drawer.locked = !drawer.locked;
                drawer.locked
            }
            Self::Void => {
                drawer.void = !drawer.void;
                drawer.void
            }
        }
    }
}

/// `/drawers info [<x> <y> <z>]`: decode the saved payload and print the slots,
/// counts, capacity and flags.
fn info_drawer(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_drawer(host, level, pos)?;
    let drawer = load_drawer(host, entity, pos)?;
    Ok(drawer.describe(host, pos))
}

/// `/drawers insert <item> <count>`: insert at the player's feet block, respecting
/// capacity, the item's stack limit and the lock/void flags.
fn insert_item(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (stack, count) = read_insert_arguments(event.command)?;
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_drawer(host, level, pos)?;
    let mut drawer = load_drawer(host, entity, pos)?;
    let item = stack.item().id(host);
    let report = drawer.insert(host, &stack, count);

    if report.moved_nothing() {
        if report.locked {
            return Err(format!(
                "the drawer at {} is locked and does not hold {item}",
                format_pos(pos)
            ));
        }
        return Err(format!(
            "the drawer at {} has no room for {item} (capacity {}/slot, {} item(s) held)",
            format_pos(pos),
            drawer.capacity,
            drawer.total_items()
        ));
    }

    if report.inserted > 0 {
        write_drawer(host, entity, pos, &drawer)?;
    }

    let mut line = format!(
        "inserted {} x {item} at {} ({} item(s) held)",
        report.inserted,
        format_pos(pos),
        drawer.total_items()
    );
    if report.left > 0 {
        line.push_str(&format!("; {} left, no room", report.left));
    }
    if report.voided > 0 {
        line.push_str(&format!("; {} voided", report.voided));
    }
    Ok(line)
}

/// `/drawers extract <slot> <count>`: take items out of the player's feet block
/// and put them in the player's inventory. The transaction aborts if the
/// inventory cannot take the whole stack, so nothing is lost.
fn extract_item(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (slot, count) = read_extract_arguments(event.command)?;
    let CommandSource::Player { player, .. } = event.source else {
        return Err("run this as a player; extracted items go to your inventory".to_owned());
    };
    let player = *player;
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_drawer(host, level, pos)?;
    let mut drawer = load_drawer(host, entity, pos)?;
    let taken = drawer.extract(slot, count)?;
    let amount = taken.count();
    let item = taken.item().id(host);
    let nbt = drawer
        .encode(host)
        .map_err(|error| format!("cannot encode the drawer at {}: {error}", format_pos(pos)))?;
    let resource = ItemResource::of(&taken);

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
            Ok(false) => Err(format!(
                "the drawer at {} refused the write; nothing was extracted",
                format_pos(pos)
            )),
            Err(error) => Err(format!(
                "cannot write the block entity at {}: {error:?}",
                format_pos(pos)
            )),
        }
    })?;

    let left = drawer
        .slots
        .get(slot)
        .and_then(Option::as_ref)
        .map_or(0, |stack| stack.count());
    Ok(format!(
        "extracted {amount} x {item} from slot {slot} at {}; {left} left in the slot",
        format_pos(pos)
    ))
}

/// `/drawers lock` and `/drawers void`: flip one flag on the feet block.
fn toggle_drawer_flag(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
    flag: Flag,
) -> Result<String, String> {
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_drawer(host, level, pos)?;
    let mut drawer = load_drawer(host, entity, pos)?;
    let value = flag.toggle(&mut drawer);
    write_drawer(host, entity, pos, &drawer)?;
    Ok(format!(
        "drawer at {}: {}={value}",
        format_pos(pos),
        flag.label()
    ))
}

/// Read and check `<item> <count>`. The dispatcher already resolved the item id
/// and count of one; this repeats the bounds the command owns.
fn read_insert_arguments(inv: &CommandInvocation) -> Result<(mod_api::ItemStack, u32), String> {
    let stack = match inv.argument("item") {
        Some(CommandArgumentValue::Item(stack)) => stack.clone(),
        _ => return Err("missing item argument <item>".to_owned()),
    };
    let count = read_count_argument(inv, "count")?;
    Ok((stack, count))
}

/// Read and check `<slot> <count>`.
fn read_extract_arguments(inv: &CommandInvocation) -> Result<(usize, u32), String> {
    let slot =
        int_argument(inv, "slot").ok_or_else(|| "missing integer argument <slot>".to_owned())?;
    if !(0..SLOT_COUNT as i32).contains(&slot) {
        return Err(format!(
            "slot must be between 0 and {}, got {slot}",
            SLOT_COUNT - 1
        ));
    }
    let count = read_count_argument(inv, "count")?;
    Ok((slot as usize, count))
}

fn read_count_argument(inv: &CommandInvocation, name: &str) -> Result<u32, String> {
    let count =
        int_argument(inv, name).ok_or_else(|| format!("missing integer argument <{name}>"))?;
    if count <= 0 {
        return Err(format!("{name} must be at least 1, got {count}"));
    }
    if count as u32 > MAX_COMMAND_COUNT {
        return Err(format!(
            "{name} must be at most {MAX_COMMAND_COUNT}, got {count}"
        ));
    }
    Ok(count as u32)
}

/// Resolve the target level and block position for `info`. Explicit coordinates
/// use the execution dimension (so `execute in` is honoured); omitted
/// coordinates use the block directly under the player's feet.
fn target(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<(LevelRef, [i32; 3]), String> {
    let Some(explicit) = explicit_position(event.command)? else {
        return feet_target(host, event.source);
    };
    Ok((execution_level(host, event)?, explicit))
}

/// The level a command executes in: the source player's own level when it is
/// the execution dimension, otherwise the dimension id resolved to a loaded
/// level.
fn execution_level(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<LevelRef, String> {
    let source_level = match event.source {
        CommandSource::Player { player, .. } => player.level(host),
        _ => None,
    };
    if let Some(level) = source_level
        && level.dimension() == event.command.dimension
    {
        return Ok(level);
    }
    let dimension = event
        .command
        .dimension
        .id(host)
        .ok_or_else(|| "the execution dimension has no id".to_owned())?;
    host.level(&dimension)
        .ok_or_else(|| format!("dimension {dimension} is not loaded"))
}

/// The block under the source player's feet: `floor(x)`, `floor(y) - 1`,
/// `floor(z)` in the player's own level. Console and command blocks are refused
/// because there is no player to stand on a block.
fn feet_target(host: &dyn Host, source: &CommandSource) -> Result<(LevelRef, [i32; 3]), String> {
    let CommandSource::Player { player, .. } = source else {
        return Err("run this as a player; the drawer is under your feet".to_owned());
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

fn find_drawer(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Result<BlockEntityRef, String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a {DRAWER_ID} there",
            format_pos(pos)
        ));
    };
    if !is_drawer(host, entity) {
        return Err(format!(
            "the block entity at {} is not {DRAWER_ID}",
            format_pos(pos)
        ));
    }
    Ok(entity)
}

/// Whether the handle is the type this mod declared. The key is captured during
/// registration; if registration never ran, nothing is accepted.
fn is_drawer(host: &dyn Host, entity: BlockEntityRef) -> bool {
    match DRAWER_KIND.get() {
        Some(expected) => entity.kind(host) == Some(*expected),
        None => false,
    }
}

/// Read the saved payload, or the fresh marker when the first tick has not run.
fn load_drawer(host: &dyn Host, entity: BlockEntityRef, pos: [i32; 3]) -> Result<Drawer, String> {
    let Some(nbt) = entity.data(host) else {
        return Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        ));
    };
    if nbt.is_empty() {
        return Ok(Drawer::marker());
    }
    Drawer::decode(host, &nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))
}

/// Encode and replace the saved payload. A `false` answer means the engine saw
/// no change; every caller changed the payload, so this is reported as a refusal
/// instead of losing the update.
fn write_drawer(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    pos: [i32; 3],
    drawer: &Drawer,
) -> Result<(), String> {
    let nbt = drawer
        .encode(host)
        .map_err(|error| format!("cannot encode the drawer at {}: {error}", format_pos(pos)))?;
    match entity.replace_data(host, nbt) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!(
            "the block entity at {} refused the write (no change)",
            format_pos(pos)
        )),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// One log line per process: a failed first-tick write would otherwise repeat.
fn note_init_error(error: &str) {
    static LOGGED: OnceLock<()> = OnceLock::new();
    if LOGGED.set(()).is_ok() {
        eprintln!("storagedrawers: cannot initialise the drawer payload: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::prelude::PlayersHost;
    use mod_api::testing::FakeHost;
    use mod_api::{
        BlockEntityUpdateTagEvent, CommandArgument, DimensionKey, ModBlockEntity,
        ModBlockEntityView, PermissionLevel, Tag,
    };

    use crate::test_support;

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

    fn item_arg(name: &str, stack: mod_api::ItemStack) -> CommandArgument {
        CommandArgument::new(name.to_owned(), CommandArgumentValue::Item(stack))
    }

    /// Run one server tick of the drawer Part, as the engine would.
    fn tick(
        host: &mut FakeHost,
        entity: &mut ModBlockEntity,
        pos: [i32; 3],
    ) -> BlockEntityTickReply {
        let mut reply = BlockEntityTickReply::Changed;
        let mut event = BlockEntityTickEvent {
            reply: &mut reply,
            pos,
            entity: ModBlockEntityView::new(entity),
        };
        DrawerPart.block_entity_tick(host, &mut event);
        reply
    }

    fn item_entry(id: &str, count: i32) -> Compound {
        let mut entry = Compound::new();
        entry.insert("id".into(), Tag::String(id.into()));
        entry.insert("count".into(), Tag::Int(count));
        entry
    }

    #[test]
    fn block_entity_ticks_are_requested() {
        let host = FakeHost::new();
        let mut event = BlockEntityTicksEvent {
            block: DRAWER_ID,
            ticks: false,
        };
        DrawerPart.block_entity_ticks(&host, &mut event);
        assert!(event.ticks);
    }

    #[test]
    fn first_tick_initialises_and_later_ticks_do_not_dirty_the_payload() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(DRAWER_ID.to_owned(), Default::default());

        assert_eq!(
            tick(&mut host, &mut entity, [4, 70, -9]),
            BlockEntityTickReply::Changed
        );
        assert_eq!(
            Drawer::decode(&host, &entity.nbt).expect("marker payload"),
            Drawer::marker()
        );

        let before = entity.nbt.clone();
        assert_eq!(
            tick(&mut host, &mut entity, [4, 70, -9]),
            BlockEntityTickReply::Unchanged
        );
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn invalid_nbt_is_left_untouched_by_the_tick() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(DRAWER_ID.to_owned(), Default::default());
        entity.nbt.insert("version".into(), Tag::Int(99));
        let before = entity.nbt.clone();

        assert_eq!(
            tick(&mut host, &mut entity, [0, 64, 0]),
            BlockEntityTickReply::Unchanged
        );
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn update_tag_publishes_the_saved_payload_only_when_it_validates() {
        let host = FakeHost::new();
        let mut nbt = Drawer::marker().encode(&host).expect("marker");
        nbt.insert(
            "items".into(),
            Tag::List(vec![
                Tag::Compound(item_entry("minecraft:stone", 5)),
                Tag::Compound(Compound::new()),
                Tag::Compound(Compound::new()),
                Tag::Compound(Compound::new()),
            ]),
        );

        let mut entity = ModBlockEntity::new(DRAWER_ID.to_owned(), Default::default());
        entity.nbt = nbt.clone();
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        assert_eq!(
            DrawerPart.block_entity_update_tag(&mut event),
            Some(nbt.clone())
        );

        entity.nbt.insert("version".into(), Tag::Int(99));
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        assert_eq!(DrawerPart.block_entity_update_tag(&mut event), None);
    }

    #[test]
    fn lock_and_void_toggle_in_memory() {
        let mut drawer = Drawer::marker();
        assert!(Flag::Locked.toggle(&mut drawer));
        assert!(drawer.locked);
        assert!(!Flag::Locked.toggle(&mut drawer));
        assert!(!drawer.locked);
        assert!(Flag::Void.toggle(&mut drawer));
        assert!(drawer.void);
    }

    #[test]
    fn command_registration_uses_level_zero_info_and_level_two_writes() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        let mut event = RegisterCommandsEvent {
            commands: &mut commands,
        };
        Mod.register_commands(&mut host, &mut event);

        let has = |usage: &str, level: u8| {
            commands
                .iter()
                .any(|command| command.usage == usage && command.level == level)
        };
        assert!(has("drawers info", 0));
        assert!(has("drawers info <x:integer> <y:integer> <z:integer>", 0));
        assert!(has("drawers insert <item:item> <count:integer>", 2));
        assert!(has("drawers extract <slot:integer> <count:integer>", 2));
        assert!(has("drawers lock", 2));
        assert!(has("drawers void", 2));
    }

    #[test]
    fn insert_arguments_refuse_zero_negative_and_oversized_counts() {
        let host = test_support::host();
        let item = test_support::stack(&host, "minecraft:stone", 1);

        let valid = invocation(
            &["drawers", "insert"],
            vec![item_arg("item", item.clone()), int_arg("count", 10)],
        );
        assert_eq!(read_insert_arguments(&valid), Ok((item.clone(), 10)));

        for count in [0, -1, MAX_COMMAND_COUNT as i32 + 1] {
            let invalid = invocation(
                &["drawers", "insert"],
                vec![item_arg("item", item.clone()), int_arg("count", count)],
            );
            assert!(
                read_insert_arguments(&invalid).is_err(),
                "count {count} should be refused"
            );
        }

        let missing_item = invocation(&["drawers", "insert"], vec![int_arg("count", 1)]);
        assert!(read_insert_arguments(&missing_item).is_err());

        let missing_count = invocation(&["drawers", "insert"], vec![item_arg("item", item)]);
        assert!(read_insert_arguments(&missing_count).is_err());
    }

    #[test]
    fn extract_arguments_refuse_unknown_slots_and_zero_counts() {
        let valid = invocation(
            &["drawers", "extract"],
            vec![int_arg("slot", 3), int_arg("count", 4)],
        );
        assert_eq!(read_extract_arguments(&valid), Ok((3, 4)));

        for slot in [-1, SLOT_COUNT as i32] {
            let invalid = invocation(
                &["drawers", "extract"],
                vec![int_arg("slot", slot), int_arg("count", 1)],
            );
            assert!(
                read_extract_arguments(&invalid).is_err(),
                "slot {slot} should be refused"
            );
        }

        for count in [0, -1, MAX_COMMAND_COUNT as i32 + 1] {
            let invalid = invocation(
                &["drawers", "extract"],
                vec![int_arg("slot", 0), int_arg("count", count)],
            );
            assert!(
                read_extract_arguments(&invalid).is_err(),
                "count {count} should be refused"
            );
        }
    }

    #[test]
    fn info_coordinates_are_all_or_nothing() {
        let none = invocation(&["drawers", "info"], vec![]);
        assert_eq!(explicit_position(&none), Ok(None));

        let partial = invocation(&["drawers", "info"], vec![int_arg("x", 1)]);
        assert!(explicit_position(&partial).is_err());

        let all = invocation(
            &["drawers", "info"],
            vec![int_arg("x", 1), int_arg("y", 2), int_arg("z", 3)],
        );
        assert_eq!(explicit_position(&all), Ok(Some([1, 2, 3])));

        let outside = invocation(
            &["drawers", "info"],
            vec![
                int_arg("x", WORLD_LIMIT + 1),
                int_arg("y", 2),
                int_arg("z", 3),
            ],
        );
        assert!(explicit_position(&outside).is_err());
    }

    #[test]
    fn console_without_coordinates_is_refused_without_touching_a_block_entity() {
        let mut host = FakeHost::new();
        let source = CommandSource::Console {
            permission: PermissionLevel::All,
        };
        let command = invocation(&["drawers", "info"], vec![]);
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
            permission: PermissionLevel::Gamemasters,
        };
        let command = invocation(
            &["drawers", "info"],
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
            format!("{:?}", host.commands.feedback[0]).contains("is not storagedrawers:drawer"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
