# Cogtopia Horizon — mods P0/P1/P2 (0.2.0)

**This is still not a playable modpack.** It adds three real Horizon native mod
projects on top of the 0.1.0 vehicle cores. They register blocks, block entities,
NBT, commands and lab-grade simulations; none of them renders a vehicle or
claims parity with the Java mods.

## Mods

| Mod | State | Tests | Package |
|---|---|---:|---:|
| `sable` | P0 anchor: `sable:subworld_anchor`, NBT, `/sable-anchor set\|get` | 8 | 22,314 B |
| `powergrid` | P2 connector + level registry + vendored DC solver, `/powergrid info\|set\|solve\|prune` | 34 | 44,128 B |
| `goingnuclear` | P2 reactor controller: six-group kinetics + thermal/steam, NBT v3, `/goingnuclear info\|set\|step\|coolant\|vent` | 39 | 47,513 B |

All three pass `cargo horizon-mod check` (host + wasm32), `cargo test`,
`cargo horizon-mod build`, and package `check`.

## Workspace

- **279 tests** across `cogtopia-physics-api`, `sable-core`,
  `simulated-core`, `aeronautics-core`, `offroad-core`, `powergrid-core` and
  `cogtopia-testkit`.
- CI green on every push; `cargo fmt --all --check` and
  `cargo clippy --workspace --all-targets -D warnings`.

## Oracle-backed numbers

- Sable 2.0.3: gravity 10.951 m/s², damping 0.08962 s⁻¹, stone 2.0 numeric
  mass units/block, exact COM/inertia.
- Simulated swivel: k=1600 s⁻², d=40 s⁻¹.
- Offroad: k=400·ScrollValue N/m per wheel, d≈0.0265·k, travel 0.9687 m,
  viscous drag λ_roll=0.880, λ_lat=7.624.
- Aeronautics: T linear in ω, T ∝ n_sail^0.664, free law
  `T=3.409·ω^1.0598·n^0.6745` (RMSE 5.39 N).

## Known limits

- Sable free-fall **position** parity remains 116.7 mm against 5 mm.
- No Sable body entity, collisions, compound colliders, client transform or
  rendering: blocked by Horizon issues #18407, #18408, #18409.
- Power Grid has no wire block/rendering/UI; it is a connector + registry +
  solver bridge.
- Going Nuclear has no turbine, real fluid, radiation, multiblock or UI; steam
  and heat are numeric lab models.
- No in-game client validation on the build nodes.

## Legal

Code is MIT. Java mods and Minecraft assets are not distributed; see
`THIRD_PARTY_NOTICES.md`.
