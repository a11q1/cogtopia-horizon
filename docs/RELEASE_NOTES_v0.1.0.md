# Cogtopia Horizon — vehicle cores 0.1.0

**This is not a playable modpack.** It is the Rust engine layer for the vehicle
systems of the Cogtopia pack, plus the Java measurements used to calibrate it.
No block, item, entity, asset, rendering, network codec or world save is
registered by the crates. `mods/sable` contains only the P0 anchor block entity.

## Highlights

- Four tested cores: Sable, Simulated, Aeronautics, Offroad.
- Sable runs Rapier 0.36 with `enhanced-determinism`, block colliders, static
  terrain, fixed step, raycasts and snapshots.
- Simulated has warm-started soft constraints and a measured hinge motor
  (`k=1600 s⁻²`, `d=40 s⁻¹`).
- Aeronautics implements the measured Java sail law
  `T = 3.409·ω^1.0598·n_sail^0.6745` (RMSE 5.39 N).
- Offroad implements the measured suspension (`k=400·ScrollValue` N/m per
  wheel, `d≈0.0265·k`) and an opt-in viscous tyre model
  (`λ_roll=0.880`, `λ_lat=7.624`).
- Testkit: hovercraft, rover, hinge servo, Java parity, measured sail/viscous
  scenarios, JSON reports and byte-identical determinism.
- `mods/sable` P0: native `sable:subworld_anchor` block entity with validated
  NBT and `/sable-anchor set|get`; `cargo horizon-mod check` and `build` pass.

## Validation

- **263 workspace tests**, `cargo fmt --all --check`, `cargo clippy
  --workspace --all-targets -D warnings`, GitHub Actions on every push.
- Java oracles: Sable 2.0.3, Simulated 1.3.0, Offroad 1.3.0, Aeronautics 1.3.0
  (NeoForge 21.1.234).

## Known limits

- Free-fall **position** parity is 116.7 mm against a 5 mm target; velocity,
  impulse, inertia, COM and rest pass. The cause is the Java non-symplectic
  position rule; the check stays red.
- Aeronautics `lift_slope`/`stall_aoa` are `null` (no wing block in the JAR) and
  the `(1−V/airflow)` term is unmeasured at V=0.
- Offroad has no wheel spin DOF and the measured damper is approximated.
- The mod layer is blocked by Horizon API issues #18407 (entity spawn), #18408
  (compound colliders/joints/CCD) and #18409 (client transform/interpolation).

## Legal

Code in this repository is MIT. Java mods and Minecraft assets are not
distributed; see `THIRD_PARTY_NOTICES.md`.
