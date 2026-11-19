use super::*;
use mod_api::prelude::PlayersHost;
use mod_api::testing::FakeHost;
use mod_api::{CommandArgument, DimensionKey};

const ALICE: u128 = 1;
const BOB: u128 = 2;
const CAROL: u128 = 3;

/// The chunk every fixture claims: block (8, 70, -8) is chunk (0, -1).
const FIXTURE_POS: [f64; 3] = [8.0, 70.0, -8.0];
const FIXTURE_KEY: &str = "minecraft:overworld:0:-1";

fn u(value: u128) -> String {
    format_uuid(value)
}

fn chunk(dimension: &str, x: i32, z: i32) -> ChunkKey {
    match ChunkKey::new(dimension, x, z) {
        Ok(key) => key,
        Err(error) => panic!("invalid fixture chunk key: {error}"),
    }
}

fn record(owner: &str, owner_name: &str, team: &str, at: i64, label: &str) -> Compound {
    let mut record = Compound::new();
    record.insert("owner_uuid".into(), Tag::String(owner.into()));
    record.insert("owner_name".into(), Tag::String(owner_name.into()));
    record.insert("team_name".into(), Tag::String(team.into()));
    record.insert("created_at".into(), Tag::Long(at));
    record.insert("name".into(), Tag::String(label.into()));
    record
}

fn invocation(literals: &[&str], arguments: Vec<CommandArgument>) -> CommandInvocation {
    CommandInvocation::new(
        literals.iter().map(|word| (*word).to_owned()).collect(),
        arguments,
        DimensionKey::OVERWORLD,
        FIXTURE_POS,
    )
}

fn invocation_at(
    literals: &[&str],
    arguments: Vec<CommandArgument>,
    position: [f64; 3],
) -> CommandInvocation {
    CommandInvocation::new(
        literals.iter().map(|word| (*word).to_owned()).collect(),
        arguments,
        DimensionKey::OVERWORLD,
        position,
    )
}

fn word_arg(name: &str, value: &str) -> CommandArgument {
    CommandArgument::new(
        name.to_owned(),
        CommandArgumentValue::String(value.to_owned()),
    )
}

fn integer_arg(name: &str, value: i32) -> CommandArgument {
    CommandArgument::new(name.to_owned(), CommandArgumentValue::Integer(value))
}

fn player_arg(name: &str, player: PlayerRef) -> CommandArgument {
    CommandArgument::new(name.to_owned(), CommandArgumentValue::Player(player))
}

fn player_source(player: PlayerRef) -> CommandSource {
    CommandSource::Player {
        player,
        permission: PermissionLevel::All,
    }
}

