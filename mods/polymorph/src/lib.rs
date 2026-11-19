//! `polymorph` P0: persistent per-player recipe choices.
//!
//! This mod owns one attachment key, `polymorph:recipe_choices`, on
//! [`Holder::Player`]. It stores a small, validated map from an output item id
//! to the recipe id a player picked for that output, plus the game time of the
//! last change. `/polymorph choose|list|clear` edits and prints that state.
//!
//! It deliberately does **not** match recipes, intercept a crafting screen or
//! draw a selection GUI: those need upstream APIs that do not exist yet (see
//! `README.md` and `docs/horizon-api-gaps.md`). The state is real and survives
//! a restart through the attachment codec; the crafting behaviour is not.
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, currently `1` |
//! | `choices` | `Compound<String -> String>` | output item id -> chosen recipe id |
//! | `updated_at` | `Long` | level game time of the last change; `0` if never changed |
//!
//! `Compound` is a `BTreeMap`, so the encoded choices are sorted by Java's
//! UTF-16 order. Every accepted id is lowercase ASCII, where UTF-16 order and
//! byte order agree, so the encoding is deterministic.
use std::collections::{BTreeMap, BTreeSet};

use mod_api::{
    AttachmentCodec, AttachmentError, AttachmentType, ClientHost, Command, CommandArgumentValue,
    CommandEvent, CommandInvocation, CommandSource, Compound, Flow, Holder, Hooks, Host, Identifier,
    PlayerRef, RegisterClientCommandsEvent, RegisterCommandsEvent, RunModCommandEvent, ServerHost,
    Tag, Text,
};

/// The attachment name, under the manifest-owned `polymorph` namespace.
const ATTACHMENT_NAME: &str = "recipe_choices";
/// NBT schema version written by this build.
const SCHEMA_VERSION: i32 = 1;
/// P0 bound for the number of choices a player may keep.
const MAX_CHOICES: usize = 256;
/// P0 bound for one output or recipe id, in Unicode scalar values.
const MAX_ID_CHARS: usize = 256;
/// The client-only stub command. It deliberately differs from the server
/// command name so it cannot shadow `/polymorph` in the chat box.
const CLIENT_COMMAND: &str = "polymorph-client";
/// What the client stub prints.
const CLIENT_HINT: &str =
    "polymorph: recipe choices live on the server; use /polymorph list there.";
/// The usage line shown for an unknown `/polymorph` subcommand.
const USAGE: &str = "usage: /polymorph choose <output_id> <recipe_id> | /polymorph list | /polymorph clear [<output_id>]";

/// One player's choices, decoded from the saved attachment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecipeChoices {
    choices: BTreeMap<String, String>,
    updated_at: i64,
}

impl RecipeChoices {
    /// The empty state, used as the attachment default.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The choices in deterministic output-id order.
    pub fn choices(&self) -> &BTreeMap<String, String> {
        &self.choices
    }

    /// The chosen recipe for `output`, if any.
    pub fn recipe_for(&self, output: &str) -> Option<&str> {
        self.choices.get(output).map(String::as_str)
    }

    /// The number of stored choices.
    pub fn len(&self) -> usize {
        self.choices.len()
    }

    /// Whether no choice is stored.
    pub fn is_empty(&self) -> bool {
        self.choices.is_empty()
    }

    /// The level game time of the last effective change; `0` before any.
    pub fn updated_at(&self) -> i64 {
        self.updated_at
    }

    /// Encode the payload in the documented schema. Every value this build
    /// constructs is already valid; [`Self::decode`] is the validating side.
    pub fn encode(&self) -> Compound {
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        let mut choices = Compound::new();
        for (output, recipe) in &self.choices {
            choices.insert(output.as_str().into(), Tag::String(recipe.as_str().into()));
        }
        nbt.insert("choices".into(), Tag::Compound(choices));
        nbt.insert("updated_at".into(), Tag::Long(self.updated_at));
        nbt
    }

    /// Decode and validate a saved payload. Every failure is a readable
    /// message; no field is indexed before its type, length or content is
    /// checked, and this never panics.
    pub fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = match field(nbt, "version") {
            Some(Tag::Int(value)) => *value,
            Some(_) => return Err("version must be an int".to_owned()),
            None => return Err("missing version".to_owned()),
        };
        if version != SCHEMA_VERSION {
            return Err(format!("unsupported version {version}"));
        }

