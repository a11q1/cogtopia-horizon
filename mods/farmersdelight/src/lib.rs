//! Farmer's Delight P0: a persistent `farmersdelight:cooking_pot` block entity.
//!
//! This is the first real piece of the port: a block, a native block entity with
//! a versioned NBT payload, a six-slot inventory, a heat flag, a cooking timer
//! and four server commands. It deliberately contains **no** recipe matching,
//! no item consumption or result production, no food items, no crops, no
//! cutting board, no effects and no rendering.
//!
//! # NBT schema v1
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | exactly `1` |
//! | `items` | `List<Compound>` | at most 6 entries `{slot:Int 0..5, id:String, count:Int 1..64}` |
//! | `cooking_time` | `Int` | `0..=1200`, never above `total_time` |
//! | `total_time` | `Int` | `0..=1200`; `0` means "no recipe running" |
//! | `heat` | `Float` | finite, `0.0..=1.0` |
//! | `recipe_id` | `String` | empty or a valid identifier, 128 chars max |
//! | `name` | `String` | empty by default, 128 chars max |
//!
//! Slots `0..=4` are the five ingredient slots and slot `5` is the result slot.
//! P0 never produces a result; the result slot is a normal storage slot until
//! recipes exist. The timer gate is the literal P0 rule: **all six slots must be
//! occupied** before `cooking_time` advances.
//!
//! The inventory lives in this compound rather than in the engine's `Items`
//! container (`Registrar::block_container`). P0 has no menu and no hopper
//! interaction, and one persisted source of truth keeps `/cookingpot info`,
//! the timer and the client update tag in agreement. A later phase that needs
//! the `ITEMS` capability should move the slots to `ModBlockEntityFields::items`
//! and keep this compound as the metadata half.
use std::sync::OnceLock;

use mod_api::{
    BlockEntityPart, BlockEntityRef, BlockEntityTickEvent, BlockEntityTickReply,
    BlockEntityTicksEvent, BlockEntityTypeKey, BlockEntityUpdateTagEvent, BlockPart, Command,
    CommandArgumentValue, CommandInvocation, CommandSource, Compound, Flow, Hooks, Host,
    Identifier, ItemKey, LevelRef, RegisterCommandsEvent, Registrar, RegistrationContext,
    RunModCommandEvent, ServerHost, Tag, Text,
};

/// The block and block entity type id. The manifest owns the `farmersdelight` namespace.
const COOKING_POT_ID: &str = "farmersdelight:cooking_pot";
/// The type path passed to `Registrar::block_entity_type`; the namespace comes from the manifest.
const COOKING_POT_PATH: &str = "cooking_pot";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// The five ingredient slots plus the result slot.
const SLOT_COUNT: usize = 6;
/// P0's per-slot item cap. The game's `max_stack_size` is checked too.
const MAX_ITEM_COUNT: u32 = 64;
/// P0 cooking-time bound, in server ticks (60 s at 20 tps).
const MAX_TOTAL_TICKS: i32 = 1200;
/// A started recipe always gets at least one tick.
const MIN_TOTAL_TICKS: i32 = 1;
/// P0 bound for `name`, in Unicode scalar values.
const MAX_NAME_CHARS: usize = 128;
/// P0 bound for `recipe_id`, in Unicode scalar values.
const MAX_RECIPE_CHARS: usize = 128;
/// Vanilla's world bound, used to reject coordinates no block can occupy.
const WORLD_LIMIT: i32 = 30_000_000;

/// The key declared in `register`, kept so commands refuse block entities of other types.
static COOKING_POT_KIND: OnceLock<BlockEntityTypeKey> = OnceLock::new();

#[derive(Default)]
struct Mod;

/// One saved slot. The slot index is the array position, so a duplicate slot
/// cannot survive decoding.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SavedItem {
    id: String,
    count: u32,
}

/// One cooking pot, decoded from its saved NBT.
#[derive(Clone, Debug, PartialEq)]
struct CookingPot {
    items: [Option<SavedItem>; SLOT_COUNT],
    cooking_time: i32,
    total_time: i32,
    heat: f32,
    recipe_id: String,
    name: String,
}

impl CookingPot {
    /// A fresh pot: six empty slots, no heat, no recipe and no progress.
    fn marker() -> Self {
        Self {
            items: std::array::from_fn(|_| None),
            cooking_time: 0,
            total_time: 0,
            heat: 0.0,
            recipe_id: String::new(),
            name: String::new(),
        }
    }

