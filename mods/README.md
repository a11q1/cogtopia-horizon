# `mods/` — Horizon mod projects

All projects target **Minecraft 26.3 / Horizon Rust**, pinned to
`nightly-2026-11-18-0b14f8a` (`0b14f8acfd97fa2c750e42795249dcc981178ca4`),
package format 6, API 0.2. The SDK is fetched by `cargo horizon-mod` into
`.horizon/sdk/` and is never committed.

| Project | State | What it does | Blocked by |
|---|---|---|---|
| `create/` | **P0/P3 built + in-game** | `create:creative_motor`, `shaft`, `cogwheel`, `large_cogwheel`, `gearbox`, `clutch`, `gearshift`, `mechanical_press`, `belt`, `mechanical_mixer`, `basin`, `mechanical_saw`, `encased_fan`; ticked RPM/stress network, 2:1 ratio, 90° gearbox, redstone control, press/belt/mixer/saw/fan, client rotor renderer prototype, NBT v2 (46 tests, 81,345 B) | trains, more machines, contraptions, graphical/two-client validation |
| `sable/` | **P0 built** | `sable:subworld_anchor` block entity, NBT v1, `/sable-anchor set\|get` | #18407 body spawn, #18408 colliders/joints/CCD, #18409 client transform |
| `powergrid/` | **P3 built** | `powergrid:connector` + registry + vendored DC solver + explicit wires, `/powergrid info\|set\|solve\|prune\|wire\|unwire` | wire block/rendering/UI/durable wires |
| `goingnuclear/` | **P3 built** | `goingnuclear:reactor_controller` + six-group kinetics + thermal/steam + numeric turbine (NBT v4, `/goingnuclear info\|set\|step\|coolant\|vent\|turbine`) | real fluid/turbine block/radiation/multiblock/rendering layers |
| `farmersdelight/` | **P0 built** | `farmersdelight:cooking_pot`, 6-slot inventory, heat/timer, `/cookingpot info\|insert\|heat\|start` | recipes/assets/crops/effects later |
| `storagedrawers/` | **P0 built** | `storagedrawers:drawer`, 4-slot inventory, capacity 32, lock/void, `/drawers info\|insert\|extract\|lock\|void` | rendering/upgrades/controller/Create compat later |
| `appleskin/` | **P0 built** | client HUD (hunger/saturation), `/appleskin on\|off\|toggle\|status` | in-game client validation later |
| `jade/` | **P0 built** | client inspection overlay, `crosshair_target`, `/jade on\|off\|toggle\|status` | entity type API gap; in-game validation later |
| `gravestone/` | **P0 built** | `gravestone:grave` block entity, 41-slot inventory/XP death snapshot, `/gravestone info\|restore\|remove\|expire` | in-game validation of death placement later |
| `polymorph/` | **P0 built** | per-player recipe choices, `/polymorph choose\|list\|clear` | crafting hook/GUI missing |
| `gravestone/` | **P0 built** | `gravestone:grave`, 41 slots + XP, death capture/restore/expire | in-game capture/restore validation; Curios slots later |
| `cogtopiateams/` | **P0 built** | `/team create\|invite\|join\|leave\|info\|kick\|disband`, level attachment | claims/quests integration later |
| `cogtopiaclaims/` | **P0 built** | `/claim here\|unclaim\|info\|list\|transfer`, chunk registry | no protection hook yet; Teams bridge later |
| `cogtopiaquests/` | **P0 built** | `/quest list\|start\|progress\|complete\|claim`, 3 built-in quests | no GUI/converter/item rewards yet |
| `cogtopiascripts/` | **P0 built** | 3/16 KubeJS scripts ported (tags + enderman grief + light fix), `/cogtopiascripts status` | 11 blocked by unported items/mods |
| `jade/` | **P0 built** | client inspection overlay: crosshair block/entity id, position, block entity NBT summary, `/jade on\|off\|toggle\|status` | in-game client validation later |
| `polymorph/` | **P0 built** | `polymorph:recipe_choices` player attachment, NBT v1, `/polymorph choose\|list\|clear`, client stub | crafting-screen / GUI API for the real hook |
| `sable-spike/` | spike | Minimal native command + content block; toolchain proof | none (not gameplay) |

Current work queue: [`QUEUE.md`](QUEUE.md) / [`queue.json`](queue.json).

## Build a project

On the build node (CT 152), from the project directory:

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/<id>.hmod
```

The native build is compiled by the launcher on the player's machine against
the exact pinned build. A `.hmod` that passes `check` is not proof of in-game
behaviour: the labs have no Horizon client.

## What P0 is not

P0 is **persistence and content registration for server-side mods**, and a
**read-only HUD/overlay** for client mods. It does not spawn a body, simulate
physics, render a vehicle, or claim parity. The playable layers still need the
Horizon API issues listed in `docs/horizon-api-gaps.md`.
