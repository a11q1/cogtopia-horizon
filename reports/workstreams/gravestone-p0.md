# Workstream Gravestone P0 — tombe persistante, capture et restauration

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/gravestone-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. 28 tests verts.**
Le bloc `gravestone:grave`, son block entity, le NBT v1, le hook de mort et les
quatre commandes existent. **Aucun rendu custom, aucun modèle de tombe, aucun
slot Curios/sac à dos, aucune base de données.**

## 1. Résumé

`mods/gravestone/` est un projet natif Horizon qui compile, se packe et passe
`cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il contient :

- un bloc data `gravestone:grave` et son block entity natif du même id ;
- un NBT versionné et validé (`version`, `owner_uuid`, `owner_name`, `items`,
  `xp`, `created_at`, `expires_at`, `protected`, `name`) ;
- une capture à la mort : snapshot des 41 slots vanilla et de l'XP total,
  placement de la tombe à la position de mort, écriture du compound, puis
  vidage de l'inventaire dans une transaction SDK ;
- une restauration tout-ou-rien : pré-validation de tous les items, dons et
  consomption de la tombe dans une transaction, puis XP et suppression du bloc ;
- une suppression opérateur et un TTL persistant (`/gravestone expire`) évalué
  par le tick du block entity ;
- `/gravestone info [<x> <y> <z>]` (niveau 0), `/gravestone restore
  [<x> <y> <z>]`, `/gravestone remove [<x> <y> <z>]` et `/gravestone expire
  <ticks>` (niveau 2) ;
- vingt-huit tests unitaires ; sept construisent un `FakeHost` pour les événements et les refus de commande, et les tests de codec l'utilisent pour résoudre les ids d'items.

Le P0 ne dépend d'aucun autre mod. Il ne capture que l'inventaire vanilla
(41 slots) : pas de Curios, pas de sac à dos, pas de coffre de fin, pas de
`EnderItems`. Le bloc est un cube `stone_bricks` générique : ce n'est pas un
modèle de tombe.

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (repris de `/work/sdk-spike/sable-spike/.horizon/sdk`, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le manifeste porte `id = "gravestone"`, `name = "Gravestone"`,
`version = "0.1.0"`, `side = "both"`, `capabilities = ["registries"]` et le
bloc `[native]` épinglé ci-dessus. `namespaces` n'est pas listé : l'id possède
déjà son namespace et `cargo-horizon-mod` refuse la répétition (`namespace
gravestone is listed twice`). Tous les ids restent dans `gravestone`.

## 3. Arborescence livrée

```
mods/gravestone/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs                 (852 lignes : Part, hook, commandes, tests)
├── src/grave.rs               (765 lignes : NBT, validation, XP, TTL)
├── src/capture.rs             (386 lignes : snapshot, position, placement)
├── src/test_support.rs        (42 lignes : fixtures d'items)
├── data/gravestone/horizon/block/grave.json
├── assets/gravestone/blockstates/grave.json
├── assets/gravestone/models/block/grave.json
├── assets/gravestone/models/item/grave.json
├── assets/gravestone/lang/en_us.json
├── README.md
└── .gitignore
```

Le Vault ne contient ni `.horizon`, ni `target`, ni `.hmod` : vérifié, zéro
occurrence. Le bloc data copie `minecraft:stone_bricks` (dureté 1,5, résistance
6, outil requis, `map_color` 11) et le modèle `cube_all` utilise
`minecraft:block/stone_bricks`. Aucune texture propre, donc aucun asset à
licencier. Le type natif est déclaré avec
`.blocks(&["gravestone:grave"])` ; c'est le moteur qui crée le block entity au
placement.

## 4. Block entity et NBT v1

Déclaration dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("grave")
    .blocks(&["gravestone:grave"])
    .build();
r.block_entity_part(&kind, GravePart)
```

### Schéma sauvegardé

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `owner_uuid` | `String` | UUID canonique 8-4-4-4-12 |
| `owner_name` | `String` | 64 caractères max, vide accepté |
| `items` | `List<Compound>` | au plus 41 entrées `{slot:Int 0..40, item:Compound}` ; slots uniques |
| `xp` | `Int` | `0..=i32::MAX` |
| `created_at` | `Long` | `0..` |
| `expires_at` | `Long` | `0..` ; `0` = jamais ; si `> 0` et `created_at > 0`, doit être `>= created_at` |
| `protected` | `Byte` | `0` ou `1` |
| `name` | `String` | 128 caractères max, vide accepté |

`items` est creux : le slot est explicite, donc une tombe à deux stacks n'écrit
pas 41 compounds vides. Les slots sont ceux de l'inventaire vanilla : 0 à 35
principal, 36 pieds, 37 jambes, 38 torse, 39 tête, 40 main secondaire. Chaque
`item` est l'échappement NBT de `ItemStack` (`id`, `count`, `components`
optionnel) : un objet endommagé ou enchanté garde son patch de composants.