    /// Encode the payload in the documented schema. Values reaching `encode`
    /// have already been validated by `decode`, by `insert`, by `start` or by
    /// `set_heat`.
    fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        let items = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(slot, item)| {
                item.as_ref().map(|item| {
                    Tag::compound([
                        ("slot", Tag::Int(slot as i32)),
                        ("id", Tag::String(item.id.as_str().into())),
                        ("count", Tag::Int(item.count as i32)),
                    ])
                })
            })
            .collect();
        nbt.insert("items".into(), Tag::List(items));
        nbt.insert("cooking_time".into(), Tag::Int(self.cooking_time));
        nbt.insert("total_time".into(), Tag::Int(self.total_time));
        nbt.insert("heat".into(), Tag::Float(self.heat.to_bits()));
        nbt.insert(
            "recipe_id".into(),
            Tag::String(self.recipe_id.as_str().into()),
        );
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

        let items = match field(nbt, "items") {
            Some(Tag::List(entries)) => decode_items(entries)?,
            Some(_) => return Err("items must be a list".to_owned()),
            None => return Err("missing items".to_owned()),
        };

        let cooking_time = read_int(nbt, "cooking_time")?;
        if !(0..=MAX_TOTAL_TICKS).contains(&cooking_time) {
            return Err(format!(
                "cooking_time must be between 0 and {MAX_TOTAL_TICKS}, got {cooking_time}"
            ));
        }
        let total_time = read_int(nbt, "total_time")?;
        if !(0..=MAX_TOTAL_TICKS).contains(&total_time) {
            return Err(format!(
                "total_time must be between 0 and {MAX_TOTAL_TICKS}, got {total_time}"
            ));
        }
        if cooking_time > total_time {
            return Err(format!(
                "cooking_time {cooking_time} is above total_time {total_time}"
            ));
        }

        let heat = match field(nbt, "heat") {
            Some(Tag::Float(bits)) => f32::from_bits(*bits),
            Some(_) => return Err("heat must be a float".to_owned()),
            None => return Err("missing heat".to_owned()),
        };
        if !heat.is_finite() {
            return Err("heat must be finite".to_owned());
        }
        if !(0.0..=1.0).contains(&heat) {
            return Err(format!("heat must be between 0 and 1, got {heat}"));
        }

        let recipe_id = read_string(nbt, "recipe_id")?;
        check_stored_recipe(&recipe_id)?;
        let name = read_string(nbt, "name")?;
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }

        Ok(Self {
            items,
            cooking_time,
            total_time,
            heat: normalise_heat(heat),
            recipe_id,
            name,
        })
    }

    /// Insert `count` items into the first empty slot. The command has already
    /// resolved a real item id; this method enforces the P0 schema bounds.
    fn insert(&mut self, id: String, count: u32) -> Result<usize, String> {
        if count == 0 || count > MAX_ITEM_COUNT {
            return Err(format!(
                "count must be between 1 and {MAX_ITEM_COUNT}, got {count}"
            ));
        }
        if Identifier::parse_namespaced(&id).is_none() {
            return Err(format!("{id:?} is not a namespaced item id"));
        }
        let Some(slot) = self.items.iter().position(Option::is_none) else {
            return Err(format!(
                "the pot is full: all {SLOT_COUNT} slots hold items"
            ));
        };
        self.items[slot] = Some(SavedItem { id, count });
        Ok(slot)
    }

    /// Set the heat factor. The caller has already range-checked it.
    fn set_heat(&mut self, heat: f32) {
        self.heat = normalise_heat(heat);
    }

    /// Start `recipe_id` with `total_ticks` clamped to `1..=1200`. A changed
    /// recipe resets the progress; restarting the same recipe keeps it (clamped
    /// down when the new total is shorter). Returns whether the recipe changed.
    fn start(&mut self, recipe_id: String, total_ticks: i32) -> bool {
        let total_ticks = clamp_total_ticks(total_ticks);
        let recipe_changed = self.recipe_id != recipe_id;
        if recipe_changed {
            self.cooking_time = 0;
        }
        self.recipe_id = recipe_id;
        self.total_time = total_ticks;
        self.cooking_time = self.cooking_time.min(total_ticks);
        recipe_changed
    }

    /// Whether the P0 timer may advance: heat, a started recipe, a positive
    /// total, remaining progress and all six slots occupied.
    fn is_cooking(&self) -> bool {
        self.heat > 0.0
            && !self.recipe_id.is_empty()
            && self.total_time > 0
            && self.cooking_time < self.total_time
            && self.items.iter().all(Option::is_some)
    }

    /// Advance one server tick, clamped at `total_time`. Returns whether the
    /// payload changed.
    fn advance_one_tick(&mut self) -> bool {
        if !self.is_cooking() {
            return false;
        }
        self.cooking_time = self.cooking_time.saturating_add(1).min(self.total_time);
        true
    }

    fn used_slots(&self) -> usize {
        self.items.iter().filter(|item| item.is_some()).count()
    }

    /// Slots, time, heat and recipe in one readable line for `/cookingpot info`.
    fn summary(&self, pos: [i32; 3]) -> String {
        let slots = self
            .items
            .iter()
            .enumerate()
            .map(|(slot, item)| match item {
                Some(item) => format!("{slot}:{} x{}", item.id, item.count),
                None => format!("{slot}:empty"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let recipe = if self.recipe_id.is_empty() {
            "-"
        } else {
            &self.recipe_id
        };
        format!(
            "cooking pot at {}: heat={:.3} time={}/{} recipe={} name={:?} slots=[{}]",
            format_pos(pos),
            self.heat,
            self.cooking_time,
            self.total_time,
            recipe,
            self.name,
            slots,
        )
    }
}

/// Decode the `items` list: at most six compounds, unique slots in `0..=5`,
/// namespaced ids and counts in `1..=64`.
fn decode_items(entries: &[Tag]) -> Result<[Option<SavedItem>; SLOT_COUNT], String> {
    if entries.len() > SLOT_COUNT {
        return Err(format!(
            "items holds {} entries; the P0 limit is {SLOT_COUNT}",
            entries.len()
        ));
    }
    let mut items: [Option<SavedItem>; SLOT_COUNT] = std::array::from_fn(|_| None);
    for (index, entry) in entries.iter().enumerate() {
        let Tag::Compound(entry) = entry else {
            return Err(format!("items[{index}] must be a compound"));
        };
        let slot = match field(entry, "slot") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err(format!("items[{index}].slot must be an int")),
            None => return Err(format!("items[{index}] is missing slot")),
        };
        if !(0..SLOT_COUNT as i32).contains(&slot) {
            return Err(format!(
                "items[{index}].slot must be between 0 and {}, got {slot}",
                SLOT_COUNT - 1
            ));
        }
        let slot = slot as usize;
        if items[slot].is_some() {
            return Err(format!("items lists slot {slot} twice"));
        }
        let id = read_string(entry, "id")
            .map_err(|error| format!("items[{index}].{error}"))
            .and_then(|id| {
                Identifier::parse_namespaced(&id)
                    .map(|_| id)
                    .ok_or_else(|| format!("items[{index}].id is not a namespaced item id"))
            })?;
        let count = match field(entry, "count") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err(format!("items[{index}].count must be an int")),
            None => return Err(format!("items[{index}] is missing count")),
        };
        if !(1..=MAX_ITEM_COUNT as i32).contains(&count) {
            return Err(format!(
                "items[{index}].count must be between 1 and {MAX_ITEM_COUNT}, got {count}"
            ));
        }
        items[slot] = Some(SavedItem {
            id,
            count: count as u32,
        });
    }
    Ok(items)
}

