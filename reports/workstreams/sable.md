# Workstream S1 — `sable-core` (Lot 5)

**Statut : noyau moteur implémenté, testé et validé sur le nœud CT 152.
Ce n'est toujours pas un mod Sable jouable.** Aucun bloc, item, entité,
enregistrement, asset, rendu ni code réseau n'a été ajouté. La couche
`mods/sable` et la définition stricte de `PORTING_PLAN.md` §2 restent à faire.

## 1. Ce qui est livré

`crates/sable-core` est un monde Rapier 0.36.1 réel, déterministe, à pas fixe,
derrière le contrat figé `cogtopia-physics-api`. Il fournit :

- `SableWorld` qui implémente `PhysicsWorld` et `ForceSink` ;
- un registre de sub-worlds (métadonnées + conversions monde↔local) ;
- des assemblages construits depuis une liste de blocs, un collider cubique par
  bloc, masse dérivée de la densité par Rapier, friction par bloc et
  `mass_override` ;
- du terrain statique groupé par section 16×16×16, un corps fixe par section,
  un collider par bloc, friction par appel ;
- un accumulateur à pas fixe (`advance`) et un pas unique documenté (`step`) ;
- des raycasts `RayFilter` avec corps, bloc, point, normale et distance ;
- des snapshots/restore avec identifiants, ordre d'insertion, vitesses, état de
  sommeil et temps ;
- une seule frontière de précision `f64 → f32`, documentée et testée.

`#![forbid(unsafe_code)]` est actif. Aucun `HashMap` n'est utilisé par le crate ;
les corps sont dans un `BTreeMap<BodyId, _>` et l'ordre de spawn est un `Vec`
explicite. Rapier est compilé avec `enhanced-determinism`.

## 2. API publique

Fichier `src/world.rs` :

```text
SableWorld::new(StepConfig)
SableWorld::config() / time() / accumulator()
SableWorld::add_subworld(Subworld) -> Result<(), PhysicsError>
SableWorld::subworld(SubworldId) -> Option<&Subworld>
SableWorld::subworlds() -> Vec<Subworld>
SableWorld::world_to_subworld(SubworldId, DVec3) -> Option<DVec3>
SableWorld::subworld_to_world(SubworldId, DVec3) -> Option<DVec3>
SableWorld::body_transform_in_subworld(BodyId) -> Option<(DVec3, DQuat)>
SableWorld::spawn_body(BodyDesc) -> Result<BodyId, PhysicsError>
SableWorld::spawn_assembly(Option<SubworldId>, IVec3, &[IVec3], DVec3, DQuat)
    -> Result<BodyId, PhysicsError>
SableWorld::spawn_assembly_with_friction(..., f64) -> Result<BodyId, PhysicsError>
SableWorld::add_static_blocks(impl IntoIterator<Item = IVec3>) -> usize
SableWorld::add_static_blocks_with_friction(..., f64) -> usize
SableWorld::add_static_block(IVec3) -> usize
SableWorld::terrain_blocks() -> Vec<IVec3>
SableWorld::terrain_block_count() -> usize
SableWorld::clear_terrain()
SableWorld::advance(f64) -> u32
SableWorld::raycast_world(DVec3, DVec3, f64, RayFilter) -> Option<RayHit>
SableWorld::raycast_from_subworld(SubworldId, DVec3, DVec3, f64, RayFilter)
    -> Option<RayHit>
SableWorld::body_world_transform(BodyId) -> Option<(DVec3, DQuat)>
SableWorld::body_blocks(BodyId) -> Option<&[BlockCollider]>
SableWorld::body_desc(BodyId) -> Option<&BodyDesc>
SableWorld::body_mass_properties(BodyId) -> Option<MassProperties>
SableWorld::wake_body(BodyId, bool)
SableWorld::is_sleeping(BodyId) -> Option<bool>
```