Le décodage est défensif : aucun indexage avant vérification de la longueur,
aucun `unwrap` sur une valeur du monde, aucun cast non contrôlé. Une version
inconnue, un champ manquant ou de mauvais type, plus de 41 entrées, un slot hors
`0..=40`, un slot dupliqué, un item vide, un id non namespacé, un count hors
`1..=99`, des composants non-compound, un UUID non canonique, un `xp` négatif,
un `expires_at` antérieur à `created_at`, un `protected` hors 0/1 ou un nom trop
long produisent un `Err(String)` lisible. Le décodage de forme ne résout pas les
ids d'items : le tick et le tag client n'ont pas de host. `resolve_items` les
résout au restore et refuse tout le lot si un id est inconnu.

### Premier tick, ticks suivants, tag client

- Un compound vide (placement par le moteur ou `/setblock`) reçoit au **premier
  tick** un marqueur valide : UUID zéro, aucun item, `xp = 0`,
  `created_at = 0`, `expires_at = 0`, `protected = 1`, `name = ""`. Réponse
  `Changed`.
- Aux ticks suivants, le payload est laissé intact. La seule écriture possible
  est l'expiration : si `expires_at > 0` et `protected = 0`, le tick prend le
  niveau « in place » (`host.levels().list_levels()` +
  `LevelRef::in_place`), lit `game_time`, et retire le bloc si
  `now >= expires_at`. Un NBT invalide n'est ni réparé ni réécrit.
- `block_entity_update_tag` renvoie une vue publique (owner, nom,
  `created_at`, `expires_at`, `protected`) **sans items ni XP** : le tag de
  chunk atteint tous les joueurs qui voient la chunk, et l'inventaire d'une
  tombe reste côté serveur. Un payload invalide n'est pas publié.

## 5. Chemin de mort

