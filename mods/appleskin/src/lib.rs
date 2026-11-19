//! `appleskin` P0: a client-only hunger and saturation HUD.
//!
//! The mod draws one small panel in `render_gui_post`, using `Corners::place`
//! so it stacks with other HUD extras instead of covering them. The panel shows
//! the local player's hunger, saturation and exhaustion read through
//! `PlayerRef::food`; when that read is unavailable it shows a placeholder and
//! names the accessor that returned `None`.
//!
//! `/appleskin on|off|toggle|status` is a **client** command: it never reaches
//! the server. The toggle is process-local (a static), so it resets when the
//! game restarts. No setting is registered because a setting row needs
//! translation keys and this P0 ships no assets.
//!
//! There is no item, no block, no registry, no mixin and no server hook.
use std::sync::atomic::{AtomicBool, Ordering};

use mod_api::{
    self, ClientHost, Command, CommandEvent, Corner, Corners, DrawContext, Flow, Hooks, PlayerFood,
    RegisterClientCommandsEvent, RenderGuiPostEvent, Text,
};

/// The command name, typed without a slash.
const COMMAND: &str = "appleskin";
/// The accessor this P0 needs for real values. It is named in the placeholder
/// when the client answers `None`, so a report can point at the exact symbol.
const FOOD_ACCESSOR: &str = "mod_api::PlayerRef::food";
/// The overlay is on by default.
const DEFAULT_ENABLED: bool = true;

/// The process-local overlay toggle. The client command is the only writer.
static ENABLED: AtomicBool = AtomicBool::new(DEFAULT_ENABLED);

fn overlay_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

fn set_overlay_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Flip the toggle and return the **new** state.
fn toggle_overlay() -> bool {
    !ENABLED.fetch_xor(true, Ordering::Relaxed)
}

#[cfg(test)]
fn reset_overlay() {
    set_overlay_enabled(DEFAULT_ENABLED);
}

fn state_word(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}

/// A validated copy of the local player's food data.
///
/// `PlayerFood` is `#[non_exhaustive]` and has no public constructor, so the
/// drawing code works on this small copy instead of the API type. That keeps
/// the formatter testable without a live client.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FoodSnapshot {
    level: i32,
    saturation: f32,
    exhaustion: f32,
}

impl FoodSnapshot {
    fn from_player_food(food: PlayerFood) -> Self {
        Self {
            level: food.level,
            saturation: food.saturation,
            exhaustion: food.exhaustion,
        }
    }

    /// Bound the values the HUD prints. The API already promises 0..=20 for
    /// the level and saturation at most the level, but a client that answers
    /// something else must not produce a negative bar or `NaN` text.
    fn normalized(self) -> Self {
        let level = self.level.clamp(0, 20);
        let saturation = if self.saturation.is_finite() {
            self.saturation.clamp(0.0, level as f32)
        } else {
            0.0
        };
        let exhaustion = if self.exhaustion.is_finite() {
            self.exhaustion.max(0.0)
        } else {
            0.0
        };
        Self {
            level,
            saturation,
            exhaustion,
        }
    }
}

/// Why the HUD has, or has not, a value to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FoodSource {
    Available(FoodSnapshot),
    NoLocalPlayer,
    AccessorReturnedNone,
}

impl FoodSource {
    /// Resolve the local player and their food. Every branch is non-panicking:
    /// no local player and a refused accessor both fall back to the placeholder.
    fn from_host(host: &dyn ClientHost) -> Self {
        let Some(player) = host.local_player() else {
            return Self::NoLocalPlayer;
        };
        let shared: &dyn mod_api::Host = host;
        match player.food(shared) {
            Some(food) => Self::Available(FoodSnapshot::from_player_food(food).normalized()),
            None => Self::AccessorReturnedNone,
        }
    }
}

/// What `/appleskin <arg>` asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandAction {
    Enable,
    Disable,
    Toggle,
    Status,
    Invalid,
}

/// Parse a command line the client `command` hook received (without a slash).
///
/// Returns `None` when the line is not ours, so other commands continue to the
/// server normally. Extra arguments are refused rather than ignored.
fn parse_command(input: &str) -> Option<CommandAction> {
    let mut words = input.trim().trim_start_matches('/').split_whitespace();
    let head = words.next()?;
    if !head.eq_ignore_ascii_case(COMMAND) {
        return None;
    }
    let Some(argument) = words.next() else {
        return Some(CommandAction::Status);
    };
    if words.next().is_some() {
        return Some(CommandAction::Invalid);
    }
    Some(match argument.to_ascii_lowercase().as_str() {
        "on" | "enable" => CommandAction::Enable,
        "off" | "disable" => CommandAction::Disable,
        "toggle" => CommandAction::Toggle,
        "status" => CommandAction::Status,
        _ => CommandAction::Invalid,
    })
}

