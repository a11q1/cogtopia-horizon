//! `gravestone` P0: a persistent grave that snapshots a death and restores it.
//!
//! This mod owns one block and one block entity type, both named
//! `gravestone:grave`. On a player death it reads the player's 41 inventory
//! slots and total XP, finds a replaceable block at the death position, places
//! the grave, writes the payload, then clears the inventory in an SDK
//! transaction. If the capture fails before the payload is written, nothing is
//! cleared.
//!
//! Commands:
//!
//! | Usage | Level | Effect |
//! | --- | --- | --- |
//! | `/gravestone info [<x> <y> <z>]` | 0 | print the grave payload |
//! | `/gravestone restore [<x> <y> <z>]` | 2 | give items and XP to the executing player |
//! | `/gravestone remove [<x> <y> <z>]` | 2 | remove the grave block |
//! | `/gravestone expire <ticks>` | 2 | set the TTL of the grave under the player |
//!
//! There is no rendering, no grave model, no Curios or backpack slot, and no
//! database. The block is a plain stone-brick cube on purpose.
use std::sync::OnceLock;

use mod_api::{
    BlockEntityPart, BlockEntityRef, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, Flow, GameRuleValue, Hooks,
    Host, HostTransaction, LevelRef, PlayerDiedEvent, PlayerRef, RegisterCommandsEvent, Registrar,
    RegistrationContext, RunModCommandEvent, ServerHost, Tag, Text,
};

mod capture;
mod grave;

#[cfg(test)]
mod test_support;

use capture::{CaptureReport, capture_on_death};
use grave::{Grave, field, format_pos};

/// The block and block entity type id. The manifest owns the `gravestone` namespace.
const GRAVE_ID: &str = "gravestone:grave";
/// The type path passed to `Registrar::block_entity_type`; the namespace comes from the manifest.
const GRAVE_PATH: &str = "grave";
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static GRAVE_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

/// The one block entity Part of `gravestone:grave`.
struct GravePart;

#[mod_api::horizon_part]
impl BlockPart for GravePart {}