        let entries = match field(nbt, "choices") {
            Some(Tag::Compound(entries)) => entries,
            Some(_) => return Err("choices must be a compound".to_owned()),
            None => return Err("missing choices".to_owned()),
        };
        if entries.len() > MAX_CHOICES {
            return Err(format!(
                "choices holds {} entries; the P0 limit is {MAX_CHOICES}",
                entries.len()
            ));
        }

        let mut choices = BTreeMap::new();
        for (key, value) in entries {
            let output = key
                .to_string()
                .map_err(|_| "choices contains a key that is not valid UTF-16".to_owned())?;
            check_id(&output, "output id")?;
            let Tag::String(recipe) = value else {
                return Err(format!("the recipe for {output} must be a string"));
            };
            let recipe = recipe
                .to_string()
                .map_err(|_| format!("the recipe for {output} is not valid UTF-16"))?;
            check_id(&recipe, "recipe id")?;
            choices.insert(output, recipe);
        }

        let updated_at = match field(nbt, "updated_at") {
            Some(Tag::Long(value)) => *value,
            Some(_) => return Err("updated_at must be a long".to_owned()),
            None => return Err("missing updated_at".to_owned()),
        };

        Ok(Self {
            choices,
            updated_at,
        })
    }

    /// Record `recipe` for `output`. Returns whether the state changed.
    ///
    /// `known_recipes` is the server's recipe id set when it can be read. With
    /// `Some`, an id absent from it is refused; with `None`, only the syntax,
    /// length and count bounds are checked. Re-selecting the same recipe is a
    /// no-op and does not move `updated_at`.
    pub fn choose(
        &mut self,
        output: &str,
        recipe: &str,
        now: i64,
        known_recipes: Option<&BTreeSet<String>>,
    ) -> Result<bool, String> {
        check_id(output, "output id")?;
        check_id(recipe, "recipe id")?;
        if let Some(known) = known_recipes {
            if !known.contains(recipe) {
                return Err(format!("unknown recipe {recipe}"));
            }
        }
        if self.choices.len() >= MAX_CHOICES && !self.choices.contains_key(output) {
            return Err(format!(
                "this player already holds {MAX_CHOICES} choices; clear one first"
            ));
        }
        if self.choices.get(output).is_some_and(|current| current == recipe) {
            return Ok(false);
        }
        self.choices.insert(output.to_owned(), recipe.to_owned());
        self.updated_at = now;
        Ok(true)
    }

    /// Remove one choice (`Some(output)`) or all of them (`None`). Returns the
    /// number removed. A removal that matches nothing does not move
    /// `updated_at`.
    pub fn clear(&mut self, output: Option<&str>, now: i64) -> Result<usize, String> {
        match output {
            Some(output) => {
                check_id(output, "output id")?;
                if self.choices.remove(output).is_some() {
                    self.updated_at = now;
                    Ok(1)
                } else {
                    Ok(0)
                }
            }
            None => {
                let removed = self.choices.len();
                if removed > 0 {
                    self.choices.clear();
                    self.updated_at = now;
                }
                Ok(removed)
            }
        }
    }

    /// A one-line summary, used by `/polymorph list` when the map is empty and
    /// by tests. Entries are in deterministic order.
    pub fn summary(&self) -> String {
        if self.choices.is_empty() {
            return "no recipe choices".to_owned();
        }
        let entries = self
            .choices
            .iter()
            .map(|(output, recipe)| format!("{output} -> {recipe}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{} recipe choice(s), updated at {}: {entries}",
            self.choices.len(),
            self.updated_at
        )
    }
}

/// The one attachment key of this mod. `copy_on_death` keeps the choices when
/// the player respawns; `sync` is off because P0 has no client UI to feed.
static CHOICES: AttachmentType<RecipeChoices> = AttachmentType {
    namespace: "polymorph",
    name: ATTACHMENT_NAME,
    default: RecipeChoices::empty,
    codec: Some(AttachmentCodec {
        encode: encode_attachment,
        decode: decode_attachment,
    }),
    copy_on_death: true,
    sync: false,
};

fn encode_attachment(choices: &RecipeChoices) -> Result<Compound, AttachmentError> {
    Ok(choices.encode())
}