/// The one block entity Part of `farmersdelight:cooking_pot`.
struct CookingPotPart;

#[mod_api::horizon_part]
impl BlockPart for CookingPotPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for CookingPotPart {
    /// Make the block entity tick. Asked once per block state when a world opens.
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    /// First tick writes the marker; later ticks only advance the timer.
    ///
    /// An empty compound is the state the engine creates on placement, so the
    /// first tick initialises it and answers `Changed`. Later ticks decode the
    /// payload and advance `cooking_time` by one when the pot is loaded; nothing
    /// else is rewritten. An invalid payload is left byte-for-byte intact:
    /// `/cookingpot info` reports the exact decode error, no silent repair and
    /// no panic. A tick that changes nothing answers `Unchanged`, so the chunk
    /// is not dirtied while the pot is idle.
    fn block_entity_tick(&self, _host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.nbt.is_empty() {
            event.entity.nbt = CookingPot::marker().encode();
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }
        let Ok(mut pot) = CookingPot::decode(&event.entity.nbt) else {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        if pot.advance_one_tick() {
            event.entity.nbt = pot.encode();
            *event.reply = BlockEntityTickReply::Changed;
        } else {
            *event.reply = BlockEntityTickReply::Unchanged;
        }
    }

    /// Publish the canonical payload to clients when the chunk is sent or the
    /// block changes. The client stores it in its copy of `nbt`; nothing draws it.
    fn block_entity_update_tag(
        &self,
        event: &mut BlockEntityUpdateTagEvent<'_>,
    ) -> Option<Compound> {
        CookingPot::decode(&event.entity.nbt)
            .ok()
            .map(|pot| pot.encode())
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Declare the block entity type and attach its Part. `.blocks` binds the
    /// type to the data-declared block `farmersdelight:cooking_pot`.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = r
            .block_entity_type(COOKING_POT_PATH)
            .blocks(&[COOKING_POT_ID])
            .build();
        let _ = COOKING_POT_KIND.set(kind);
        if let Err(error) = r.block_entity_part(&kind, CookingPotPart) {
            // Registration is once per process; a refused Part leaves the block
            // without behaviour, so surface it in the log instead of panicking.
            eprintln!("farmersdelight: cannot attach the cooking pot block entity Part: {error}");
        }
    }

    /// `/cookingpot info` reads, the other three usages write persistent world
    /// data under the player's feet.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("cookingpot info"));
        event.commands.push(Command::new(
            "cookingpot info <x:integer> <y:integer> <z:integer>",
        ));
        event.commands.push(Command::op(
            "cookingpot insert <item:id> <count:integer>",
            2,
        ));
        event
            .commands
            .push(Command::op("cookingpot heat <heat:number>", 2));
        event.commands.push(Command::op(
            "cookingpot start <recipe_id:id> <total_ticks:integer>",
            2,
        ));
    }

