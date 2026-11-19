# Cogtopia Horizon — 13 mods P0/P1/P2 (0.3.0)

**Still not a playable modpack.** This release adds the independent native mods
built on the 0.2.0 foundations. They register blocks, block entities, NBT,
commands and lab-grade data/simulation; rendering, assets and in-game client
validation remain largely absent.

## Mods

| Mod | State | Tests | Package |
|---|---|---:|---:|
| Sable | P0 anchor | 8 | 22,314 B |
| Power Grid | P2 connector + registry + DC solver | 34 | 44,128 B |
| Going Nuclear | P2 kinetics + thermal/steam | 39 | 47,513 B |
| Farmer's Delight | P0 cooking pot | 15 | 27,952 B |
| Storage Drawers | P0 drawer | 19 | 31,315 B |
| AppleSkin | P0 client HUD | 15 | 11,474 B |
| Jade | P0 client inspection | 13 | 16,081 B |
| Polymorph | P0 recipe choices | 12 | 23,596 B |
| Gravestone | P0 grave + inventory/XP | 28 | 39,907 B |
| Cogtopia Teams | P0 `/team` | 16 | 29,667 B |
| Cogtopia Claims | P0 `/claim` | 17 | 29,661 B |
| Cogtopia Quests | P0 `/quest` | 16 | 24,143 B |
| Cogtopia Scripts | P0 3/16 KubeJS scripts | 16 | 21,724 B |

All 13 pass `cargo horizon-mod check` (host + wasm32), `cargo test`,
`cargo horizon-mod build`, and package `check`.

## Workspace

- **279 tests** across the API, four vehicle cores, `powergrid-core` and the
  testkit.
- CI green on every push; fmt and clippy clean.

## Decisions

- `mr_auth` is **dropped**: `online_mode=true` is sufficient.
- JEI is dropped; native recipe UI is the target.
- FTB/Sophisticated/Pattern/Voice Chat remain ARR and are not copied.

## Known limits

- No Sable body/collision/render layer (#18407/#18408/#18409).
- No Create completion yet: trains, UI, many machines and addons are blocked.
- Power Grid has no wire block/rendering/UI.
- Going Nuclear has no turbine/fluid/radiation/multiblock/UI.
- Claims have no protection hook yet; teams/claims/quests are not integrated.
- No in-game client validation on CT 152.

## Legal

Code is MIT. Java mods and Minecraft assets are not distributed; see
`THIRD_PARTY_NOTICES.md`.