fn console_source(permission: PermissionLevel) -> CommandSource {
    CommandSource::Console { permission }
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

fn player_host(uuid: u128, entity: u32, name: &str) -> (FakeHost, PlayerRef) {
    let mut host = FakeHost::new();
    host.join(uuid, entity).name = name.to_owned();
    let player = host.player(uuid).expect("joined player is online");
    (host, player)
}

fn saved(host: &mut FakeHost) -> ClaimsState {
    CLAIMS
        .get_existing(&mut host.attachments, Holder::Level)
        .expect("saved claims decode")
        .expect("claims are present")
}

fn set_dimension(dimension: Option<&str>) {
    TEST_DIMENSION.with(|current| {
        *current.borrow_mut() = dimension.map(str::to_owned);
    });
}

fn set_test_now(now: i64) {
    TEST_NOW.with(|clock| clock.set(now));
}

#[test]
fn chunk_key_parses_and_formats_canonical_text() {
    let parsed = ChunkKey::parse("minecraft:overworld:3:-2").expect("valid key");
    assert_eq!(parsed.dimension(), "minecraft:overworld");
    assert_eq!(parsed.x(), 3);
    assert_eq!(parsed.z(), -2);
    assert_eq!(parsed.to_string(), "minecraft:overworld:3:-2");

    let nested = ChunkKey::parse("mypack:deep/dim:0:0").expect("namespaced dimension");
    assert_eq!(nested.dimension(), "mypack:deep/dim");
    assert_eq!(nested.to_string(), "mypack:deep/dim:0:0");

    // -1 >> 4 is -1: negative blocks floor into the previous chunk.
    let from_block = ChunkKey::from_block("minecraft:overworld", [-1, 70, 17])
        .expect("block position inside the border");
    assert_eq!((from_block.x(), from_block.z()), (-1, 1));
    assert_eq!(from_block.to_string(), "minecraft:overworld:-1:1");

    let edge = ChunkKey::new("minecraft:the_nether", MAX_CHUNK_COORD, -MAX_CHUNK_COORD)
        .expect("world border edge");
    assert_eq!(edge.to_string(), "minecraft:the_nether:1875000:-1875000");
}

#[test]
fn chunk_key_refuses_invalid_text() {
    for text in [
        "",
        "0:0",
        "minecraft:overworld:0",
        "Minecraft:overworld:0:0",
        "minecraft:over world:0:0",
        "minecraft::0:0",
        "minecraft:overworld:+1:0",
        "minecraft:overworld:01:0",
        "minecraft:overworld:0:00",
        "minecraft:overworld:-0:0",
        "minecraft:overworld:0x:0",
        "minecraft:overworld:1875001:0",
        "minecraft:overworld:0:-1875001",
        "minecraft:overworld:99999999999:0",
    ] {
        assert!(
            ChunkKey::parse(text).is_err(),
            "{text:?} must not parse as a chunk key"
        );
    }

    assert!(
        ChunkKey::new("minecraft:overworld", MAX_CHUNK_COORD + 1, 0).is_err(),
        "a chunk beyond the world border is refused"
    );
    assert!(
        ChunkKey::new("Overworld", 0, 0).is_err(),
        "a dimension outside namespace:path is refused"
    );
}

#[test]
fn claim_records_owner_and_refuses_a_duplicate() {
    let mut state = ClaimsState::default();
    assert!(state.is_empty());
    let key = chunk("minecraft:overworld", 4, -7);
    let claim = state
        .claim_chunk(&key, &u(ALICE), "Alice", "", "base", 11)
        .expect("first claim");

    assert_eq!(claim.owner_uuid(), u(ALICE));
    assert_eq!(claim.owner_name(), "Alice");
    assert_eq!(claim.team_name(), "");
    assert_eq!(claim.created_at(), 11);
    assert_eq!(claim.name(), "base");
    assert!(claim.is_owned_by(&u(ALICE)));
    assert!(!claim.is_owned_by(&u(BOB)));
    assert_eq!(state.len(), 1);
    assert_eq!(state.claim(&key), Some(&claim));

    let error = state
        .claim_chunk(&key, &u(BOB), "Bob", "", "", 12)
        .expect_err("the chunk already has an owner");
    assert!(error.contains("already claimed by Alice"));
    assert_eq!(state.len(), 1, "a refused claim writes nothing");

    assert!(
        state
            .claim_chunk(
                &chunk("minecraft:the_nether", 0, 0),
                "not-a-uuid",
                "Bob",
                "",
                "",
                1
            )
            .is_err(),
        "a malformed owner UUID is refused"
    );
    assert!(
        state
            .claim_chunk(
                &chunk("minecraft:the_nether", 0, 0),
                &u(BOB),
                "Bob",
                "",
                "two words",
                1
            )
            .is_err(),
        "a label outside the allowed characters is refused"
    );
    assert!(
        state
            .claim_chunk(
                &chunk("minecraft:the_nether", 0, 0),
                &u(BOB),
                "Bob",
                "has space",
                "",
                1
            )
            .is_err(),
        "an invalid team snapshot is refused"
    );
}

#[test]
fn unclaim_requires_the_owner_or_the_same_team() {
    let mut state = ClaimsState::default();
    let personal = chunk("minecraft:overworld", 0, 0);
    let team_claim = chunk("minecraft:overworld", 1, 0);
    state
        .claim_chunk(&personal, &u(ALICE), "Alice", "", "", 1)
        .expect("personal claim");
    state
        .claim_chunk(&team_claim, &u(ALICE), "Alice", "Builders", "", 2)
        .expect("team claim");

    let error = state
        .unclaim(&personal, &u(BOB), None)
        .expect_err("an outsider cannot unclaim");
    assert!(error.contains("belongs to Alice"));
    assert!(
        state.unclaim(&personal, &u(BOB), Some("Builders")).is_err(),
        "a personal claim ignores a team name"
    );
    assert!(
        state
            .unclaim(&team_claim, &u(BOB), Some("Raiders"))
            .is_err(),
        "another team cannot unclaim"
    );

    let removed = state
        .unclaim(&team_claim, &u(BOB), Some("builders"))
        .expect("a team member may unclaim, ignoring ASCII case");
    assert_eq!(removed.team_name(), "Builders");
    assert_eq!(state.len(), 1);

    let removed = state
        .unclaim(&personal, &u(ALICE), None)
        .expect("the owner may unclaim");
    assert_eq!(removed.owner_uuid(), u(ALICE));
    assert!(state.is_empty());

    assert!(
        state.unclaim(&personal, &u(ALICE), None).is_err(),
        "unclaiming twice is refused"
    );
}

#[test]
fn claim_limit_is_enforced() {
    let mut state = ClaimsState::default();
    for index in 0..MAX_CLAIMS {
        let key = chunk("minecraft:overworld", index as i32, 0);
        state
            .claim_chunk(&key, &u(ALICE), "Alice", "", "", 1)
            .expect("claim below the limit");
    }
    assert_eq!(state.len(), MAX_CLAIMS);

    let overflow = chunk("minecraft:overworld", MAX_CLAIMS as i32, 0);
    let error = state
        .claim_chunk(&overflow, &u(BOB), "Bob", "", "", 1)
        .expect_err("the 1025th claim is refused");
    assert!(error.contains("1024"));
    assert_eq!(state.len(), MAX_CLAIMS);
    assert!(state.claim_by_text(&overflow.to_string()).is_none());
}

#[test]
fn nbt_round_trip_keeps_every_field_and_order() {
    let mut state = ClaimsState::default();
    state
        .claim_chunk(
            &chunk("minecraft:overworld", 2, 3),
            &u(CAROL),
            "Carol",
            "",
            "farm",
            10,
        )
        .expect("first claim");
    state
        .claim_chunk(
            &chunk("minecraft:the_nether", -1, 0),
            &u(ALICE),
            "Alice",
            "Builders",
            "",
            20,
        )
        .expect("second claim");
    state
        .claim_chunk(
            &chunk("minecraft:overworld", 0, -5),
            &u(BOB),
            "Bob",
            "",
            "mine",
            30,
        )
        .expect("third claim");

    let nbt = state.encode();
    assert_eq!(field(&nbt, "version"), Some(&Tag::Int(SCHEMA_VERSION)));
    assert_eq!(ClaimsState::decode(&nbt), Ok(state.clone()));
    assert_eq!(state.encode(), nbt, "encoding is deterministic");

    let Some(Tag::Compound(claims)) = field(&nbt, "claims") else {
        panic!("claims must encode as a compound");
    };
    let keys = claims
        .keys()
        .map(|key| key.to_string().expect("ASCII key"))
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        vec![
            "minecraft:overworld:0:-5".to_owned(),
            "minecraft:overworld:2:3".to_owned(),
            "minecraft:the_nether:-1:0".to_owned(),
        ],
        "the compound is sorted by key"
    );

    let Some(Tag::Compound(nether)) = field(claims, "minecraft:the_nether:-1:0") else {
        panic!("the nether record");
    };
    let Some(Tag::String(owner)) = field(nether, "owner_uuid") else {
        panic!("owner_uuid");
    };
    assert_eq!(owner.to_string().expect("ASCII owner"), u(ALICE));
    let Some(Tag::String(team)) = field(nether, "team_name") else {
        panic!("team_name");
    };
    assert_eq!(team.to_string().expect("ASCII team"), "Builders");
    let Some(Tag::Long(created_at)) = field(nether, "created_at") else {
        panic!("created_at");
    };
    assert_eq!(*created_at, 20);
    let Some(Tag::String(name)) = field(nether, "name") else {
        panic!("name");
    };
    assert_eq!(name.to_string().expect("ASCII label"), "");
}