#[mod_api::horizon_part]
impl BlockEntityPart for GravePart {
    /// Make the block entity tick. Asked once per block state when a world opens.
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// First tick writes the marker; later ticks are read-only except for TTL
    /// expiry. An invalid payload is left byte-for-byte intact: no repair, no
    /// panic.
    ///
    /// Expiry needs the level and the event has no level handle. The level in
    /// place is the one whose block entities are ticking, so the tick asks the
    /// level service for it. The cheap `expires_at`/`protected` read avoids
    /// that lookup for the common grave with no TTL.
    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = Grave::marker().encode();
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }

        let expires_at = match field(&event.entity.nbt, "expires_at") {
            Some(Tag::Long(value)) => *value,
            _ => {
                *event.reply = BlockEntityTickReply::Unchanged;
                return;
            }
        };
        let protected = match field(&event.entity.nbt, "protected") {
            Some(Tag::Byte(value)) => *value != 0,
            _ => true,
        };
        if expires_at <= 0 || protected {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        }

        let Ok(grave) = Grave::decode(&event.entity.nbt) else {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        let Some(level) = host
            .levels()
            .list_levels()
            .into_iter()
            .find(|level| level.in_place(host))
        else {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        let Some(now) = level.game_time(host) else {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        if grave.is_expired(now) {
            let _ = level.remove_block(host, event.pos, false);
        }
        *event.reply = BlockEntityTickReply::Unchanged;
    }

    /// Publish a redacted metadata view to clients when the chunk is sent or
    /// the block changes. The hook gets no host, so this is a shape check: a
    /// corrupt tag is not sent. Items and XP stay server-side; the chunk update
    /// tag reaches every tracking player and P0 draws nothing.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        Grave::decode(&event.entity.nbt)
            .ok()
            .map(|grave| grave.public_view().encode())
    }
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the block entity type and attach its Part. `.blocks` binds the
    /// type to the data-declared block `gravestone:grave`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r.block_entity_type(GRAVE_PATH).blocks(&[GRAVE_ID]).build();
        let _ = GRAVE_KIND.set(kind);
        if let Err(error) = r.block_entity_part(&kind, GravePart) {
            // Registration is once per process; a refused Part leaves the block
            // without behaviour, so surface it in the log instead of panicking.
            eprintln!("gravestone: cannot attach the grave block entity Part: {error}");
        }
    }

    /// `info` is readable by everyone; every write is operator level.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("gravestone info"));
        event.commands.push(Command::new(
            "gravestone info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op("gravestone restore", 2));
        event.commands.push(Command::op(
            "gravestone restore <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event.commands.push(Command::op("gravestone remove", 2));
        event.commands.push(Command::op(
            "gravestone remove <x:integer> <y:integer> <z:integer>",
            2,
        ));
        event
            .commands
            .push(Command::op("gravestone expire <ticks:integer>", 2));
    }

    /// Execute an already parsed `/gravestone` usage. The dispatcher checked
    /// permissions and resolved the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("gravestone") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("info") => info_grave(host, event),
            Some("restore") => restore_grave(host, event),
            Some("remove") => remove_grave(host, event),
            Some("expire") => expire_grave(host, event),
            _ => Err(
                "usage: /gravestone info [<x> <y> <z>] | /gravestone restore [<x> <y> <z>] | /gravestone remove [<x> <y> <z>] | /gravestone expire <ticks>"
                    .to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("gravestone: {error}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }

    /// Capture a death. The hook hears every player death, before vanilla drops
    /// loot and XP. Creative and spectator deaths are skipped because the game
    /// does not take their inventory; `keep_inventory` is skipped for the same
    /// reason.
    fn player_died(&self, host: &mut dyn ServerHost, event: &mut PlayerDiedEvent<'_>) {
        let Some(player) = host.player(event.player) else {
            return;
        };
        if player.is_spectator(host) == Some(true) || player.is_creative(host) == Some(true) {
            return;
        }
        if let Some(level) = player.level(host)
            && matches!(
                level.game_rule(host, "keep_inventory"),
                Ok(Some(GameRuleValue::Bool(true)))
            )
        {
            return;
        }

        let line = match capture_on_death(host, player) {
            Ok(CaptureReport::Empty) => return,
            Ok(CaptureReport::Grave {
                pos,
                items,
                xp,
                xp_cleared,
            }) => {
                let mut line = format!(
                    "gravestone: saved {items} stack(s) and {xp} XP in a grave at {}",
                    format_pos(pos)
                );
                if !xp_cleared {
                    line.push_str(" (the experience bar could not be cleared)");
                }
                line
            }
            Err(error) => format!("gravestone: {error}; your inventory was not cleared"),
        };
        let _ = player.tell(host, Text::literal(line));
    }
}

/// Whether the handle is the type this mod declared. Captured during
/// registration; if registration never ran, nothing is accepted.
pub(crate) fn is_grave(host: &dyn Host, entity: BlockEntityRef) -> bool {
    match GRAVE_KIND.get() {
        Some(expected) => entity.kind(host) == Some(*expected),
        None => false,
    }
}

/// `/gravestone info`: decode the shape and print the owner, slots, XP and TTL.
fn info_grave(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_grave(host, level, pos)?;
    let nbt = read_payload(host, entity, pos)?;
    let grave = Grave::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    Ok(grave.summary(pos))
}

/// `/gravestone restore`: resolve every item first, give them all and consume
/// the grave in one transaction, then restore XP and remove the block.
fn restore_grave(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let CommandSource::Player { player, .. } = event.source else {
        return Err(
            "run this as a player; the grave gives its contents to the executor".to_owned(),
        );
    };
    let player = *player;
    let (level, pos) = target(host, event)?;
    let entity = find_grave(host, level, pos)?;
    let nbt = read_payload(host, entity, pos)?;
    let grave = Grave::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    if grave.is_empty() {
        return Err(format!(
            "the grave at {} is empty; nothing to restore",
            format_pos(pos)
        ));
    }
    let stacks = grave
        .resolve_items(host)
        .map_err(|error| format!("the grave at {} is corrupt: {error}", format_pos(pos)))?;
    let item_count = stacks.len();
    let consumed = grave.consumed().encode();

    host.transaction(|host, _tx| -> Result<(), String> {
        for (index, stack) in stacks.into_iter().enumerate() {
            player.give_stack(host, stack).map_err(|error| {
                format!("the player refused item {index}; nothing was restored: {error:?}")
            })?;
        }
        match entity.replace_data(host, consumed.clone()) {
            Ok(true) => Ok(()),
            Ok(false) => {
                Err("the grave refused the consume write; nothing was restored".to_owned())
            }
            Err(error) => Err(format!(
                "cannot write the grave at {}; nothing was restored: {error:?}",
                format_pos(pos)
            )),
        }
    })?;

    let xp_result = restore_xp(host, player, grave.xp);
    let removed = level.remove_block(host, pos, false);
    let mut line = format!(
        "restored {item_count} stack(s) and {} XP from the grave at {}",
        grave.xp,
        format_pos(pos)
    );
    if let Err(error) = xp_result {
        line.push_str(&format!("; experience not restored: {error}"));
    }
    if removed {
        line.push_str("; the grave block was removed");
    } else {
        line.push_str("; the emptied grave block remains; use /gravestone remove");
    }
    Ok(line)
}

/// `/gravestone remove`: delete the block, even when its payload is corrupt.
fn remove_grave(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_grave(host, level, pos)?;
    let (items, xp, note) = match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => match Grave::decode(&nbt) {
            Ok(grave) => (grave.items.len(), grave.xp, String::new()),
            Err(error) => (0, 0, format!(" (corrupt payload: {error})")),
        },
        _ => (0, 0, String::new()),
    };
    if !level.remove_block(host, pos, false) {
        return Err(format!(
            "the level refused to remove the block at {}",
            format_pos(pos)
        ));
    }
    Ok(format!(
        "removed the grave at {}; destroyed {items} stack(s) and {xp} XP{note}",
        format_pos(pos)
    ))
}

/// `/gravestone expire <ticks>`: set the TTL of the grave under the player.
/// Zero means "never expire" and turns protection on.
fn expire_grave(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let ticks = read_ticks(event.command)?;
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_grave(host, level, pos)?;
    let nbt = read_payload(host, entity, pos)?;
    let mut grave = Grave::decode(&nbt)
        .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos)))?;
    let now = level
        .game_time(host)
        .ok_or_else(|| "the level's game time is unavailable".to_owned())?;
    grave.set_ttl(now, ticks);
    match entity.replace_data(host, grave.encode()) {
        // Ok(false) is "no change": asking for the TTL already in force is a
        // success, not a refusal.
        Ok(_) => {}
        Err(error) => return Err(format!("cannot write the grave: {error:?}")),
    }
    Ok(if ticks == 0 {
        format!(
            "protection enabled: the grave at {} never expires",
            format_pos(pos)
        )
    } else {
        format!(
            "the grave at {} expires at game time {} ({ticks} ticks from now)",
            format_pos(pos),
            grave.expires_at
        )
    })
}