fn decode_attachment(nbt: &Compound) -> Result<RecipeChoices, AttachmentError> {
    RecipeChoices::decode(nbt).map_err(|_| AttachmentError::Decode)
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// `/polymorph choose` and `clear` edit a player's own state, so they are
    /// open to everyone (level 0). Reading is open too.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new(
            "polymorph choose <output_id:id> <recipe_id:id>",
        ));
        event.commands.push(Command::new("polymorph list"));
        event.commands.push(Command::new("polymorph clear"));
        event
            .commands
            .push(Command::new("polymorph clear <output_id:id>"));
    }

    /// Execute an already parsed `/polymorph` usage. The server has checked
    /// permissions and resolved the id arguments before this runs.
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some("polymorph") {
            return Flow::Continue;
        }
        let outcome = match event.command.literals.get(1).map(String::as_str) {
            Some("choose") => choose_command(host, event),
            Some("list") => list_command(host, event),
            Some("clear") => clear_command(host, event),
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
                    .feedback(Text::literal(format!("polymorph: {error}")));
            }
        }
        Flow::Cancel
    }

    /// The client command stub: one client-only name so the stub cannot
    /// shadow the server command tree.
    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event.commands.push(Command::new(CLIENT_COMMAND));
    }

    /// Run the client stub, or leave the command to the server.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let Some(line) = client_stub_line(event.command) else {
            return Flow::Continue;
        };
        let _ = host.chat_line(Text::literal(line));
        Flow::Cancel
    }
}

/// `/polymorph choose <output_id> <recipe_id>` for the executing player.
fn choose_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let output = id_argument(event.command, "output_id")?;
    let recipe = id_argument(event.command, "recipe_id")?;

    // P0 keys on an item id, so an id the item registry does not know is
    // refused before any state is written.
    let identifier = Identifier::parse(&output)
        .map_err(|_| format!("output id {output:?} is not a valid identifier"))?;
    if host.item_key(&identifier).is_none() {
        return Err(format!("unknown output item {output}"));
    }

    let holder = Holder::Player(player.uuid());
    let known = known_recipes(host);
    let mut choices = load(host, holder)?;
    let changed = choices.choose(&output, &recipe, now(host, player), known.as_ref())?;
    if !changed {
        return Ok(vec![format!(
            "polymorph: {output} already uses {recipe}"
        )]);
    }
    save(host, holder, &choices)?;
    Ok(vec![format!(
        "polymorph: {output} now uses {recipe} ({} choice(s))",
        choices.len()
    )])
}

/// `/polymorph list` for the executing player, one line per choice.
fn list_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let choices = load(host, Holder::Player(player.uuid()))?;
    if choices.is_empty() {
        return Ok(vec!["polymorph: no recipe choices".to_owned()]);
    }
    let mut lines = vec![format!(
        "polymorph: {} recipe choice(s), updated at {}",
        choices.len(),
        choices.updated_at()
    )];
    for (output, recipe) in choices.choices() {
        lines.push(format!("  {output} -> {recipe}"));
    }
    Ok(lines)
}

/// `/polymorph clear [<output_id>]` for the executing player.
fn clear_command(
    host: &mut dyn ServerHost,
    event: &RunModCommandEvent<'_>,
) -> Result<Vec<String>, String> {
    let player = player_source(event)?;
    let output = if event.command.argument("output_id").is_some() {
        Some(id_argument(event.command, "output_id")?)
    } else {
        None
    };
    let holder = Holder::Player(player.uuid());
    let mut choices = load(host, holder)?;
    let removed = choices.clear(output.as_deref(), now(host, player))?;
    if removed == 0 {
        return Ok(vec![match output {
            Some(output) => format!("polymorph: no choice for {output}"),
            None => "polymorph: no recipe choices to clear".to_owned(),
        }]);
    }
    save(host, holder, &choices)?;
    Ok(vec![format!("polymorph: cleared {removed} choice(s)")])
}

/// The executing player, or a refusal for the console, a command block or a
/// function without a player source.
fn player_source(event: &RunModCommandEvent<'_>) -> Result<PlayerRef, String> {
    match event.source {
        CommandSource::Player { player, .. } => Ok(*player),
        _ => Err("run this as a player; recipe choices are per player".to_owned()),
    }
}

/// Read `<name:id>` as a canonical identifier. The dispatcher delivers `id`
/// as `Id`; accepting `String` keeps the parser usable when a host changes
/// that mapping.
fn id_argument(inv: &CommandInvocation, name: &str) -> Result<String, String> {
    let text = match inv.argument(name) {
        Some(CommandArgumentValue::Id(identifier)) => identifier.to_string(),
        Some(CommandArgumentValue::String(text)) => canonical_id(text, name)?,
        Some(_) => return Err(format!("{name} must be an identifier")),
        None => return Err(format!("missing identifier argument <{name}>")),
    };
    check_id(&text, name)?;
    Ok(text)
}

