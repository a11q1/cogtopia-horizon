//! `cogtopiaquests` P0: persistent per-player quest progress.
//!
//! This mod owns one attachment key, `cogtopiaquests:quests`, on
//! [`Holder::Player`]. It stores the quests a player started, completed and
//! claimed, plus a clamped progress value per quest. `/quest list|start|
//! progress|complete|claim` edits and prints that state.
//!
//! The quest catalogue is compiled into the mod ([`QUEST_TABLE`]); P0 has no
//! data pack, no converter and no GUI. Rewards are text only: claiming records
//! the claim, it does not pay an item.
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `active` | `List<String>` | started, not completed, sorted |
//! | `completed` | `List<String>` | completed, sorted |
//! | `claimed` | `List<String>` | completed and claimed, sorted |
//! | `progress` | `Compound<String -> Int>` | quest id -> progress, 0..=target |
//!
//! `Compound` is a `BTreeMap` and every list is encoded from a `BTreeSet`, so
//! the encoding is sorted and deterministic. Quest ids are ASCII, where Java's
//! UTF-16 order and byte order agree.
use std::collections::{BTreeMap, BTreeSet};

use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, Command, CommandArgumentValue,
    CommandInvocation, CommandSource, Compound, Flow, Holder, Hooks, PlayerRef,
    RegisterCommandsEvent, RunModCommandEvent, ServerHost, Tag, Text,
};

/// The attachment name, under the manifest-owned `cogtopiaquests` namespace.
const ATTACHMENT_NAME: &str = "quests";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// P0 bound for the number of active quests of one player.
const MAX_ACTIVE: usize = 256;
/// P0 bound for the number of completed quests of one player.
const MAX_COMPLETED: usize = 1024;
/// P0 bound for one quest id, in Unicode scalar values.
const MAX_ID_CHARS: usize = 64;
/// Upper bound of a progress value and of a quest target. Keeps `u32` values
/// inside the signed `Int` NBT payload without any lossy cast surprise.
const MAX_PROGRESS: u32 = 1_000_000;
/// The usage line shown for an unknown `/quest` subcommand.
const USAGE: &str = "usage: /quest list | /quest start <id> | /quest progress <id> <n> | /quest complete <id> | /quest claim <id>";

/// One quest of the compiled catalogue. Fields are private: the table below is
/// the only writer, so the target is always non-zero and bounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestDef {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    reward: &'static str,
    target: u32,
}

impl QuestDef {
    /// The stable quest id stored in the player attachment.
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// The display title.
    pub fn title(&self) -> &'static str {
        self.title
    }

    /// The one-line description shown when the quest starts.
    pub fn description(&self) -> &'static str {
        self.description
    }

    /// The reward text shown when the quest is claimed. P0 does not pay it.
    pub fn reward(&self) -> &'static str {
        self.reward
    }

    /// The progress a player must reach before completing the quest.
    pub fn target(&self) -> u32 {
        self.target
    }
}

/// The built-in P0 catalogue. No data pack, no file loading, no FTB data.
pub const QUEST_TABLE: [QuestDef; 3] = [
    QuestDef {
        id: "first_steps",
        title: "First Steps",
        description: "Take your first steps in Cogtopia and get your bearings.",
        reward: "50 Cogs",
        target: 1,
    },
    QuestDef {
        id: "team_player",
        title: "Team Player",
        description: "Join a team with /team join <name> and meet your neighbours.",
        reward: "150 Cogs",
        target: 1,
    },
    QuestDef {
        id: "power_on",
        title: "Power On",
        description: "Place three Power Grid connectors to start a network.",
        reward: "300 Cogs",
        target: 3,
    },
];

/// The catalogue entry named `id`, if the compiled table defines it.
pub fn quest_def(id: &str) -> Option<&'static QuestDef> {
    QUEST_TABLE.iter().find(|quest| quest.id == id)
}

/// One player's quest state, decoded from the saved attachment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestsState {
    active: BTreeSet<String>,
    completed: BTreeSet<String>,
    claimed: BTreeSet<String>,
    progress: BTreeMap<String, u32>,
}

impl QuestsState {
    /// The empty state, used as the attachment default.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The active quest ids, sorted.
    pub fn active(&self) -> &BTreeSet<String> {
        &self.active
    }

    /// The completed quest ids, sorted.
    pub fn completed(&self) -> &BTreeSet<String> {
        &self.completed
    }

    /// The claimed quest ids, sorted. Always a subset of [`Self::completed`].
    pub fn claimed(&self) -> &BTreeSet<String> {
        &self.claimed
    }