Trait `PhysicsWorld` : `step`, `spawn`, `despawn`, `raycast`, `body_ids`,
`snapshot`, `restore`, `set_collision_groups` (méthode par défaut qui renvoie
`false` ; `SableWorld` l'implémente). Trait `ForceSink` : `state`,
`centre_of_mass`, `apply_force`, `apply_force_at`, `apply_torque`.

Constantes : `DEFAULT_DENSITY = 1000.0`, `DEFAULT_FRICTION = 0.6`,
`TERRAIN_SECTION = 16`, `RAY_FILTER_ALL`, `PRECISION_LIMIT_BLOCKS = 65_536.0`.

## 3. Repère, précision et centre de masse

**Décision de repère :** une seule scène Rapier en coordonnées monde. Les
`translation` de `BodyDesc`/`BodyState`, les forces et les rayons sont en monde.
Un `Subworld` est une métadonnée de spawn et un helper de conversion ; il ne
crée pas une seconde scène. Cela garde une seule broad phase, un seul gestionnaire
d'îlots et un ordre de pas unique et déterministe.

**Frontière de précision :** `convert::to_backend_f64` est la seule conversion
`f64 → f32` du crate ; `to_backend`, `pose_to_backend`, etc. l'appellent tous.
Les valeurs sortantes sont élargies sans perte par `from_backend_f64`.

**Origine du corps ≠ centre de masse :** `BodyState::translation` et
`body_world_transform` renvoient l'origine du repère du corps, utilisée pour le
rendu. Un assemblage ancré sur son premier bloc a donc son origine au coin de ce
bloc, et son centre de masse à +0,5 m sur chaque axe. `ForceSink::centre_of_mass`
lit `RigidBody::center_of_mass()` (le `world_com` Rapier) et renvoie le point
monde réel. C'est documenté en tête de `src/world.rs` et dans la doc de la
méthode.

**`apply_force_at` :** la force est accumulée puis appliquée au début du pas par
`RigidBody::add_force_at_point`. Rapier calcule alors le couple avec le bras
`point - world_com`, c'est-à-dire autour du centre de masse. `sable-core` ne
réimplémente pas ce calcul. C'est documenté dans l'implémentation de
`ForceSink`.

Le test `centre_of_mass_drives_torque_and_differs_from_the_body_origin` utilise
deux blocs `[0,0,0]` et `[1,0,0]`, un corps en `(0,10,0)` :

```text
origine du corps : (0.0, 10.0, 0.0)
centre de masse  : (1.0, 10.5, 0.5)   écart 1.2247 m
force            : 100 N vers +Z en (1.0, 11.0, 0.5)
ω attendu        : +0.0025 rad/s autour de X (I_com,x = 333.33 kg·m²)
ω mesuré         : (0.002497919835150242, 0.0, 0.0) rad/s
```

L'erreur relative sur `ω_x` est de 0,08 %. `ω_y` et `ω_z` sont exactement nuls.
Avec un bras calculé depuis `translation`, on obtiendrait `r = (1,1,0.5)`,
`τ = (100,−100,0)` et un `ω_y ≈ −2,0e-3 rad/s` ; le test l'exclut
(`|ω_y| < 1e-5`). Le test vérifie aussi que `body_world_transform` renvoie bien
`(0,10,0)`, pas le centre de masse.

## 4. Tests

50 tests d'intégration + 6 tests unitaires + 2 doctests = **58 exécutions, toutes réussies**.
Aucun `#[ignore]`, aucun `unsafe`, aucun `unwrap` sur une entrée de jeu hors
tests.

### `tests/api.rs` (11)

1. `assembled_mass_properties_match_rapier_within_one_e_pm_six_relative`
2. `mass_override_replaces_the_collider_density_mass`
3. `spawn_assembly_places_one_collider_per_block_with_local_offsets`
4. `empty_or_invalid_bodies_are_rejected_before_mutation`
5. `duplicate_and_unknown_subworlds_are_rejected`
6. `despawn_returns_the_snapshot_and_removes_the_body`
7. `static_bodies_have_finite_descriptor_mass_and_no_backend_inertia`
8. `body_ids_are_sorted_and_spawn_order_is_preserved_in_snapshots`
9. `f32_conversion_error_at_ten_thousand_blocks_is_below_two_millimetres`
10. `two_hundred_spawned_bodies_step_under_eight_milliseconds`
11. `body_blocks_are_public_and_descriptors_keep_their_density`

### `tests/dynamics.rs` (11)

1. `free_fall_matches_the_analytic_solution_within_one_percent`
2. `falling_box_lands_and_stops_on_a_plane`
3. `thousand_kilogram_box_rests_without_sinking_more_than_one_centimetre`
4. `five_block_tower_stays_standing_for_six_hundred_steps`
5. `doubling_the_mass_halves_the_acceleration_under_the_same_force`
6. `off_centre_force_produces_the_expected_angular_velocity_sign_and_magnitude`
7. `centre_of_mass_drives_torque_and_differs_from_the_body_origin`
8. `per_block_friction_changes_the_sliding_distance`
9. `kinematic_bodies_move_at_constant_velocity_and_ignore_gravity`
10. `sleeping_bodies_can_be_woken`
11. `zero_and_negative_time_do_not_advance_the_world`

### `tests/persistence.rs` (6)

1. `snapshot_json_round_trip_preserves_ids_order_state_and_time`
2. `restore_rejects_duplicate_ids_before_mutating_the_world`
3. `six_hundred_step_replay_produces_byte_identical_json_snapshots`
4. `advance_accumulates_caps_substeps_and_drops_extra_time`
5. `step_runs_exactly_one_fixed_step_and_does_not_consume_the_accumulator`
6. `static_terrain_is_deduplicated_and_counted`

### `tests/queries.rs` (7)

1. `raycast_hits_terrain_at_the_expected_distance_and_normal`
2. `raycast_miss_returns_none`
3. `raycast_exclude_skips_the_caster`
4. `raycast_filter_respects_static_and_kinematic_flags`
5. `terrain_chunk_seam_does_not_catch_a_slider`
6. `subworld_transform_round_trips_for_bodies`
7. `raycast_from_subworld_translates_the_ray_origin`

### `tests/collision_groups.rs` (6)

1. `overlapping_dynamic_bodies_collide_with_all_groups` — deux cubes qui se
   chevauchent se repoussent, vitesses opposées.
2. `separated_layers_pass_through_each_other_without_a_contact` — couche 1
   excluant 2 et couche 2 excluant 1 : poses **bit-identiques** sur 60 pas.
3. `filtered_body_still_collides_with_unfiltered_terrain` — un corps filtré
   atterrit quand même sur le terrain en `ALL`.
4. `setting_groups_keeps_the_id_and_state_and_is_idempotent` — id, état et
   snapshot inchangés ; id inconnu refusé.
5. `group_changes_are_deterministic_across_two_worlds` — même trace, snapshots
   JSON identiques.
6. `mass_only_body_has_no_collider_to_filter` — un corps sans collider renvoie
   `false`.

### Doctest

`sable-core/src/lib.rs - (line 18)` : création d'un monde, terrain, spawn,
`advance`, lecture du transform. Réussi.

## 5. Mesures

Machine de validation : **CT 152 `cogtopia-horizon-agents` (10.10.10.60), 8 vCPU,
24 Gio, Rust 1.96**, profil `test` (dev, opt-level 0), `CT_JOBS=2`.

| Mesure | Valeur |
|---|---|
| 200 corps dynamiques, chute libre, 3×60 pas | **2,246 ms/pas** (meilleure moyenne, debug, CT 152) |
| Même scénario, release, machine locale 6 vCPU | 0,178 ms/pas |
| 200 corps posés sur un sol, contacts, release | 0,046 ms/pas (moyenne sur 3×20 pas) |
| Chute libre 1 s à 60 Hz | 16,0667 m au lieu de 16,0 m, soit +0,417 % |
| Chute libre 1 s à 240 Hz | 16,0167 m, soit +0,104 % |
| Boîte de 1000 kg au repos | enfoncement 3e-5 m (0,03 mm) |
| Tour de 5 blocs, 600 pas | dérive latérale < 1 mm, compression verticale ≈ 17 mm, endormie, aucun NaN |
| Masse de 3 blocs (1000 + 2500 + 500 + 1000 kg) | 3000 kg côté API, 2999,99976 kg côté Rapier (8e-8 relatif) |
| Inertie, pire écart absolu | 3,75e-4 pour des valeurs ≈ 7e3 (5e-8 relatif), dans la tolérance 1e-6 relative |
| Replay 600 pas, deux mondes | JSON strictement identique octet pour octet |
| Snapshot → JSON → restore | états identiques (valeurs f32), `time` à 1 ULP près (2e-16), dans 1e-9 |
| Conversion f32 à 10 000 blocs | erreur max < 0,5 mm ; 3,8 mm à 100 000 blocs |

Note sur le pas de temps : Rapier 0.36 utilise une intégration symplectique.
La chute mesurée suit empiriquement `½ g t² (1 + dt/4)`, soit +0,42 % à 60 Hz.
Le test épingle cette valeur au lieu de masquer l'écart derrière une tolérance
large. Ce n'est pas une erreur de conversion `f64`/`f32`.

Note performance : le budget de 8 ms est tenu sur le scénario demandé de
200 corps en chute libre, sans contacts. Une sonde debug avec 200 corps en
contact sur un sol donnait ≈ 86 ms/pas en non optimisé ; en release le même
scénario tombe à 0,046 ms/pas. Le chiffre de production à retenir est la mesure
release, pas la sonde debug.

## 6. Validation

Exécuté et réussi :

```sh
cd crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 \
  cargo test -p sable-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 \
  cargo clippy -p sable-core --all-targets -- -D warnings

cd ..
CT_JOBS=4 tools/ct_test.sh v02 sable-core -- --nocapture
```

Sur CT 152 (run v0.2) : 50 tests d'intégration + 6 unitaires + 2 doctests réussis, `fmt --all` et
`clippy -D warnings` propres. Le rsync de `ct_test.sh` exclut `target/` ; le
binaire de test est construit dans `/work/target/v02`.

## 7. Volontairement hors périmètre

- Couche mod : `horizon-mod.toml`, identifiants, enregistrement de blocs,
  items, entités, recettes, assets, rendu, HUD, touches.
- Réseau : codecs, synchronisation client/serveur, prédiction, interpolation.
- Joints et contraintes rigides : c'est le travail de `simulated-core`
  (contraintes souples via `ForceSink`).
- Sauvegarde de monde complète et migration de sauvegarde : le noyau fournit
  des snapshots, pas un format de sauvegarde de pack.
- Comparaison à un oracle Java, validation en jeu, deux clients, redémarrage.
- Aucun `unsafe`, aucun accès direct au GPU ou au réseau.

## 8. Écarts de l'API contournés

1. **Terrain absent de `WorldSnapshot`.** Le contrat ne transporte que
   `subworlds`, `bodies` et `time`. `restore` remplace les corps mais **conserve**
   le terrain du monde vivant ; `terrain_blocks()` permet de le sauvegarder à
   part et `clear_terrain()` de le réinitialiser. Un snapshot seul n'est donc pas
   une sauvegarde complète du monde.
2. **`RayFilter` : `Default` contredit sa doc.** Le derive met
   `include_static = false` et `include_kinematic = false`, alors que les
   commentaires disent « defaults to true ». Le backend applique les champs
   littéralement et expose `RAY_FILTER_ALL` pour le comportement documenté. Une
   correction du contrat est recommandée.
3. **Pas de variante d'erreur pour les sub-worlds.** Un doublon ou une
   référence inconnue renvoie `PhysicsError::Backend(String)`.
4. **Pas de cache de contacts ni de timer de sommeil dans le snapshot.**
   `restore` reconstruit Rapier : les identifiants, l'ordre, les poses, les
   vitesses, le booléen `asleep` et `time` sont exacts, mais les impulsions de
   warm-start et le temps passé sous le seuil de sommeil sont perdus. La
   continuation est déterministe depuis l'état restauré, mais pas bit-identique
   à une exécution ininterrompue. `detect_collisions` peut réveiller les corps
   insérés, donc l'état de sommeil est réappliqué en dernier dans `restore`.
5. **`BodyState` ne porte pas l'inertie.** `body_mass_properties(BodyId)` a été
   ajouté localement pour comparer la masse Rapier aux `MassProperties` de l'API.
6. **Pas d'impulsion dans `ForceSink`.** Les tests d'impulsion utilisent une
   force d'un seul pas (`F·dt`), pas une API d'impulsion.
7. **`ForceSink::centre_of_mass`** a été ajouté au contrat pendant le
   workstream. `SableWorld` le surcharge avec le `world_com` Rapier ; c'est
   couvert par le test à deux blocs ci-dessus.
8. **Groupes de collision non sérialisés.** `PhysicsWorld::set_collision_groups`
   applique les `InteractionGroups` de Rapier aux colliders **présents** ;
   `BodyDesc` et `WorldSnapshot` n'ont pas de champ pour eux. Un `restore`
   reconstruit donc tous les colliders en `ALL` et l'appelant doit réappliquer
   ses filtres. Un corps sans collider (masse seule) renvoie `false`, tout comme
   un id inconnu. Un corps endormi n'est pas réveillé par le changement de
   groupes : `wake_body` reste à la charge de l'appelant.

## 9. Limites numériques connues

- **Une seule scène f32.** Toute la physique est en `f32` dans un seul repère
  monde. L'erreur d'arrondi est `≤ |x|·2⁻²⁴` : 0,49 mm à 10 000 blocs,
  < 1,96 mm sous 65 536 blocs (≈ 64 km), 3,9 mm à 100 000 blocs, puis double à
  chaque binade. Les sub-worlds ne déplacent pas la scène : ils ne récupèrent
  pas la précision perdue. Pour du contenu loin de l'origine, il faudra soit
  recentrer les scènes par région, soit passer Rapier en `f64` (changement de
  workspace, hors de ce workstream).
- **Intégration symplectique.** L'écart de discrétisation en chute libre est
  `½ g t² · dt/4`, soit 0,42 % à 60 Hz et 0,10 % à 240 Hz. Il diminue avec le
  pas mais ne disparaît pas.
- **Masse et inertie en f32.** La comparaison API/Rapier tient à 1e-6
  *relatif*, pas absolu : 2,4e-4 kg d'écart sur 3000 kg. Les tests utilisent
  `approx` avec `max_relative = 1e-6`.
- **Sommeil.** Rapier endort un corps sous 0,05 m/s et 0,5 rad/s pendant 0,5 s
  et remet alors ses vitesses à zéro. C'est le comportement voulu, mais un test
  qui attend une petite vitesse après ~30 pas doit en tenir compte (le test
  d'impulsion hors axe s'arrête avant le seuil).
- **Contacts et CCD.** Le CCD est activé par défaut via `BodyDesc::from_blocks`
  (`ccd = true`), ce qui est correct pour les projectiles rapides mais a un coût.
  Les performances de contact dépendent fortement du profil de compilation :
  toujours mesurer en release pour du contenu réel.
- **`restore` n'est pas une capsule temporelle complète.** Voir le point 8.4 :
  l'état exposé est exact, l'état interne du solveur ne l'est pas.
