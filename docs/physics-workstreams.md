# Vehicle cores — workstream contract

Status: **engine work, not playable mods.** This document fixes what each of
the four big vehicle systems must deliver before any Horizon content or
registration work starts. It follows `PORTING_PLAN.md` §2 (the strict
definition of "ported") and §6 lots 5–6.

## Why cores first

Sable, Simulated, Aeronautics and Offroad depend on each other in that order.
Writing block, entity and rendering code before the shared physics contract is
stable would repeat the Create prototype's mistake: a binary that loads, with
no verified behaviour behind it. The cores below are ordinary Rust crates with
deterministic tests. They are the part that can be compared to Java oracles and
replayed without a game client.

A core passing its tests does **not** mean the mod is ported. The mod layer
(`mods/sable`, `mods/simulated`, `mods/aeronautics`, `mods/offroad`) still owes
manifests, IDs, assets, persistence, network sync and in-game validation.

## Status — 2026-11-18

All five workstreams are delivered as engine cores: 263 workspace tests green
(`cargo test --workspace` on CT 152), fmt and clippy clean. The testkit flies a
hovercraft to 4.9967 m, drives a rover 42.881 m, restores both from a mid-run
snapshot and reproduces byte-identical snapshots on a second run. A Java parity
scenario compares Sable 2.0.3: gravity 10.951 m/s², damping 0.08962 s⁻¹, stone
2.0 units/block; velocity (0.1467 %), impulse, inertia and COM match, while
free-fall **position** still fails at 116.7 mm. The opt-in integration profile
(`substeps`, `explicit_damping`) halves the velocity error but cannot express
Java's non-symplectic position rule (fraction ≈ 0.58). No mod layer, no in-game
validation; Lots 5 and 6 remain open. Details:
`reports/workstreams/README.md`.

## Frozen contract

`crates/cogtopia-physics-api` is frozen while the four workstreams run. It
defines units (1 block = 1 m, gravity 32 m/s²), `BodyId`, `SubworldId`,
`BodyDesc`, `BodyState`, `BlockCollider`, `MassProperties`, `RayHit`,
`StepConfig`, the `ForceSink`/`Environment`/`PhysicsWorld` traits and snapshots.

Rules:

- Do not edit `cogtopia-physics-api` from a workstream. Report a missing type
  or method to the orchestrator instead; parallel branches must not diverge.
- Do not add a dependency that is not already in that crate's `Cargo.toml`.
- Use `f64` in the contract. Only the Rapier boundary in `sable-core` converts
  to `f32`, once, in a named function.
- `BodyState::translation` is the body-frame origin; the centre of mass is
  queried through `ForceSink::centre_of_mass`. `apply_force_at` always receives
  world points and the backend applies torque about the centre of mass.
- Iterate bodies and collections in `BodyId`/`IVec3` order, never `HashMap`
  order, when the result affects physics or hashes.

## Workstreams

### S1 — `sable-core` (Lot 5)

Deliver:

- `SableWorld` implementing `PhysicsWorld` + `ForceSink` over Rapier 0.36 with
  the `enhanced-determinism` feature.
- Sub-world registry (`Subworld` from the API), world↔local conversion for
  body transforms and ray origins.
- Assembly spawn from a block list: one collider per block, density-derived
  mass, exact `MassProperties`, optional `mass_override`.
- Static terrain: batched blocks with per-block friction.
- Fixed-step accumulator (`advance(dt)` -> 0..=max_substeps fixed steps).
- Raycasts with `RayFilter`, returning body, block and normal.
- Snapshot/restore that preserves ids, order, velocities, sleep state and time.
- 15+ tests: analytic free fall, rest on a plane, box stack stability, mass
  scaling, off-centre impulse, raycast hit/miss/exclusion, snapshot round-trip,
  deterministic replay of 600 steps, chunked terrain seam.

Do not: implement blocks/items/entities, network codecs, rendering, or joints.
Joints are Simulated's soft-constraint job for now.

### S2 — `simulated-core` (Lot 6)

Deliver:

- `AssemblyPlan` from a list of block positions and an origin, with exposed
  faces grouped into `AttachmentPoint`s (position, outward normal, area).
- `ConstraintSpec` for fixed, hinge and slider constraints, solved as soft
  impulses through `ForceSink` (no backend joints required).
- `ConstraintSolver` with stiffness/damping, position and velocity error,
  iteration cap, and a documented stability condition.
- `ControlState` (throttle, steer, pitch, roll, yaw, brake) with clamping.
- `ContraptionSource` adapter trait: the Create contraption layer will provide
  blocks and local transforms; the core must not depend on Create types.
