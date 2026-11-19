# Mod queue

Machine-readable source: [`queue.json`](queue.json). The orchestrator starts the
highest-priority `queued` item when a slot is free; `in_progress` items are
already running. Statuses are honest: `partial`, `blocked`, `decision`,
`rewrite` and `not-a-mod` are not “done”.

## In progress

No active slot. The independent P0 queue is empty; the next work is **Create**
(trains/UI/machines), which unblocks the remaining mods.

## Next in queue

| Priority | Mod | Target | Depends on |
|---:|---|---|---|
| 7 | **Gravestone Curios Compat** | slots/backpack integration | Gravestone, Curios contract |
| 8 | **Central Kitchen** | Create automation for FD recipes | Farmer's Delight, Create |
| 9 | **Slice & Dice** | slicer/sprinkler | Farmer's Delight, Create |
| 10 | **Storage Drawers Create Compat** | extraction/insertion/contraptions | Storage Drawers, Create |

## Waiting on Create

Create is `partial`: trains, several machines and the UI are still missing.
These addons start only after the relevant Create subsystem is stable.

- Steam 'n' Rails (after trains)
- Create Railways Navigator (after stations/schedules)
- Create Enchantment Industry
- Create Shuffle Filter
- Create Dragons Plus (audit first)
- Stam1o Create Tweaks (server rules only)

## Community / server

- FTB Teams → FTB Chunks → FTB Quests: **ARR reimplementation**, no code copy.
- Simple Voice Chat: **ARR**, new protocol and permissions.
- Auth `mr_auth`: **dropped** — `online_mode=true` is sufficient; no distinct
  Cogtopia need is documented.
- KubeJS: rewrite the **16 scripts** (~1,036 lines) natively; Rhino disappears.

## Blocked

- **Sable P1** (body, collisions, compound colliders, client transform):
  Horizon issues #18407, #18408, #18409.
- **Create Pattern Schematics**: ARR, written permission or replacement.
- **Sophisticated Backpacks** (+ Create integration): ARR, permission or
  clean-room replacement.
- **Power Grid** wires/rendering/UI: needs block placement/rendering work.
- **Going Nuclear** turbine/fluid/radiation/multiblock/UI: needs fluid and
  hazard layers.

## Done

| Mod | State | Tests | Package |
|---|---|---:|---:|
| Sable | P0 anchor | 8 | 22,314 B |
| Polymorph | P0 per-player recipe choices | 12 | 23,596 B |
| Power Grid | P3 connector + registry + DC solver + wires | 46 | 53,639 B |
| Going Nuclear | P3 kinetics + thermal/steam + numeric turbine | 50 | 57,300 B |
| Farmer's Delight | P0 cooking pot (inventory, heat, timer) | 15 | 27,952 B |
| Storage Drawers | P0 drawer (4 slots, capacity, lock/void) | 19 | 31,315 B |
| AppleSkin | P0 client HUD (hunger/saturation) | 15 | 11,474 B |
| Jade | P0 client inspection overlay | 13 | 16,081 B |
| Gravestone | P0 grave (41 slots, XP, death/restore) | 28 | 39,907 B |
| Cogtopia Teams | P0 /team data + commands | 16 | 29,667 B |
| Cogtopia Claims | P0 /claim registry | 17 | 29,661 B |
| Cogtopia Quests | P0 /quest progress | 16 | 24,143 B |
| Cogtopia Scripts | P0 3/16 scripts ported, 11 blocked | 16 | 21,724 B |

## Not mods

JEI is dropped in favour of the native recipe UI. Architectury, BaguetteLib,
Curios, DragonLib and KotlinForForge become minimal Rust contracts; FTB Library
and Sophisticated Core are replaced by internal contracts, not ported.
