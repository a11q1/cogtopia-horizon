//! Tests for the audit table, the status command and the two native rules.
//!
//! The data files are embedded with `include_str!`, so a missing or renamed
//! tag file breaks the build instead of shipping a package with an empty
//! `data/` folder. The JSON is parsed with serde_json, not matched as text.
use super::*;
use mod_api::prelude::PlayersHost;
use mod_api::testing::FakeHost;
use mod_api::{CommandSource, Flow, PermissionLevel};

const ENDERMAN_HOLDABLE_TAG: &str =
    include_str!("../data/minecraft/tags/block/enderman_holdable.json");
const DIRT_TAG: &str = include_str!("../data/minecraft/tags/item/dirt.json");

/// Run `/cogtopiascripts ...` through the mod's real command handler.
fn run(host: &mut FakeHost, literals: &[&str]) -> Flow {
    let source = CommandSource::Console {
        permission: PermissionLevel::All,
    };
    let command = invocation(literals);
    let mut event = RunModCommandEvent {
        source: &source,
        command: &command,
        cancelled: false,
    };
    Mod.run_mod_command(host, &mut event)
}

/// All command feedback of this host, as text.
fn feedback(host: &FakeHost) -> String {
    host.commands
        .feedback
        .iter()
        .map(|text| format!("{text:?}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn table_has_sixteen_unique_scripts() {
    assert_eq!(SCRIPT_TABLE.len(), 16, "the Java pack has sixteen scripts");
    let mut paths: Vec<&str> = SCRIPT_TABLE.iter().map(|script| script.path).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), 16, "every script row has a unique path");
    for expected in [
        "server_scripts/create_wrench.js",
        "server_scripts/json_recipes.js",
        "server_scripts/light/light_drop.js",
        "server_scripts/light/light_swap.js",
        "server_scripts/recipes_add.js",
        "server_scripts/recipes_remove.js",
        "server_scripts/simplemagnet/simplemagnet.js",
        "server_scripts/simplemagnet/simplemagnet_recipe.js",
        "server_scripts/stop_endermen.js",
        "server_scripts/tags.js",
        "server_scripts/tooltips.js",
        "server_scripts/trial_pops.js",
        "startup_scripts/justcreatepop/justcreatepop.js",
        "startup_scripts/light_fix.js",
        "startup_scripts/modid_change.js",
        "startup_scripts/simplemagnet/simplemagnet.js",
    ] {
        assert!(
            script(expected).is_some(),
            "missing audit row for {expected}"
        );
    }
}

#[test]
fn table_counts_are_the_p0_scope() {
    let counts = counts();
    assert_eq!(
        counts,
        VerdictCounts {
            data: 2,
            native: 1,
            drop: 2,
            blocked: 11,
        }
    );
    assert_eq!(counts.ported(), 3);
    assert_eq!(
        counts.ported() + counts.drop + counts.blocked,
        SCRIPT_TABLE.len()
    );
}

#[test]
fn every_row_has_a_purpose_and_a_note() {
    for script in &SCRIPT_TABLE {
        assert!(!script.purpose.is_empty(), "{}: purpose", script.path);
        assert!(!script.note.is_empty(), "{}: note", script.path);
        assert!(
            script
                .depends
                .iter()
                .all(|dependency| !dependency.is_empty()),
            "{}: empty dependency",
            script.path
        );
    }
}

#[test]
fn ported_rows_name_a_delivery() {
    for script in &SCRIPT_TABLE {
        if script.is_ported() {
            assert!(
                !script.port.is_empty(),
                "{} is ported but names no delivery",
                script.path
            );
        } else {
            assert!(
                script.port.is_empty(),
                "{} is not ported but names a delivery",
                script.path
            );
        }
    }
    assert_eq!(
        script("server_scripts/stop_endermen.js")
            .expect("stop_endermen row")
            .port,
        "data/minecraft/tags/block/enderman_holdable.json"
    );
    assert_eq!(
        script("server_scripts/tags.js").expect("tags row").port,
        "data/minecraft/tags/item/dirt.json"
    );
    assert!(
        script("startup_scripts/light_fix.js")
            .expect("light_fix row")
            .port
            .starts_with("native: light_fix")
    );
}

#[test]
fn status_prints_the_header_counts_and_every_script() {
    let mut host = FakeHost::new();
    assert_eq!(run(&mut host, &[COMMAND, "status"]), Flow::Cancel);
    let text = feedback(&host);
    assert!(text.contains("audit of 16 KubeJS scripts"), "{text}");
    assert!(
        text.contains("ported: 3 (port-data 2, port-native 1) - dropped: 2 - blocked: 11"),
        "{text}"
    );
    for script in &SCRIPT_TABLE {
        assert!(text.contains(script.path), "status omits {}", script.path);
        assert!(
            text.contains(script.verdict.label()),
            "status omits the verdict of {}",
            script.path
        );
    }
    assert!(text.contains("status only"), "{text}");
}

#[test]
fn status_without_a_subcommand_prints_the_usage() {
    let mut host = FakeHost::new();
    assert_eq!(run(&mut host, &[COMMAND]), Flow::Cancel);
    assert_eq!(
        host.commands.feedback.len(),
        1,
        "the usage is one line, not a table"
    );
    assert!(feedback(&host).contains(USAGE), "{}", feedback(&host));
}

#[test]
fn status_refuses_an_unknown_subcommand() {
    for literals in [
        &[COMMAND, "unknown"][..],
        &[COMMAND, "status", "extra"][..],
        &[COMMAND, "stop"][..],
    ] {
        let mut host = FakeHost::new();
        assert_eq!(run(&mut host, literals), Flow::Cancel);
        assert_eq!(host.commands.feedback.len(), 1);
        assert!(
            feedback(&host).contains(USAGE),
            "{literals:?} must print the usage"
        );
    }
}

