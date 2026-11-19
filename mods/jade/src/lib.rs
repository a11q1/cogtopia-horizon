//! `jade` P0: a client-only block and entity inspection overlay.
//!
//! The mod reads the client's ordinary crosshair pick
//! ([`ClientHost::crosshair_target`]), turns it into a small [`Target`], and
//! draws the result in the HUD from `render_gui_post`. `/jade` is a client
//! command registered through `register_client_commands`; it is consumed by
//! the client and never reaches the server.
//!
//! What the pinned API exposes on a client:
//!
//! - the hit result: `ClientHost::crosshair_target() -> Option<CrosshairTarget>`,
//!   with `Block { pos, state, hit }` and `Entity { entity, point }` variants;
//! - the block id: `BlockStatesHost::block_state_string(BlockState)` (the
//!   `minecraft:oak_stairs[...]` form, cut before `[`);
//! - the client block entity's synced NBT: `BlockEntityRef::data(&dyn Host)`;
//! - the entity type: `EntityRef::kind(&dyn Host) -> Option<EntityTypeKey>`,
//!   then `EntityTypeKey::id(&dyn Host)`;
//! - HUD text and fills: `Hooks::render_gui_post` with `DrawContext::text` and
//!   `DrawContext::fill`.
//!
//! The entity type has a **contract gap**: `EntityRef::kind` is documented
//! `Side: server`, and `CrosshairTarget::Entity` carries only the handle and
//! the hit point. The client game does implement the read (it is how the
//! client's own entity commands resolve a type), so Jade calls it and falls
//! back to the exact symbol in the HUD when it returns `None`. Upstream should
//! document it `Side: both` or add a client-side type field to
//! `CrosshairTarget::Entity`.
//!
//! `render_frame_pre` and `render_frame_post` were inspected first: they give
//! the frame timing and a client host, but no draw context, so they cannot
//! draw the label. The HUD hook is the available drawing hook.
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::{
    ClientHost, Command, CommandEvent, Compound, CrosshairTarget, DrawContext, Flow, Hooks,
    RegisterClientCommandsEvent, RenderGuiPostEvent, Text,
};

/// The one heading drawn while the overlay is enabled.
const HEADING: &str = "Jade P0";
/// Refusal shown for an unknown `/jade` argument. The state is left untouched.
const USAGE: &str = "Jade P0: usage: /jade [on|off|toggle|status]";
/// The exact client-side API gap this P0 reports if the type read refuses.
const ENTITY_TYPE_GAP: &str = "type: n/a (EntityRef::kind returned none)";
/// Longest synced entity name or NBT key drawn, in characters.
const MAX_TEXT_CHARS: usize = 32;
/// How many block entity NBT key names are summarised.
const MAX_NBT_KEYS: usize = 4;
/// Longest NBT key name drawn, in characters.
const MAX_NBT_KEY_CHARS: usize = 24;
/// HUD line height, in GUI pixels.
const LINE_HEIGHT: f32 = 10.0;
/// Distance from the top and left edges, in GUI pixels.
const MARGIN: f32 = 6.0;

/// The client toggle. Enabled at start so the P0 proves it is loaded.
struct Mod {
    enabled: AtomicBool,
}

impl Default for Mod {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(true),
        }
    }
}

/// One `/jade` usage, already parsed. `None` from [`parse_command`] means the
/// line is not ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandAction {
    Toggle,
    Set(bool),
    Status,
    Invalid,
}

/// Parse a slash-free client command line. Only the exact first word `jade`
/// is ours; `jadefoo` and every other command return `None`.
fn parse_command(input: &str) -> Option<CommandAction> {
    let mut words = input.split_whitespace();
    if words.next()? != "jade" {
        return None;
    }
    match words.collect::<Vec<_>>().as_slice() {
        [] | ["toggle"] => Some(CommandAction::Toggle),
        ["on"] => Some(CommandAction::Set(true)),
        ["off"] => Some(CommandAction::Set(false)),
        ["status"] => Some(CommandAction::Status),
        _ => Some(CommandAction::Invalid),
    }
}

/// The inspected crosshair target. The strings are already bounded and safe
/// to draw: no raw NBT value is stored.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    BlockInfo {
        id: String,
        pos: [i32; 3],
        nbt: Option<String>,
    },
    Entity {
        network_id: u32,
        type_id: Option<String>,
        name: Option<String>,
        pos: [f64; 3],
    },
}