    /// The progress of every active and completed quest, keyed by id.
    pub fn progress(&self) -> &BTreeMap<String, u32> {
        &self.progress
    }

    /// The progress recorded for `id`; `0` when the quest never started.
    pub fn progress_of(&self, id: &str) -> u32 {
        self.progress.get(id).copied().unwrap_or(0)
    }

    /// Whether `id` is active.
    pub fn is_active(&self, id: &str) -> bool {
        self.active.contains(id)
    }

    /// Whether `id` is completed.
    pub fn is_completed(&self, id: &str) -> bool {
        self.completed.contains(id)
    }

    /// Whether `id` is both completed and claimed.
    pub fn is_claimed(&self, id: &str) -> bool {
        self.claimed.contains(id)
    }

    /// Start `id`, whose compiled target is `target`.
    ///
    /// Refuses an invalid id, an invalid target, an already active quest, a
    /// completed quest (P0 has no repeatable quests) and a player already
    /// holding [`MAX_ACTIVE`] active quests.
    pub fn start(&mut self, id: &str, target: u32) -> Result<(), String> {
        validate_id(id)?;
        validate_target(target)?;
        if self.completed.contains(id) {
            return Err(format!("{id} is already completed; it cannot be restarted"));
        }
        if self.active.contains(id) {
            return Err(format!("{id} is already active"));
        }
        if self.active.len() >= MAX_ACTIVE {
            return Err(format!(
                "you already hold {MAX_ACTIVE} active quests; complete one first"
            ));
        }
        self.active.insert(id.to_owned());
        self.progress.insert(id.to_owned(), 0);
        Ok(())
    }

    /// Set the progress of the active quest `id`, clamped to `0..=target`.
    /// Returns the value actually stored.
    ///
    /// Refuses an invalid id or target, a completed quest and a quest that was
    /// never started. This is the lab/testing hook behind `/quest progress`.
    pub fn set_progress(&mut self, id: &str, value: u32, target: u32) -> Result<u32, String> {
        validate_id(id)?;
        validate_target(target)?;
        if self.completed.contains(id) {
            return Err(format!("{id} is already completed"));
        }
        if !self.active.contains(id) {
            return Err(format!(
                "{id} is not active; start it with /quest start {id}"
            ));
        }
        let capped = value.min(target);
        self.progress.insert(id.to_owned(), capped);
        Ok(capped)
    }

    /// Complete the active quest `id`, whose compiled target is `target`.
    ///
    /// The quest leaves `active`, enters `completed` and its progress is set to
    /// the target. Refuses an unknown/never-started quest, an already completed
    /// quest, and a progress below the target.
    pub fn complete(&mut self, id: &str, target: u32) -> Result<u32, String> {
        validate_id(id)?;
        validate_target(target)?;
        if !self.active.contains(id) {
            if self.completed.contains(id) {
                return Err(format!("{id} is already completed"));
            }
            return Err(format!(
                "{id} is not active; start it with /quest start {id}"
            ));
        }
        let current = self.progress_of(id);
        if current < target {
            return Err(format!("{id} needs {target} progress, you have {current}"));
        }
        self.active.remove(id);
        self.completed.insert(id.to_owned());
        self.progress.insert(id.to_owned(), target);
        Ok(target)
    }

    /// Claim the reward text of the completed quest `id`.
    ///
    /// P0 only records the claim: no item is granted. Refuses a quest that is
    /// not completed and a claim made twice.
    pub fn claim(&mut self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        if !self.completed.contains(id) {
            return Err(format!("{id} is not completed; finish it before claiming"));
        }
        if self.claimed.contains(id) {
            return Err(format!("{id} is already claimed"));
        }
        self.claimed.insert(id.to_owned());
        Ok(())
    }

    /// Encode the payload in the documented schema. Every value this build
    /// constructs is already valid; [`Self::decode`] is the validating side.
    pub fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("active".into(), id_list(&self.active));
        nbt.insert("completed".into(), id_list(&self.completed));
        nbt.insert("claimed".into(), id_list(&self.claimed));

