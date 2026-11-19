# sable-spike — Horizon SDK spike (source only)

Minimal Horizon native mod used to prove the current mod toolchain for the
Sable workstream. It ships two things and no physics:

- a server command `/sable-spike` that reports the caller's position and
  dimension id;
- a data-declared block `sable:subworld_anchor` (template `minecraft:iron_block`,
  model reusing `minecraft:block/obsidian`, no custom texture).

The full findings are in
`reports/workstreams/sdk-spike.md`. This folder holds source, manifest and
data only: no SDK, no `target/`, no assets copied from Minecraft.

## Pinned build

| Item | Value |
| --- | --- |
| Horizon build | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Game | Minecraft Java 26.3 |
| SDK package format | 6, content API 0.2 |
| Mixins rev | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Rust toolchain pinned by the SDK | 1.99.1 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

## Reproduce

On a build node with Rust and network access to the SDK releases:

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
cd mods/sable-spike
cargo horizon-mod check            # fetches .horizon/sdk/ on first run
cargo horizon-mod build            # target/horizon-mod/sable_spike.hmod
cargo horizon-mod check target/horizon-mod/sable_spike.hmod
```

Expected `check` summary on the pinned build:

```
Sable Spike uses 82 items of the API (1 Part kind, 1 capability, 13 fields or
variants, 3 hooks, 4 hook arguments, 1 macro, 22 methods, 9 traits, 28 types).
Made for 0b14f8a.
```

The package is `native-mod` format
`native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0`,
7873 bytes, SHA-256 `c0824c1a692169e4a7e03f81189ca03ac8efe4ab1b3cd1c6a3264b9f8e2afa92`.

## Namespace note

The manifest lists `namespaces = ["sable"]` only so the block id is exactly
`sable:subworld_anchor` for this spike. The real Sable mod will own that
namespace; this package is not for publication.

## Not verified here

No Horizon client or launcher was available on the build node, so the command
output, the block's in-game rendering and the `/summon` workaround were not
exercised in a running game. `cargo horizon-mod build --wasm` refuses this
project (`native mod in wasm group`); a WebAssembly variant needs its own
project.
