# Workstream Storage Drawers — tiroir P0

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/storagedrawers-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. 19 tests verts.**
Rendu, upgrades, contrôleur, comparateur et compatibilité Create restent hors
périmètre.

## 1. Résumé

`mods/storagedrawers` est un projet natif Horizon qui compile, se packe et passe
`cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il contient :

- un bloc data `storagedrawers:drawer` et son block entity natif du même id ;
- un NBT versionné et validé (`version`, `items`, `capacity`, `locked`, `void`,
  `name`) ;
- un inventaire de quatre slots utilisant le codec `ItemStack` du SDK ;
- une initialisation au premier tick, des ticks suivants en lecture seule et une
  publication client des données ;
- `/drawers info` (niveau 0), `insert`, `extract`, `lock` et `void` (niveau 2) ;
- dix-neuf tests unitaires, dont huit sur le modèle pur et onze sur le block
  entity, les commandes et les refus.

Il ne contient **pas** de rendu de tiroir ou d'item, d'upgrade, de contrôleur,
de comparateur, de capability `ITEMS` (donc pas d'interaction hopper), ni de
compatibilité Create. Le bloc utilise `minecraft:block/oak_planks` : aucun asset
propre à licencier.

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (extrait, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK a été copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk` vers
`/work/storagedrawers-p0/.horizon/sdk` uniquement pour le build. Le Vault ne
contient ni `.horizon`, ni `target`, ni `.hmod`, ni `Cargo.lock`.

## 3. Arborescence livrée

```
mods/storagedrawers/
├── horizon-mod.toml
├── Cargo.toml
├── .gitignore
├── README.md
├── src/lib.rs                block entity, commandes, tests
├── src/drawer.rs             NBT, inventaire, capacité, lock/void, tests
├── src/test_support.rs       fixtures FakeHost (items résolus par thread)
├── data/storagedrawers/horizon/block/drawer.json
├── assets/storagedrawers/blockstates/drawer.json
├── assets/storagedrawers/models/block/drawer.json
├── assets/storagedrawers/models/item/drawer.json
└── assets/storagedrawers/lang/en_us.json
```

Le manifeste porte `id = "storagedrawers"`, `version = "0.1.0"`,
`side = "both"`, `capabilities = ["registries"]` et le bloc `[native]` épinglé
ci-dessus. `namespaces` n'est **pas** répété : l'id possède déjà son namespace
et `cargo-horizon-mod` refuse la répétition (`namespace storagedrawers is listed
twice`). Tous les ids restent dans `storagedrawers`.

### Bloc et assets

Le bloc data copie `minecraft:oak_planks` (dureté 2, résistance 3, outil requis,
`map_color` 13) et le modèle `cube_all` utilise `minecraft:block/oak_planks`.
Aucune texture propre, donc aucun asset à licencier. Le type natif est déclaré
avec `.blocks(&["storagedrawers:drawer"])` ; le moteur crée le block entity au
placement.

## 4. Block entity et NBT

Déclaration dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("drawer")
    .blocks(&["storagedrawers:drawer"])
    .build();