- Assembly mass/inertia via `MassProperties::from_blocks`.
- 12+ tests: exposed-face count for 1/2/8 blocks, assembly mass, fixed
  constraint closes a gap, hinge holds an offset, slider respects limits,
  solver never adds energy over 1 000 steps, detach removes only its constraint.

Do not: register anything, or require Rapier. It must build with only the API,
`glam` and `serde`.

### S3 — `aeronautics-core` (Lot 6)

Deliver:

- `AeroSurface` kinds: `Wing`, `ControlSurface` (pitch/roll/yaw axis, max
  deflection), `BluffBody` (drag), `Float` (buoyancy volume).
- `Propeller` with radius, axis, max RPM and thrust coefficient.
- `Aircraft` describing body id, surfaces, propellers and mass.
- `FlightInput` and `step()` applying forces at world-space surface points via
  `ForceSink`, using `Environment` for air density, wind and fluid.
- Model: dynamic pressure, lift slope with stall, quadratic drag, control
  deflection, propeller thrust `Ct·ρ·n²·D⁴`, reaction torque, Archimedes
  buoyancy plus submerged drag.
- 12+ tests: zero lift at zero AoA for a symmetric wing, lift grows with α,
  stall drop past the critical angle, drag scales with v², thrust with RPM²,
  buoyancy balances weight at the documented submerged fraction, no force in
  vacuum, symmetric inputs produce zero net torque.

Do not: read keys, draw a HUD, or know about Minecraft. Inputs arrive as data.

### S4 — `offroad-core` (Lot 6)

Deliver:

- `Wheel` (mount point, radius, suspension rest/stiffness/damping, friction,
  steerable, driven) and `Vehicle` (body, wheels, mass, engine curve, brake).
- Raycast suspension along the body's local down axis through `PhysicsWorld`
  raycasts, spring + damper, normal force clamped at zero.
- Tyre model: longitudinal/lateral slip proxy, friction circle clamped by
  `mu·Fz`, rolling resistance, engine torque curve with RPM limits, braking,
  steering geometry (Ackermann optional, document the choice).
- `DriveInput` and `step()` returning telemetry (contacts, RPM, speed, slip).
- 12+ tests: static ride height solves `k·x = m·g/n`, bump damping, no force
  when airborne, acceleration bounded by `mu·g`, braking distance monotonic,
  steering produces yaw moment, reversed input brakes instead of accelerating.

Do not: depend on Rapier or on Aeronautics. Forces only through `ForceSink`.

### T1 — `cogtopia-testkit`

Build after S1–S4 have compiling APIs:

- Scenario harness with block-built platforms and a fixed input trace.
- `hovercraft` scenario: Sable body + Simulated assembly + Aeronautics lift,
  reaches and holds altitude within tolerance.
- `rover` scenario: Sable body + Simulated assembly + Offroad wheels, travels
  a measured distance and stops within a braking budget.
- Snapshot/restore in the middle of both scenarios, then continue the trace.
- Determinism: run each scenario twice, compare `WorldSnapshot` exactly.
- JSON report with per-step samples and a pass/fail summary.

### K1 — SDK spike (`mods/sable-spike`)

Independent of the cores. Goal: prove the current Horizon SDK path with a real
project, not a mock.

- `cargo horizon-mod new sable-spike --template native` on the build node.
- Inspect the pinned SDK: hooks, `Parts`, attachments, entity/level access.
- Implement the smallest real mod: a command that reports the player's
  position and spawns nothing; plus a content block `sable:subworld_anchor`
  declared in data.
- `cargo horizon-mod check`, `cargo horizon-mod build --wasm`.
- Report which hooks are missing for Sable (entity spawn, custom collision,
  level tick, client interpolation) and file them as a list, not as code.

## Build and test

The Vault is the source of truth but not a build directory. Use a target
outside it:

```sh
cd crates
CARGO_TARGET_DIR=/root/work/target cargo test -p cogtopia-physics-api
```

Heavy builds and the SDK spike run on the Proxmox build node
`cogtopia-horizon-agents` (`10.10.10.60`, CT 152, 8 cores, 24 GiB):

```sh
tools/ct_test.sh <agent-name> <crate>
```

It rsyncs `crates/` to `/work/agents/<agent-name>/` and runs
`cargo test -p <crate>` there, so parallel agents never share a target dir.

## Honest reporting

Each workstream ends with a short report in `reports/workstreams/<name>.md`:
what compiles, what is tested, measured numbers (masses, forces, step cost),
what is deliberately stubbed, and which Java behaviour still needs an oracle.
No completion percentage and no "port done" claim.
