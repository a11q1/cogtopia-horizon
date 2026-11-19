//! `cogtopiascripts` P0: the KubeJS dependency of the pack, replaced by data
//! and two small native server rules, without Rhino and without JavaScript.
//!
//! The pack shipped sixteen KubeJS scripts (1,036 lines). This mod does not
//! translate them line by line and does not embed a scripting runtime. It
//! carries:
//!
//! 1. a compiled **audit table** of the sixteen scripts ([`SCRIPT_TABLE`]),
//!    with a verdict per script (`port-data`, `port-native`, `drop`,
//!    `blocked`) and the reason. `/cogtopiascripts status` prints it;
//! 2. the two **data** edits that are legal and self-contained:
//!    `data/minecraft/tags/block/enderman_holdable.json` (replace, empty) and
//!    `data/minecraft/tags/item/dirt.json` (`remove` moss_block);
//! 3. two **native** rules, each with an explicit refusal set:
//!    - `stop_endermen`: `entity_mob_griefing` denies an enderman's take or
//!      place of a block; spawn, teleport and anger are explicitly not
//!      cancelled;
//!    - `light_fix`: a `minecraft:light` placed or broken queues
//!      `LevelRef::check_light` at its cell. The original script also set
//!      `destroySpeed = 0`; that override is refused because the SDK exposes
//!      block properties only for blocks the mod declares, not for vanilla
//!      ones.
//!
//! It deliberately does **not** port KubeJS recipes, loot modifiers, item
//! components, the `simplemagnet` item, the `justcreatepop` blocks, the
//! Create/Create Deco tags, or any asset. The report
//! `reports/workstreams/cogtopiascripts-p0.md` lists every blocked item and
//! its owner mod.
//!
//! There is no gameplay claim: the command reads the compiled table, the two
//! tag files are plain data, and no in-game client or server has exercised
//! the rules at the time of writing.
use std::sync::OnceLock;

use mod_api::{
    BlockKey, BlockState, BreakBlockEvent, Command, CommandInvocation, EntityMobGriefingEvent,
    EntityPlaceEvent, EntityTypeKey, Flow, Hooks, Host, RegisterCommandsEvent, Registrar,
    RegistrationContext, RunModCommandEvent, ServerHost, Text,
};

/// The command root, also the first literal every usage starts with.
pub const COMMAND: &str = "cogtopiascripts";
/// The only usage this build registers.
pub const USAGE: &str = "usage: /cogtopiascripts status";
/// The mod version shown by the status header.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// `minecraft:light`, the only block `light_fix` acts on.
const LIGHT_BLOCK_ID: &str = "minecraft:light";
/// `minecraft:enderman`, the only kind `stop_endermen` acts on.
const ENDERMAN_ID: &str = "minecraft:enderman";

/// Resolved `minecraft:light`; set once at registration. A `None` (tests, or
/// a registration that did not run) makes every light rule a no-op.
static LIGHT_BLOCK: OnceLock<BlockKey> = OnceLock::new();
/// Resolved `minecraft:enderman`, on the same life as [`LIGHT_BLOCK`].
static ENDERMAN: OnceLock<EntityTypeKey> = OnceLock::new();

/// What became of one KubeJS script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Carried by a plain data file (a tag), no code.
    PortData,
    /// Carried by a native server rule.
    PortNative,
    /// The script has no effect left in the Horizon pack; kept only as history.
    Drop,
    /// Not portable in P0: a missing mod, item or API surface is named.
    Blocked,
}

impl Verdict {
    /// The short label used by the status table and the report.
    pub const fn label(self) -> &'static str {
        match self {
            Self::PortData => "port-data",
            Self::PortNative => "port-native",
            Self::Drop => "drop",
            Self::Blocked => "blocked",
        }
    }

    /// Whether the script has a delivery in this package.
    pub const fn is_ported(self) -> bool {
        matches!(self, Self::PortData | Self::PortNative)
    }
}