#[test]
fn decode_refuses_invalid_payloads() {
    let mut valid_state = ClaimsState::default();
    valid_state
        .claim_chunk(
            &chunk("minecraft:overworld", 0, 0),
            &u(ALICE),
            "Alice",
            "",
            "base",
            5,
        )
        .expect("fixture claim");
    let valid = valid_state.encode();

    let mut future = valid.clone();
    future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
    assert!(ClaimsState::decode(&future).is_err());

    let mut wrong_version = valid.clone();
    wrong_version.insert("version".into(), Tag::String("1".into()));
    assert!(ClaimsState::decode(&wrong_version).is_err());

    assert!(ClaimsState::decode(&Compound::new()).is_err());

    let mut missing_claims = valid.clone();
    missing_claims.retain(|key, _| !matches!(key.to_string(), Ok(name) if name == "claims"));
    assert!(ClaimsState::decode(&missing_claims).is_err());

    let mut wrong_claims = valid.clone();
    wrong_claims.insert("claims".into(), Tag::List(Vec::new()));
    assert!(ClaimsState::decode(&wrong_claims).is_err());

    for bad_key in [
        "garbage",
        "minecraft:overworld:01:0",
        "Minecraft:overworld:0:0",
        "minecraft:overworld:0",
        "minecraft:overworld:1875001:0",
    ] {
        let mut payload = Compound::new();
        payload.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        let mut claims = Compound::new();
        claims.insert(
            bad_key.into(),
            Tag::Compound(record(&u(1), "Alice", "", 1, "")),
        );
        payload.insert("claims".into(), Tag::Compound(claims));
        assert!(
            ClaimsState::decode(&payload).is_err(),
            "key {bad_key:?} must be refused"
        );
    }

    for bad_record in [
        record("not-a-uuid", "Alice", "", 1, ""),
        record(&u(1), "", "", 1, ""),
        record(&u(1), "Alice", "bad team", 1, ""),
        record(&u(1), "Alice", "", -1, ""),
        record(&u(1), "Alice", "", 1, "bad label"),
        record(&u(1), "Alice", "", 1, &"x".repeat(MAX_CLAIM_NAME_CHARS + 1)),
    ] {
        let mut payload = Compound::new();
        payload.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        let mut claims = Compound::new();
        claims.insert("minecraft:overworld:0:0".into(), Tag::Compound(bad_record));
        payload.insert("claims".into(), Tag::Compound(claims));
        assert!(
            ClaimsState::decode(&payload).is_err(),
            "an invalid claim record must be refused"
        );
    }

    let mut too_many = Compound::new();
    for index in 0..MAX_CLAIMS + 1 {
        too_many.insert(
            format!("minecraft:overworld:{index}:0").as_str().into(),
            Tag::Compound(record(&u(1), "Alice", "", 1, "")),
        );
    }
    let mut payload = Compound::new();
    payload.insert("version".into(), Tag::Int(SCHEMA_VERSION));
    payload.insert("claims".into(), Tag::Compound(too_many));
    let error = ClaimsState::decode(&payload).expect_err("the payload is over the limit");
    assert!(error.contains("1024"));
}