/// Canonicalise an id typed as text: the game defaults a bare path to
/// `minecraft:`, and the stored form is always namespaced and lowercase.
fn canonical_id(text: &str, what: &str) -> Result<String, String> {
    if text.chars().count() > MAX_ID_CHARS {
        return Err(format!("{what} is longer than {MAX_ID_CHARS} characters"));
    }
    let identifier = Identifier::parse(text)
        .map_err(|_| format!("{what} {text:?} is not a valid identifier"))?;
    let canonical = identifier.to_string();
    check_id(&canonical, what)?;
    Ok(canonical)
}

/// Validate an id already in canonical form: nonempty lowercase
/// `namespace:path` with at most [`MAX_ID_CHARS`] characters.
fn check_id(text: &str, what: &str) -> Result<(), String> {
    if text.is_empty() {
        return Err(format!("{what} must not be empty"));
    }
    if text.chars().count() > MAX_ID_CHARS {
        return Err(format!("{what} is longer than {MAX_ID_CHARS} characters"));
    }
    let Some((namespace, path)) = text.split_once(':') else {
        return Err(format!("{what} {text:?} must be namespace:path"));
    };
    if namespace.is_empty() || path.is_empty() {
        return Err(format!("{what} {text:?} must have a namespace and a path"));
    }
    if Identifier::parse_namespaced(text).is_none() {
        return Err(format!(
            "{what} {text:?} is not a valid lowercase namespace:path identifier"
        ));
    }
    Ok(())
}

/// The player's saved choices. An invalid saved payload is an error, not a
/// silent default: the command reports it and leaves the data untouched.
fn load(host: &mut dyn ServerHost, holder: Holder) -> Result<RecipeChoices, String> {
    CHOICES
        .get_existing(host.attachments(), holder)
        .map(|choices| choices.unwrap_or_default())
        .map_err(|error| format!("cannot read the saved recipe choices: {error:?}"))
}

/// Persist the choices through the attachment codec.
fn save(host: &mut dyn ServerHost, holder: Holder, choices: &RecipeChoices) -> Result<(), String> {
    CHOICES
        .set(host.attachments(), holder, choices.clone())
        .map_err(|error| format!("cannot save the recipe choices: {error:?}"))
}

/// The crafting recipe ids the server currently has. P0 only needs the
/// crafting table's recipes: they are the ones a conflict can come from.
///
/// The `testing` fake host has no recipe table, so the unit-test build reads a
/// thread-local set instead; `cargo horizon-mod check` compiles the real path
/// against the exact pinned SDK.
#[cfg(not(test))]
fn known_recipes(host: &dyn Host) -> Option<BTreeSet<String>> {
    let recipes = host.recipes_of_type("minecraft:crafting");
    if recipes.is_empty() {
        // No table yet (or a pack with no crafting recipe): do not call every
        // syntactically valid id unknown.
        return None;
    }
    Some(recipes.iter().map(|recipe| recipe.id.clone()).collect())
}

#[cfg(test)]
thread_local! {
    static TEST_RECIPES: std::cell::RefCell<Option<BTreeSet<String>>> =
        const { std::cell::RefCell::new(None) };
    static TEST_NOW: std::cell::Cell<i64> = const { std::cell::Cell::new(42) };
}

#[cfg(test)]
fn known_recipes(_: &dyn Host) -> Option<BTreeSet<String>> {
    TEST_RECIPES.with(|recipes| recipes.borrow().clone())
}

/// The level game time of the last change. The fake host has no level clock,
/// so the unit-test build uses a settable logical time.
#[cfg(not(test))]
fn now(host: &dyn Host, player: PlayerRef) -> i64 {
    player
        .level(host)
        .and_then(|level| level.game_time(host))
        .unwrap_or(0)
}

#[cfg(test)]
fn now(_: &dyn Host, _: PlayerRef) -> i64 {
    TEST_NOW.with(|now| now.get())
}