r.block_entity_part(&kind, DrawerPart)
```

### Schéma sauvegardé

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `items` | `List<Compound>` | 0 à 4 entrées ; un compound vide = slot vide |
| `capacity` | `Int` | `1..=99`, défaut `32` |
| `locked` | `Byte` | `0`/`1` exactement ; toute autre valeur refusée |
| `void` | `Byte` | `0`/`1` exactement ; toute autre valeur refusée |
| `name` | `String` | UTF-16 valide, 128 caractères max |

Chaque stack est encodé par le codec du SDK : `ItemStack::to_nbt` produit
`{id, count, components?}`, et `ItemStack::from_nbt` résout l'id auprès du
registre du host. Le tiroir rejette :

- un id d'item inconnu (`items[i].id "…" is not a known item`) ;
- un id non syntaxiquement valide (`Identifier::parse`) ;
- un count nul, négatif ou non entier ;
- un count supérieur à `capacity` ;
- un count supérieur à la limite effective de l'item
  (`min(capacity, max_stack_size de l'item, composant minecraft:max_stack_size)`) ;
- une liste `items` de plus de 4 entrées, une entrée qui n'est pas un compound,
  une version inconnue, un flag hors `0`/`1`, un nom trop long ou non UTF-16.

Aucun indexage non vérifié, aucun `unwrap` sur une valeur du monde, aucune
réparation silencieuse, aucun panic dans le code de production. Les erreurs sont
des `String` lisibles.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` écrit le marqueur : quatre slots
   vides, `capacity = 32`, `locked = 0`, `void = 0`, `name = ""`. La réponse est
   `Changed`, donc le payload est sauvegardé.
3. Aux ticks suivants, le payload est seulement validé ; la réponse est
   `Unchanged` pour ne pas salir le chunk. Un NBT invalide est laissé intact.
4. `/drawers info` fait le décodage complet (ids d'items compris) et rapporte
   l'erreur exacte.
5. `block_entity_update_tag` publie le payload sauvegardé aux clients quand le
   chunk est envoyé ou que le bloc change. Le client le stocke dans sa copie de
   `nbt` ; rien ne le dessine.

## 5. Commandes

| Usage | Niveau | Comportement |
| --- | --- | --- |
| `/drawers info` | 0 | Affiche les réglages, chaque slot, le total et la capacité sous les pieds |
| `/drawers info <x> <y> <z>` | 0 | Idem aux coordonnées, dimension d'exécution (`execute in` respecté) |
| `/drawers insert <item> <count>` | 2 | Insère sous les pieds du joueur |
| `/drawers extract <slot> <count>` | 2 | Retire du tiroir sous les pieds et donne au joueur |
| `/drawers lock` | 2 | Bascule `locked` |
| `/drawers void` | 2 | Bascule `void` |

« Sous les pieds » est exactement `floor(x)`, `floor(y) - 1`, `floor(z)` dans le
niveau du joueur. `insert`, `extract`, `lock` et `void` exigent un joueur ; la
console et les command blocks sont refusés. `info` sans coordonnées exige aussi
un joueur ; avec `<x> <y> <z>`, la dimension d'exécution est utilisée. Les
coordonnées sont bornées à `±30_000_000` avant tout accès au monde.

Règles d'insertion :

- fusion d'abord dans les stacks de même item et mêmes composants, puis
  remplissage des slots vides ;
- limite par slot = `min(capacity, max_stack_size de l'item, composant
  max_stack_size du stack)`, jamais moins de 1 ;
- un tiroir verrouillé n'accepte que les items qu'il contient déjà, y compris
  dans ses slots vides ; un tiroir vide verrouillé refuse donc tout ;
- avec `void`, le surplus est détruit et compté ; sans `void`, il reste dans la
  main et la commande indique combien ;
- `extract` refuse un slot vide ou hors `0..4` ; la transaction est annulée si
  l'inventaire du joueur ne peut pas prendre tout le stack, donc rien n'est
  perdu.

Refus explicites, avec feedback et sans panic : aucun block entity à la
position, block entity d'un autre type, NBT absent ou invalide, item inconnu,
count nul/négatif/trop grand, slot hors bornes, console sans coordonnées,
coordonnées hors bornes.

## 6. Tests

**19 tests unitaires**, tous verts :

| Test | Couverture |
| --- | --- |
| `nbt_round_trip_keeps_every_field` | round-trip NBT avec deux stacks, flags et nom |
| `insert_fills_matching_stacks_then_empty_slots_up_to_capacity` | fusion, remplissage, capacité 32/slot, total 128 |
| `void_destroys_overflow_instead_of_leaving_it` | `void` détruit le surplus, sans `void` il reste |
| `lock_refuses_an_item_the_drawer_does_not_hold` | lock refuse un nouvel item, accepte l'item verrouillé |
| `lock_still_fills_empty_slots_with_the_item_it_holds` | lock remplit un slot vide avec l'item déjà présent |
| `invalid_oversized_and_unknown_items_are_refused` | id inconnu, count 0/négatif/trop grand, 5 slots, mauvaise version, flag invalide, limite d'item |
| `extract_takes_at_most_what_the_slot_holds` | extraction partielle, extraction du reste, slot vide, slot hors bornes |
| `shape_validation_accepts_canonical_nbt_and_refuses_a_bad_version` | validation sans host de `block_entity_update_tag` |
| `block_entity_ticks_are_requested` | `block_entity_ticks` met `ticks = true` |
| `first_tick_initialises_and_later_ticks_do_not_dirty_the_payload` | premier tick `Changed`, ticks suivants `Unchanged` |
| `invalid_nbt_is_left_untouched_by_the_tick` | NBT invalide non réparé |
| `update_tag_publishes_the_saved_payload_only_when_it_validates` | publication du payload valide, `None` si invalide |
| `lock_and_void_toggle_in_memory` | bascule des deux flags |
| `command_registration_uses_level_zero_info_and_level_two_writes` | six usages, niveaux 0 et 2 |
| `insert_arguments_refuse_zero_negative_and_oversized_counts` | parsing de `insert`, item manquant, count refusé |
| `extract_arguments_refuse_unknown_slots_and_zero_counts` | slot `-1`/`4`, count 0/négatif/trop grand |
| `info_coordinates_are_all_or_nothing` | `<x> <y> <z>` complets ou absents, bornes |
| `console_without_coordinates_is_refused_without_touching_a_block_entity` | refus console via `FakeHost` |
| `a_foreign_block_entity_is_refused_by_type` | block entity d'un autre type via `FakeHost` |

`cargo test` :

```
running 19 tests
...
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

La fixture d'items est complétée une fois **par thread** : le SDK garde la table
de parts et les noms résolus en thread-local, donc un `Once` global aurait
laissé les autres threads sans items. `src/test_support.rs` centralise cette
initialisation.

## 7. Validation

### `cargo horizon-mod check`

```
Storage Drawers uses 306 items of the API (4 Part kinds, 2 capabilitys, 64
fields or variants, 9 hooks, 16 hook arguments, 2 macros, 111 methods, 22
traits, 76 types). Made for 0b14f8a.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. L'outil signale six
constructions champ par champ (`BlockEntityTickEvent`, `BlockEntityTicksEvent`,
`BlockEntityUpdateTagEvent`, `RegisterCommandsEvent`, `RunModCommandEvent` dans
les tests, et la variante `CommandArgumentValue::Item` dans
`read_insert_arguments`) : un champ ajouté dans un futur build cassera ces
lignes, comportement attendu et documenté.

`cargo clippy --all-targets -- -D warnings` est également vert.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/storagedrawers.hmod
```

### `cargo horizon-mod check target/horizon-mod/storagedrawers.hmod`

```
storagedrawers 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  31315 bytes, SHA-256 6aac8f8f8816a14fbfb486016c130749ec31fbc909a56eb3a7dc2af2e0728c28, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

| Élément | Valeur |
| --- | --- |
| Fichier | `target/horizon-mod/storagedrawers.hmod` |
| Taille | **31 315 octets** |
| SHA-256 | `6aac8f8f8816a14fbfb486016c130749ec31fbc909a56eb3a7dc2af2e0728c28` |
| Entrées | 13 |
| Format | `native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0`, pour 26.3 |
| Signature | aucune (`unsigned`) |

Le paquet contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
les quatre assets, le fichier data, `src/lib.rs`, `src/drawer.rs`,
`src/test_support.rs` et `uses.json`. Le README est embarqué : son digest est
donc inclus dans le SHA ci-dessus, et il renvoie au présent rapport au lieu
d'inscrire son propre SHA.

## 8. Ce qui est persisté et ce qui ne l'est pas

- Le compound NBT du block entity, avec le chunk, par le moteur : `version`,
  `items`, `capacity`, `locked`, `void`, `name`.
- Le lien bloc ↔ type est déclaratif : le type natif liste
  `storagedrawers:drawer`, donc un bloc placé recrée le bon block entity au
  chargement.
- Les données client sont un miroir du payload canonique, pas une source
  d'autorité. Elles ne sont pas sauvegardées côté client.
- Aucun inventaire moteur `Items`, aucune capability `ITEMS`, aucun menu : les
  hoppers, comparateurs et menus vanilla ne voient pas ce tiroir. C'est une
  limite assumée du P0, pas un contournement.

## 9. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie exacte de `/drawers`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès des commandes via `FakeHost`** : le double ne
  stocke pas de NBT de block entity (`block_entity_data`/`replace_data`). Les
  arguments, les refus, le codec et les opérations pures sont testés ; le
  `replace_data` réel et le don au joueur ne le sont qu'au niveau API. Le chemin
  heureux `insert`/`extract`/`lock`/`void` reste à valider en jeu.
- **`block_entity_update_tag` sans host** : ce hook ne peut pas résoudre les ids
  d'items. Il valide la forme (types, bornes, syntaxe des ids) et publie le
  compound sauvegardé ; l'identité registre est vérifiée par le tick et les
  commandes. Un id inconnu introduit par `/data merge block` serait donc publié
  tel quel au client, mais refusé par `info`/`insert`/`extract`.
- **Sémantique de capacité** : `capacity` compte des **items** par slot (défaut
  32), pas des stacks de 64. Ce n'est pas la capacité réelle de Storage Drawers
  (32 stacks × 64 items) ; c'est la borne P0 demandée.
- **Lock verrouille un tiroir vide à rien** : un tiroir vide verrouillé refuse
  toute insertion jusqu'à déverrouillage. Choix P0 documenté, pas la sémantique
  complète de l'upgrade « lock ».
- **`name` sans commande ni rendu** : le champ est persisté, validé et publié,
  mais aucune commande ne l'écrit et aucun renderer ne l'affiche.
- **Pas de capability `ITEMS`** : les hoppers, comparateurs, menus et le bris du
  bloc ne vident pas l'inventaire. Le P0 n'expose que les commandes.
- **Pas de `Drop`/conservation à la casse** : casser le bloc ne dépose pas les
  items stockés, car le block entity ne peut pas écrire de drops dans ce P0.
- **Extraction vers l'inventaire du joueur uniquement** : console, command
  blocks et fonctions sans joueur sont refusés ; il n'y a pas de sortie vers un
  conteneur voisin.
- **Bornes arbitraires** : `capacity` 1..=99, count de commande 1..=396 et
  `MAX_NAME_CHARS = 128` sont des garde-fous de persistance, pas une
  spécification de parité Storage Drawers.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 10. Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/storagedrawers-p0
# copier mods/storagedrawers/ dans /work/storagedrawers-p0/ (sans .horizon, target, .hmod)
cd /work/storagedrawers-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/storagedrawers.hmod
```

Le premier `cargo horizon-mod check` télécharge le SDK `0b14f8a` dans
`.horizon/sdk/` ; un accès réseau au canal Nightly est nécessaire. Les commandes
`build` et `check` suivantes réutilisent ce SDK.

## 11. Prochaines étapes hors P0

1. Exposer l'inventaire par `r.block_container(&block, ModContainer { .. })` ou
   une capability `ITEMS` pour les hoppers/comparateurs, en décidant alors si
   les slots vivent dans `Items` du moteur ou dans `items` du NBT (une seule
   source d'autorité).
2. Ajouter le rendu du tiroir et des items, puis les upgrades et le contrôleur.
3. Ajouter le dépôt des items à la casse et une commande `name`.
4. Valider en jeu sur un client Horizon : persistance après redémarrage,
   `insert`/`extract` réels, publication `block_entity_update_tag`.