/// One audited script. Every field is a compile-time fact: there is no file
/// scan at runtime and no code loading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptAudit {
    /// Path relative to the KubeJS root, as shipped by the Java pack.
    pub path: &'static str,
    /// What the script did, in one line.
    pub purpose: &'static str,
    /// The P0 verdict.
    pub verdict: Verdict,
    /// Where the port lives (`data/...`, `native: ...`) or `""` when nothing ships.
    pub port: &'static str,
    /// One-line reason shown by `/cogtopiascripts status`.
    pub note: &'static str,
    /// Mods or API surfaces the script needs, empty when it needs none.
    pub depends: &'static [&'static str],
}

impl ScriptAudit {
    /// Whether this row has a delivery in the package.
    pub const fn is_ported(&self) -> bool {
        self.verdict.is_ported()
    }
}

/// The sixteen scripts of `agency_tools/cogtopia-pack/kubejs/`, in path order
/// (13 server scripts, 3 startup scripts). The table is the source of truth
/// for the command and the report.
pub const SCRIPT_TABLE: [ScriptAudit; 16] = [
    ScriptAudit {
        path: "server_scripts/create_wrench.js",
        purpose: "Adds vanilla, Create, Create Deco and DnDesor blocks to the create:wrench_pickup block tag.",
        verdict: Verdict::Blocked,
        port: "",
        note: "Create, Create Deco and DnDesor are not ported; create: is not this mod's namespace",
        depends: &["create", "createdeco", "dndecor"],
    },
    ScriptAudit {
        path: "server_scripts/json_recipes.js",
        purpose: "Create recipes: copper filling/deploying/sandpaper, item_application, splashing, haunting, compacting, mechanical_crafting, crushing, sequenced_assembly.",
        verdict: Verdict::Blocked,
        port: "",
        note: "create:* recipe kinds and items (refined_radiance, shadow_steel, track_phantom) are not ported",
        depends: &["create", "railways", "create_sa"],
    },
    ScriptAudit {
        path: "server_scripts/light/light_drop.js",
        purpose: "Breaking minecraft:light replaces it with air and drops a light item carrying block_state, light_level and a custom name.",
        verdict: Verdict::Blocked,
        port: "",
        note: "native rule budget spent; needs block_drops plus a block_state/custom_data/custom_name stack",
        depends: &[],
    },
    ScriptAudit {
        path: "server_scripts/light/light_swap.js",
        purpose: "Shapeless recipes: light 15 from glowstone dust and #c:glass_blocks, then the fifteen one-step level cycles.",
        verdict: Verdict::Blocked,
        port: "",
        note: "#c:glass_blocks is empty in the bare Horizon target; the 1.21.1 component form is not a verified 26.3 recipe form",
        depends: &["c:glass_blocks"],
    },
    ScriptAudit {
        path: "server_scripts/recipes_add.js",
        purpose: "Two 3x3 shaped recipes: 4x create:refined_radiance_casing and 4x create:shadow_steel_casing.",
        verdict: Verdict::Blocked,
        port: "",
        note: "create:refined_radiance, create:shadow_steel and their casings are not ported",
        depends: &["create"],
    },
    ScriptAudit {
        path: "server_scripts/recipes_remove.js",
        purpose: "Removes recipes of Sophisticated Backpacks, Create SA and Easy Villagers, with a manual-only rename path.",
        verdict: Verdict::Drop,
        port: "",
        note: "the target mods are absent from the Horizon pack; there is no recipe left to remove",
        depends: &["sophisticatedbackpacks", "create_sa", "easy_villagers"],
    },
    ScriptAudit {
        path: "server_scripts/simplemagnet/simplemagnet.js",
        purpose: "Magnet: sneak-use toggles it, a player tick pulls item entities within ten blocks and clears their pickup delay.",
        verdict: Verdict::Blocked,
        port: "",
        note: "simplemagnet:simple_magnet does not exist in the port; needs item use, player tick and entity motion",
        depends: &["simplemagnet"],
    },
    ScriptAudit {
        path: "server_scripts/simplemagnet/simplemagnet_recipe.js",
        purpose: "Shaped recipe for simplemagnet:simple_magnet (iron, lapis, brass ingot, polished rose quartz).",
        verdict: Verdict::Blocked,
        port: "",
        note: "the output item and create:brass_ingot / create:polished_rose_quartz are not ported",
        depends: &["simplemagnet", "create"],
    },
    ScriptAudit {
        path: "server_scripts/stop_endermen.js",
        purpose: "Empties minecraft:enderman_holdable so endermen cannot pick blocks up.",
        verdict: Verdict::PortData,
        port: "data/minecraft/tags/block/enderman_holdable.json",
        note: "tag replace with no values, plus the native entity_mob_griefing guard",
        depends: &[],
    },
    ScriptAudit {
        path: "server_scripts/tags.js",
        purpose: "Removes minecraft:moss_block from the minecraft:dirt item tag.",
        verdict: Verdict::PortData,
        port: "data/minecraft/tags/item/dirt.json",
        note: "values empty plus remove: the Horizon tag loader applies removals after additions",
        depends: &[],
    },
    ScriptAudit {
        path: "server_scripts/tooltips.js",
        purpose: "Adds a tooltip line to every @justcreatepop item and to create:blaze_burner.",
        verdict: Verdict::Blocked,
        port: "",
        note: "justcreatepop and Create are not ported; a tooltip on an absent item has no effect",
        depends: &["justcreatepop", "create"],
    },
    ScriptAudit {
        path: "server_scripts/trial_pops.js",
        purpose: "LootJS: adds fifteen justcreatepop items to the two trial-chamber reward tables.",
        verdict: Verdict::Blocked,
        port: "",
        note: "LootJS is not ported and the justcreatepop items are absent; a mod may write vanilla tags only, not loot tables",
        depends: &["justcreatepop", "lootjs"],
    },
    ScriptAudit {
        path: "startup_scripts/justcreatepop/justcreatepop.js",
        purpose: "Declares fifteen cardinal 'pop' blocks (cutout, candle sound, box 2/0/2..14/16/14).",
        verdict: Verdict::Blocked,
        port: "",
        note: "P1 content: fifteen block declarations plus blockstates, models, textures and cutout render",
        depends: &["justcreatepop"],
    },
    ScriptAudit {
        path: "startup_scripts/light_fix.js",
        purpose: "Changes minecraft:light: destroy speed 0 and no tool requirement.",
        verdict: Verdict::PortNative,
        port: "native: light_fix (entity_place, break_block)",
        note: "queues check_light on place and break; the destroySpeed/requiresTool override is refused",
        depends: &[],
    },
    ScriptAudit {
        path: "startup_scripts/modid_change.js",
        purpose: "Renames the KubeJS, Create Deco and Create Encased mods in the mods screen.",
        verdict: Verdict::Drop,
        port: "",
        note: "cosmetic only, no SDK equivalent; Create Deco and Create Encased are not ported",
        depends: &["createdeco", "createcasing"],
    },
    ScriptAudit {
        path: "startup_scripts/simplemagnet/simplemagnet.js",
        purpose: "Declares the simplemagnet:simple_magnet item (unstackable, shift-use tooltip).",
        verdict: Verdict::Blocked,
        port: "",
        note: "the item declaration and its behaviour must land together (see the two magnet scripts)",
        depends: &["simplemagnet"],
    },
];

