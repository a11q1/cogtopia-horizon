# Third-party notices

This repository contains the **Cogtopia Horizon port tracking**: original Rust
code, documentation, test reports and measurements. It does **not** contain the
Java mods, Minecraft assets, game JARs, launcher binaries or private reference
archives.

## Original work

The Rust crates under `crates/`, the tools and the documentation written for
this port are MIT-licensed (see `LICENSE`). The Horizon engine and its mod API
are separate projects under their own licences.

## Java references

The port targets, but does not redistribute:

- **Create** (MIT) and its addons, each under its own licence;
- **Sable 2.0.3** (PolyForm Shield License 1.0.0);
- **Simulated**, **Aeronautics** and **Offroad 1.3.0**, bundled by their
  authors under their own terms;
- **FTB**, **Sophisticated**, **Farmer's Delight** and other pack mods, some
  All Rights Reserved.

Only observable behaviour, configuration values, data-file values and measured
numbers are recorded in `tests/java-oracles/`. No class file, source file,
texture, model or sound from those mods is included. Any future code or asset
reuse requires a separate written permission and will be documented before it
enters this repository.

Minecraft is a trademark of Mojang Synergies AB. No Minecraft code or asset is
included.

## Rust dependencies

`rapier3d`, `glam`, `serde` and the other crates fetched by Cargo keep their own
licences (Apache-2.0 / MIT). They are dependencies, not vendored source.