#[test]
fn claims_of_filters_owner_and_team_in_key_order() {
    let mut state = ClaimsState::default();
    state
        .claim_chunk(
            &chunk("minecraft:overworld", 1, 0),
            &u(ALICE),
            "Alice",
            "",
            "",
            1,
        )
        .expect("alice claim");
    state
        .claim_chunk(
            &chunk("minecraft:overworld", -1, 0),
            &u(ALICE),
            "Alice",
            "",
            "",
            1,
        )
        .expect("alice claim");
    state
        .claim_chunk(
            &chunk("minecraft:overworld", 0, 0),
            &u(BOB),
            "Bob",
            "Builders",
            "",
            1,
        )
        .expect("bob claim");

    let alice = state
        .claims_of(&u(ALICE), None)
        .into_iter()
        .map(|(key, _)| key.to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        alice,
        vec![
            "minecraft:overworld:-1:0".to_owned(),
            "minecraft:overworld:1:0".to_owned(),
        ]
    );

    let team = state
        .claims_of(&u(CAROL), Some("builders"))
        .into_iter()
        .map(|(key, _)| key.to_owned())
        .collect::<Vec<_>>();
    assert_eq!(team, vec!["minecraft:overworld:0:0".to_owned()]);

    // A claim matching both the UUID and the team is listed once.
    let both = state.claims_of(&u(BOB), Some("Builders"));
    assert_eq!(both.len(), 1);
    assert!(state.claims_of(&u(CAROL), None).is_empty());
}