#[test]
fn status_leaves_another_mods_command_alone() {
    let mut host = FakeHost::new();
    assert_eq!(run(&mut host, &["claim", "list"]), Flow::Continue);
    assert!(host.commands.feedback.is_empty());
}

#[test]
fn status_is_open_to_a_level_zero_player() {
    let mut host = FakeHost::new();
    host.join(0xabc, 7).name = "Alice".to_owned();
    let player = host.player(0xabc).expect("joined player");
    let source = CommandSource::Player {
        player,
        permission: PermissionLevel::All,
    };
    let command = invocation(&[COMMAND, "status"]);
    let mut event = RunModCommandEvent {
        source: &source,
        command: &command,
        cancelled: false,
    };
    assert_eq!(Mod.run_mod_command(&mut host, &mut event), Flow::Cancel);
    assert!(feedback(&host).contains("audit of 16 KubeJS scripts"));
}

#[test]
fn enderman_guard_applies_only_to_endermen() {
    assert_eq!(
        enderman_grief_outcome(Some("minecraft:enderman")),
        RuleOutcome::Applied
    );
    for kind in [
        "minecraft:endermite",
        "minecraft:zombie",
        "minecraft:shulker",
        "minecraft:player",
        "",
    ] {
        assert_eq!(
            enderman_grief_outcome(Some(kind)),
            RuleOutcome::Refused(RuleRefusal::NotEnderman),
            "{kind} must be refused"
        );
    }
    assert_eq!(
        enderman_grief_outcome(None),
        RuleOutcome::Refused(RuleRefusal::UnknownEntityKind)
    );
}

#[test]
fn enderman_guard_names_its_refusals() {
    assert_eq!(RuleRefusal::NotEnderman.label(), "not_enderman");
    assert_eq!(
        RuleRefusal::UnknownEntityKind.label(),
        "unknown_entity_kind"
    );
    // The refusals that keep the port faithful: spawn, teleport and anger are
    // not griefing actions and have no refusal variant because the rule never
    // subscribes to their hooks.
    assert!(!RuleRefusal::NotEnderman.label().contains("spawn"));
    assert!(!RuleRefusal::NotEnderman.label().contains("teleport"));
}

#[test]
fn light_fix_applies_only_to_minecraft_light() {
    assert_eq!(
        light_fix_outcome(Some("minecraft:light")),
        RuleOutcome::Applied
    );
    for block in [
        "minecraft:glowstone",
        "minecraft:sea_lantern",
        "minecraft:air",
        "minecraft:light_block",
        "",
    ] {
        assert_eq!(
            light_fix_outcome(Some(block)),
            RuleOutcome::Refused(RuleRefusal::NotLight),
            "{block} must be refused"
        );
    }
    assert_eq!(
        light_fix_outcome(None),
        RuleOutcome::Refused(RuleRefusal::UnknownBlock)
    );
}

#[test]
fn light_fix_names_its_refusals() {
    for (refusal, label) in [
        (RuleRefusal::UnknownBlock, "unknown_block"),
        (RuleRefusal::NotLight, "not_light"),
        (RuleRefusal::NoPlacer, "no_placer"),
        (RuleRefusal::NoLevel, "no_level"),
        (RuleRefusal::NoActingPlayer, "no_acting_player"),
        (RuleRefusal::LightCheckRefused, "light_check_refused"),
    ] {
        assert_eq!(refusal.label(), label);
    }
    // `destroySpeed`/`requiresTool` are deliberately absent: the SDK overrides
    // block properties for declared blocks only.
    assert!(light_fix_outcome(Some("minecraft:light")).is_applied());
}

#[test]
fn enderman_holdable_tag_is_a_replace_with_no_values() {
    let tag: serde_json::Value =
        serde_json::from_str(ENDERMAN_HOLDABLE_TAG).expect("enderman_holdable is JSON");
    assert_eq!(
        tag.get("replace").and_then(serde_json::Value::as_bool),
        Some(true),
        "the tag must replace vanilla's entries"
    );
    assert_eq!(
        tag.get("values")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(0),
        "the tag must hold no value"
    );
}

#[test]
fn dirt_tag_removes_only_moss_block() {
    let tag: serde_json::Value = serde_json::from_str(DIRT_TAG).expect("dirt tag is JSON");
    assert!(
        tag.get("replace").is_none(),
        "dirt must merge with vanilla's tag, not replace it"
    );
    assert_eq!(
        tag.get("values")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(0),
        "the port adds no dirt entry of its own"
    );
    let remove: Vec<&str> = tag
        .get("remove")
        .and_then(serde_json::Value::as_array)
        .expect("dirt tag has a remove list")
        .iter()
        .map(|value| value.as_str().expect("remove entries are strings"))
        .collect();
    assert_eq!(remove, ["minecraft:moss_block"]);
}

#[test]
fn refusal_labels_are_stable_tokens() {
    let labels = [
        RuleRefusal::UnknownEntityKind.label(),
        RuleRefusal::NotEnderman.label(),
        RuleRefusal::UnknownBlock.label(),
        RuleRefusal::NotLight.label(),
        RuleRefusal::NoPlacer.label(),
        RuleRefusal::NoLevel.label(),
        RuleRefusal::NoActingPlayer.label(),
        RuleRefusal::LightCheckRefused.label(),
    ];
    let mut unique = labels.to_vec();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), labels.len(), "refusal labels are unique");
    for label in labels {
        assert!(
            label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_'),
            "{label} is not a lowercase token"
        );
    }
}
