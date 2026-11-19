use super::*;
use std::collections::HashMap;

use mod_api::prelude::PlayersHost;
use mod_api::testing::FakeHost;
use mod_api::{
    AttachmentAccess, AttachmentHost, Attachments, CommandArgument, DimensionKey, PermissionLevel,
};

fn invocation(literals: &[&str], arguments: Vec<CommandArgument>) -> CommandInvocation {
    CommandInvocation::new(
        literals.iter().map(|word| (*word).to_owned()).collect(),
        arguments,
        DimensionKey::OVERWORLD,
        [0.0, 64.0, 0.0],
    )
}

fn word_arg(name: &str, value: &str) -> CommandArgument {
    CommandArgument::new(
        name.to_owned(),
        CommandArgumentValue::String(value.to_owned()),
    )
}

fn int_arg(name: &str, value: i32) -> CommandArgument {
    CommandArgument::new(name.to_owned(), CommandArgumentValue::Integer(value))
}

fn player_source(player: PlayerRef) -> CommandSource {
    CommandSource::Player {
        player,
        permission: PermissionLevel::All,
    }
}

fn run(host: &mut FakeHost, source: &CommandSource, command: &CommandInvocation) -> Flow {
    let mut event = RunModCommandEvent {
        source,
        command,
        cancelled: false,
    };
    Mod.run_mod_command(host, &mut event)
}