/// Read `<ticks:integer>` and refuse negatives.
fn read_ticks(inv: &CommandInvocation) -> Result<i64, String> {
    let ticks =
        int_argument(inv, "ticks").ok_or_else(|| "missing integer argument <ticks>".to_owned())?;
    if ticks < 0 {
        return Err(format!("ticks must be 0 or more, got {ticks}"));
    }
    Ok(i64::from(ticks))
}

/// Restore the visible XP from a stored total. The SDK has no atomic setter for
/// `totalExperience`, so this sets the level and the bar; the hidden total is a
/// documented P0 gap.
fn restore_xp(host: &mut dyn ServerHost, player: PlayerRef, total: i32) -> Result<(), String> {
    if total <= 0 {
        return Ok(());
    }
    let (level, points) = grave::split_xp(total);
    if !player.set_experience_levels(host, level) {
        return Err("the player refused the experience level write".to_owned());
    }
    let needed = player.xp_needed_for_next_level(host).unwrap_or(0);
    let points = if needed > 0 {
        points.min(needed - 1)
    } else {
        0
    };
    if !player.set_experience_points(host, points) {
        return Err("the player refused the experience progress write".to_owned());
    }
    Ok(())
}

/// Resolve the target level and block position for `info`, `restore` and
/// `remove`. Explicit coordinates use the execution dimension (`execute in` is
/// honoured); omitted coordinates use the block under the player's feet.
fn target(host: &dyn Host, event: &RunModCommandEvent<'_>) -> Result<(LevelRef, [i32; 3]), String> {
    let Some(explicit) = explicit_position(event.command)? else {
        return feet_target(host, event.source);
    };
    Ok((execution_level(host, event)?, explicit))
}