/// How many rows of the table carry each verdict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VerdictCounts {
    pub data: usize,
    pub native: usize,
    pub drop: usize,
    pub blocked: usize,
}

impl VerdictCounts {
    /// Count `table` in one pass.
    pub fn of(table: &[ScriptAudit]) -> Self {
        let mut counts = Self::default();
        for script in table {
            match script.verdict {
                Verdict::PortData => counts.data += 1,
                Verdict::PortNative => counts.native += 1,
                Verdict::Drop => counts.drop += 1,
                Verdict::Blocked => counts.blocked += 1,
            }
        }
        counts
    }

    /// Data plus native deliveries.
    pub const fn ported(&self) -> usize {
        self.data + self.native
    }
}

/// The compiled counts of [`SCRIPT_TABLE`], checked by the tests.
pub fn counts() -> VerdictCounts {
    VerdictCounts::of(&SCRIPT_TABLE)
}

/// The row whose `path` is exactly `path`, if any.
pub fn script(path: &str) -> Option<&'static ScriptAudit> {
    SCRIPT_TABLE.iter().find(|script| script.path == path)
}

/// Why a native rule did not act. Each variant is a deliberate refusal, not
/// an error path hidden from the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleRefusal {
    /// The entity handle is stale or its kind was not readable.
    UnknownEntityKind,
    /// The mob is not `minecraft:enderman`; the rule never touches another kind.
    NotEnderman,
    /// The block state's block was not readable.
    UnknownBlock,
    /// The block is not `minecraft:light`; the rule never touches another block.
    NotLight,
    /// A placement with no placer handle cannot resolve its level.
    NoPlacer,
    /// The placer (or the breaking player) has no readable level.
    NoLevel,
    /// A break with no acting player (console, block, async removal).
    NoActingPlayer,
    /// `LevelRef::check_light` answered false: stale, unloaded, out of height
    /// or client side, so nothing was queued.
    LightCheckRefused,
}