/// Run one command line and return the chat feedback, or `None` when the line
/// is not an `appleskin` command. A refused argument changes nothing.
fn run_command(input: &str) -> Option<String> {
    let action = parse_command(input)?;
    Some(match action {
        CommandAction::Enable => {
            set_overlay_enabled(true);
            format!("AppleSkin overlay {}", state_word(true))
        }
        CommandAction::Disable => {
            set_overlay_enabled(false);
            format!("AppleSkin overlay {}", state_word(false))
        }
        CommandAction::Toggle => {
            let enabled = toggle_overlay();
            format!("AppleSkin overlay {}", state_word(enabled))
        }
        CommandAction::Status => {
            format!("AppleSkin overlay is {}", state_word(overlay_enabled()))
        }
        CommandAction::Invalid => {
            format!("usage: /{} [on|off|toggle|status]", COMMAND)
        }
    })
}

/// The text and bar a frame draws. Kept independent of the renderer so the
/// formatting is testable with ordinary values.
#[derive(Clone, Debug, PartialEq)]
struct HudPlan {
    title: &'static str,
    lines: Vec<String>,
    /// Hunger fraction, 0..=1, when the values are available.
    bar: Option<f32>,
}

impl HudPlan {
    fn for_source(source: FoodSource) -> Self {
        match source {
            FoodSource::Available(food) => Self {
                title: "AppleSkin P0",
                lines: vec![
                    format!("Hunger {}/20", food.level),
                    format!("Saturation {:.1}", food.saturation),
                    format!("Exhaustion {:.1}", food.exhaustion),
                ],
                bar: Some(food.level as f32 / 20.0),
            },
            FoodSource::NoLocalPlayer => Self::placeholder("food: no local player"),
            FoodSource::AccessorReturnedNone => {
                Self::placeholder(&format!("food: {} -> None", FOOD_ACCESSOR))
            }
        }
    }

    fn placeholder(reason: &str) -> Self {
        Self {
            title: "AppleSkin P0",
            lines: vec![
                "Hunger --/20".to_owned(),
                "Saturation --".to_owned(),
                reason.to_owned(),
            ],
            bar: None,
        }
    }
}

/// Draw the panel in the top-left corner. `draw` and `corners` are the ones the
/// `render_gui_post` hook received, so placement and drawing stay in GUI pixels.
fn draw_hud(draw: &mut dyn DrawContext, corners: &mut Corners, plan: &HudPlan) {
    let measured = plan
        .lines
        .iter()
        .map(|line| draw.text_width(line))
        .fold(0.0_f32, f32::max);
    let width = (measured + 8.0).max(104.0);
    let line_height = 10.0;
    let bar_height = if plan.bar.is_some() { 8.0 } else { 0.0 };
    let height = 4.0 + line_height + bar_height + plan.lines.len() as f32 * line_height + 2.0;
    let (x, y) = corners.place(Corner::TopLeft, width, height);

    draw.fill([x, y, width, height], 0xC0_10_10_10);
    draw.text(plan.title, [x + 4.0, y + 4.0], 0xFF_FF_D2_7F, true);

    let mut cursor = y + 4.0 + line_height;
    if let Some(fraction) = plan.bar {
        let bar_width = width - 8.0;
        draw.fill([x + 4.0, cursor, bar_width, 4.0], 0xFF_3A_2A_16);
        let filled = bar_width * fraction.clamp(0.0, 1.0);
        if filled > 0.0 {
            draw.fill([x + 4.0, cursor, filled, 4.0], 0xFF_E0_A0_30);
        }
        cursor += bar_height;
    }
    for line in &plan.lines {
        draw.text(line, [x + 4.0, cursor], 0xFF_FF_FF_FF, true);
        cursor += line_height;
    }
}