#[test]
fn transfer_is_owner_only_and_refuses_self() {
    let mut state = ClaimsState::default();
    let claimed = chunk("minecraft:overworld", 0, 0);
    state
        .claim_chunk(&claimed, &u(ALICE), "Alice", "", "base", 1)
        .expect("fixture claim");

    assert!(
        state
            .transfer(&claimed, &u(BOB), &u(CAROL), "Carol")
            .is_err(),
        "a non-owner cannot transfer"
    );
    assert!(
        state
            .transfer(&claimed, &u(ALICE), &u(ALICE), "Alice")
            .is_err(),
        "transferring to the current owner is refused"
    );
    state
        .transfer(&claimed, &u(ALICE), &u(BOB), "Bob")
        .expect("the owner transfers the claim");

    let claim = state.claim(&claimed).expect("the claim remains");
    assert_eq!(claim.owner_uuid(), u(BOB));
    assert_eq!(claim.owner_name(), "Bob");
    assert_eq!(claim.created_at(), 1, "transfer keeps the creation time");
    assert_eq!(claim.name(), "base", "transfer keeps the label");

    assert!(
        state
            .transfer(
                &chunk("minecraft:overworld", 9, 9),
                &u(BOB),
                &u(CAROL),
                "Carol"
            )
            .is_err(),
        "an unclaimed chunk cannot be transferred"
    );
}

#[test]
fn command_claim_info_and_unclaim_cycle() {
    let (mut host, alice) = player_host(ALICE, 100, "Alice");
    set_test_now(77);
    let alice_source = player_source(alice);

    let start = host.commands.feedback.len();
    assert_eq!(
        run(
            &mut host,
            &alice_source,
            &invocation(&["claim", "here"], vec![word_arg("name", "base")])
        ),
        Flow::Cancel
    );
    assert!(feedback_from(&host, start).contains(&format!("claimed {FIXTURE_KEY}")));

    let state = saved(&mut host);
    let claim = state
        .claim_by_text(FIXTURE_KEY)
        .expect("the fixture chunk is claimed");
    assert_eq!(claim.owner_uuid(), u(ALICE));
    assert_eq!(claim.owner_name(), "Alice");
    assert_eq!(claim.name(), "base");
    assert_eq!(claim.created_at(), 77);

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &alice_source,
        &invocation(
            &["claim", "info"],
            vec![integer_arg("x", 0), integer_arg("z", -1)],
        ),
    );
    let info = feedback_from(&host, start);
    assert!(info.contains(&format!("{FIXTURE_KEY} is owned by Alice")));
    assert!(info.contains("name: base"));

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &alice_source,
        &invocation(&["claim", "unclaim"], Vec::new()),
    );
    assert!(feedback_from(&host, start).contains(&format!("released {FIXTURE_KEY}")));
    assert!(saved(&mut host).is_empty());

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &alice_source,
        &invocation(&["claim", "info"], Vec::new()),
    );
    assert!(feedback_from(&host, start).contains("is unclaimed"));
}