impl Mod {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// Flip the toggle and return the new state.
    fn toggle(&self) -> bool {
        let previous = self.enabled.fetch_xor(true, Ordering::Relaxed);
        !previous
    }

    fn state_line(&self, enabled: bool) -> String {
        format!("{HEADING}: overlay {}", if enabled { "on" } else { "off" })
    }

    /// Apply one client command line. `None` means the line is not `/jade`
    /// and must be left to the game and the server. `Some` is the feedback
    /// line; an invalid argument changes no state.
    fn apply_command(&self, input: &str) -> Option<String> {
        match parse_command(input)? {
            CommandAction::Toggle => {
                let enabled = self.toggle();
                Some(self.state_line(enabled))
            }
            CommandAction::Set(enabled) => {
                self.set_enabled(enabled);
                Some(self.state_line(enabled))
            }
            CommandAction::Status => Some(self.state_line(self.enabled())),
            CommandAction::Invalid => Some(USAGE.to_owned()),
        }
    }

    /// Lines to draw, or nothing when the overlay is disabled. Used by the
    /// disabled-state test to exercise the same gate as the HUD hook.
    #[cfg(test)]
    fn visible_lines(&self, target: Option<&Target>) -> Vec<String> {
        if !self.enabled() {
            return Vec::new();
        }
        overlay_lines(target)
    }

    fn render_overlay(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !self.enabled() {
            return;
        }
        let target = inspect_target(host);
        let lines = overlay_lines(target.as_ref());
        draw_lines(event.draw, &lines);
    }
}

/// Build the HUD lines. The heading is always present while enabled; a
/// missing target leaves only the placeholder heading.
fn overlay_lines(target: Option<&Target>) -> Vec<String> {
    let mut lines = vec![HEADING.to_owned()];
    match target {
        Some(Target::BlockInfo { id, pos, nbt }) => {
            lines.push(format!("{id} @ {} {} {}", pos[0], pos[1], pos[2]));
            if let Some(nbt) = nbt {
                lines.push(format!("NBT: {nbt}"));
            }
        }
        Some(Target::Entity {
            network_id,
            type_id,
            name,
            pos,
        }) => {
            let name = name
                .as_deref()
                .map(|name| clean_text(name, MAX_TEXT_CHARS))
                .filter(|name| !name.is_empty());
            let mut line = format!("entity#{network_id}");
            if let Some(type_id) = type_id {
                line.push(' ');
                line.push_str(type_id);
            }
            if let Some(name) = name {
                line.push_str(&format!(" \"{name}\""));
            }
            line.push_str(&format!(" @ {:.1} {:.1} {:.1}", pos[0], pos[1], pos[2]));
            lines.push(line);
            if type_id.is_none() {
                lines.push(ENTITY_TYPE_GAP.to_owned());
            }
        }
        None => {}
    }
    lines
}

/// Read the crosshair pick from the client and resolve what the API allows.
/// Never falls back to a server query: this is a client-only mod.
fn inspect_target(host: &dyn ClientHost) -> Option<Target> {
    match host.crosshair_target()? {
        CrosshairTarget::Block { pos, state, .. } => {
            // `PlayerRef::level` is side-both and returns the client's level.
            let level = host.local_player().and_then(|player| player.level(host));
            // `block_state_string` is side-both and returns
            // `minecraft:oak_stairs[facing=east,...]`; the id is before `[`.
            let id = host
                .block_state_string(state)
                .map(|value| value.split('[').next().unwrap_or("unknown").to_owned())
                .unwrap_or_else(|| "unknown".to_owned());
            let nbt = level
                .and_then(|level| host.block_entity(level, [pos.x, pos.y, pos.z]))
                .and_then(|block_entity| block_entity.data(host))
                .map(|nbt| summarize_nbt(&nbt));
            Some(Target::BlockInfo {
                id,
                pos: [pos.x, pos.y, pos.z],
                nbt,
            })
        }
        CrosshairTarget::Entity { entity, point } => {
            // `EntityRef::kind` is documented server-only; the client game
            // implements it in this pinned build. If a future backend refuses
            // it, the HUD names the exact symbol instead of inventing a type.
            let type_id = entity.kind(host).map(|kind| kind.id(host));
            let name = entity.name(host);
            let pos = entity.position(host).unwrap_or(point);
            Some(Target::Entity {
                network_id: entity.id(),
                type_id,
                name,
                pos,
            })
        }
        // `CrosshairTarget` is non-exhaustive; a future variant is ignored.
        _ => None,
    }
}

