# Cogtopia Horizon — mods to port (English)

This is the English working list for explaining the project. It follows
`reports/horizon-mod-selection.csv`: **139 audited JARs**, of which **40 are
selected**, **51 are dropped**, **46 are deferred**, and **2 are rewritten
natively** (KubeJS and Rhino). The target is **Minecraft 26.3 on Horizon Rust**;
the source pack is **Minecraft 1.21.1 / NeoForge**.

The 40 selected JARs are not 40 mods to rewrite one by one. Five are Java
libraries that become small Rust contracts, one is a runtime that disappears,
and several are client UI replacements. The table says which action applies.

## Core physics and vehicles

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| Create | `create-1.21.1-6.0.10.jar` | `create` | Native port, then stable Rust contracts for addons | Partial: legacy 0.9.0 core; candidate `4206494` built natively on Horizon `9f42064` (322 tests); 114-injection audit: 71 direct API, 16 renamed, 16 architectural, 11 engine gaps; current-SDK slices (motor, shaft, small/large cogs, gearbox, clutch, gearshift, mechanical press, belt, kinetic-powered belts, mechanical mixer and basin, mechanical saw, encased fan, client rotor renderer prototype, press ITEMS capability, belt-to-press feed, hopper output, 2:1 ratio, 90° turn, signed RPM, NBT v2, 46 tests) validated in-game; contraptions, trains, UI and many machines pending |
| Sable | `sable-neoforge-1.21.1-2.0.3.jar` | `sable` | Deep port: sub-worlds, rigid bodies, collisions, persistence, network | Engine core `sable-core` done (59 tests); mod P0 anchor block entity built; body/collision layer blocked by Horizon API gaps |
| Create Aeronautics bundle | `create-aeronautics-bundled-1.21.1-1.3.0.jar` | `aeronautics_bundled` | Split into three separate Horizon modules | `simulated-core` (73 tests), `aeronautics-core` (35), `offroad-core` (27); no mod layer |
| Going Nuclear | `goingnuclear-0.512-6.jar` (target stable `0.512-8`) | `goingnuclear` | Separate `goingnuclear` mod: reactor, steam, radiation, UI | P3 controller: kinetics + thermal/steam + numeric turbine (50 tests, NBT v4, 57 300 o); fluid, turbine block, radiation, multiblock, UI pending |

The bundle contains **Simulated 1.3.0** (assemblies, constraints, controls),
**Aeronautics 1.3.0** (lift, drag, propellers, buoyancy) and **Offroad 1.3.0**
(wheels, suspension, engine, brakes). Horizon keeps them as three explicit
modules, not one opaque JAR.

## Create machinery, trains and addons

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| Power Grid | `powergrid-mc1.21.1-0.5.5.1.jar` | `powergrid` | Separate mod; move the existing Rust solver into it | P3 connector + registry + DC solver + wires, `/powergrid info\|set\|solve\|prune\|wire\|unwire` (46 tests, 53 639 o); no block/rendering/UI |
| Steam 'n' Rails | `railways-0.2.1+neoforge-mc1.21.1.jar` | `railways` | Port after Create trains | Not started |
| Create Railways Navigator | `createrailwaysnavigator-neoforge-1.21.1-beta-0.9.1-C6.jar` | `createrailwaysnavigator` | Port after stations and schedules | Not started |
| Create Enchantment Industry | `create-enchantment-industry-2.4.2.jar` | `create_enchantment_industry` | Port liquid XP, machines and recipes | Not started |
| Create Shuffle Filter | `create-shufflefilter-2.1.0-neo.jar` | `createshufflefilter` | Small machine and menu port | Not started |
| Create Pattern Schematics | `create_pattern_schematics-2.0.10.jar` | `create_pattern_schematics` | **ARR**: written permission or replacement required | Blocked |
| Create Dragons Plus | `CreateDragonsPlus-1.11.2b.jar` | `create_dragons_plus` | Audit each feature, then port the retained subset | Not started |
| Stam1o Create Tweaks | `Stam1oCreateTweaks-1.0.8+1.21.1-Neo.jar` | `stam1ocreatetweaks` | Reimplement only the server rules that are actually used | Not started |

## Storage

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| Storage Drawers | `StorageDrawers-neoforge-1.21.1-13.11.4.jar` | `storagedrawers` | Native port: drawers, upgrades, controller, rendering | P0 drawer built (19 tests, 31 315 o); upgrades/controller/rendering pending |
| Storage Drawers Create Compat | `storage-drawers-create-compat-1.0.1.jar` | `mr_storage_drawerscreatecompat` | Integration after both systems exist | Not started |
| Sophisticated Backpacks | `sophisticatedbackpacks-1.21.1-3.25.64.1933.jar` | `sophisticatedbackpacks` | **ARR**: permission or replacement required | Blocked |
| Sophisticated Backpacks Create Integration | `sophisticatedbackpackscreateintegration-1.21.1-0.1.7.119.jar` | `sophisticatedbackpackscreateintegration` | Integration after backpacks and Create | Not started |
| Sophisticated Core | `sophisticatedcore-1.21.1-1.4.60.2057.jar` | `sophisticatedcore` | Do not port the library; absorb only the needed contracts | N/A |

## Food

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| Farmer's Delight | `FarmersDelight-1.21.1-1.3.2.jar` | `farmersdelight` | Native port: crops, knives, cooking pot, cutting board, stove, meals | P0 cooking pot built (15 tests, 27 952 o); crops, knives, recipes, assets pending |
| Create Central Kitchen | `create-central-kitchen-2.5.0.jar` | `create_central_kitchen` | Create automation for the retained recipes | Not started |
| Slice & Dice | `sliceanddice-forge-4.2.4.jar` | `sliceanddice` | Slicer/sprinkler integration after FD and Create | Not started |