fn feedback_from(host: &FakeHost, start: usize) -> String {
    host.commands.feedback[start..]
        .iter()
        .map(|text| format!("{text:?}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn player_host(uuid: u128, entity: u32) -> (FakeHost, PlayerRef) {
    let mut host = FakeHost::new();
    host.join(uuid, entity);
    let player = host.player(uuid).expect("joined player is online");
    (host, player)
}

fn saved(host: &mut FakeHost, holder: Holder) -> QuestsState {
    QUESTS
        .get_existing(&mut host.attachments, holder)
        .expect("saved quests decode")
        .expect("quests are present")
}

/// A store with one map per holder, as the game keeps them. `FakeHost`
/// deliberately answers every holder from one map, which cannot show
/// per-player isolation.
#[derive(Default)]
struct PerHolderStore {
    maps: HashMap<Holder, Attachments>,
}

impl AttachmentHost for PerHolderStore {
    fn attachments(
        &mut self,
        holder: Holder,
        _access: AttachmentAccess,
    ) -> Result<&mut Attachments, AttachmentError> {
        Ok(self.maps.entry(holder).or_default())
    }
}

fn progress_entry(nbt: &Compound, id: &str) -> Option<i32> {
    let Some(Tag::Compound(entries)) = field(nbt, "progress") else {
        return None;
    };
    entries
        .iter()
        .find(|(key, _)| key.to_string().ok().as_deref() == Some(id))
        .and_then(|(_, value)| match value {
            Tag::Int(value) => Some(*value),
            _ => None,
        })
}

#[test]
fn default_encodes_the_documented_empty_schema() {
    let state = QuestsState::default();
    assert!(state.active().is_empty());
    assert!(state.completed().is_empty());
    assert!(state.claimed().is_empty());
    assert!(state.progress().is_empty());
    assert_eq!(state.progress_of("first_steps"), 0);

    let nbt = state.encode();
    assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
    assert_eq!(field(&nbt, "active"), Some(&Tag::List(Vec::new())));
    assert_eq!(field(&nbt, "completed"), Some(&Tag::List(Vec::new())));
    assert_eq!(field(&nbt, "claimed"), Some(&Tag::List(Vec::new())));
    assert_eq!(
        field(&nbt, "progress"),
        Some(&Tag::Compound(Compound::new()))
    );
    assert_eq!(QuestsState::decode(&nbt), Ok(state));
}

#[test]
fn quest_table_is_consistent() {
    assert_eq!(QUEST_TABLE.len(), 3);
    let mut ids = BTreeSet::new();
    for def in &QUEST_TABLE {
        validate_id(def.id()).expect("table id is valid");
        validate_target(def.target()).expect("table target is valid");
        assert!(!def.title().is_empty());
        assert!(!def.description().is_empty());
        assert!(!def.reward().is_empty());
        assert!(
            ids.insert(def.id()),
            "quest id {} is defined twice",
            def.id()
        );
    }
    assert_eq!(quest_def("first_steps").map(QuestDef::target), Some(1));
    assert_eq!(quest_def("team_player").map(QuestDef::target), Some(1));
    assert_eq!(quest_def("power_on").map(QuestDef::target), Some(3));
    assert!(quest_def("not_a_quest").is_none());
}

#[test]
fn start_refuses_duplicates_and_completed_quests() {
    let mut state = QuestsState::default();
    state
        .start("first_steps", 1)
        .expect("first start is accepted");
    assert!(state.is_active("first_steps"));
    assert_eq!(state.progress_of("first_steps"), 0);

    let duplicate = state
        .start("first_steps", 1)
        .expect_err("a second start is refused");
    assert!(duplicate.contains("already active"));
    assert_eq!(state.active().len(), 1);

    state
        .set_progress("first_steps", 1, 1)
        .expect("reach the target");
    state.complete("first_steps", 1).expect("complete");
    assert!(state.is_completed("first_steps"));
    assert!(!state.is_active("first_steps"));

    let restart = state
        .start("first_steps", 1)
        .expect_err("a completed quest cannot restart");
    assert!(restart.contains("already completed"));
    assert!(state.active().is_empty());

    assert!(
        state.start("Power_On", 3).is_err(),
        "uppercase ids are refused"
    );
    assert!(state.start("power_on", 0).is_err(), "target 0 is refused");
}

#[test]
fn progress_is_clamped_to_the_target() {
    let mut state = QuestsState::default();
    state.start("power_on", 3).expect("start power_on");

    assert_eq!(
        state.set_progress("power_on", 2, 3).expect("mid progress"),
        2
    );
    assert_eq!(state.progress_of("power_on"), 2);
    assert_eq!(
        state
            .set_progress("power_on", 9, 3)
            .expect("over the target"),
        3,
        "a value above the target is clamped"
    );
    assert_eq!(state.progress_of("power_on"), 3);
    assert_eq!(
        state.set_progress("power_on", 0, 3).expect("reset to zero"),
        0
    );
    assert_eq!(state.progress_of("power_on"), 0);

    let error = state
        .set_progress("team_player", 1, 1)
        .expect_err("a quest that was never started has no progress");
    assert!(error.contains("not active"));

    state
        .set_progress("power_on", 3, 3)
        .expect("reach the target");
    state.complete("power_on", 3).expect("complete power_on");
    let error = state
        .set_progress("power_on", 0, 3)
        .expect_err("a completed quest no longer accepts progress");
    assert!(error.contains("already completed"));
}

#[test]
fn complete_requires_the_target() {
    let mut state = QuestsState::default();
    state.start("power_on", 3).expect("start");

    let early = state
        .complete("power_on", 3)
        .expect_err("0/3 cannot complete");
    assert!(early.contains("needs 3 progress, you have 0"));
    assert!(state.is_active("power_on"));

    state
        .set_progress("power_on", 3, 3)
        .expect("reach the target");
    assert_eq!(state.complete("power_on", 3), Ok(3));
    assert_eq!(state.progress_of("power_on"), 3);
    assert!(state.completed().contains("power_on"));

    assert!(
        state.complete("first_steps", 1).is_err(),
        "a quest that never started cannot complete"
    );
}

#[test]
fn claim_requires_completion_and_is_once_only() {
    let mut state = QuestsState::default();
    state.start("first_steps", 1).expect("start");

    let early = state
        .claim("first_steps")
        .expect_err("an active quest cannot be claimed");
    assert!(early.contains("not completed"));

    state
        .set_progress("first_steps", 1, 1)
        .expect("reach the target");
    state.complete("first_steps", 1).expect("complete");
    state.claim("first_steps").expect("first claim is accepted");
    assert!(state.is_claimed("first_steps"));

    let twice = state.claim("first_steps").expect_err("claim twice");
    assert!(twice.contains("already claimed"));
    assert_eq!(state.claimed().len(), 1);
    assert!(
        state.claim("team_player").is_err(),
        "a quest that never completed cannot be claimed"
    );
}

#[test]
fn nbt_round_trip_keeps_every_field() {
    let mut state = QuestsState::default();
    state.start("power_on", 3).expect("start power_on");
    state
        .set_progress("power_on", 2, 3)
        .expect("power_on progress");
    state.start("first_steps", 1).expect("start first_steps");
    state
        .set_progress("first_steps", 1, 1)
        .expect("first_steps progress");
    state.complete("first_steps", 1).expect("complete");
    state.claim("first_steps").expect("claim");

    let nbt = state.encode();
    assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
    assert_eq!(progress_entry(&nbt, "power_on"), Some(2));
    assert_eq!(progress_entry(&nbt, "first_steps"), Some(1));

    let Some(Tag::List(active)) = field(&nbt, "active") else {
        panic!("active must encode as a list");
    };
    assert_eq!(active.len(), 1);
    assert_eq!(QuestsState::decode(&nbt), Ok(state));
}

#[test]
fn decode_refuses_inconsistent_payloads() {
    let mut state = QuestsState::default();
    state.start("first_steps", 1).expect("start");
    state.set_progress("first_steps", 1, 1).expect("progress");
    state.complete("first_steps", 1).expect("complete");
    state.claim("first_steps").expect("claim");
    let valid = state.encode();

    let mut future = valid.clone();
    future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
    assert!(QuestsState::decode(&future).is_err());

    assert!(QuestsState::decode(&Compound::new()).is_err());

    let mut wrong_active = valid.clone();
    wrong_active.insert("active".into(), Tag::String("first_steps".into()));
    assert!(QuestsState::decode(&wrong_active).is_err());

    let mut overlap = valid.clone();
    overlap.insert(
        "active".into(),
        Tag::List(vec![Tag::String("first_steps".into())]),
    );
    let error = QuestsState::decode(&overlap).expect_err("active and completed overlap");
    assert!(error.contains("both active and completed"));

    let mut unclaimed = valid.clone();
    unclaimed.insert(
        "claimed".into(),
        Tag::List(vec![
            Tag::String("first_steps".into()),
            Tag::String("team_player".into()),
        ]),
    );
    let error = QuestsState::decode(&unclaimed).expect_err("claimed without completed");
    assert!(error.contains("claimed but not completed"));

    let mut missing_progress = valid.clone();
    missing_progress.insert("progress".into(), Tag::Compound(Compound::new()));
    let error = QuestsState::decode(&missing_progress).expect_err("missing progress entry");
    assert!(error.contains("no progress entry"));

    let mut unlisted = valid.clone();
    let mut entries = Compound::new();
    entries.insert("first_steps".into(), Tag::Int(1));
    entries.insert("team_player".into(), Tag::Int(1));
    unlisted.insert("progress".into(), Tag::Compound(entries));
    let error = QuestsState::decode(&unlisted).expect_err("progress for an unlisted quest");
    assert!(error.contains("neither active nor completed"));

    let mut wrong_progress = valid.clone();
    let mut entries = Compound::new();
    entries.insert("first_steps".into(), Tag::Int(0));
    wrong_progress.insert("progress".into(), Tag::Compound(entries));
    let error = QuestsState::decode(&wrong_progress).expect_err("completed with 0 progress");
    assert!(error.contains("has progress 0/1"));

    let mut above_target = valid.clone();
    let mut entries = Compound::new();
    entries.insert("first_steps".into(), Tag::Int(9));
    above_target.insert("progress".into(), Tag::Compound(entries));
    let error = QuestsState::decode(&above_target).expect_err("progress above target");
    assert!(error.contains("above its target"));

    let mut negative = valid.clone();
    let mut entries = Compound::new();
    entries.insert("first_steps".into(), Tag::Int(-1));
    negative.insert("progress".into(), Tag::Compound(entries));
    assert!(QuestsState::decode(&negative).is_err());

    let mut too_many = valid.clone();
    let mut ids = Vec::new();
    let mut entries = Compound::new();
    for index in 0..=MAX_ACTIVE {
        let id = format!("q{index}");
        ids.push(Tag::String(id.as_str().into()));
        entries.insert(id.as_str().into(), Tag::Int(0));
    }
    too_many.insert("active".into(), Tag::List(ids));
    too_many.insert("completed".into(), Tag::List(Vec::new()));
    too_many.insert("claimed".into(), Tag::List(Vec::new()));
    too_many.insert("progress".into(), Tag::Compound(entries));
    let error = QuestsState::decode(&too_many).expect_err("257 active quests");
    assert!(error.contains("P0 limit is 256"));
}

#[test]
fn two_player_holders_keep_separate_quests() {
    let mut host = FakeHost::new();
    host.join(1, 100);
    host.join(2, 101);
    let alice = host.player(1).expect("alice is online");
    let bob = host.player(2).expect("bob is online");
    assert_ne!(alice.uuid(), bob.uuid());

    let mut store = PerHolderStore::default();
    let mut alice_state = QuestsState::default();
    alice_state.start("first_steps", 1).expect("alice starts");
    let mut bob_state = QuestsState::default();
    bob_state.start("power_on", 3).expect("bob starts");
    bob_state
        .set_progress("power_on", 2, 3)
        .expect("bob progresses");

    QUESTS
        .set(
            &mut store,
            Holder::Player(alice.uuid()),
            alice_state.clone(),
        )
        .expect("alice saves");
    QUESTS
        .set(&mut store, Holder::Player(bob.uuid()), bob_state.clone())
        .expect("bob saves");

    let alice_read = QUESTS
        .get(&mut store, Holder::Player(alice.uuid()))
        .expect("alice reads");
    let bob_read = QUESTS
        .get(&mut store, Holder::Player(bob.uuid()))
        .expect("bob reads");
    assert_eq!(alice_read, alice_state);
    assert_eq!(bob_read, bob_state);
    assert!(alice_read.is_active("first_steps"));
    assert!(!alice_read.is_active("power_on"));
    assert_eq!(bob_read.progress_of("power_on"), 2);
    assert!(
        QUESTS
            .get_existing(&mut store, Holder::Level)
            .expect("level reads")
            .is_none(),
        "a player quest state must not leak into another holder"
    );
}

#[test]
fn the_active_limit_is_enforced() {
    let mut state = QuestsState::default();
    for index in 0..MAX_ACTIVE {
        state
            .start(&format!("q{index}"), 1)
            .expect("quest below the limit");
    }
    assert_eq!(state.active().len(), MAX_ACTIVE);

    let error = state
        .start("overflow", 1)
        .expect_err("the 257th active quest is refused");
    assert!(error.contains("256 active quests"));
    assert!(!state.is_active("overflow"));

    state.set_progress("q0", 1, 1).expect("reach the target");
    state.complete("q0", 1).expect("complete one");
    state
        .start("overflow", 1)
        .expect("a freed slot accepts a new quest");
    assert_eq!(state.active().len(), MAX_ACTIVE);
}

#[test]
fn ids_are_bounded() {
    let mut state = QuestsState::default();
    let long = "a".repeat(MAX_ID_CHARS + 1);
    assert!(state.start("", 1).is_err());
    assert!(state.start(&long, 1).is_err());
    assert!(state.start("Bad Id", 1).is_err());
    assert!(state.start("bad/id", 1).is_err());
    assert!(state.start("bad:id", 1).is_err());
    assert!(state.start("first_steps", MAX_PROGRESS + 1).is_err());
    assert!(state.active().is_empty());

    let max = "a".repeat(MAX_ID_CHARS);
    state.start(&max, 1).expect("64 characters are accepted");
    assert_eq!(state.active().len(), 1);
}

#[test]
fn commands_start_progress_complete_claim() {
    let (mut host, player) = player_host(3, 102);
    let source = player_source(player);
    let holder = Holder::Player(player.uuid());

    let mut mark = host.commands.feedback.len();
    let start = invocation(&["quest", "start"], vec![word_arg("id", "first_steps")]);
    assert_eq!(run(&mut host, &source, &start), Flow::Cancel);
    let text = feedback_from(&host, mark);
    assert!(text.contains("started first_steps"));
    assert!(text.contains("0/1"));
    let saved_state = saved(&mut host, holder);
    assert!(saved_state.is_active("first_steps"));

    mark = host.commands.feedback.len();
    let progress = invocation(
        &["quest", "progress"],
        vec![word_arg("id", "first_steps"), int_arg("n", 4)],
    );
    assert_eq!(run(&mut host, &source, &progress), Flow::Cancel);
    let text = feedback_from(&host, mark);
    assert!(text.contains("progress 1/1"));
    assert!(text.contains("clamped"));

    mark = host.commands.feedback.len();
    let complete = invocation(&["quest", "complete"], vec![word_arg("id", "first_steps")]);
    assert_eq!(run(&mut host, &source, &complete), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("completed first_steps"));
    let saved_state = saved(&mut host, holder);
    assert!(saved_state.is_completed("first_steps"));
    assert!(!saved_state.is_active("first_steps"));

    mark = host.commands.feedback.len();
    let claim = invocation(&["quest", "claim"], vec![word_arg("id", "first_steps")]);
    assert_eq!(run(&mut host, &source, &claim), Flow::Cancel);
    let text = feedback_from(&host, mark);
    assert!(text.contains("claimed first_steps"));
    assert!(text.contains("50 Cogs"));
    assert!(text.contains("not implemented"));
    let saved_state = saved(&mut host, holder);
    assert!(saved_state.is_claimed("first_steps"));

    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &claim), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("already claimed"));

    let mut other = player_host(4, 103);
    assert!(
        QUESTS
            .get_existing(&mut other.0.attachments, Holder::Player(other.1.uuid()))
            .expect("read")
            .is_none(),
        "another player's commands must not write this state"
    );
}