/// The level a command executes in: the source player's own level when it is
/// the execution dimension, otherwise the dimension id resolved to a loaded level.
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
/// `floor(z)` in the player's own level. Console and command blocks are refused.
fn feet_target(host: &dyn Host, source: &CommandSource) -> Result<(LevelRef, [i32; 3]), String> {
    let CommandSource::Player { player, .. } = source else {
        return Err("run this as a player; the grave is under your feet".to_owned());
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
pub(crate) fn floor_coord(value: f64, axis: &str) -> Result<i32, String> {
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

fn find_grave(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Result<BlockEntityRef, String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a {GRAVE_ID} there",
            format_pos(pos)
        ));
    };
    if !is_grave(host, entity) {
        return Err(format!(
            "the block entity at {} is not {GRAVE_ID}",
            format_pos(pos)
        ));
    }
    Ok(entity)
}

/// Read a saved payload. A missing or empty compound is an error, not a silent
/// marker: an empty grave block is only initialised on its next tick.
fn read_payload(
    host: &dyn Host,
    entity: BlockEntityRef,
    pos: [i32; 3],
) -> Result<Compound, String> {
    match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => Ok(nbt),
        Some(_) => Err(format!(
            "the grave at {} is not initialised yet; it is initialised on its next tick",
            format_pos(pos)
        )),
        None => Err(format!(
            "the grave at {} has no saved data",
            format_pos(pos)
        )),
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

    /// Run one server tick of the grave Part, as the engine would.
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
        GravePart.block_entity_tick(host, &mut event);
        reply
    }

    #[test]
    fn block_entity_ticks_are_requested() {
        let host = FakeHost::new();
        let mut event = BlockEntityTicksEvent {
            block: GRAVE_ID,
            ticks: false,
        };
        GravePart.block_entity_ticks(&host, &mut event);
        assert!(event.ticks);
    }

    #[test]
    fn first_tick_initialises_and_later_ticks_are_read_only() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(GRAVE_ID.to_owned(), Default::default());

        assert_eq!(
            tick(&mut host, &mut entity, [4, 70, -9]),
            BlockEntityTickReply::Changed
        );
        assert_eq!(
            Grave::decode(&entity.nbt).expect("marker payload"),
            Grave::marker()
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
        let mut entity = ModBlockEntity::new(GRAVE_ID.to_owned(), Default::default());
        entity.nbt.insert("version".into(), Tag::Int(99));
        let before = entity.nbt.clone();

        assert_eq!(
            tick(&mut host, &mut entity, [0, 64, 0]),
            BlockEntityTickReply::Unchanged
        );
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn update_tag_publishes_only_a_valid_redacted_payload() {
        let marker = Grave::marker().encode();
        let mut entity = ModBlockEntity::new(GRAVE_ID.to_owned(), Default::default());
        entity.nbt = marker;
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        let tag = GravePart
            .block_entity_update_tag(&mut event)
            .expect("marker payload");
        assert_eq!(Grave::decode(&tag), Ok(Grave::marker()));

        let host = test_support::host();
        let stone = test_support::stack(&host, "minecraft:stone", 64);
        let mut grave = Grave::new(
            "12345678-9abc-def0-1122-334455667788".to_owned(),
            "Steve".to_owned(),
            vec![grave::GraveItem {
                slot: 0,
                item: stone.to_nbt(&host).expect("stone encodes"),
            }],
            100,
            50,
            "Steve's grave".to_owned(),
        );
        grave.set_ttl(50, 600);
        entity.nbt = grave.encode();
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        let tag = GravePart
            .block_entity_update_tag(&mut event)
            .expect("valid payload");
        let public = Grave::decode(&tag).expect("redacted payload stays valid");
        assert!(public.items.is_empty(), "items must not reach clients");
        assert_eq!(public.xp, 0, "xp must not reach clients");
        assert_eq!(public.owner_uuid, grave.owner_uuid);
        assert_eq!(public.owner_name, grave.owner_name);
        assert_eq!(public.expires_at, grave.expires_at);
        assert_eq!(public.name, grave.name);

        entity.nbt.insert("version".into(), Tag::Int(99));
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        assert_eq!(GravePart.block_entity_update_tag(&mut event), None);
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
        assert!(has("gravestone info", 0));
        assert!(has(
            "gravestone info <x:integer> <y:integer> <z:integer>",
            0
        ));
        assert!(has("gravestone restore", 2));
        assert!(has(
            "gravestone restore <x:integer> <y:integer> <z:integer>",
            2
        ));
        assert!(has("gravestone remove", 2));
        assert!(has(
            "gravestone remove <x:integer> <y:integer> <z:integer>",
            2
        ));
        assert!(has("gravestone expire <ticks:integer>", 2));
    }

    #[test]
    fn expire_refuses_negative_ticks_and_accepts_zero() {
        assert_eq!(
            read_ticks(&invocation(
                &["gravestone", "expire"],
                vec![int_arg("ticks", 600)]
            )),
            Ok(600)
        );
        assert_eq!(
            read_ticks(&invocation(
                &["gravestone", "expire"],
                vec![int_arg("ticks", 0)]
            )),
            Ok(0)
        );
        assert!(
            read_ticks(&invocation(
                &["gravestone", "expire"],
                vec![int_arg("ticks", -1)]
            ))
            .is_err()
        );
        assert!(read_ticks(&invocation(&["gravestone", "expire"], vec![])).is_err());
    }

    #[test]
    fn coordinates_are_all_or_nothing_and_bounded() {
        let none = invocation(&["gravestone", "info"], vec![]);
        assert_eq!(explicit_position(&none), Ok(None));

        let partial = invocation(&["gravestone", "info"], vec![int_arg("x", 1)]);
        assert!(explicit_position(&partial).is_err());

        let all = invocation(
            &["gravestone", "info"],
            vec![int_arg("x", 1), int_arg("y", 2), int_arg("z", 3)],
        );
        assert_eq!(explicit_position(&all), Ok(Some([1, 2, 3])));

        let outside = invocation(
            &["gravestone", "info"],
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
        let command = invocation(&["gravestone", "info"], vec![]);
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
            &["gravestone", "info"],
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
            format!("{:?}", host.commands.feedback[0]).contains("is not gravestone:grave"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }

    #[test]
    fn info_without_a_block_entity_reports_where_to_place_one() {
        let mut host = FakeHost::new();
        let level = host.level.level();
        host.players.join(1, 100, level);
        let player = host.player(1).expect("joined player");
        let source = CommandSource::Player {
            player,
            permission: PermissionLevel::All,
        };
        let command = invocation(
            &["gravestone", "info"],
            vec![int_arg("x", 3), int_arg("y", 64), int_arg("z", 2)],
        );
        let mut event = RunModCommandEvent {
            source: &source,
            command: &command,
            cancelled: false,
        };
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("no block entity"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