/// The client stub's decision as a pure function, so it is testable without a
/// client backend.
fn client_stub_line(command: &str) -> Option<&'static str> {
    let command = command.trim();
    (command == CLIENT_COMMAND).then_some(CLIENT_HINT)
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
    use mod_api::{Attachments, CommandArgument, DimensionKey, PermissionLevel};

    fn invocation(literals: &[&str], arguments: Vec<CommandArgument>) -> CommandInvocation {
        CommandInvocation::new(
            literals.iter().map(|word| (*word).to_owned()).collect(),
            arguments,
            DimensionKey::OVERWORLD,
            [0.0, 64.0, 0.0],
        )
    }

    fn id_arg(name: &str, value: &str) -> CommandArgument {
        CommandArgument::new(
            name.to_owned(),
            CommandArgumentValue::Id(Identifier::parse(value).expect("valid test id")),
        )
    }

    fn text_arg(name: &str, value: &str) -> CommandArgument {
        CommandArgument::new(
            name.to_owned(),
            CommandArgumentValue::String(value.to_owned()),
        )
    }

    fn choices_from(pairs: &[(&str, &str)], updated_at: i64) -> RecipeChoices {
        let mut choices = RecipeChoices::default();
        for (output, recipe) in pairs {
            assert!(
                choices
                    .choose(output, recipe, updated_at, None)
                    .expect("valid fixture choice")
            );
        }
        choices
    }

    fn set_test_now(now: i64) {
        TEST_NOW.with(|clock| clock.set(now));
    }

    fn set_known_recipes(ids: &[&str]) {
        TEST_RECIPES.with(|recipes| {
            *recipes.borrow_mut() = Some(ids.iter().map(|id| (*id).to_owned()).collect());
        });
    }

    fn clear_known_recipes() {
        TEST_RECIPES.with(|recipes| *recipes.borrow_mut() = None);
    }

    /// A store with one map per holder, as the game keeps them. `FakeHost`
    /// deliberately answers every holder from one map, which cannot show
    /// per-player isolation.
    #[derive(Default)]
    struct PerHolderStore {
        maps: std::collections::HashMap<Holder, Attachments>,
    }

    impl mod_api::AttachmentHost for PerHolderStore {
        fn attachments(
            &mut self,
            holder: Holder,
            _access: mod_api::AttachmentAccess,
        ) -> Result<&mut Attachments, AttachmentError> {
            Ok(self.maps.entry(holder).or_default())
        }
    }

    thread_local! {
        static FIXTURE_ITEMS: std::cell::OnceCell<()> = const { std::cell::OnceCell::new() };
    }

    fn ensure_fixture_items() {
        FIXTURE_ITEMS.with(|items| {
            items.get_or_init(|| {
                let mut host = FakeHost::new();
                let ids = ["minecraft:stone", "minecraft:oak_planks"]
                    .into_iter()
                    .map(|id| Identifier::parse(id).expect("valid fixture id"));
                host.registries
                    .resolve_items(ids)
                    .expect("fixture items resolve");
            });
        });
    }

    fn player_host(uuid: u128, entity: u32) -> (FakeHost, PlayerRef) {
        ensure_fixture_items();
        let mut host = FakeHost::new();
        host.join(uuid, entity);
        let player = host.player(uuid).expect("joined player");
        (host, player)
    }

    fn run(host: &mut FakeHost, source: &CommandSource, command: &CommandInvocation) -> Flow {
        let mut event = RunModCommandEvent {
            source,
            command,
            cancelled: false,
        };
        Mod.run_mod_command(host, &mut event)
    }

    fn all_feedback(host: &FakeHost) -> String {
        host.commands
            .feedback
            .iter()
            .map(|text| format!("{text:?}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn default_encodes_the_documented_empty_schema() {
        let choices = RecipeChoices::default();
        assert!(choices.is_empty());
        assert_eq!(choices.len(), 0);
        assert_eq!(choices.updated_at(), 0);
        assert_eq!(choices.summary(), "no recipe choices");

        let nbt = choices.encode();
        assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
        assert_eq!(field(&nbt, "updated_at"), Some(&Tag::Long(0)));
        assert_eq!(
            field(&nbt, "choices"),
            Some(&Tag::Compound(Compound::new()))
        );
        assert_eq!(RecipeChoices::decode(&nbt), Ok(choices));
    }

    #[test]
    fn choose_records_a_choice_and_bumps_updated_at() {
        let mut choices = RecipeChoices::default();
        assert!(
            choices
                .choose("minecraft:stone", "minecraft:stone_from_cobblestone", 7, None)
                .expect("valid choice")
        );
        assert_eq!(choices.len(), 1);
        assert_eq!(
            choices.recipe_for("minecraft:stone"),
            Some("minecraft:stone_from_cobblestone")
        );
        assert_eq!(choices.updated_at(), 7);

        // The same choice is a no-op and does not move the timestamp.
        assert!(
            !choices
                .choose("minecraft:stone", "minecraft:stone_from_cobblestone", 9, None)
                .expect("same choice")
        );
        assert_eq!(choices.updated_at(), 7);

        assert!(
            choices
                .choose("minecraft:stone", "minecraft:stone_from_deepslate", 11, None)
                .expect("changed recipe")
        );
        assert_eq!(choices.updated_at(), 11);
        assert_eq!(choices.summary().matches("minecraft:stone ->").count(), 1);
    }

    #[test]
    fn list_summary_is_deterministic_and_sorted() {
        let choices = choices_from(
            &[
                ("minecraft:z_item", "minecraft:z_recipe"),
                ("minecraft:a_item", "minecraft:a_recipe"),
                ("minecraft:m_item", "minecraft:m_recipe"),
            ],
            5,
        );
        assert_eq!(choices.choices().keys().cloned().collect::<Vec<_>>(), [
            "minecraft:a_item".to_owned(),
            "minecraft:m_item".to_owned(),
            "minecraft:z_item".to_owned(),
        ]);
        assert_eq!(
            choices.summary(),
            "3 recipe choice(s), updated at 5: minecraft:a_item -> minecraft:a_recipe, \
             minecraft:m_item -> minecraft:m_recipe, minecraft:z_item -> minecraft:z_recipe"
        );

        let nbt = choices.encode();
        let Some(Tag::Compound(entries)) = field(&nbt, "choices") else {
            panic!("choices must encode as a compound");
        };
        let encoded_keys = entries
            .keys()
            .map(|key| key.to_string().expect("fixture key is UTF-16"))
            .collect::<Vec<_>>();
        assert_eq!(encoded_keys, [
            "minecraft:a_item".to_owned(),
            "minecraft:m_item".to_owned(),
            "minecraft:z_item".to_owned(),
        ]);
    }

    #[test]
    fn clear_removes_one_or_all_choices() {
        let mut choices = choices_from(
            &[
                ("minecraft:a_item", "minecraft:a_recipe"),
                ("minecraft:b_item", "minecraft:b_recipe"),
            ],
            5,
        );
        assert_eq!(choices.clear(Some("minecraft:a_item"), 6), Ok(1));
        assert_eq!(choices.updated_at(), 6);
        assert_eq!(choices.clear(Some("minecraft:a_item"), 7), Ok(0));
        assert_eq!(choices.updated_at(), 6, "a miss must not move the timestamp");
        assert_eq!(choices.clear(None, 8), Ok(1));
        assert_eq!(choices.updated_at(), 8);
        assert_eq!(choices.clear(None, 9), Ok(0));
        assert_eq!(choices.updated_at(), 8);
        assert!(choices.is_empty());
        assert!(choices.clear(Some("minecraft:bad id"), 10).is_err());
    }

    #[test]
    fn invalid_ids_are_refused() {
        let mut choices = RecipeChoices::default();
        for bad in [
            "",
            "minecraft:",
            ":stone",
            "Stone",
            "minecraft:stone ",
            "minecraft/stone",
            "minecraft:stone:extra",
            "minecraft:stöne",
        ] {
            assert!(
                choices.choose(bad, "minecraft:stone_from_cobblestone", 1, None).is_err(),
                "output {bad:?} should be refused"
            );
            assert!(
                choices.choose("minecraft:stone", bad, 1, None).is_err(),
                "recipe {bad:?} should be refused"
            );
        }
        assert!(choices.is_empty());
        assert_eq!(choices.updated_at(), 0);
    }

    #[test]
    fn oversized_ids_are_refused() {
        let long = format!("minecraft:{}", "a".repeat(MAX_ID_CHARS));
        assert!(long.chars().count() > MAX_ID_CHARS);

        let mut choices = RecipeChoices::default();
        let output_error = choices
            .choose(&long, "minecraft:stone_from_cobblestone", 1, None)
            .expect_err("oversized output");
        assert!(output_error.contains("longer than"));
        let recipe_error = choices
            .choose("minecraft:stone", &long, 1, None)
            .expect_err("oversized recipe");
        assert!(recipe_error.contains("longer than"));
        assert!(choices.is_empty());
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let choices = choices_from(
            &[
                ("minecraft:oak_planks", "minecraft:oak_planks_from_logs"),
                ("minecraft:stick", "minecraft:stick_from_planks"),
                ("minecraft:stone", "minecraft:stone_from_cobblestone"),
            ],
            123,
        );
        let nbt = choices.encode();
        assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
        assert_eq!(field(&nbt, "updated_at"), Some(&Tag::Long(123)));
        assert_eq!(RecipeChoices::decode(&nbt), Ok(choices));
    }

    #[test]
    fn decode_refuses_invalid_entries() {
        let valid = choices_from(
            &[("minecraft:stone", "minecraft:stone_from_cobblestone")],
            3,
        )
        .encode();

        let mut future = valid.clone();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(RecipeChoices::decode(&future).is_err());

        assert!(RecipeChoices::decode(&Compound::new()).is_err());

        let mut wrong_choices = valid.clone();
        wrong_choices.insert("choices".into(), Tag::List(Vec::new()));
        assert!(RecipeChoices::decode(&wrong_choices).is_err());

        let mut wrong_value = valid.clone();
        let mut entries = Compound::new();
        entries.insert("minecraft:stone".into(), Tag::Int(1));
        wrong_value.insert("choices".into(), Tag::Compound(entries));
        assert!(RecipeChoices::decode(&wrong_value).is_err());

        let mut bad_key = valid.clone();
        let mut entries = Compound::new();
        entries.insert("Stone".into(), Tag::String("minecraft:r".into()));
        bad_key.insert("choices".into(), Tag::Compound(entries));
        assert!(RecipeChoices::decode(&bad_key).is_err());

        let mut bad_recipe = valid.clone();
        let mut entries = Compound::new();
        entries.insert("minecraft:stone".into(), Tag::String("Stone".into()));
        bad_recipe.insert("choices".into(), Tag::Compound(entries));
        assert!(RecipeChoices::decode(&bad_recipe).is_err());

        let mut too_many = valid.clone();
        let mut entries = Compound::new();
        for index in 0..=MAX_CHOICES {
            let key = format!("minecraft:item_{index}");
            entries.insert(key.as_str().into(), Tag::String("minecraft:recipe".into()));
        }
        too_many.insert("choices".into(), Tag::Compound(entries));
        assert!(RecipeChoices::decode(&too_many).is_err());

        let mut wrong_time = valid.clone();
        wrong_time.insert("updated_at".into(), Tag::Int(1));
        assert!(RecipeChoices::decode(&wrong_time).is_err());

        let mut missing_time = valid;
        missing_time.retain(|key, _| !matches!(key.to_string(), Ok(name) if name == "updated_at"));
        assert!(RecipeChoices::decode(&missing_time).is_err());
    }

    #[test]
    fn two_player_holders_keep_separate_choices() {
        let mut host = FakeHost::new();
        host.join(1, 100);
        host.join(2, 101);
        let alice = host.player(1).expect("alice is online");
        let bob = host.player(2).expect("bob is online");
        assert_ne!(alice.uuid(), bob.uuid());

        // A store with one map per holder, as the game keeps them. The two
        // FakeHost players provide real UUIDs; the store proves the key.
        let mut store = PerHolderStore::default();
        let alice_choices = choices_from(
            &[("minecraft:oak_planks", "minecraft:oak_planks_from_logs")],
            10,
        );
        let bob_choices = choices_from(
            &[("minecraft:oak_planks", "minecraft:oak_planks_from_bamboo")],
            20,
        );
        CHOICES
            .set(
                &mut store,
                Holder::Player(alice.uuid()),
                alice_choices.clone(),
            )
            .expect("alice saves");
        CHOICES
            .set(&mut store, Holder::Player(bob.uuid()), bob_choices.clone())
            .expect("bob saves");

        let alice_read = CHOICES
            .get(&mut store, Holder::Player(alice.uuid()))
            .expect("alice reads");
        let bob_read = CHOICES
            .get(&mut store, Holder::Player(bob.uuid()))
            .expect("bob reads");
        assert_eq!(alice_read, alice_choices);
        assert_eq!(bob_read, bob_choices);
        assert_eq!(
            alice_read.recipe_for("minecraft:oak_planks"),
            Some("minecraft:oak_planks_from_logs")
        );
        assert_eq!(
            bob_read.recipe_for("minecraft:oak_planks"),
            Some("minecraft:oak_planks_from_bamboo")
        );
        assert!(
            CHOICES
                .get_existing(&mut store, Holder::Level)
                .expect("level reads")
                .is_none(),
            "a player choice must not leak into another holder"
        );
    }

    #[test]
    fn player_command_choose_list_clear() {
        let (mut host, player) = player_host(3, 102);
        set_test_now(42);
        set_known_recipes(&["minecraft:oak_planks_from_logs"]);
        let source = CommandSource::Player {
            player,
            permission: PermissionLevel::All,
        };
        let holder = Holder::Player(player.uuid());

        let choose = invocation(
            &["polymorph", "choose"],
            vec![
                id_arg("output_id", "minecraft:oak_planks"),
                id_arg("recipe_id", "minecraft:oak_planks_from_logs"),
            ],
        );
        assert_eq!(run(&mut host, &source, &choose), Flow::Cancel);
        assert!(all_feedback(&host).contains("now uses"));
        let saved = CHOICES
            .get_existing(&mut host.attachments, holder)
            .expect("saved choices decode")
            .expect("choices are present");
        assert_eq!(
            saved.recipe_for("minecraft:oak_planks"),
            Some("minecraft:oak_planks_from_logs")
        );
        assert_eq!(saved.updated_at(), 42);

        let list = invocation(&["polymorph", "list"], vec![]);
        assert_eq!(run(&mut host, &source, &list), Flow::Cancel);
        assert!(all_feedback(&host)
            .contains("minecraft:oak_planks -> minecraft:oak_planks_from_logs"));

        let clear = invocation(
            &["polymorph", "clear"],
            vec![id_arg("output_id", "minecraft:oak_planks")],
        );
        assert_eq!(run(&mut host, &source, &clear), Flow::Cancel);
        assert!(all_feedback(&host).contains("cleared 1"));
        let saved = CHOICES
            .get_existing(&mut host.attachments, holder)
            .expect("cleared choices decode")
            .expect("the attachment is still present");
        assert!(saved.is_empty());

        assert_eq!(run(&mut host, &source, &choose), Flow::Cancel);
        let clear_all = invocation(&["polymorph", "clear"], vec![]);
        assert_eq!(run(&mut host, &source, &clear_all), Flow::Cancel);
        assert!(all_feedback(&host).contains("cleared 1"));
        let saved = CHOICES
            .get_existing(&mut host.attachments, holder)
            .expect("cleared choices decode")
            .expect("the attachment is still present");
        assert!(saved.is_empty());
    }

    #[test]
    fn commands_refuse_console_and_unknown_ids() {
        let (mut host, player) = player_host(4, 103);
        set_test_now(50);
        let source = CommandSource::Player {
            player,
            permission: PermissionLevel::All,
        };
        let console = CommandSource::Console {
            permission: PermissionLevel::All,
        };
        let choose = invocation(
            &["polymorph", "choose"],
            vec![
                id_arg("output_id", "minecraft:oak_planks"),
                id_arg("recipe_id", "minecraft:oak_planks_from_logs"),
            ],
        );

        assert_eq!(run(&mut host, &console, &choose), Flow::Cancel);
        assert!(all_feedback(&host).contains("run this as a player"));

        clear_known_recipes();
        let unknown_output = invocation(
            &["polymorph", "choose"],
            vec![
                id_arg("output_id", "minecraft:not_an_item"),
                id_arg("recipe_id", "minecraft:anything"),
            ],
        );
        assert_eq!(run(&mut host, &source, &unknown_output), Flow::Cancel);
        assert!(all_feedback(&host).contains("unknown output item"));

        set_known_recipes(&["minecraft:oak_planks_from_logs"]);
        let unknown_recipe = invocation(
            &["polymorph", "choose"],
            vec![
                id_arg("output_id", "minecraft:oak_planks"),
                id_arg("recipe_id", "polymorph:missing_recipe"),
            ],
        );
        assert_eq!(run(&mut host, &source, &unknown_recipe), Flow::Cancel);
        assert!(all_feedback(&host).contains("unknown recipe"));

        let bad_text = invocation(
            &["polymorph", "choose"],
            vec![
                text_arg("output_id", "Stone"),
                id_arg("recipe_id", "minecraft:oak_planks_from_logs"),
            ],
        );
        assert_eq!(run(&mut host, &source, &bad_text), Flow::Cancel);
        assert!(all_feedback(&host).contains("not a valid identifier"));

        let list_empty = invocation(&["polymorph", "list"], vec![]);
        assert_eq!(run(&mut host, &source, &list_empty), Flow::Cancel);
        assert!(all_feedback(&host).contains("no recipe choices"));

        assert!(
            CHOICES
                .get_existing(&mut host.attachments, Holder::Player(player.uuid()))
                .expect("read")
                .is_none(),
            "no refused command may write state"
        );
    }

    #[test]
    fn client_stub_is_registered_and_only_takes_its_own_command() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        let mut event = RegisterClientCommandsEvent {
            commands: &mut commands,
        };
        Mod.register_client_commands(&mut host, &mut event);
        assert_eq!(commands, vec![Command::new(CLIENT_COMMAND)]);

        assert_eq!(client_stub_line("polymorph-client"), Some(CLIENT_HINT));
        assert_eq!(client_stub_line("  polymorph-client  "), Some(CLIENT_HINT));
        assert_eq!(client_stub_line("polymorph list"), None);
        assert_eq!(client_stub_line("polymorphc"), None);
    }
}