## Teams, claims and quests

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| FTB Teams | `ftb-teams-neoforge-2101.1.10.jar` | `ftbteams` | **ARR**: reimplement teams in Cogtopia | P0 Cogtopia Teams built (16 tests, 29 667 o); claims/quests integration pending |
| FTB Chunks | `ftb-chunks-neoforge-2101.1.20.jar` | `ftbchunks` | **ARR**: reimplement claims and protections | P0 Cogtopia Claims built (17 tests, 29 661 o); enforcement hook/Teams bridge pending |
| FTB Quests | `ftb-quests-neoforge-2101.1.27.jar` | `ftbquests` | **ARR**: data converter + native quest system | P0 Cogtopia Quests built (16 tests, 24 143 o); GUI/converter/rewards pending |
| FTB Library | `ftb-library-neoforge-2101.1.32.jar` | `ftblibrary` | Do not port; replace with internal Cogtopia contracts | N/A |

## Client essentials

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| AppleSkin | `appleskin-neoforge-mc1.21-3.0.9.jar` | `appleskin` | Native HUD extension for hunger/saturation | P0 client HUD built (15 tests, 11 474 o); in-game validation pending |
| EMI | `emi-1.1.24+1.21.1+neoforge.jar` | `emi` | Native recipe/uses UI, not a port | Not started |
| EMI Loot | `emi_loot-0.7.9+1.21+neoforge.jar` | `emi_loot` | Only the useful loot/uses functions | Not started |
| JEI | `jei-1.21.1-neoforge-19.27.0.343.jar` | `jei` | Drop; retained only so EMI can consume JEI-only plugins | N/A |
| Jade | `Jade-1.21.1-NeoForge-15.10.5.jar` | `jade` | Native inspection overlay | P0 client overlay built (13 tests, 16 081 o); `EntityRef::kind` client contract gap; in-game validation pending |
| Jade Addons | `JadeAddons-1.21.1-NeoForge-6.1.0.jar` | `jadeaddons` | Small integrations after their mods exist | Not started |

## Server services

| Mod | Selected JAR | Mod ID | Horizon action | Status |
|---|---|---|---|---|
| Auth | `auth-v1.5.1.jar` | `mr_auth` | Drop: `online_mode=true` is sufficient; no distinct need documented | Dropped |
| Gravestone | `gravestone-neoforge-1.21.1-1.0.37.jar` | `gravestone` | Small native death/inventory mod | P0 grave built (28 tests, 39 907 o); in-game capture/restore validation pending |
| Gravestone Curios Compat | `gravestonecurioscompat-1.21.1-NeoForge-4.0.2.jar` | `gravestonecurioscompat` | After slots and backpacks exist | Not started |
| Polymorph | `polymorph-neoforge-1.1.0+1.21.1.jar` | `polymorph` | Native recipe-choice persistence/UI | P0 per-player choices built (12 tests, 23 596 o); no crafting hook/GUI yet |
| Simple Voice Chat | `voicechat-neoforge-1.21.1-2.6.20.jar` | `voicechat;voicechat_api` | **ARR**: new protocol and permissions | Not started |

## Java libraries replaced by Rust contracts

These five JARs are selected only because gameplay mods depend on them. They
are **not** ported as standalone mods; the Rust port exposes only the contracts
that are actually used.

| Library | Selected JAR | Mod ID | Action |
|---|---|---|---|
| Architectury | `architectury-13.0.8-neoforge.jar` | `architectury` | Minimal Rust contract |
| BaguetteLib | `baguettelib-1.21.1-NeoForge-2.0.3.jar` | `baguettelib` | Minimal Rust contract |
| Curios | `curios-neoforge-9.5.1+1.21.1.jar` | `curios` | Minimal slot contract |
| DragonLib | `dragonlib-neoforge-1.21.1-beta-3.0.28.jar` | `dragonlib` | Minimal Rust contract |
| KotlinForForge | `kotlinforforge-5.11.0-all.jar` | — | No Kotlin runtime in Horizon |

## Rewritten, not ported (2)

| Mod | Selected JAR | Action |
|---|---|---|
| KubeJS | `kubejs-neoforge-2101.7.2-build.368.jar` | Rewrite the pack's **16 scripts** (~1,036 lines) as native Cogtopia declarations/hooks; P0: 3/16 ported, 11 blocked, 2 dropped (16 tests, 21 724 o) |
| Rhino | `rhino-2101.2.7-build.85.jar` | Drop the JavaScript runtime; it disappears with KubeJS |

## Not in the first target

- **51 dropped JARs**: decorative or already covered by Horizon (for example
  Advancement Plaques, some FTB/EMI duplicates, client shaders and
  performance mods).
- **46 deferred JARs**: optional or unproven for the first multiplayer build
  (for example Amendments, Armor Poser, extra decoration).

The full per-JAR reasons are in `reports/horizon-mod-selection.csv`, and the
execution order is in `PORTING_PLAN.md` (lots 2–12).

## Legal note

Create is MIT. Sable is PolyForm Shield. Simulated/Aeronautics/Offroad, FTB,
Sophisticated and several others are All Rights Reserved or have specific
terms. This list does **not** grant permission to copy their code or assets.
Each ARR mod needs written permission, a free replacement, or a clean-room
reimplementation from observable behaviour. No Java JAR or Minecraft asset is
distributed with this project.
