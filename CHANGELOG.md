# Changelog

## 0.1.0 — vehicle cores (2026-11-19)

**Not a playable modpack.** This milestone is the Rust vehicle engine layer and
its Java oracle measurements. No block, item, entity, asset, rendering, network
codec or world save is registered by these crates. `mods/sable` contains only
the P0 anchor block entity.

### Vehicle cores

- `cogtopia-physics-api` — frozen contract: units, bodies, mass/inertia, COM,
  raycasts, collision groups, snapshots, `body_kind`.
- `sable-core` — Rapier 0.36 deterministic world, block colliders, static
  terrain, fixed step, raycasts, persistence, `IntegrationProfile`.
- `simulated-core` — assemblies, exposed faces, soft constraints, warm start,
  `HingeMotor` (k=1600/d=40), knob to static bodies.
- `aeronautics-core` — lift/drag/stall, generic propellers, buoyancy,
  `SailPropeller` with the measured Java law.
- `offroad-core` — raycast suspension, Coulomb and measured viscous tyre
  models, engine/brakes/steering.
- `cogtopia-testkit` — hovercraft, rover, hinge servo, Java parity,
  measured sail/viscous scenarios, JSON reports, determinism.

### Java oracle measurements

- Sable 2.0.3: gravity 10.951 m/s², linear damping 0.08962 s⁻¹, stone 2.0
  mass units/block, exact COM/inertia, μ ≈ 0.64, rest 2.51 mm.
- Simulated 1.3.0: default rotary joint is rigid; swivel servo k=1600 s⁻²,
  d=40 s⁻¹.
- Offroad 1.3.0: ride height 1.4662 m, k=400·ScrollValue N/m per wheel,
  d≈0.0265·k, travel 0.9687 m, viscous drag λ_roll=0.880, λ_lat=7.624.
- Aeronautics 1.3.0: rotor works when placed after assembly; T linear in ω,
  T ∝ n_sail^0.664; free law `T=3.409·ω^1.0598·n^0.6745` (RMSE 5.39 N).

### Mod layer

- `mods/sable` P0: native block entity `sable:subworld_anchor`, NBT v1,
  `/sable-anchor set|get`, `cargo horizon-mod check`/`build` pass.
- Blocked by Horizon API issues #18407 (entity spawn), #18408 (compound
  colliders/joints/CCD), #18409 (client transform/interpolation).

### Validation

- 263 workspace tests, `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets -D warnings`, CI on every push.
- Known failure kept visible: Sable free-fall **position** parity is 116.7 mm
  against a 5 mm target; velocity/impulse/inertia/COM pass.