/// Summarise a client block entity compound without walking its values.
/// Only the key count and at most four sanitized key names are drawn, so a
/// large inventory list costs nothing and cannot flood the HUD.
fn summarize_nbt(nbt: &Compound) -> String {
    if nbt.is_empty() {
        return "empty".to_owned();
    }
    let count = nbt.len();
    let keys: Vec<String> = nbt
        .keys()
        .take(MAX_NBT_KEYS)
        .map(|key| clean_text(&key.to_string_lossy(), MAX_NBT_KEY_CHARS))
        .collect();
    let noun = if count == 1 { "key" } else { "keys" };
    let mut summary = format!("{count} {noun}: {}", keys.join(", "));
    if count > keys.len() {
        summary.push_str(", ...");
    }
    summary
}

/// Replace control characters (a synced name may contain a newline) and bound
/// the length in characters, not bytes. The suffix makes truncation visible.
fn clean_text(value: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (index, character) in value.chars().enumerate() {
        if index >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(if character.is_control() {
            ' '
        } else {
            character
        });
    }
    out
}

/// Draw the box and its lines, centred at the top of the HUD. Every value is
/// finite-checked through `f32::max`, so a zero-sized window cannot produce
/// a negative or NaN origin.
fn draw_lines(draw: &mut dyn DrawContext, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let width = lines
        .iter()
        .map(|line| draw.text_width(line))
        .fold(0.0_f32, f32::max);
    let height = lines.len() as f32 * LINE_HEIGHT;
    let screen_width = draw.size()[0];
    let x = ((screen_width - width) / 2.0).max(MARGIN);
    let y = MARGIN;
    draw.fill([x - 3.0, y - 2.0, width + 6.0, height + 4.0], 0x7800_0000);
    for (index, line) in lines.iter().enumerate() {
        let color = if index == 0 { 0xFFFF_D966 } else { 0xFFFF_FFFF };
        draw.text(line, [x, y + index as f32 * LINE_HEIGHT], color, true);
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Register the client command tree. A client command has no operator
    /// level, so every usage uses `Command::new` (level 0).
    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        for usage in ["jade", "jade on", "jade off", "jade toggle", "jade status"] {
            event.commands.push(Command::new(usage));
        }
    }

    /// Run `/jade` locally. Returning `Flow::Cancel` sets `ran`, so neither
    /// the server nor another client command handler sees the line.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        match self.apply_command(event.command) {
            Some(line) => {
                // Chat delivery is best-effort: a refused line must not undo
                // the toggle or stop the command from being consumed.
                let _ = host.chat_line(Text::literal(line));
                Flow::Cancel
            }
            None => Flow::Continue,
        }
    }

    /// The HUD hook is the client drawing hook: it provides a `DrawContext`.
    /// `render_frame_pre/post` only carry the frame timing, not a draw batch.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        self.render_overlay(host, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::Tag;
    use mod_api::testing::FakeHost;

    fn block_target() -> Target {
        Target::BlockInfo {
            id: "minecraft:chest".to_owned(),
            pos: [10, 64, -3],
            nbt: Some("2 keys: Items, CustomName".to_owned()),
        }
    }

    fn entity_target() -> Target {
        Target::Entity {
            network_id: 42,
            type_id: Some("minecraft:pig".to_owned()),
            name: Some("Boaty".to_owned()),
            pos: [1.5, 64.0, -3.2],
        }
    }

    #[test]
    fn client_command_registration_lists_every_jade_usage() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        let mut event = RegisterClientCommandsEvent {
            commands: &mut commands,
        };
        Mod::default().register_client_commands(&mut host, &mut event);

        let usages: Vec<&str> = commands
            .iter()
            .map(|command| command.usage.as_str())
            .collect();
        assert_eq!(
            usages,
            ["jade", "jade on", "jade off", "jade toggle", "jade status"]
        );
        assert!(commands.iter().all(|command| command.level == 0));
    }

    #[test]
    fn bare_jade_toggles_and_reports_state() {
        let module = Mod::default();
        assert!(module.enabled());

        assert_eq!(
            module.apply_command("jade"),
            Some("Jade P0: overlay off".to_owned())
        );
        assert!(!module.enabled());

        assert_eq!(
            module.apply_command("jade"),
            Some("Jade P0: overlay on".to_owned())
        );
        assert!(module.enabled());
    }

    #[test]
    fn explicit_on_and_off_set_state_idempotently() {
        let module = Mod::default();

        assert_eq!(
            module.apply_command("jade off"),
            Some("Jade P0: overlay off".to_owned())
        );
        assert_eq!(
            module.apply_command("jade off"),
            Some("Jade P0: overlay off".to_owned())
        );
        assert!(!module.enabled());

        assert_eq!(
            module.apply_command("jade on"),
            Some("Jade P0: overlay on".to_owned())
        );
        assert_eq!(
            module.apply_command("jade on"),
            Some("Jade P0: overlay on".to_owned())
        );
        assert!(module.enabled());
    }

    #[test]
    fn invalid_arguments_are_refused_without_changing_state() {
        let module = Mod::default();
        assert_eq!(module.apply_command("jade maybe"), Some(USAGE.to_owned()));
        assert!(module.enabled());

        module.set_enabled(false);
        assert_eq!(module.apply_command("jade on now"), Some(USAGE.to_owned()));
        assert!(!module.enabled());
    }

    #[test]
    fn status_reports_the_current_state() {
        let module = Mod::default();
        assert_eq!(
            module.apply_command("jade status"),
            Some("Jade P0: overlay on".to_owned())
        );
        module.set_enabled(false);
        assert_eq!(
            module.apply_command("jade status"),
            Some("Jade P0: overlay off".to_owned())
        );
    }

    #[test]
    fn another_command_is_not_consumed() {
        let module = Mod::default();
        assert_eq!(module.apply_command("time set day"), None);
        assert_eq!(module.apply_command("jadefoo"), None);
        assert!(module.enabled());
    }

    #[test]
    fn disabled_overlay_draws_nothing() {
        let module = Mod::default();
        module.set_enabled(false);
        assert!(module.visible_lines(Some(&block_target())).is_empty());
        assert!(module.visible_lines(None).is_empty());
    }

    #[test]
    fn block_target_shows_id_position_and_nbt_summary() {
        let lines = overlay_lines(Some(&block_target()));
        assert_eq!(lines[0], "Jade P0");
        assert_eq!(lines[1], "minecraft:chest @ 10 64 -3");
        assert_eq!(lines[2], "NBT: 2 keys: Items, CustomName");
    }

    #[test]
    fn entity_target_shows_type_id_position_and_name() {
        let lines = overlay_lines(Some(&entity_target()));
        assert_eq!(lines[0], "Jade P0");
        assert_eq!(
            lines[1],
            "entity#42 minecraft:pig \"Boaty\" @ 1.5 64.0 -3.2"
        );
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn missing_entity_type_reports_the_exact_accessor() {
        let target = Target::Entity {
            network_id: 7,
            type_id: None,
            name: None,
            pos: [0.0, 64.0, 0.0],
        };
        let lines = overlay_lines(Some(&target));
        assert_eq!(lines[1], "entity#7 @ 0.0 64.0 0.0");
        assert_eq!(lines[2], ENTITY_TYPE_GAP);
        assert!(ENTITY_TYPE_GAP.contains("EntityRef::kind"));
    }

    #[test]
    fn missing_target_leaves_only_the_placeholder() {
        assert_eq!(overlay_lines(None), vec!["Jade P0".to_owned()]);
    }

    #[test]
    fn nbt_summary_is_bounded_to_four_keys() {
        let mut nbt = Compound::new();
        for (index, key) in ["a", "b", "c", "d", "e", "f"].iter().enumerate() {
            nbt.insert((*key).into(), Tag::Int(index as i32));
        }
        assert_eq!(summarize_nbt(&nbt), "6 keys: a, b, c, d, ...");
        assert_eq!(summarize_nbt(&Compound::new()), "empty");
    }

    #[test]
    fn long_and_control_character_names_are_bounded() {
        let mut nbt = Compound::new();
        nbt.insert("a\nvery long key that should be cut".into(), Tag::Int(1));
        let summary = summarize_nbt(&nbt);
        assert!(!summary.contains('\n'));
        assert!(summary.contains("..."), "unexpected summary: {summary}");
    }
}