#[test]
fn commands_refuse_console_unknown_and_out_of_order() {
    let (mut host, player) = player_host(5, 104);
    let source = player_source(player);
    let console = CommandSource::Console {
        permission: PermissionLevel::All,
    };

    let list = invocation(&["quest", "list"], vec![]);
    let start = invocation(&["quest", "start"], vec![word_arg("id", "first_steps")]);
    let claim = invocation(&["quest", "claim"], vec![word_arg("id", "first_steps")]);

    let mut mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &console, &start), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("run this as a player"));
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &console, &list), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("run this as a player"));
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &claim), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("not completed"));

    mark = host.commands.feedback.len();
    let unknown = invocation(&["quest", "start"], vec![word_arg("id", "not_a_quest")]);
    assert_eq!(run(&mut host, &source, &unknown), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("unknown quest"));
    assert!(
        QUESTS
            .get_existing(&mut host.attachments, Holder::Player(player.uuid()))
            .expect("read")
            .is_none(),
        "a refused command must not write state"
    );

    assert_eq!(run(&mut host, &source, &start), Flow::Cancel);
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &start), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("already active"));

    let early = invocation(&["quest", "complete"], vec![word_arg("id", "first_steps")]);
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &early), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("needs 1 progress"));

    let wrong_type = invocation(
        &["quest", "progress"],
        vec![word_arg("id", "first_steps"), word_arg("n", "many")],
    );
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &wrong_type), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("n must be an integer"));

    let missing = invocation(&["quest", "start"], vec![]);
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &missing), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("missing argument <id>"));

    let unknown_subcommand = invocation(&["quest", "teleport"], vec![]);
    mark = host.commands.feedback.len();
    assert_eq!(run(&mut host, &source, &unknown_subcommand), Flow::Cancel);
    assert!(feedback_from(&host, mark).contains("usage: /quest"));
}