#[test]
fn command_refuses_console_for_player_only_usages() {
    let (mut host, alice) = player_host(ALICE, 100, "Alice");
    let console = console_source(PermissionLevel::Owners);
    let target = player_arg("player", alice);

    for (literals, arguments) in [
        (vec!["claim", "here"], Vec::new()),
        (vec!["claim", "unclaim"], Vec::new()),
        (vec!["claim", "list"], Vec::new()),
        (vec!["claim", "transfer"], vec![target]),
    ] {
        let start = host.commands.feedback.len();
        run(
            &mut host,
            &console,
            &invocation(&literals, arguments.clone()),
        );
        let text = feedback_from(&host, start);
        assert!(
            text.contains("run this as a player"),
            "console must be refused for {literals:?}: {text}"
        );
    }
    assert!(
        CLAIMS
            .get_existing(&mut host.attachments, Holder::Level)
            .expect("holder read")
            .is_none(),
        "a refused command writes nothing"
    );
}

#[test]
fn command_refuses_a_taken_chunk_and_another_owners_unclaim() {
    let (mut host, alice) = player_host(ALICE, 100, "Alice");
    host.join(BOB, 101).name = "Bob".to_owned();
    let bob = host.player(BOB).expect("Bob is online");

    run(
        &mut host,
        &player_source(alice),
        &invocation(&["claim", "here"], Vec::new()),
    );
    assert!(saved(&mut host).claim_by_text(FIXTURE_KEY).is_some());

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &player_source(bob),
        &invocation(&["claim", "here"], Vec::new()),
    );
    let text = feedback_from(&host, start);
    assert!(text.contains("already claimed by Alice"), "{text}");
    assert_eq!(saved(&mut host).len(), 1);

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &player_source(bob),
        &invocation(&["claim", "unclaim"], Vec::new()),
    );
    let text = feedback_from(&host, start);
    assert!(text.contains("belongs to Alice"), "{text}");
    assert_eq!(saved(&mut host).len(), 1);

    // Refusals keep the claim and the feedback names the reason.
    let start = host.commands.feedback.len();
    run(
        &mut host,
        &player_source(bob),
        &invocation(
            &["claim", "info"],
            vec![integer_arg("x", 0), integer_arg("z", -1)],
        ),
    );
    assert!(feedback_from(&host, start).contains("owned by Alice"));
}

#[test]
fn command_list_shows_own_claims_in_key_order() {
    let (mut host, alice) = player_host(ALICE, 100, "Alice");
    host.join(BOB, 101).name = "Bob".to_owned();
    let bob = host.player(BOB).expect("Bob is online");
    let alice_source = player_source(alice);

    // Block x=-1 is chunk -1, block x=8 is chunk 0.
    for position in [[-1.0, 64.0, 0.0], FIXTURE_POS] {
        run(
            &mut host,
            &alice_source,
            &invocation_at(&["claim", "here"], Vec::new(), position),
        );
    }
    run(
        &mut host,
        &player_source(bob),
        &invocation_at(&["claim", "here"], Vec::new(), [40.0, 64.0, 40.0]),
    );

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &alice_source,
        &invocation(&["claim", "list"], Vec::new()),
    );
    let text = feedback_from(&host, start);
    assert!(text.contains("2 claim(s) of 1024"), "{text}");
    let first = text.find("minecraft:overworld:-1:0").expect("first claim");
    let second = text.find("minecraft:overworld:0:-1").expect("second claim");
    assert!(first < second, "claims are listed in key order: {text}");
    assert!(!text.contains("minecraft:overworld:2:2"), "{text}");
}

