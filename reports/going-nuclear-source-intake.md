# Going Nuclear private source intake

Date: 2026-11-18

The mod owner's authorized source archive was received as `createmod.rar`.
It remains private and is excluded from version control.

## Integrity and reference

- Archive format: RAR5
- Archive size: 1,459,506,966 bytes
- Archive SHA-256: `a97cefc3da84d7fe0995e980cba49a48f486eb4df3747578ee4e6af18752be61`
- Full archive test: passed with official UnRAR 7.23
- Uncompressed archive: 2,248,018,017 bytes, 24,333 files
- Stable reference JAR: `dist/goingnuclear-0.512-8.jar`
- Stable JAR SHA-256: `8393c8fd75bf4ce67921818336792d2f8e34ad94b0feb88e63a946a8a5bd75e3`
- Stable JAR ZIP test: passed

The source declares Minecraft 1.21.1, NeoForge 21.1.256, Create 6.0.11-313
and mod version 0.512-8. The parity target is exclusively the built stable
0.512-8 JAR, not the private working tree as a whole.

Working-tree-only material is confidential: it must not be described in public
documentation, copied into public code, committed, bundled or distributed.

## Local working copy

The useful private copy is in ignored path `upstream/going-nuclear-source`.
It retains source, tests, Git history, documentation, assets, generation tools
and reference releases. The resulting copy is about 61 MiB.

The following bulk or private development data was deliberately excluded:

- `.claude/` and local settings;
- `.gradle/` and `build/`;
- `run/`, development worlds and logs;
- the 276 MB `tools/ai/feed.csv` training corpus.

The original RAR remains the recovery source for every excluded file.

## Port impact

The six delayed-neutron groups, decay constants, generation time, 20 ms
substep and point-kinetics integration used by the current Rust foundation are
unchanged in 0.512-8. The existing bounded numeric core therefore remains a
valid starting point.

Version 0.512-8 substantially expands the remaining port scope: control-room
instruments and alarms, Argus, physics modes, power hold, sound and rendering,
fuel-cycle behavior, Sable/Aeronautics fixes and additional compatibility.
Create Horizon currently pins Java Create 6.0.10, so behavior affected by the
mod's 6.0.11-313 build dependency requires an explicit compatibility review.