`Hooks::player_died` reçoit `PlayerDiedEvent { player: u128, cause }`, donc un
UUID et pas un `PlayerRef`. Le mod résout le joueur par `host.player(uuid)` et
ignore les morts de créatif, de spectateur et les mondes où `keep_inventory`
est vrai (le jeu ne prend pas l'inventaire dans ces cas).

Ordre exact de `capture_on_death` :

1. `player.level`, `entity.position`, `floor` des trois coordonnées.
2. `player.inventory_slots(host)` et `player.experience(host)`. Si l'un des deux
   est `None`, **rien n'est fait**.
3. `snapshot_from_parts` : validation du nombre de slots (≤ 41), de chaque slot
   (`0..=40`), de chaque count (`1..=99`), encodage de chaque stack par
   `ItemStack::to_nbt`, tri par slot. Si un stack ne s'encode pas, **rien n'est
   fait**.
4. `grave_position` : scan de `floor(y)` à `floor(y) + 8` pour le premier bloc
   dont `host.block_states().replaceable(state) == Some(true)` (air, herbe, eau,
   neige). Si aucun, **rien n'est fait**.
5. `place_grave` : `host.block_state_id("gravestone:grave")`,
   `level.set_block(..., NEIGHBORS | CLIENTS)`, vérification de
   `host.block_entity`, vérification du type, puis
   `entity.replace_data(grave.encode())`. Toute erreur retire le bloc et
   **rien n'est vidé**.
6. `host.transaction { pour chaque slot capturé : player.set_inventory_slot(slot,
   None) }`. La transaction couvre les inventaires de joueurs : un refus remet
   les slots précédents. En cas d'échec, le bloc est retiré et l'inventaire est
   conservé.
7. `clear_xp` : `set_experience_levels(0)` puis `set_experience_points(0)`. Si
   le joueur refuse et que la barre n'est pas visiblement vide, la copie d'XP
   de la tombe est mise à zéro pour éviter un doublon.
8. Feedback chat : position, nombre de stacks, XP ; sinon la raison exacte et
   « your inventory was not cleared ».

Une mort sans objet et sans XP ne crée pas de tombe. Une mort dans le vide, dans
un endroit sans bloc remplaçable ou avec un inventaire hors schéma (slot 41/42
d'un mod) ne vide pas l'inventaire : c'est la conséquence assumée du contrat
« on ne vide que si la capture a réussi ».

**Dépendance non validée en jeu :** le SDK n'expose pas de
`create_block_entity`. Le chemin repose sur `Level.set_block`, qui doit créer le
block entity du bloc déclaré. Le code le vérifie juste après et annule la
capture s'il est absent. Seul un lancement dans un vrai monde peut confirmer ce
point.

## 6. Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/gravestone info` | 0 | Lit la tombe sous les pieds |
| `/gravestone info <x> <y> <z>` | 0 | Lit la tombe aux coordonnées, dimension d'exécution |
| `/gravestone restore` | 2 | Donne items + XP au joueur qui exécute |
| `/gravestone restore <x> <y> <z>` | 2 | Idem aux coordonnées |
| `/gravestone remove` | 2 | Supprime la tombe sous les pieds |
| `/gravestone remove <x> <y> <z>` | 2 | Supprime la tombe aux coordonnées |
| `/gravestone expire <ticks>` | 2 | Règle le TTL de la tombe sous les pieds |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. `expire` exige toujours un joueur. `info`, `restore` et `remove`
acceptent des coordonnées ; la dimension est celle de l'exécution, donc
`execute in minecraft:the_nether run gravestone restore …` fonctionne. Les
coordonnées sont bornées à ±30 000 000 avant tout accès au monde.

`restore` pré-valide tous les items avec `resolve_items` avant de donner quoi
que ce soit. Les dons (`player.give_stack`) et l'écriture « tombe consommée »
(`entity.replace_data`) se font dans une transaction : si le joueur refuse un
stack, tout est annulé et la tombe reste intacte. Les stacks qui ne tiennent pas
sont lâchés aux pieds, comme `/give`. Une tombe vide (0 item, 0 XP) est refusée.
Une tombe corrompue est refusée avec l'erreur exacte ; `remove` reste possible.

`remove` détruit les items et l'XP de la tombe (niveau 2). Il affiche le nombre
de stacks et l'XP détruits ; un payload corrompu est signalé mais n'empêche pas
la suppression.

`expire` : `ticks > 0` → `expires_at = now + ticks`, `protected = false` ;
`ticks == 0` → `expires_at = 0`, `protected = true` (jamais) ; `ticks < 0` →
refusé. Le tick évalue le TTL quand le chunk est chargé, donc le TTL survit à un
redémarrage.

## 7. Tests

`cargo test` : **28 tests, 0 échec** (28 unitaires, 0 doc-test).

```
test capture::tests::a_negative_total_is_captured_as_zero ... ok
test capture::tests::an_empty_death_produces_no_grave_record ... ok
test capture::tests::snapshot_captures_every_slot_and_sorts_it ... ok
test capture::tests::snapshot_refuses_duplicate_out_of_range_and_oversized_slots ... ok
test capture::tests::the_grave_position_is_the_first_replaceable_block_above_the_feet ... ok
test capture::tests::the_scan_is_bounded_to_eight_blocks_above_the_feet ... ok
test grave::tests::consumed_keeps_the_identity_but_nothing_to_restore ... ok
test grave::tests::duplicate_and_out_of_range_slots_are_refused ... ok
test grave::tests::items_are_capped_at_the_forty_one_player_slots ... ok
test grave::tests::malformed_headers_are_refused ... ok
test grave::tests::malformed_items_are_refused ... ok
test grave::tests::nbt_round_trip_keeps_every_field ... ok
test grave::tests::resolve_refuses_an_unknown_item_id ... ok
test grave::tests::snapshot_items_resolve_back_to_the_same_stacks ... ok
test grave::tests::summary_names_the_owner_slots_and_xp ... ok
test grave::tests::the_marker_is_owned_by_nobody_and_never_expires ... ok
test grave::tests::ttl_and_protection_decide_expiry ... ok
test grave::tests::xp_splits_into_the_vanilla_level_curve ... ok
test tests::a_foreign_block_entity_is_refused_by_type ... ok
test tests::block_entity_ticks_are_requested ... ok
test tests::command_registration_uses_level_zero_info_and_level_two_writes ... ok
test tests::console_without_coordinates_is_refused_without_touching_a_block_entity ... ok
test tests::coordinates_are_all_or_nothing_and_bounded ... ok
test tests::expire_refuses_negative_ticks_and_accepts_zero ... ok
test tests::first_tick_initialises_and_later_ticks_are_read_only ... ok
test tests::info_without_a_block_entity_reports_where_to_place_one ... ok
test tests::invalid_nbt_is_left_untouched_by_the_tick ... ok
test tests::update_tag_publishes_only_a_valid_redacted_payload ... ok

test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Correspondance avec les exigences du P0 :

| Exigence | Test(s) |
| --- | --- |
| round-trip NBT | `nbt_round_trip_keeps_every_field`, `the_marker_is_owned_by_nobody_and_never_expires` |
| snapshot/restore d'inventaire | `snapshot_captures_every_slot_and_sorts_it`, `snapshot_items_resolve_back_to_the_same_stacks`, `resolve_refuses_an_unknown_item_id` |
| capacité/refus | `items_are_capped_at_the_forty_one_player_slots`, `duplicate_and_out_of_range_slots_are_refused`, `malformed_items_are_refused`, `malformed_headers_are_refused`, `snapshot_refuses_duplicate_out_of_range_and_oversized_slots` |
| XP | `xp_splits_into_the_vanilla_level_curve`, `a_negative_total_is_captured_as_zero` |
| TTL/expiration | `ttl_and_protection_decide_expiry`, `consumed_keeps_the_identity_but_nothing_to_restore` |
| premier tick / ticks suivants | `first_tick_initialises_and_later_ticks_are_read_only`, `invalid_nbt_is_left_untouched_by_the_tick` |
| parsing/refus de commande | `command_registration_uses_level_zero_info_and_level_two_writes`, `expire_refuses_negative_ticks_and_accepts_zero`, `coordinates_are_all_or_nothing_and_bounded`, `console_without_coordinates_is_refused_without_touching_a_block_entity`, `a_foreign_block_entity_is_refused_by_type`, `info_without_a_block_entity_reports_where_to_place_one` |
| tag de mise à jour | `update_tag_publishes_only_a_valid_redacted_payload` |
| position de la tombe | `the_grave_position_is_the_first_replaceable_block_above_the_feet`, `the_scan_is_bounded_to_eight_blocks_above_the_feet` |

Répartition :

| Fichier | Tests | Couverture |
| --- | ---: | --- |
| `src/grave.rs` | 12 | round-trip NBT, marqueur, capacité 41, slots dupliqués/hors borne, items malformés, en-têtes malformés, courbe d'XP, TTL/protection, tombe consommée, résolution des stacks (durabilité conservée), id inconnu refusé, résumé |
| `src/capture.rs` | 6 | snapshot trié, refus doublon/slot hors borne/count trop grand, mort vide, XP négatif ramené à 0, premier bloc remplaçable, borne de 8 blocs |
| `src/lib.rs` | 10 | ticks demandés, premier tick/ticks suivants, NBT invalide intact, tag client, enregistrement des commandes 0/2, ticks négatifs, coordonnées tout-ou-rien, refus console, refus de type étranger, absence de block entity |

`FakeHost` ne fournit ni `player_inventory_slots`, ni `player_experience`, ni
`entity_position`, ni `block_states`/`block_state_id`, ni
`LevelRef::set_block`/`remove_block`, ni `Levels::list_levels` : le chemin
complet de capture et le `restore` réel ne sont pas couverts par un faux monde.
Les briques pures (codec, snapshot, choix de position, TTL, parsing) le sont.
C'est une limite du double de test, pas du mod.

## 8. Validation sur CT 152

Commandes exécutées dans `/work/gravestone-p0` :

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/gravestone.hmod
```

### `cargo horizon-mod check`

```
    Checking mod-gravestone v0.1.0 (/work/gravestone-p0)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.21s
Gravestone uses 356 items of the API (4 Part kinds, 2 capabilitys, 72 fields or
variants, 11 hooks, 21 hook arguments, 2 macros, 132 methods, 25 traits, 87
types). Made for 0b14f8a.
`BlockEntityTickEvent`: built field by field (src/lib.rs:577). A new field in a
later game build will break this line.
...
```

Les cinq avertissements « built field by field » portent sur les events
construits dans les tests (`BlockEntityTickEvent`, `BlockEntityTicksEvent`,
`BlockEntityUpdateTagEvent`, `RegisterCommandsEvent`, `RunModCommandEvent`).
Ils sont attendus pour un paquet épinglé : une montée de Nightly doit être
suivie de la mise à jour des tests.

### `cargo test`

```
running 28 tests
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/gravestone.hmod
```

### `cargo horizon-mod check target/horizon-mod/gravestone.hmod`

```
gravestone 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  39907 bytes, SHA-256
  668af0c34545ea07d566277bbaabc79f38aa7f008c9a310a03f084252d4e905a, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and
  test against the exact pinned Horizon and Mixins revisions before review.
```

### Paquet

| Élément | Valeur |
| --- | --- |
| Fichier | `target/horizon-mod/gravestone.hmod` |
| Taille | **39 907 octets** |
| SHA-256 | `668af0c34545ea07d566277bbaabc79f38aa7f008c9a310a03f084252d4e905a` |
| Format | `native-1`, non signé |
| Contenu | manifeste, `Cargo.toml`/`Cargo.lock`, `README.md`, 4 sources, 4 assets, 1 data, `uses.json` |

## 9. API gaps et limites

### Manques ou frictions SDK constatés

1. **`player_died` ne donne que l'UUID.** `PlayerDiedEvent` expose `player:
   u128` et `cause: Option<&str>`, pas de `PlayerRef`. Le mod résout par
   `Host::player(uuid)` ; un faux joueur est donc ignoré. Un `PlayerRef` dans
   l'event éviterait cette résolution et couvrirait les faux joueurs.
2. **Pas de setter de `totalExperience`.** `PlayerExperience` est en lecture
   seule (`#[non_exhaustive]`) ; seuls `PlayerRef::set_experience_levels` et
   `set_experience_points` écrivent. La barre visible est restaurée depuis le
   total stocké, mais le total caché ne peut pas être remis à la valeur de la
   tombe. C'est la limite la plus visible du P0.
3. **Pas de `clear_inventory`.** Le vidage fait 41 appels
   `player_set_inventory_slot(slot, None)`. La transaction les rend
   tout-ou-rien, mais une call unique serait plus simple et plus sûre.
4. **Pas de création explicite de block entity.** Aucun
   `Level::create_block_entity` / `spawn_block_entity`. Le seul chemin est
   `LevelRef::set_block` puis `BlockEntityRef::replace_data`, en supposant que
   `set_block` crée le block entity du bloc déclaré. Le code le vérifie et
   annule la capture sinon, mais ce n'est pas prouvé sans monde réel.
5. **`BlockEntityTickEvent` n'a pas de `level`.** L'expiration doit retrouver le
   niveau « in place » avec `host.levels().list_levels()` +
   `LevelRef::in_place(host)`, un parcours des niveaux chargés à chaque tick de
   TTL. Un champ `level: LevelRef` dans l'event supprimerait ce contournement.
6. **`FakeHost` incomplet pour ce mod.** Il n'implémente pas
   `player_inventory_slots`, `player_experience`, `entity_position`,
   `block_states`, `block_state_id`, `LevelRef::set_block`/`remove_block` ni
   `Levels::list_levels`. Les chemins de capture et d'expiration réels ne sont
   donc pas testables avec le double fourni.
7. **Pas de position/dimension dans `player_died`.** Le mod lit
   `entity.position` et `player.level` ; c'est correct, mais l'event ne porte
   pas la position de mort ni la dimension, ce qui oblige à ces lectures.

### Limites P0 assumées

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La création du block entity par `set_block`, la capture
  réelle à la mort, le feedback chat et la persistance après redémarrage n'ont
  pas été exercés.
- **Pas de rendu** : cube `stone_bricks` générique, aucun modèle de tombe,
  aucun renderer, aucun texte flottant.
- **Pas de Curios/backpack** : seuls les 41 slots vanilla sont capturés.
- **Pas de dimension dans le NBT** : `execute in` est nécessaire pour agir sur
  une tombe d'une autre dimension.
- **Pas de base de données** : le NBT du chunk est la seule source de vérité.
- **Restauration destructive de l'XP visible** : elle écrase le niveau et la
  barre avec l'instantané ; l'XP gagnée après la mort est perdue. C'est le
  comportement « restaurer l'instantané », pas « ajouter l'XP ».
- **Pas de réparation silencieuse** : un NBT invalide reste intact ; `info` et
  `restore` rapportent l'erreur, `remove` permet de nettoyer.
- **Bornes P0 arbitraires** : 41 slots, 99 par stack, 64 caractères de nom de
  joueur, 128 caractères de libellé, scan de 8 blocs au-dessus des pieds.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 10. État de la queue

`mods/queue.json` : `gravestone` passe de `in_progress` à `mod-p0-done` avec
`28 tests, 39,907 B`. `mods/QUEUE.md` et `mods/README.md` reflètent le même
état. La compatibilité Curios reste dépendante de `gravestone` et de `curios`.
