# Java oracle captures

These files are **measurements**, not Java code or Minecraft assets. They were
produced in disposable labs to calibrate the Rust cores and to keep the port
honest. No class file, source file, texture, model or sound is stored here.

## Source builds

| Item | Value |
|---|---|
| Minecraft | 1.21.1 |
| NeoForge | 21.1.234 |
| Sable | `sable-neoforge-1.21.1-2.0.3.jar` |
| Aeronautics bundle | `create-aeronautics-bundled-1.21.1-1.3.0.jar` (Simulated/Aeronautics/Offroad 1.3.0) |
| Create | `create-1.21.1-6.0.10.jar` |
| Labs | CT 153 `cogtopia-java-oracle` (10.10.10.61, ports 25568/25575) and CT 154 `cogtopia-java-joints` (10.10.10.62, ports 25568/25575) |
| Worlds | `/srv/java-oracle` (Sable, untouched), `/srv/java-oracle-aero` (Aeronautics), `/srv/java-joints` (joints), `/srv/java-offroad` (Offroad, ports 25570/25577, clone of the joints lab) |

The servers are stopped; the worlds are kept for reproducibility. Start with
`cd /srv/<lab> && setsid nohup ./start.sh > console.log 2>&1 < /dev/null &`.

## Files

| File | Content |
|---|---|
| `sable_block_properties.json` | 30 rules / 1,504 blocks: `sable:mass`, `volume`, friction, restitution, tags |
| `sable_runtime.json` | mass table, COM, inertia, free fall, impulse, rest, friction, restitution, persistence |
| `sable_command_lang.json` | observable `/sable` command keys |
| `aeronautics_config.json` | TOML values, propeller multipliers, floating materials |
| `aeronautics_runtime.json` | RPM sweep (4/8/16/32/64), thrust at 9/25/49 sails, frozen rotor, null fits |
| `simulated_config.json` | Simulated TOML and stress values |
| `simulated_runtime.json` | default rotary joint, swivel servo k/d fits |
| `offroad_config.json` | Offroad TOML (stress values only) |
| `offroad_runtime.json` | ride height per tire, `k = 400 x ScrollValue`, damping rings and drops, viscous tyre drag, plot access |
| `raw/` | command transcripts and selected log lines |

## Method

- Flat world (`4× stone + 1× grass`, surface y = −59).
- `/sable assemble area` assembles blocks into a sublevel; `/sable info` reports
  mass, position, velocity, angular velocity, inertia and COM.
- `/tick freeze` + `/tick sprint N` samples exactly at tick boundaries;
  `/tick step` does **not** advance Sable physics.
- Commands via RCON; no player, no client and no Minecraft asset is required.
- The labs are isolated; CT137 and the public server are never touched.

## Known limits

- **Aeronautics**: the RPM **is** readable after assembly (gear ratios 4/8/16/
  32/64 survive; the speedometer is at its plot coordinates), but the
  `aeronautics:propeller_bearing` **rotor stays frozen** (`Angle` and
  `RotationSpeed` = 0) while `Speed`/`LastGenerated` follow the network. The
  measured force is an assembly transient plus static-sail aero, not propeller
  thrust; RPM has no effect on the trajectory. `thrust_coeff`, `lift_slope` and
  `stall_aoa` are `null` until a Sable/Aeronautics build ticks the rotor inside
  the sub-level.
- **Offroad**: no player is needed. The tyre lives in the wheel-mount block
  entity NBT (`CurrentStack`), so `/data merge block` installs it; assembled
  block entities stay readable at their plot coordinates
  (`/data get block 20481032 128 …`). The Java tyre is a **viscous** contact,
  not Coulomb, so no constant `mu` exists.
- **Offroad suspension**: `k = 400 x ScrollValue` N/m per wheel, but at the
  default (10) the body rides on the full-extension stop, so `k` is measured
  from the mass/height slope and `d` only extrapolated (`d ~ 0.0265 k`).
- **Sable free fall**: the Java position rule is not symplectic; the Rust
  parity check keeps a documented failure rather than fitting Java's samples.
- **Restitution**: slime measured 0.518 against the JAR's 0.5, close but not
  exact.

## Reproduce

The environment is documented in
`reports/workstreams/java-oracle.md`, `java-aeronautics.md`,
`java-joints.md` and `java-offroad.md`. The server staging lives on the
Proxmox labs, not in this repository; no private JAR is committed.