#[test]
fn command_transfer_moves_the_claim_to_an_online_player() {
    let (mut host, alice) = player_host(ALICE, 100, "Alice");
    host.join(BOB, 101).name = "Bob".to_owned();
    let bob = host.player(BOB).expect("Bob is online");
    let alice_source = player_source(alice);
    let bob_source = player_source(bob);

    run(
        &mut host,
        &alice_source,
        &invocation(&["claim", "here"], Vec::new()),
    );

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &alice_source,
        &invocation(&["claim", "transfer"], vec![player_arg("player", bob)]),
    );
    let text = feedback_from(&host, start);
    assert!(
        text.contains(&format!("transferred {FIXTURE_KEY} to Bob")),
        "{text}"
    );

    let state = saved(&mut host);
    let claim = state.claim_by_text(FIXTURE_KEY).expect("claim remains");
    assert_eq!(claim.owner_uuid(), u(BOB));
    assert_eq!(claim.owner_name(), "Bob");

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &bob_source,
        &invocation(&["claim", "unclaim"], Vec::new()),
    );
    assert!(feedback_from(&host, start).contains("released"));
    assert!(saved(&mut host).is_empty());
}

#[test]
fn admin_unclaim_requires_level_two_and_removes_any_claim() {
    let (mut host, alice) = player_host(ALICE, 100, "Alice");
    run(
        &mut host,
        &player_source(alice),
        &invocation(&["claim", "here"], Vec::new()),
    );
    assert_eq!(saved(&mut host).len(), 1);

    set_dimension(Some("minecraft:overworld"));
    let admin_usage = invocation(
        &["claim", "admin", "unclaim"],
        vec![integer_arg("x", 0), integer_arg("z", -1)],
    );

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &console_source(PermissionLevel::All),
        &admin_usage,
    );
    let text = feedback_from(&host, start);
    assert!(text.contains("needs permission level 2"), "{text}");
    assert_eq!(saved(&mut host).len(), 1);

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &console_source(PermissionLevel::Gamemasters),
        &admin_usage,
    );
    let text = feedback_from(&host, start);
    assert!(text.contains("by operator order"), "{text}");
    assert!(saved(&mut host).is_empty());

    let start = host.commands.feedback.len();
    run(
        &mut host,
        &console_source(PermissionLevel::Gamemasters),
        &invocation(
            &["claim", "admin", "disband"],
            vec![integer_arg("x", 0), integer_arg("z", -1)],
        ),
    );
    assert!(feedback_from(&host, start).contains("usage: /claim"));
    set_dimension(None);
}

#[test]
fn command_tree_registers_level_zero_and_level_two() {
    let mut host = FakeHost::new();
    let mut commands = Vec::new();
    let mut event = RegisterCommandsEvent {
        commands: &mut commands,
    };
    Mod.register_commands(&mut host, &mut event);

    for usage in [
        "claim here",
        "claim here <name:word>",
        "claim unclaim",
        "claim info",
        "claim info <x:integer> <z:integer>",
        "claim list",
        "claim transfer <player:player>",
    ] {
        let command = commands
            .iter()
            .find(|command| command.usage == usage)
            .unwrap_or_else(|| panic!("missing usage {usage}"));
        assert_eq!(command.level, 0, "{usage} is open to players");
    }

    let admin = commands
        .iter()
        .find(|command| command.usage == "claim admin unclaim <x:integer> <z:integer>")
        .expect("admin usage");
    assert_eq!(admin.level, 2);
    assert_eq!(commands.len(), 8);
}

#[test]
fn shared_empty_state_is_not_written_by_a_read() {
    let mut host = FakeHost::new();
    assert!(
        !CLAIMS
            .has(&mut host.attachments, Holder::Level)
            .expect("holder read")
    );
    assert!(load(&mut host).expect("empty state").is_empty());
    assert!(
        !CLAIMS
            .has(&mut host.attachments, Holder::Level)
            .expect("holder read"),
        "reading the registry must not insert its default"
    );

    assert_eq!(CLAIMS.namespace, "cogtopiaclaims");
    assert_eq!(CLAIMS.name, "claims");
    assert!(CLAIMS.codec.is_some(), "the codec persists the payload");
    assert!(!CLAIMS.copy_on_death, "claims are not player data");
    assert!(!CLAIMS.sync, "P0 has no client to feed");
}