#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Advertise the client command so the chat box colours and completes it.
    /// Each usage is separate; the client command tree has no argument kinds
    /// for a free-form mode word here.
    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        for usage in [
            "appleskin",
            "appleskin on",
            "appleskin off",
            "appleskin toggle",
            "appleskin status",
        ] {
            event.commands.push(Command::new(usage));
        }
    }

    /// Handle `/appleskin …` locally. `Flow::Cancel` sets `cancelled`, so the
    /// line never reaches the server. Other lines continue untouched.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let Some(reply) = run_command(event.command) else {
            return Flow::Continue;
        };
        // A rejected chat line must not turn a handled command into a panic.
        let _ = host.chat_line(Text::literal(reply));
        Flow::Cancel
    }

    /// Draw after the vanilla HUD. The hook is not called under F1, and the
    /// `Corners` allocator keeps the panel clear of the minimap and other
    /// extras.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !overlay_enabled() {
            return;
        }
        let plan = HudPlan::for_source(FoodSource::from_host(host));
        draw_hud(event.draw, event.corners, &plan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::testing::FakeHost;
    use std::sync::{Mutex, MutexGuard};

    /// The toggle is process-global, so the tests that change it run one at a
    /// time. A poisoned lock is recovered instead of panicking the suite.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock() -> MutexGuard<'static, ()> {
        match TEST_LOCK.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// A `DrawContext` that records calls. Only the methods this mod uses are
    /// implemented; the trait's other defaults are never reached.
    #[derive(Default)]
    struct Recorder {
        fills: Vec<([f32; 4], u32)>,
        texts: Vec<(String, [f32; 2], u32, bool)>,
    }

    impl DrawContext for Recorder {
        fn fill(&mut self, rect: [f32; 4], argb: u32) {
            self.fills.push((rect, argb));
        }

        fn text(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool) {
            self.texts.push((text.to_owned(), at, argb, shadow));
        }

        fn text_width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 6.0
        }
    }

    #[test]
    fn default_overlay_is_enabled() {
        let _guard = lock();
        reset_overlay();
        assert!(overlay_enabled());
        assert_eq!(parse_command("appleskin"), Some(CommandAction::Status));
    }

    #[test]
    fn off_disables_the_overlay_and_reports_it() {
        let _guard = lock();
        reset_overlay();
        assert_eq!(
            run_command("appleskin off").as_deref(),
            Some("AppleSkin overlay off")
        );
        assert!(!overlay_enabled());
    }

    #[test]
    fn on_enables_the_overlay_and_reports_it() {
        let _guard = lock();
        reset_overlay();
        set_overlay_enabled(false);
        assert_eq!(
            run_command("appleskin on").as_deref(),
            Some("AppleSkin overlay on")
        );
        assert!(overlay_enabled());
    }

    #[test]
    fn toggle_flips_the_overlay() {
        let _guard = lock();
        reset_overlay();
        assert_eq!(
            run_command("appleskin toggle").as_deref(),
            Some("AppleSkin overlay off")
        );
        assert!(!overlay_enabled());
        assert_eq!(
            run_command("appleskin toggle").as_deref(),
            Some("AppleSkin overlay on")
        );
        assert!(overlay_enabled());
    }

    #[test]
    fn status_reports_without_changing_the_overlay() {
        let _guard = lock();
        reset_overlay();
        assert_eq!(
            run_command("appleskin status").as_deref(),
            Some("AppleSkin overlay is on")
        );
        assert!(overlay_enabled());
        set_overlay_enabled(false);
        assert_eq!(
            run_command("appleskin status").as_deref(),
            Some("AppleSkin overlay is off")
        );
        assert!(!overlay_enabled());
    }

    #[test]
    fn invalid_arguments_are_refused_without_changing_the_overlay() {
        let _guard = lock();
        reset_overlay();
        for line in [
            "appleskin maybe",
            "appleskin on now",
            "appleskin toggle off",
        ] {
            assert_eq!(
                run_command(line).as_deref(),
                Some("usage: /appleskin [on|off|toggle|status]")
            );
            assert!(overlay_enabled(), "{line} must not change the toggle");
        }
    }

    #[test]
    fn command_parser_ignores_other_commands_and_accepts_a_slash_and_case() {
        assert_eq!(parse_command("other"), None);
        assert_eq!(parse_command(""), None);
        assert_eq!(
            parse_command("/AppleSkin TOGGLE"),
            Some(CommandAction::Toggle)
        );
        assert_eq!(
            parse_command("  appleskin   enable  "),
            Some(CommandAction::Enable)
        );
    }

    #[test]
    fn hud_plan_formats_hunger_saturation_and_exhaustion() {
        let food = FoodSnapshot {
            level: 17,
            saturation: 8.5,
            exhaustion: 1.5,
        }
        .normalized();
        let plan = HudPlan::for_source(FoodSource::Available(food));
        assert_eq!(plan.title, "AppleSkin P0");
        assert_eq!(
            plan.lines,
            ["Hunger 17/20", "Saturation 8.5", "Exhaustion 1.5"]
        );
        assert_eq!(plan.bar, Some(17.0 / 20.0));
    }

    #[test]
    fn hud_plan_clamps_out_of_range_food_values() {
        let high = FoodSnapshot {
            level: 99,
            saturation: 500.0,
            exhaustion: -3.0,
        }
        .normalized();
        assert_eq!(high.level, 20);
        assert_eq!(high.saturation, 20.0);
        assert_eq!(high.exhaustion, 0.0);

        let low = FoodSnapshot {
            level: -7,
            saturation: -2.0,
            exhaustion: f32::NAN,
        }
        .normalized();
        assert_eq!(low.level, 0);
        assert_eq!(low.saturation, 0.0);
        assert_eq!(low.exhaustion, 0.0);
    }

    #[test]
    fn hud_plan_names_the_accessor_in_the_placeholder() {
        let plan = HudPlan::for_source(FoodSource::AccessorReturnedNone);
        assert_eq!(plan.bar, None);
        assert_eq!(plan.lines[0], "Hunger --/20");
        assert_eq!(plan.lines[1], "Saturation --");
        assert!(
            plan.lines[2].contains(FOOD_ACCESSOR),
            "placeholder must name {FOOD_ACCESSOR}: {}",
            plan.lines[2]
        );

        let no_player = HudPlan::for_source(FoodSource::NoLocalPlayer);
        assert!(no_player.lines[2].contains("no local player"));
        assert_eq!(no_player.bar, None);
    }

    #[test]
    fn draw_hud_places_a_panel_a_bar_and_all_lines() {
        let food = FoodSnapshot {
            level: 17,
            saturation: 8.5,
            exhaustion: 1.5,
        }
        .normalized();
        let plan = HudPlan::for_source(FoodSource::Available(food));
        let mut draw = Recorder::default();
        let mut corners = Corners::new(320.0, 240.0, 0.0);
        draw_hud(&mut draw, &mut corners, &plan);

        assert_eq!(draw.fills.len(), 3, "panel, bar background and bar fill");
        assert_eq!(draw.texts.len(), 4, "title plus three value lines");
        assert_eq!(draw.texts[0].0, "AppleSkin P0");
        assert_eq!(draw.texts[1].0, "Hunger 17/20");
        assert_eq!(draw.texts[2].0, "Saturation 8.5");
        assert_eq!(draw.texts[3].0, "Exhaustion 1.5");
        assert!(draw.texts.iter().all(|(_, _, _, shadow)| *shadow));

        let panel = draw.fills[0].0;
        let bar = draw.fills[1].0;
        let filled = draw.fills[2].0;
        assert_eq!(panel[1], 2.0, "top-left corner margin");
        assert_eq!(bar[1], panel[1] + 14.0, "bar sits under the title row");
        assert!(filled[2] > 0.0 && filled[2] < bar[2], "bar is partial");
    }

    #[test]
    fn draw_hud_without_food_draws_only_the_placeholder_panel() {
        let plan = HudPlan::for_source(FoodSource::NoLocalPlayer);
        let mut draw = Recorder::default();
        let mut corners = Corners::new(320.0, 240.0, 0.0);
        draw_hud(&mut draw, &mut corners, &plan);

        assert_eq!(draw.fills.len(), 1, "no bar without a value");
        assert_eq!(draw.texts.len(), 4);
        assert_eq!(draw.texts[2].0, "Saturation --");
        assert!(draw.texts[3].0.contains("no local player"));
    }

    #[test]
    fn register_client_commands_advertises_every_usage() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        let mut event = RegisterClientCommandsEvent {
            commands: &mut commands,
        };
        Mod.register_client_commands(&mut host, &mut event);

        let usages: Vec<&str> = commands.iter().map(|c| c.usage.as_str()).collect();
        assert_eq!(
            usages,
            [
                "appleskin",
                "appleskin on",
                "appleskin off",
                "appleskin toggle",
                "appleskin status",
            ]
        );
        assert!(commands.iter().all(|c| c.level == 0));
    }

    #[test]
    fn command_hook_ignores_other_commands() {
        let mut host = FakeHost::new();
        let mut event = CommandEvent {
            command: "time set day",
            cancelled: false,
        };
        assert_eq!(Mod.command(&mut host, &mut event), Flow::Continue);
        assert!(!event.cancelled);
    }

    #[test]
    fn render_gui_post_returns_early_when_disabled() {
        let _guard = lock();
        set_overlay_enabled(false);
        let host = FakeHost::new();
        let mut draw = Recorder::default();
        let mut corners = Corners::new(320.0, 240.0, 0.0);
        let mut event = RenderGuiPostEvent {
            draw: &mut draw,
            corners: &mut corners,
        };
        Mod.render_gui_post(&host, &mut event);
        assert!(draw.fills.is_empty());
        assert!(draw.texts.is_empty());
    }
}