#[test]
fn progress_command_clamps_negative_and_keeps_the_active_quest() {
    let (mut host, player) = player_host(6, 105);
    let source = player_source(player);
    let holder = Holder::Player(player.uuid());

    let start = invocation(&["quest", "start"], vec![word_arg("id", "power_on")]);
    assert_eq!(run(&mut host, &source, &start), Flow::Cancel);

    let mark = host.commands.feedback.len();
    let negative = invocation(
        &["quest", "progress"],
        vec![word_arg("id", "power_on"), int_arg("n", -5)],
    );
    assert_eq!(run(&mut host, &source, &negative), Flow::Cancel);
    let text = feedback_from(&host, mark);
    assert!(text.contains("progress 0/3"));
    assert!(text.contains("clamped"));
    assert_eq!(saved(&mut host, holder).progress_of("power_on"), 0);

    let three = invocation(
        &["quest", "progress"],
        vec![word_arg("id", "power_on"), int_arg("n", 3)],
    );
    assert_eq!(run(&mut host, &source, &three), Flow::Cancel);
    assert_eq!(saved(&mut host, holder).progress_of("power_on"), 3);
    assert!(saved(&mut host, holder).is_active("power_on"));
}

#[test]
fn list_shows_active_completed_and_available() {
    let mut state = QuestsState::default();
    state.start("power_on", 3).expect("start power_on");
    state
        .set_progress("power_on", 2, 3)
        .expect("power_on progress");
    state.start("first_steps", 1).expect("start first_steps");
    state
        .set_progress("first_steps", 1, 1)
        .expect("first_steps progress");
    state.complete("first_steps", 1).expect("complete");
    state.claim("first_steps").expect("claim");

    let lines = list_lines(&state);
    assert_eq!(lines[0], "quest: 1 active, 1 completed, 1 available");
    assert!(
        lines.contains(&"  active: power_on 2/3 - Power On".to_owned()),
        "active line: {lines:?}"
    );
    assert!(
        lines.contains(&"  completed (claimed): first_steps - First Steps".to_owned()),
        "completed line: {lines:?}"
    );
    assert!(
        lines.contains(&"  available: team_player (0/1) - Team Player".to_owned()),
        "available line: {lines:?}"
    );

    let empty = list_lines(&QuestsState::default());
    assert_eq!(empty[0], "quest: 0 active, 0 completed, 3 available");
    assert!(!all_lines(&empty).contains("unknown quest"));

    let mut claimed = QuestsState::default();
    claimed.start("first_steps", 1).expect("start");
    claimed.set_progress("first_steps", 1, 1).expect("progress");
    claimed.complete("first_steps", 1).expect("complete");
    let lines = list_lines(&claimed);
    assert!(lines.contains(&"  completed (unclaimed): first_steps - First Steps".to_owned()));
    assert!(
        lines.contains(&"  available: team_player (0/1) - Team Player".to_owned()),
        "team_player is still available: {lines:?}"
    );
}

fn all_lines(lines: &[String]) -> String {
    lines.join("\n")
}

#[test]
fn command_tree_registers_five_level_zero_usages() {
    let mut host = FakeHost::new();
    let mut commands = Vec::new();
    {
        let mut event = RegisterCommandsEvent {
            commands: &mut commands,
        };
        Mod.register_commands(&mut host, &mut event);
    }
    assert_eq!(commands.len(), 5);
    for command in &commands {
        assert_eq!(command.level, 0);
    }
    let usages = commands
        .iter()
        .map(|command| command.usage.as_str())
        .collect::<Vec<_>>();
    assert!(usages.contains(&"quest list"));
    assert!(usages.contains(&"quest start <id:word>"));
    assert!(usages.contains(&"quest progress <id:word> <n:integer>"));
    assert!(usages.contains(&"quest complete <id:word>"));
    assert!(usages.contains(&"quest claim <id:word>"));
}