        let mut progress = Compound::new();
        for (id, value) in &self.progress {
            // Every value is at most MAX_PROGRESS (1_000_000), far below
            // i32::MAX, so this cast is lossless by construction.
            progress.insert(id.as_str().into(), Tag::Int(*value as i32));
        }
        nbt.insert("progress".into(), Tag::Compound(progress));
        nbt
    }

    /// Decode and validate a saved payload. Every failure is a readable
    /// message; no field is indexed before its type, length or content is
    /// checked, and this never panics.
    ///
    /// Consistency rules: `active` and `completed` are disjoint, `claimed` is
    /// a subset of `completed`, `progress` holds exactly one entry per active
    /// or completed quest, and a completed quest defined by the catalogue has
    /// progress equal to its target.
    pub fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = match field(nbt, "version") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err("version must be an int".to_owned()),
            None => return Err("missing version".to_owned()),
        };
        if version != SCHEMA_VERSION {
            return Err(format!("unsupported version {version}"));
        }

        let active = id_set(nbt, "active", MAX_ACTIVE)?;
        let completed = id_set(nbt, "completed", MAX_COMPLETED)?;
        let claimed = id_set(nbt, "claimed", MAX_COMPLETED)?;

        for id in &active {
            if completed.contains(id) {
                return Err(format!("{id} is both active and completed"));
            }
        }
        for id in &claimed {
            if !completed.contains(id) {
                return Err(format!("{id} is claimed but not completed"));
            }
        }

        let entries = match field(nbt, "progress") {
            Some(Tag::Compound(entries)) => entries,
            Some(_) => return Err("progress must be a compound".to_owned()),
            None => return Err("missing progress".to_owned()),
        };
        if entries.len() > MAX_ACTIVE + MAX_COMPLETED {
            return Err(format!(
                "progress holds {} entries; the P0 limit is {}",
                entries.len(),
                MAX_ACTIVE + MAX_COMPLETED
            ));
        }

        let mut progress = BTreeMap::new();
        for (key, value) in entries {
            let id = key
                .to_string()
                .map_err(|_| "progress contains a key that is not valid UTF-16".to_owned())?;
            validate_id(&id)?;
            let Tag::Int(raw) = value else {
                return Err(format!("the progress of {id} must be an int"));
            };
            if *raw < 0 {
                return Err(format!("the progress of {id} is negative"));
            }
            let value = *raw as u32;
            if value > MAX_PROGRESS {
                return Err(format!(
                    "the progress of {id} is {value}; the P0 limit is {MAX_PROGRESS}"
                ));
            }
            if let Some(def) = quest_def(&id) {
                if value > def.target {
                    return Err(format!(
                        "the progress of {id} is {value}, above its target {}",
                        def.target
                    ));
                }
                if completed.contains(&id) && value != def.target {
                    return Err(format!(
                        "completed quest {id} has progress {value}/{}",
                        def.target
                    ));
                }
            }
            progress.insert(id, value);
        }

        for id in active.iter().chain(completed.iter()) {
            if !progress.contains_key(id) {
                return Err(format!("{id} has no progress entry"));
            }
        }
        for id in progress.keys() {
            if !active.contains(id) && !completed.contains(id) {
                return Err(format!(
                    "progress lists {id}, which is neither active nor completed"
                ));
            }
        }

        Ok(Self {
            active,
            completed,
            claimed,
            progress,
        })
    }
}

/// The one attachment key of this mod. `copy_on_death` keeps quest progress
/// when the player respawns; `sync` is off because P0 has no client UI to feed.
static QUESTS: AttachmentType<QuestsState> = AttachmentType {
    namespace: "cogtopiaquests",
    name: ATTACHMENT_NAME,
    default: QuestsState::empty,
    codec: Some(AttachmentCodec {
        encode: encode_attachment,
        decode: decode_attachment,
    }),
    copy_on_death: true,
    sync: false,
};

fn encode_attachment(state: &QuestsState) -> Result<Compound, AttachmentError> {
    Ok(state.encode())
}

fn decode_attachment(nbt: &Compound) -> Result<QuestsState, AttachmentError> {
    QuestsState::decode(nbt).map_err(|_| AttachmentError::Decode)
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Every `/quest` usage is open to players (level 0). `/quest progress`
    /// is the lab/testing hook the workstream asked for; claiming still
    /// requires a completed quest, enforced by the state.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("quest list"));
        event.commands.push(Command::new("quest start <id:word>"));
        event
            .commands
            .push(Command::new("quest progress <id:word> <n:integer>"));
        event
            .commands
            .push(Command::new("quest complete <id:word>"));
        event.commands.push(Command::new("quest claim <id:word>"));
    }

    /// Execute an already parsed `/quest` usage. The server has checked the
    /// usage's permission level and parsed the arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("quest") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("list") => list_command(host, event),
            Some("start") => start_command(host, event),
            Some("progress") => progress_command(host, event),
            Some("complete") => complete_command(host, event),
            Some("claim") => claim_command(host, event),
            _ => Err(USAGE.to_owned()),
        };
        match outcome {
            Ok(lines) => {
                for line in lines {
                    if !line.is_empty() {
                        let _ = host.commands().feedback(Text::literal(line));
                    }
                }
            }
            Err(error) => {
                let _ = host
                    .commands()
                    .feedback(Text::literal(format!("quest: {error}")));
            }
        }
        Flow::Cancel
    }
}

