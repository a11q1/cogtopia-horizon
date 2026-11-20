# Workstreams véhicules — index des rapports

État au **2026-11-20**. Tous les chiffres viennent des rapports détaillés et ont
été revalidés ensemble sur le nœud CT 152.

| Workstream | Livrable | Tests | Rapport |
|---|---|---:|---|
| Contrat | `crates/cogtopia-physics-api` | 13 | — |
| PG1 — Power Grid core | `crates/powergrid-core` (DC solver + world adapter) | 16 | [`powergrid-core.md`](powergrid-core.md) |
| S1 — Sable | `crates/sable-core` sur Rapier 0.36 + profil d'intégration | 59 | [`sable.md`](sable.md) |
| S2 — Simulated | `crates/simulated-core` + warm start + hinge motor | 73 | [`simulated.md`](simulated.md) |
| S3 — Aeronautics | `crates/aeronautics-core` + `spin` + `SailPropeller` mesuré | 35 | [`aeronautics.md`](aeronautics.md) |
| S4 — Offroad | `crates/offroad-core` + loi mesurée + `TyreModel::Viscous` | 27 | [`offroad.md`](offroad.md) |
| T1 — Testkit | `crates/cogtopia-testkit` + parité Java + hinge servo + modèles mesurés | 56 | [`testkit.md`](testkit.md) |
| K1 — SDK spike | `mods/sable-spike` | `check` + `build` | [`sdk-spike.md`](sdk-spike.md) |
| P0 — Sable ancre | `mods/sable` : block entity + NBT + commande | `check` + `build` + 8 tests | [`sable-p0.md`](sable-p0.md) |
| P0 — Jade overlay | `mods/jade` : overlay client + `/jade` | `check` + `build` + 13 tests | [`jade-p0.md`](jade-p0.md) |
| C1 — Create candidat | archive `4206494`, audit 114 injections, build natif legacy | 322 tests + build 15 min 8 s | [`create-candidate-4206494.md`](create-candidate-4206494.md) |
| C2 — Create P0/P1 SDK | `mods/create` : moteur, arbre, engrenages, boîte de vitesses, clutch, gearshift, presse, tapis alimentés par le réseau, mixer/bassin, chaîne tapis → presse → hopper, réseau RPM/stress, NBT, commandes | 27 tests + validation en jeu | [`create-mod-p0.md`](create-mod-p0.md) |

**Total : 279 tests verts** (`cargo test --workspace` sur CT 152), `cargo fmt
--all --check` et `cargo clippy --workspace --all-targets -D warnings` propres.
Le P0 Sable ajoute 8 tests de mod (`cargo test` dans `/work/sable-p0`), hors
total workspace.

## Correctifs inclus dans ces chiffres

- **Contrat v0.2** : `CollisionGroups` (collider de charge restauré, coût debug
  **3,02 → 0,21 ms/pas**, trajectoire inchangée à 0,000 m), `Propeller::spin`,
  `VehicleTelemetry::Default`. Rapport [`contract-v0.2.md`](contract-v0.2.md).
- **Warm start Simulated** : écart statique **14,22 → 3,56 cm** à k=400, d=40,
  32 m/s², indépendant de la masse.
- **Parité Java** : gravité **10,951 m/s²**, amortissement **0,08962 s⁻¹**,
  pierre **2,0 unités/bloc**. Rapport [`java-parity.md`](java-parity.md).
- **Profil d'intégration** : `IntegrationProfile` opt-in (`substeps` 1..=8,
  `explicit_damping`), défaut bit-identique. Réduit l'erreur de vitesse de
  0,2955 % à 0,1467 % et rend l'impulsion exacte (1,19e-7), sans corriger la
  position (règle Java non symplectique).
- **Moteur de hinge** : `HingeMotor` (`k=1600`, `d=40`, clamp), cible 0,3 rad
  exacte, sag 0,039968 rad à k=1600, 100 moteurs en 1,008 ms/pas debug.
- **Core gaps** : `body_kind` (statique/kinématique à masse infinie),
  `Assembly::hinge_angle` public, `DEFAULT_MOTOR_MAX_TORQUE` à 1e7 N·m. Base
  statique réelle bit-identique sur 120 pas ; sag inchangé 0,039968 rad.
- **Hinge servo testkit** : bras réel 2 t sur Sable, cible 0,5 rad atteinte à
  2,8e-6 rad, sag 0,039968/0,158007 rad à k=1600/400, snapshot et déterminisme.
  [`hinge-servo.md`](hinge-servo.md).

## Résultats d'intégration

- **Hovercraft** (Sable + Simulated + Aeronautics) : altitude COM 4,9967 m,
  `|v_y|` max 0,01265 m/s, écart de la charge 2,342 cm, inclinaison 0,0°.
- **Rover** (Sable + Offroad) : 42,881 m parcourus, arrêt à 0,0172 m/s en
  0,70 s, force normale jamais négative.
- **Snapshot/restore** au pas 120 : divergence 0,0 m / 0,0 m/s.
- **Déterminisme** : snapshots de 600 et 342 pas byte-identiques.

## Parité Java — ce qui passe et ce qui échoue

| Mesure | Résultat | Verdict |
|---|---:|---|
| Vitesse de chute libre (25 échantillons) | erreur max 0,1467 % | passe (< 1 %) |
| Position de chute libre | erreur max **116,7 mm** | **échoue** (< 5 mm) |
| Impulsion 98 N·s (plateforme 98 kg) | Δv = 1,0000001 m/s (1,19e-7) | passe (< 0,5 %) |
| Inertie 7×7×1 | erreur 1,44e-6 | passe |
| COM | 0,0 m sur la géométrie asymétrique | passe |
| Repos sur terrain | enfoncement 0,0 mm vs Java 2,51 mm | passe (< 5 mm) |