    /// Execute an already parsed `/cookingpot` usage. The server has checked
    /// permissions and resolved the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("cookingpot") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("info") => info_pot(host, event),
            Some("insert") => insert_item(host, event),
            Some("heat") => set_heat(host, event),
            Some("start") => start_cooking(host, event),
            _ => Err(
                "usage: /cookingpot info [<x> <y> <z>] | /cookingpot insert <item> <count> | /cookingpot heat <0..1> | /cookingpot start <recipe_id> <total_ticks>"
                    .to_owned(),
            ),
        };
        let line = match outcome {
            Ok(line) => line,
            Err(error) => format!("farmersdelight: {error}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}

/// `/cookingpot info`: decode the saved payload and print slots, time, heat and recipe.
fn info_pot(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let (level, pos) = target(host, event)?;
    let entity = find_pot(host, level, pos)?;
    let pot = read_pot(host, entity, pos)?;
    Ok(pot.summary(pos))
}

/// `/cookingpot insert <item> <count>`: put the held item id into the first
/// empty slot of the pot under the player's feet.
fn insert_item(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (id, key) = item_argument(host, event.command)?;
    let count = read_insert_count(event.command)?;
    let limit = host.max_stack_size(key).unwrap_or(MAX_ITEM_COUNT);
    if count > limit {
        return Err(format!(
            "count must be between 1 and {limit} for {id}, got {count}"
        ));
    }
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_pot(host, level, pos)?;
    let mut pot = read_pot_for_write(host, entity, pos)?;
    let slot = pot.insert(id.clone(), count)?;
    let message = format!(
        "inserted {count} x {id} into slot {slot} at {} ({} of {SLOT_COUNT} slots used)",
        format_pos(pos),
        pot.used_slots()
    );
    store(host, entity, pos, &pot, message)
}

/// `/cookingpot heat <0..1>`: set the heat factor under the player's feet.
fn set_heat(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let heat = read_heat(event.command)?;
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_pot(host, level, pos)?;
    let mut pot = read_pot_for_write(host, entity, pos)?;
    pot.set_heat(heat);
    let message = format!(
        "heat set to {:.3} at {} (time {}/{}, recipe {})",
        pot.heat,
        format_pos(pos),
        pot.cooking_time,
        pot.total_time,
        if pot.recipe_id.is_empty() {
            "-"
        } else {
            &pot.recipe_id
        }
    );
    store(host, entity, pos, &pot, message)
}

/// `/cookingpot start <recipe_id> <total_ticks>`: start a recipe timer. The
/// total is clamped to `1..=1200`; a changed recipe restarts the progress.
fn start_cooking(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<String, String> {
    let (recipe_id, total_ticks) = read_start(event.command)?;
    let (level, pos) = feet_target(host, event.source)?;
    let entity = find_pot(host, level, pos)?;
    let mut pot = read_pot_for_write(host, entity, pos)?;
    let changed = pot.start(recipe_id.clone(), total_ticks);
    let message = format!(
        "started {recipe_id} on {} tick(s) at {} ({})",
        pot.total_time,
        format_pos(pos),
        if changed {
            "recipe changed, progress reset"
        } else {
            "same recipe, progress kept"
        }
    );
    store(host, entity, pos, &pot, message)
}

/// Read the `<item:id>` argument and resolve it in the item registry. P0 stores
/// the canonical id and a count, not the item's component patch.
fn item_argument(host: &dyn Host, inv: &CommandInvocation) -> Result<(String, ItemKey), String> {
    let identifier = match inv.argument("item") {
        Some(CommandArgumentValue::Id(identifier)) => identifier.clone(),
        // The dispatcher delivers `id` as `Id`; accepting `String` keeps the
        // pure parser usable when a future host changes that mapping.
        Some(CommandArgumentValue::String(text)) => Identifier::parse(text)
            .map_err(|_| format!("item {text:?} is not a valid identifier"))?,
        Some(_) => return Err("item must be an identifier".to_owned()),
        None => return Err("missing identifier argument <item>".to_owned()),
    };
    let key = host
        .item_key(&identifier)
        .ok_or_else(|| format!("unknown item {identifier}"))?;
    Ok((identifier.to_string(), key))
}

/// Read and range-check `<count:integer>`.
fn read_insert_count(inv: &CommandInvocation) -> Result<u32, String> {
    let count =
        int_argument(inv, "count").ok_or_else(|| "missing integer argument <count>".to_owned())?;
    if count <= 0 {
        return Err(format!(
            "count must be between 1 and {MAX_ITEM_COUNT}, got {count}"
        ));
    }
    let count = u32::try_from(count)
        .map_err(|_| format!("count must be between 1 and {MAX_ITEM_COUNT}, got {count}"))?;
    if count > MAX_ITEM_COUNT {
        return Err(format!(
            "count must be between 1 and {MAX_ITEM_COUNT}, got {count}"
        ));
    }
    Ok(count)
}

/// Read and range-check `<heat:number>`. Non-finite and out-of-range values are
/// refused before any world access.
fn read_heat(inv: &CommandInvocation) -> Result<f32, String> {
    let value =
        number_argument(inv, "heat").ok_or_else(|| "missing number argument <heat>".to_owned())?;
    if !value.is_finite() {
        return Err("heat must be finite".to_owned());
    }
    if !(0.0..=1.0).contains(&value) {
        return Err(format!("heat must be between 0 and 1, got {value}"));
    }
    Ok(normalise_heat(value as f32))
}

/// Read `<recipe_id:id>` and `<total_ticks:integer>`, canonicalise the id and
/// clamp the total to `1..=1200` (out-of-range totals are clamped, not refused,
/// as specified for P0).
fn read_start(inv: &CommandInvocation) -> Result<(String, i32), String> {
    let recipe = match inv.argument("recipe_id") {
        Some(CommandArgumentValue::Id(identifier)) => identifier.to_string(),
        // The dispatcher delivers `id` as `Id`; accepting `String` keeps the
        // pure parser usable when a future host changes that mapping.
        Some(CommandArgumentValue::String(text)) => canonical_recipe(text)?,
        Some(_) => return Err("recipe_id must be an identifier".to_owned()),
        None => return Err("missing identifier argument <recipe_id>".to_owned()),
    };
    let total = int_argument(inv, "total_ticks")
        .ok_or_else(|| "missing integer argument <total_ticks>".to_owned())?;
    Ok((recipe, clamp_total_ticks(total)))
}

/// Clamp a requested cooking duration into the P0 window.
fn clamp_total_ticks(total_ticks: i32) -> i32 {
    total_ticks.clamp(MIN_TOTAL_TICKS, MAX_TOTAL_TICKS)
}

/// Canonicalise a recipe id typed as text: non-empty, valid and namespaced.
fn canonical_recipe(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Err("recipe_id must not be empty".to_owned());
    }
    if text.chars().count() > MAX_RECIPE_CHARS {
        return Err(format!(
            "recipe_id is longer than {MAX_RECIPE_CHARS} characters"
        ));
    }
    Identifier::parse(text)
        .map(|identifier| identifier.to_string())
        .map_err(|_| format!("recipe_id {text:?} is not a valid identifier"))
}

/// Validate a recipe id already stored in NBT. Empty means "no recipe"; the
/// stored text is kept as written so a decode/encode round trip is lossless.
fn check_stored_recipe(text: &str) -> Result<(), String> {
    if text.chars().count() > MAX_RECIPE_CHARS {
        return Err(format!(
            "recipe_id is longer than {MAX_RECIPE_CHARS} characters"
        ));
    }
    if text.is_empty() {
        return Ok(());
    }
    Identifier::parse(text)
        .map(|_| ())
        .map_err(|_| format!("recipe_id {text:?} is not a valid identifier"))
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
/// `floor(z)` in the player's own level. Console and command blocks are refused
/// because there is no player to stand on a block.
fn feet_target(host: &dyn Host, source: &CommandSource) -> Result<(LevelRef, [i32; 3]), String> {
    let CommandSource::Player { player, .. } = source else {
        return Err("run this as a player; the cooking pot is under your feet".to_owned());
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

fn find_pot(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> Result<BlockEntityRef, String> {
    let Some(entity) = host.block_entity(level, pos) else {
        return Err(format!(
            "no block entity at {}; place a {COOKING_POT_ID} there",
            format_pos(pos)
        ));
    };
    if !is_pot(host, entity) {
        return Err(format!(
            "the block entity at {} is not {COOKING_POT_ID}",
            format_pos(pos)
        ));
    }
    Ok(entity)
}

/// Whether the handle is the type this mod declared. The key is captured during
/// registration; if registration never ran, nothing is accepted.
fn is_pot(host: &dyn Host, entity: BlockEntityRef) -> bool {
    match COOKING_POT_KIND.get() {
        Some(expected) => entity.kind(host) == Some(*expected),
        None => false,
    }
}

/// Read a saved payload for `info`: a missing or empty compound is an error, not
/// a silent marker.
fn read_pot(host: &dyn Host, entity: BlockEntityRef, pos: [i32; 3]) -> Result<CookingPot, String> {
    match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => CookingPot::decode(&nbt)
            .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos))),
        Some(_) => Err(format!(
            "the block entity at {} is not initialised yet; it is initialised on its next tick",
            format_pos(pos)
        )),
        None => Err(format!(
            "the block entity at {} has no saved data",
            format_pos(pos)
        )),
    }
}

/// Read a saved payload for a write. An empty compound is the placement state and
/// becomes a marker; a non-empty invalid payload is refused instead of overwritten.
fn read_pot_for_write(
    host: &dyn Host,
    entity: BlockEntityRef,
    pos: [i32; 3],
) -> Result<CookingPot, String> {
    match entity.data(host) {
        Some(nbt) if !nbt.is_empty() => CookingPot::decode(&nbt)
            .map_err(|error| format!("invalid NBT at {}: {error}", format_pos(pos))),
        _ => Ok(CookingPot::marker()),
    }
}

/// Replace the saved payload. `replace_data` keeps the entity identity and
/// position and synchronises the change.
fn store(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    pos: [i32; 3],
    pot: &CookingPot,
    message: String,
) -> Result<String, String> {
    match entity.replace_data(host, pot.encode()) {
        Ok(_) => Ok(message),
        Err(error) => Err(format!(
            "cannot write the block entity at {}: {error:?}",
            format_pos(pos)
        )),
    }
}

/// Normalise negative zero so equal contents have equal encodings.
fn normalise_heat(value: f32) -> f32 {
    if value == 0.0 { 0.0 } else { value }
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

fn read_int(nbt: &Compound, key: &str) -> Result<i32, String> {
    match field(nbt, key) {
        Some(Tag::Int(value)) => Ok(*value),
        Some(_) => Err(format!("{key} must be an int")),
        None => Err(format!("missing {key}")),
    }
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

    fn id_arg(name: &str, value: &str) -> CommandArgument {
        CommandArgument::new(
            name.to_owned(),
            CommandArgumentValue::Id(Identifier::parse(value).expect("test id parses")),
        )
    }

    fn text_arg(name: &str, value: &str) -> CommandArgument {
        CommandArgument::new(
            name.to_owned(),
            CommandArgumentValue::String(value.to_owned()),
        )
    }

    /// A pot with all six slots filled, heat 1 and a 10-tick recipe running.
    fn loaded_pot() -> CookingPot {
        let mut pot = CookingPot::marker();
        for slot in 0..SLOT_COUNT {
            assert_eq!(pot.insert(format!("minecraft:item_{slot}"), 1), Ok(slot));
        }
        pot.set_heat(1.0);
        pot.start("farmersdelight:cooking/test".to_owned(), 10);
        pot
    }

    /// Run one server tick of the cooking pot Part, as the engine would.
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
        CookingPotPart.block_entity_tick(host, &mut event);
        reply
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let pot = CookingPot {
            items: [
                Some(SavedItem {
                    id: "minecraft:carrot".to_owned(),
                    count: 3,
                }),
                None,
                Some(SavedItem {
                    id: "farmersdelight:tomato".to_owned(),
                    count: 64,
                }),
                None,
                None,
                Some(SavedItem {
                    id: "minecraft:bowl".to_owned(),
                    count: 1,
                }),
            ],
            cooking_time: 42,
            total_time: 200,
            heat: 0.25,
            recipe_id: "farmersdelight:cooking/stew".to_owned(),
            name: "kitchen pot".to_owned(),
        };
        assert_eq!(CookingPot::decode(&pot.encode()), Ok(pot));
    }

    #[test]
    fn insert_fills_the_first_empty_slot_and_refuses_a_full_pot() {
        let mut pot = CookingPot::marker();
        assert_eq!(pot.insert("minecraft:carrot".to_owned(), 2), Ok(0));
        assert_eq!(pot.insert("minecraft:potato".to_owned(), 5), Ok(1));
        assert_eq!(pot.used_slots(), 2);

        for slot in 2..SLOT_COUNT {
            assert_eq!(pot.insert(format!("minecraft:item_{slot}"), 1), Ok(slot));
        }
        assert_eq!(pot.used_slots(), SLOT_COUNT);
        assert!(pot.insert("minecraft:apple".to_owned(), 1).is_err());
    }

    #[test]
    fn insert_refuses_bad_counts_and_ids() {
        let mut pot = CookingPot::marker();
        assert!(pot.insert("minecraft:carrot".to_owned(), 0).is_err());
        assert!(
            pot.insert("minecraft:carrot".to_owned(), MAX_ITEM_COUNT + 1)
                .is_err()
        );
        assert!(pot.insert("not a namespaced id".to_owned(), 1).is_err());
        assert!(pot.insert("minecraft:carrot".to_owned(), 1).is_ok());
        assert_eq!(pot.used_slots(), 1);
    }

    #[test]
    fn the_timer_advances_only_for_a_heated_loaded_pot_and_stops_at_total() {
        let mut pot = loaded_pot();
        pot.items[3] = None;
        assert!(
            !pot.advance_one_tick(),
            "one empty slot must block the timer"
        );
        pot.items[3] = Some(SavedItem {
            id: "minecraft:item_3".to_owned(),
            count: 1,
        });

        pot.set_heat(0.0);
        assert!(!pot.advance_one_tick(), "no heat must block the timer");
        pot.set_heat(1.0);

        assert!(pot.advance_one_tick());
        assert_eq!(pot.cooking_time, 1);
        assert!(pot.advance_one_tick());
        assert_eq!(pot.cooking_time, 2);

        pot.cooking_time = pot.total_time;
        assert!(
            !pot.advance_one_tick(),
            "a finished recipe must not advance"
        );
        assert_eq!(pot.cooking_time, pot.total_time);

        pot.start("farmersdelight:cooking/test".to_owned(), 10);
        pot.cooking_time = 9;
        assert!(pot.advance_one_tick());
        assert_eq!(pot.cooking_time, 10);
        assert!(!pot.advance_one_tick());
        assert_eq!(pot.cooking_time, 10);
    }

    #[test]
    fn a_missing_recipe_or_total_blocks_the_timer() {
        let mut pot = loaded_pot();
        pot.recipe_id.clear();
        assert!(!pot.advance_one_tick());
        pot.recipe_id = "farmersdelight:cooking/test".to_owned();
        pot.total_time = 0;
        assert!(!pot.advance_one_tick());
        pot.total_time = 10;
        assert!(pot.advance_one_tick());
    }

    #[test]
    fn start_clamps_the_total_and_resets_only_a_changed_recipe() {
        let mut pot = CookingPot::marker();
        assert!(pot.start("farmersdelight:cooking/test".to_owned(), -50));
        assert_eq!(pot.total_time, MIN_TOTAL_TICKS);
        assert!(!pot.start("farmersdelight:cooking/test".to_owned(), 5000));
        assert_eq!(pot.total_time, MAX_TOTAL_TICKS);

        let mut pot = loaded_pot();
        pot.cooking_time = 4;
        assert!(
            !pot.start("farmersdelight:cooking/test".to_owned(), 20),
            "the same recipe keeps the progress"
        );
        assert_eq!(pot.cooking_time, 4);
        assert_eq!(pot.total_time, 20);

        assert!(
            pot.start("farmersdelight:cooking/other".to_owned(), 20),
            "a new recipe resets the progress"
        );
        assert_eq!(pot.cooking_time, 0);
        assert_eq!(pot.recipe_id, "farmersdelight:cooking/other");

        assert_eq!(clamp_total_ticks(i32::MIN), MIN_TOTAL_TICKS);
        assert_eq!(clamp_total_ticks(0), MIN_TOTAL_TICKS);
        assert_eq!(clamp_total_ticks(1), 1);
        assert_eq!(clamp_total_ticks(1200), 1200);
        assert_eq!(clamp_total_ticks(i32::MAX), MAX_TOTAL_TICKS);
    }

    #[test]
    fn first_tick_initialises_and_later_ticks_are_read_only_when_idle() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(COOKING_POT_ID.to_owned(), Default::default());

        assert_eq!(
            tick(&mut host, &mut entity, [4, 70, -9]),
            BlockEntityTickReply::Changed
        );
        assert_eq!(CookingPot::decode(&entity.nbt), Ok(CookingPot::marker()));

        let before = entity.nbt.clone();
        assert_eq!(
            tick(&mut host, &mut entity, [4, 70, -9]),
            BlockEntityTickReply::Unchanged
        );
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn a_loaded_tick_advances_and_rewrites_the_payload() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(COOKING_POT_ID.to_owned(), Default::default());
        let pot = loaded_pot();
        entity.nbt = pot.encode();

        assert_eq!(
            tick(&mut host, &mut entity, [0, 64, 0]),
            BlockEntityTickReply::Changed
        );
        let decoded = CookingPot::decode(&entity.nbt).expect("the tick wrote a valid payload");
        assert_eq!(decoded.cooking_time, 1);

        let mut finished = decoded;
        finished.cooking_time = finished.total_time;
        entity.nbt = finished.encode();
        let before = entity.nbt.clone();
        assert_eq!(
            tick(&mut host, &mut entity, [0, 64, 0]),
            BlockEntityTickReply::Unchanged
        );
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn invalid_nbt_is_left_untouched_by_the_tick() {
        let mut host = FakeHost::new();
        let mut entity = ModBlockEntity::new(COOKING_POT_ID.to_owned(), Default::default());
        entity.nbt.insert("version".into(), Tag::Int(99));
        let before = entity.nbt.clone();

        assert_eq!(
            tick(&mut host, &mut entity, [0, 64, 0]),
            BlockEntityTickReply::Unchanged
        );
        assert_eq!(entity.nbt, before);
    }

    #[test]
    fn update_tag_publishes_the_canonical_payload() {
        let pot = loaded_pot();
        let mut entity = ModBlockEntity::new(COOKING_POT_ID.to_owned(), Default::default());
        entity.nbt = pot.encode();
        let mut event = BlockEntityUpdateTagEvent {
            pos: [8, 65, -2],
            entity: &entity,
        };
        let tag = CookingPotPart
            .block_entity_update_tag(&mut event)
            .expect("valid payload");
        assert_eq!(CookingPot::decode(&tag), Ok(pot));
    }

    #[test]
    fn malformed_schemas_are_refused_without_panicking() {
        assert!(CookingPot::decode(&Compound::new()).is_err());

        let mut future = CookingPot::marker().encode();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(CookingPot::decode(&future).is_err());

        let mut wrong_type = CookingPot::marker().encode();
        wrong_type.insert("heat".into(), Tag::Int(1));
        assert!(CookingPot::decode(&wrong_type).is_err());

        let mut bad_heat = CookingPot::marker().encode();
        bad_heat.insert("heat".into(), Tag::Float(f32::NAN.to_bits()));
        assert!(CookingPot::decode(&bad_heat).is_err());
        bad_heat.insert("heat".into(), Tag::Float(1.5f32.to_bits()));
        assert!(CookingPot::decode(&bad_heat).is_err());

        let mut over_time = CookingPot::marker().encode();
        over_time.insert("total_time".into(), Tag::Int(MAX_TOTAL_TICKS + 1));
        assert!(CookingPot::decode(&over_time).is_err());

        let mut over_progress = loaded_pot().encode();
        over_progress.insert("cooking_time".into(), Tag::Int(11));
        assert!(CookingPot::decode(&over_progress).is_err());

        let mut duplicate = CookingPot::marker().encode();
        let entry = Tag::compound([
            ("slot", Tag::Int(0)),
            ("id", Tag::String("minecraft:carrot".into())),
            ("count", Tag::Int(1)),
        ]);
        duplicate.insert("items".into(), Tag::List(vec![entry.clone(), entry]));
        assert!(CookingPot::decode(&duplicate).is_err());

        let mut bad_slot = CookingPot::marker().encode();
        bad_slot.insert(
            "items".into(),
            Tag::List(vec![Tag::compound([
                ("slot", Tag::Int(6)),
                ("id", Tag::String("minecraft:carrot".into())),
                ("count", Tag::Int(1)),
            ])]),
        );
        assert!(CookingPot::decode(&bad_slot).is_err());

        let mut bad_count = CookingPot::marker().encode();
        bad_count.insert(
            "items".into(),
            Tag::List(vec![Tag::compound([
                ("slot", Tag::Int(0)),
                ("id", Tag::String("minecraft:carrot".into())),
                ("count", Tag::Int(0)),
            ])]),
        );
        assert!(CookingPot::decode(&bad_count).is_err());

        let mut bad_id = CookingPot::marker().encode();
        bad_id.insert(
            "items".into(),
            Tag::List(vec![Tag::compound([
                ("slot", Tag::Int(0)),
                ("id", Tag::String("carrot".into())),
                ("count", Tag::Int(1)),
            ])]),
        );
        assert!(CookingPot::decode(&bad_id).is_err());

        let mut long_name = CookingPot::marker().encode();
        long_name.insert(
            "name".into(),
            Tag::String("x".repeat(MAX_NAME_CHARS + 1).as_str().into()),
        );
        assert!(CookingPot::decode(&long_name).is_err());
    }

    #[test]
    fn command_arguments_parse_and_refuse_bad_values() {
        let heat = invocation(&["cookingpot", "heat"], vec![number_arg("heat", 0.25)]);
        assert_eq!(read_heat(&heat), Ok(0.25));

        for (name, value) in [
            ("negative", -0.001),
            ("too high", 1.001),
            ("nan", f64::NAN),
            ("infinity", f64::INFINITY),
        ] {
            let command = invocation(&["cookingpot", "heat"], vec![number_arg("heat", value)]);
            assert!(read_heat(&command).is_err(), "heat {name} must be refused");
        }
        let missing = invocation(&["cookingpot", "heat"], vec![]);
        assert!(read_heat(&missing).is_err());

        let count = invocation(
            &["cookingpot", "insert"],
            vec![text_arg("item", "ignored"), int_arg("count", 12)],
        );
        assert_eq!(read_insert_count(&count), Ok(12));
        for bad in [0, -1, MAX_ITEM_COUNT as i32 + 1] {
            let command = invocation(
                &["cookingpot", "insert"],
                vec![text_arg("item", "ignored"), int_arg("count", bad)],
            );
            assert!(
                read_insert_count(&command).is_err(),
                "count {bad} must be refused"
            );
        }

        let start = invocation(
            &["cookingpot", "start"],
            vec![
                id_arg("recipe_id", "farmersdelight:cooking/stew"),
                int_arg("total_ticks", 9999),
            ],
        );
        assert_eq!(
            read_start(&start),
            Ok(("farmersdelight:cooking/stew".to_owned(), MAX_TOTAL_TICKS))
        );
        let negative = invocation(
            &["cookingpot", "start"],
            vec![
                id_arg("recipe_id", "farmersdelight:cooking/stew"),
                int_arg("total_ticks", -7),
            ],
        );
        assert_eq!(
            read_start(&negative),
            Ok(("farmersdelight:cooking/stew".to_owned(), MIN_TOTAL_TICKS))
        );
        let empty = invocation(
            &["cookingpot", "start"],
            vec![text_arg("recipe_id", ""), int_arg("total_ticks", 20)],
        );
        assert!(read_start(&empty).is_err());

        let none = invocation(&["cookingpot", "info"], vec![]);
        assert_eq!(explicit_position(&none), Ok(None));
        let partial = invocation(&["cookingpot", "info"], vec![int_arg("x", 1)]);
        assert!(explicit_position(&partial).is_err());
        let all = invocation(
            &["cookingpot", "info"],
            vec![int_arg("x", 1), int_arg("y", 2), int_arg("z", 3)],
        );
        assert_eq!(explicit_position(&all), Ok(Some([1, 2, 3])));
        let outside = invocation(
            &["cookingpot", "info"],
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
        let command = invocation(&["cookingpot", "info"], vec![]);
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
            &["cookingpot", "info"],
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
                .contains("is not farmersdelight:cooking_pot"),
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
            &["cookingpot", "info"],
            vec![int_arg("x", 3), int_arg("y", 64), int_arg("z", 2)],
        );
        let mut event = RunModCommandEvent {
            source: &source,
            command: &command,
            cancelled: false,
        };
        // No block entity at the target: the command reports where to place one.
        assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
        assert!(
            format!("{:?}", host.commands.feedback[0]).contains("no block entity"),
            "unexpected feedback: {:?}",
            host.commands.feedback
        );
    }
}