/// `/quest list`: active with progress, completed with claim state, available.
fn list_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let state = load(host, Holder::Player(player.uuid()))?;
    Ok(list_lines(&state))
}

/// The lines of `/quest list`, in deterministic order.
fn list_lines(state: &QuestsState) -> Vec<String> {
    let available = QUEST_TABLE
        .iter()
        .filter(|def| !state.is_active(def.id()) && !state.is_completed(def.id()))
        .collect::<Vec<_>>();
    let mut lines = vec![format!(
        "quest: {} active, {} completed, {} available",
        state.active().len(),
        state.completed().len(),
        available.len()
    )];
    for id in state.active() {
        match quest_def(id) {
            Some(def) => lines.push(format!(
                "  active: {id} {}/{} - {}",
                state.progress_of(id),
                def.target(),
                def.title()
            )),
            None => lines.push(format!(
                "  active: {id} {}/? - unknown quest",
                state.progress_of(id)
            )),
        }
    }
    for id in state.completed() {
        let marker = if state.is_claimed(id) {
            "claimed"
        } else {
            "unclaimed"
        };
        match quest_def(id) {
            Some(def) => lines.push(format!("  completed ({marker}): {id} - {}", def.title())),
            None => lines.push(format!("  completed ({marker}): {id} - unknown quest")),
        }
    }
    if available.is_empty() {
        lines.push("  available: (none)".to_owned());
    } else {
        for def in available {
            lines.push(format!(
                "  available: {} (0/{}) - {}",
                def.id(),
                def.target(),
                def.title()
            ));
        }
    }
    lines
}

/// `/quest start <id>` for the executing player.
fn start_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let id = word_argument(event.command, "id")?;
    let def = quest_def(&id).ok_or_else(|| unknown_quest(&id))?;
    let holder = Holder::Player(player.uuid());
    let mut state = load(host, holder)?;
    state.start(def.id(), def.target())?;
    save(host, holder, &state)?;
    Ok(vec![format!(
        "quest: started {} - {} (0/{}). {}",
        def.id(),
        def.title(),
        def.target(),
        def.description()
    )])
}

/// `/quest progress <id> <n>` for the executing player, clamped to the target.
fn progress_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let id = word_argument(event.command, "id")?;
    let raw = integer_argument(event.command, "n")?;
    let def = quest_def(&id).ok_or_else(|| unknown_quest(&id))?;
    let requested = if raw <= 0 { 0 } else { raw as u32 };
    let holder = Holder::Player(player.uuid());
    let mut state = load(host, holder)?;
    let value = state.set_progress(def.id(), requested, def.target())?;
    save(host, holder, &state)?;
    let note = if raw < 0 || requested > def.target() {
        " (clamped)"
    } else {
        ""
    };
    Ok(vec![format!(
        "quest: {} progress {}/{}{note}",
        def.id(),
        value,
        def.target()
    )])
}

/// `/quest complete <id>` for the executing player.
fn complete_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let id = word_argument(event.command, "id")?;
    let def = quest_def(&id).ok_or_else(|| unknown_quest(&id))?;
    let holder = Holder::Player(player.uuid());
    let mut state = load(host, holder)?;
    let target = state.complete(def.id(), def.target())?;
    save(host, holder, &state)?;
    Ok(vec![format!(
        "quest: completed {} - {} ({target}/{target}); /quest claim {} to claim the reward",
        def.id(),
        def.title(),
        def.id()
    )])
}

/// `/quest claim <id>` for the executing player. Records the claim only.
fn claim_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let id = word_argument(event.command, "id")?;
    let def = quest_def(&id).ok_or_else(|| unknown_quest(&id))?;
    let holder = Holder::Player(player.uuid());
    let mut state = load(host, holder)?;
    state.claim(def.id())?;
    save(host, holder, &state)?;
    Ok(vec![format!(
        "quest: claimed {}; reward: {} (payout is not implemented yet)",
        def.id(),
        def.reward()
    )])
}