L'échec de position est expliqué et non masqué : Java applique une règle de
position non symplectique (fraction ≈ 0,58), Rapier est symplectique. Le profil
d'intégration opt-in (`substeps`, `explicit_damping`) divise l'erreur de vitesse
par deux mais ne peut pas exprimer cette règle ; `substeps = 1` est l'optimum
mesuré. Il faudrait une règle trapézoïdale/midpoint pour aller plus loin.

## Oracles Java

- **Sable 2.0.3** : gravité 10,951 m/s², amortissement 0,08962 s⁻¹, pierre
  2,0 unités/bloc, inertie/COM exacts. [`java-oracle.md`](java-oracle.md),
  `tests/java-oracles/sable_runtime.json`.
- **Aeronautics** : le RPM est lisible après assemblage (4/8/16/32/64) et le
  rotor tourne **si le bearing est posé après l'assemblage** (le « rotor gelé »
  de la 3ᵉ passe était un artefact). `T` est linéaire en ω, `T ∝ n_sail^0,664`,
  loi libre `T = 3,409·ω^1,0598·n^0,6745` (RMSE 5,39 N) ; la forme publiée colle
  avec `n=2√n_sails`, `C_T_eff=1,2` (RMSE 4,93 N). `lift_slope`/`stall_aoa`
  restent `null`. [`java-aeronautics.md`](java-aeronautics.md).
- **SailPropeller mesuré** : `SailPropeller` dans `aeronautics-core`, loi
  `T = 3,409·ω^1,0598·n^0,6745`, signe `-sign(ω)`, densité par ratio, 7 tests.
  Erreur max 3,8 % (RMSE 5,38 N) sur les 12 points mesurés.
- **Modèles mesurés sur Sable** : `sail_thrust` 3,185448 m/s² vs 3,185442
  théorie ; `viscous_roll` 4,120695 m/s (0,65 % du continu), compression
  0,066596 m (théorie 0,067075). 8 tests testkit.
- **Unités Sable** : convention numérique `SABLE_MASS_UNIT_KG=1.0`, pierre
  2,0 kg/m³, plateforme 7×7 = 98 kg, impulsion 98 N·s → Δv 1,0 ; le banc du
  rover visqueux est supprimé.
- **Power Grid core** : `crates/powergrid-core` (16 tests) : solveur DC +
  topologie monde. Le mod `powergrid` P2 est branché dessus (connecteur +
  registre de niveau + `/powergrid solve|prune|wire|unwire`, 46 tests,
  53 639 o).
- **Mods P0/P1/P2/P3** : `sable:subworld_anchor` (8 tests, 22 314 o),
  `powergrid:connector` (34 tests, 44 128 o), `goingnuclear:reactor_controller`
  (50 tests, 57 300 o, NBT v4 + cinétique + thermique/vapeur + turbine
  numérique),
  `farmersdelight:cooking_pot` (15 tests, 27 952 o, inventaire + timer),
  `storagedrawers:drawer` (19 tests, 31 315 o, 4 slots),
  `appleskin` client HUD (15 tests, 11 474 o), `jade` client overlay
  (13 tests, 16 081 o), `polymorph` recipe choices (12 tests, 23 596 o),
  `gravestone` grave 41 slots + XP (28 tests, 39 907 o), `cogtopiateams`
  `/team` (16 tests, 29 667 o), `cogtopiaclaims` `/claim` (17 tests,
  29 661 o), `cogtopiaquests` `/quest` (16 tests, 24 143 o),
  `cogtopiascripts` 3/16 scripts (16 tests, 21 724 o) ; les treize passent
  `cargo horizon-mod check` + `build`. Aucun bloc turbine, aucun fluide réel,
  aucun rayonnement, aucun rendu serveur.
- **Joints Simulated** : `rotary` par défaut rigide (écart 88 µm), servo swivel
  k=1600/d=40 (statique 1652,6, +3,3 %), analogue Rust = `Fixed` k=1600/d=40.
  [`java-joints.md`](java-joints.md).
- **Offroad** : hauteur d'essieu 1,4662 m (standard), **k = 400·ScrollValue
  N/m/roue** (4 007 à S=10), **d ≈ 0,0265·k**, course 0,9687 m ; frottement
  visqueux `λ_roll=0,880 s⁻¹`, `λ_lat=7,624 s⁻¹`, μ **null**.
  [`java-offroad.md`](java-offroad.md).

## Ce que ces rapports ne prouvent pas

- Aucun mod jouable au sens gameplay : `mods/sable` livre une ancre de données
  (block entity, NBT, commande), mais pas de corps, collision, rendu, réseau ni
  validation à deux clients.
- Coefficients aérodynamiques, raideur de joint Simulated et comportement
  Offroad non mesurés côté Java.
- Lots 5 et 6 de `PORTING_PLAN.md` toujours ouverts.

## Conteneurs

- **CT 152** `cogtopia-horizon-agents` (`10.10.10.60`) : build/tests, 8 vCPU,
  24 Gio, étiquettes `cogtopia;horizon;rust;build;agents`.
- **CT 153** `cogtopia-java-oracle` (`10.10.10.61`) : labo Java 1.21.1,
  NeoForge 21.1.234, Sable 2.0.3, port 25568, étiquettes
  `cogtopia;horizon;java;oracle;minecraft`. Serveur arrêté, monde conservé.