impl RuleRefusal {
    /// A stable lowercase token, used by the tests and the report.
    pub const fn label(self) -> &'static str {
        match self {
            Self::UnknownEntityKind => "unknown_entity_kind",
            Self::NotEnderman => "not_enderman",
            Self::UnknownBlock => "unknown_block",
            Self::NotLight => "not_light",
            Self::NoPlacer => "no_placer",
            Self::NoLevel => "no_level",
            Self::NoActingPlayer => "no_acting_player",
            Self::LightCheckRefused => "light_check_refused",
        }
    }
}

/// The outcome of testing one native rule against a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleOutcome {
    /// The rule applies to this target.
    Applied,
    /// The rule refuses this target for the named reason.
    Refused(RuleRefusal),
}

impl RuleOutcome {
    /// Whether the rule applies.
    pub const fn is_applied(self) -> bool {
        matches!(self, Self::Applied)
    }
}

/// `stop_endermen` decision: only `minecraft:enderman` is acted on.
///
/// The original script removed every `minecraft:enderman_holdable` entry,
/// which stops an enderman from *taking* a block. The native guard denies the
/// same mob's `entity_mob_griefing`, which covers taking and placing the block
/// it already carries. Spawn, teleport, anger and attacks are not griefing and
/// are explicitly left alone.
pub fn enderman_grief_outcome(kind: Option<&str>) -> RuleOutcome {
    match kind {
        Some(ENDERMAN_ID) => RuleOutcome::Applied,
        Some(_) => RuleOutcome::Refused(RuleRefusal::NotEnderman),
        None => RuleOutcome::Refused(RuleRefusal::UnknownEntityKind),
    }
}

/// `light_fix` decision: only `minecraft:light` is acted on.
pub fn light_fix_outcome(block_id: Option<&str>) -> RuleOutcome {
    match block_id {
        Some(LIGHT_BLOCK_ID) => RuleOutcome::Applied,
        Some(_) => RuleOutcome::Refused(RuleRefusal::NotLight),
        None => RuleOutcome::Refused(RuleRefusal::UnknownBlock),
    }
}

/// Whether `state` is the resolved `minecraft:light` block. A registration
/// that did not run, or a state of another block, answers false (refusal).
fn is_light(state: BlockState) -> bool {
    LIGHT_BLOCK
        .get()
        .is_some_and(|light| state.block() == *light)
}