fn unknown_quest(id: &str) -> String {
    format!("unknown quest {id}; /quest list shows the catalogue")
}

/// The executing player, or a refusal for the console, a command block or a
/// function without a player source.
fn player_source(event: &RunModCommandEvent<'_>) -> Result<PlayerRef, String> {
    match event.source {
        CommandSource::Player { player, .. } => Ok(*player),
        _ => Err("run this as a player; quest progress is per player".to_owned()),
    }
}

/// Read `<id:word>` as text. The dispatcher delivers `word` as `String`.
fn word_argument(inv: &CommandInvocation, name: &str) -> Result<String, String> {
    match inv.argument(name) {
        Some(CommandArgumentValue::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("{name} must be a word")),
        None => Err(format!("missing argument <{name}>")),
    }
}

/// Read `<n:integer>` as a signed integer. The dispatcher delivers `integer`
/// as `Integer`.
fn integer_argument(inv: &CommandInvocation, name: &str) -> Result<i32, String> {
    match inv.argument(name) {
        Some(CommandArgumentValue::Integer(value)) => Ok(*value),
        Some(_) => Err(format!("{name} must be an integer")),
        None => Err(format!("missing argument <{name}>")),
    }
}

/// The player's saved quest state. An invalid saved payload is an error, not a
/// silent default: the command reports it and leaves the data untouched.
fn load(host: &mut dyn ServerHost, holder: Holder) -> Result<QuestsState, String> {
    QUESTS
        .get_existing(host.attachments(), holder)
        .map(|state| state.unwrap_or_default())
        .map_err(|error| format!("cannot read the saved quests: {error:?}"))
}

/// Persist the state through the attachment codec.
fn save(host: &mut dyn ServerHost, holder: Holder, state: &QuestsState) -> Result<(), String> {
    QUESTS
        .set(host.attachments(), holder, state.clone())
        .map_err(|error| format!("cannot save the quests: {error:?}"))
}

/// Validate a quest id: 1..=64 characters, lowercase ASCII letters, digits and
/// `_ - .`. The compiled catalogue uses the same rule.
fn validate_id(id: &str) -> Result<(), String> {
    let length = id.chars().count();
    if length == 0 {
        return Err("a quest id must not be empty".to_owned());
    }
    if length > MAX_ID_CHARS {
        return Err(format!("a quest id is at most {MAX_ID_CHARS} characters"));
    }
    if !id.chars().all(|character| {
        character.is_ascii_lowercase()
            || character.is_ascii_digit()
            || matches!(character, '_' | '-' | '.')
    }) {
        return Err(format!(
            "quest id {id:?} may only contain lowercase ASCII letters, digits and _ - ."
        ));
    }
    Ok(())
}

/// Validate a target: 1..=MAX_PROGRESS, so a stored value always fits the
/// signed `Int` payload and progress 0 means "not started".
fn validate_target(target: u32) -> Result<(), String> {
    if target == 0 {
        return Err("a quest target must be at least 1".to_owned());
    }
    if target > MAX_PROGRESS {
        return Err(format!("a quest target is at most {MAX_PROGRESS}"));
    }
    Ok(())
}

/// Encode a sorted id set as an NBT string list.
fn id_list(ids: &BTreeSet<String>) -> Tag {
    Tag::List(
        ids.iter()
            .map(|id| Tag::String(id.as_str().into()))
            .collect(),
    )
}

/// Read a bounded, duplicate-free, valid id list.
fn id_set(record: &Compound, what: &str, limit: usize) -> Result<BTreeSet<String>, String> {
    let raw = string_list(record, what)?;
    if raw.len() > limit {
        return Err(format!(
            "{what} holds {} entries; the P0 limit is {limit}",
            raw.len()
        ));
    }
    let mut set = BTreeSet::new();
    for id in raw {
        validate_id(&id)?;
        if !set.insert(id) {
            return Err(format!("{what} holds the same quest twice"));
        }
    }
    Ok(set)
}

fn string_list(record: &Compound, what: &str) -> Result<Vec<String>, String> {
    match field(record, what) {
        Some(Tag::List(items)) => {
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let Tag::String(value) = item else {
                    return Err(format!("{what} must hold strings"));
                };
                values.push(
                    value
                        .to_string()
                        .map_err(|_| format!("{what} holds a string that is not valid UTF-16"))?,
                );
            }
            Ok(values)
        }
        Some(_) => Err(format!("{what} must be a list")),
        None => Err(format!("missing {what}")),
    }
}

/// Read a compound entry without allocating a UTF-16 key per lookup.
fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests;
