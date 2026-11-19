# `crates/` — vehicle engine cores

These crates are the Rust foundation for the four vehicle systems of the
Cogtopia pack:

| Crate | Java reference | Role |
|---|---|---|
| `cogtopia-physics-api` | — | frozen shared contract: units, ids, bodies, forces, snapshots |
| `sable-core` | Sable 2.0.3 | sub-worlds, block colliders, Rapier fixed step, raycasts, persistence |
| `simulated-core` | Simulated 1.3.0 | assemblies, exposed faces, soft constraints, controls |
| `aeronautics-core` | Aeronautics 1.3.0 | lift, drag, stall, propellers, buoyancy |
| `offroad-core` | Offroad 1.3.0 | suspension, tyres, engine, brakes, steering |
| `powergrid-core` | Power Grid 0.5.5.1 | deterministic DC solver and world topology/persistence |
| `cogtopia-testkit` | — | deterministic scenarios, snapshot replay, JSON reports |

**These are not playable mods.** No block, item, entity, recipe, asset or
network registration lives here. A playable mod still owes a `horizon-mod.toml`,
SDK hooks, content, rendering, save migration and two-client validation. See
[`../docs/physics-workstreams.md`](../docs/physics-workstreams.md) and
`PORTING_PLAN.md` §2.

## Build

```sh
cd crates
CARGO_TARGET_DIR=/root/work/target cargo test --workspace
```

The Vault is a source store, not a build directory: never let Cargo write
`target/` into it.

## Licences

The Java reference projects must not be decompiled or copied. Sable is
PolyForm Shield; Aeronautics/Simulated/Offroad and the extracted pack JARs keep
their own terms. These crates are written from public behaviour, the pack's
observable data and the porting plan, and are MIT-licensed as original work.
Any asset, model or texture reuse requires a separate documented permission.