/// The mod's hooks. A unit struct: the two registry keys live in statics so
/// the hot `entity_mob_griefing` path does no string allocation.
#[derive(Default)]
struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    /// Resolve the two vanilla keys once. `block_key` and `entity_type_key`
    /// are requests; an unknown id is refused at load, which is the wanted
    /// failure for a typo. No content is declared.
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        let _ = LIGHT_BLOCK.set(r.block_key(LIGHT_BLOCK_ID));
        let _ = ENDERMAN.set(r.entity_type_key(ENDERMAN_ID));
    }

    /// `/cogtopiascripts` and `/cogtopiascripts status`, both open to level 0:
    /// the command only prints the compiled audit, it changes nothing.
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new(COMMAND));
        event.commands.push(Command::new("cogtopiascripts status"));
    }

    /// Print the status table for `status`; every other shape is the usage
    /// line. A command of another mod is left to its owner (`Flow::Continue`).
    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        if event.command.literals.first().map(String::as_str) != Some(COMMAND) {
            return Flow::Continue;
        }
        let lines = match event.command.literals.get(1).map(String::as_str) {
            Some("status") if event.command.literals.len() == 2 => status_lines(),
            _ => vec![USAGE.to_owned()],
        };
        for line in lines {
            let _ = host.commands().feedback(Text::literal(line));
        }
        Flow::Cancel
    }

    /// `stop_endermen`: deny an enderman's block take/place. The hook is only
    /// asked for an actual griefing action, so clearing `can_grief` is exactly
    /// "this enderman does not change the world". A stale handle or another
    /// mob leaves the game's answer untouched (refusal).
    fn entity_mob_griefing(&self, host: &dyn Host, event: &mut EntityMobGriefingEvent) {
        let Some(enderman) = ENDERMAN.get() else {
            return;
        };
        if event.entity.kind(host) == Some(*enderman) {
            event.can_grief = false;
        }
    }

    /// `light_fix`, placement side: once a `minecraft:light` block is placed,
    /// queue a light check at its cell. The check is queued for the next light
    /// update, after the write, so a placement another listener cancels only
    /// wastes the check. A non-light block, no placer or no level is a refusal.
    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        if !is_light(event.state) {
            return Flow::Continue;
        }
        let Some(placer) = event.placer else {
            return Flow::Continue;
        };
        let Some(level) = placer.level(host) else {
            return Flow::Continue;
        };
        let _ = level.check_light(host, [event.pos.x, event.pos.y, event.pos.z]);
        Flow::Continue
    }

    /// `light_fix`, break side: the break event runs before the removal, and
    /// `check_light` is queued for the next light update, so the cell is
    /// recomputed after the block is air. The acting player names the level;
    /// a console or asynchronous break, or a non-light block, is a refusal.
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        if !is_light(event.state) {
            return Flow::Continue;
        }
        let Some(player) = host.players().acting_player() else {
            return Flow::Continue;
        };
        let Some(level) = player.level(host) else {
            return Flow::Continue;
        };
        let _ = level.check_light(host, event.pos);
        Flow::Continue
    }
}

/// The body of `/cogtopiascripts status`: a header, the counts, one row per
/// script and a disclaimer. No line claims that a rule was exercised in game.
fn status_lines() -> Vec<String> {
    let counts = counts();
    let mut lines = vec![
        format!(
            "cogtopiascripts {VERSION} - audit of {} KubeJS scripts (no Rhino, no JavaScript, no KubeJS code)",
            SCRIPT_TABLE.len()
        ),
        format!(
            "ported: {} (port-data {}, port-native {}) - dropped: {} - blocked: {}",
            counts.ported(),
            counts.data,
            counts.native,
            counts.drop,
            counts.blocked
        ),
        format!("  #  {:<11} {:<48} {}", "verdict", "script", "port / note"),
    ];
    for (index, script) in SCRIPT_TABLE.iter().enumerate() {
        let delivery = if script.port.is_empty() {
            script.note
        } else {
            script.port
        };
        lines.push(format!(
            "{:>3}  {:<11} {:<48} {}",
            index + 1,
            script.verdict.label(),
            script.path,
            delivery
        ));
    }
    lines.push(
        "status only: this command reads the compiled table, runs no script and touches no block, entity or recipe."
            .to_owned(),
    );
    lines
}

/// Build a command invocation for the tests and for a future console helper.
///
/// Not used by the hooks: the server parses `/cogtopiascripts status` before
/// `run_mod_command` is called.
pub fn invocation(literals: &[&str]) -> CommandInvocation {
    CommandInvocation::new(
        literals.iter().map(|word| (*word).to_owned()).collect(),
        Vec::new(),
        mod_api::DimensionKey::OVERWORLD,
        [0.0, 64.0, 0.0],
    )
}

#[cfg(test)]
mod tests;
