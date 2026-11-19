# Cogtopia Horizon — Power Grid P3, Going Nuclear P3 (0.4.0)

**Still not a playable modpack.** This release deepens the two energy mods with
explicit DC wires and a numeric turbine/electric stage. No rendering, fluid,
turbine block, radiation or UI.

## Changes

### Power Grid P3

- `WireRecord { network_id, a, b, resistance }`, unordered pair, one wire per
  pair, max 4096 wires/network.
- `/powergrid wire <network> <node_a> <node_b> <resistance>`,
  `/powergrid unwire`, `/powergrid wires`, `solve` includes them.
- Explicit wire wins over an implicit `connections` pair; warning printed.
- 46 tests, package **53,639 B**.

### Going Nuclear P3

- Numeric turbine stage: pressure/steam → rpm → shaft/electric power, load
  curve, efficiency, overpressure relief.
- NBT v4 with v3/v2/v1 migration.
- `/goingnuclear turbine <0..1>`.
- Sample: 26.64 bar, 1,440 rpm, 1.590 kW shaft, 1.133 kW electric at load 0.75.
- 50 tests, package **57,300 B**.

## Current mod set (13)

Sable P0, Power Grid P3, Going Nuclear P3, Farmer's Delight P0, Storage Drawers
P0, AppleSkin P0, Jade P0, Polymorph P0, Gravestone P0, Cogtopia Teams P0,
Cogtopia Claims P0, Cogtopia Quests P0, Cogtopia Scripts P0.

All pass `cargo horizon-mod check` (host + wasm32), `cargo test`,
`cargo horizon-mod build`, and package `check`.

## Workspace

- **279 tests** across API, vehicle cores, `powergrid-core` and testkit.
- CI green, fmt/clippy clean.

## Known limits

- No wire block/rendering/durable wires; no Power Grid UI/voltmeter.
- No real fluid, turbine block, Create rotation, radiation, multiblock or UI.
- Sable body/collision/render blocked by #18407/#18408/#18409.
- Create completion still the gate for trains, UI, addons and the remaining
  dependency mods.
- No in-game client validation on CT 152.

## Legal

Code is MIT. Java mods and Minecraft assets are not distributed; see
`THIRD_PARTY_NOTICES.md`.
