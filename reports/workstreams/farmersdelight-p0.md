# Workstream Farmer's Delight P0 — marmite persistante et minuteur

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/farmersdelight-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. 15 tests verts.**
Le bloc `farmersdelight:cooking_pot`, son block entity, l'inventaire NBT de six
slots et le minuteur existent. **Aucune recette, aucun item, aucune culture,
aucune planche à découper, aucun effet et aucun rendu.**

## 1. Résumé

`mods/farmersdelight/` est un projet natif Horizon qui compile, se packe et
passe `cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il contient :

- un bloc data `farmersdelight:cooking_pot` et son block entity natif du même id ;
- un NBT versionné et validé (`version`, `items`, `cooking_time`, `total_time`,
  `heat`, `recipe_id`, `name`) ;
- un inventaire de six slots persisté dans le compound, avec insertion dans le
  premier slot libre ;
- une initialisation au premier tick, un tick ultérieur qui ne fait qu'avancer le
  minuteur, et une publication client par `block_entity_update_tag` ;
- `/cookingpot info [<x> <y> <z>]` (niveau 0), `/cookingpot insert <item> <count>`,
  `/cookingpot heat <0..1>` et `/cookingpot start <recipe_id> <total_ticks>`
  (niveau 2) ;
- quinze tests unitaires, dont six via `mod_api::testing::FakeHost`.

Le P0 s'arrête au minuteur : `recipe_id` est une chaîne validée, pas une recette
du registre ; aucun ingrédient n'est consommé et aucun résultat n'est produit.

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (repris de `/work/powergrid-p0`, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le manifeste porte `id = "farmersdelight"`, `name = "Farmer's Delight"`,
`version = "0.1.0"`, `side = "both"`, `capabilities = ["registries"]` et le bloc
`[native]` épinglé ci-dessus. Comme pour Sable, Going Nuclear et Power Grid,
`namespaces` n'est pas listé : l'id possède déjà son namespace et
`cargo-horizon-mod` refuse la répétition (`namespace farmersdelight is listed
twice`). Tous les ids restent dans `farmersdelight`.

## 3. Arborescence livrée

```
mods/farmersdelight/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs
├── data/farmersdelight/horizon/block/cooking_pot.json
├── assets/farmersdelight/blockstates/cooking_pot.json
├── assets/farmersdelight/models/block/cooking_pot.json
├── assets/farmersdelight/models/item/cooking_pot.json
├── assets/farmersdelight/lang/en_us.json
├── README.md
└── .gitignore
```

Le Vault ne contient ni `.horizon`, ni `target`, ni `.hmod` : vérifié, zéro
occurrence. Le bloc data copie `minecraft:iron_block` (dureté 5, résistance 6,
outil requis, `map_color` 29) et le modèle `cube_all` utilise
`minecraft:block/iron_block`. Aucune texture propre, donc aucun asset à
licencier. Le type natif est déclaré avec
`.blocks(&["farmersdelight:cooking_pot"])` ; c'est le moteur qui crée le block
entity au placement.

## 4. Block entity et NBT v1

Déclaration dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("cooking_pot")
    .blocks(&["farmersdelight:cooking_pot"])
    .build();
r.block_entity_part(&kind, CookingPotPart)
```

### Schéma sauvegardé

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `items` | `List<Compound>` | au plus 6 entrées `{slot:Int 0..5, id:String, count:Int 1..64}` ; slots uniques |
| `cooking_time` | `Int` | `0..=1200`, jamais au-dessus de `total_time` |
| `total_time` | `Int` | `0..=1200` ; `0` = aucune recette lancée |
| `heat` | `Float` | fini, `0.0..=1.0` |
| `recipe_id` | `String` | vide ou identifiant valide, 128 caractères max |
| `name` | `String` | UTF-16 valide, 128 caractères max, vide par défaut |

Les slots `0..=4` sont les cinq emplacements d'ingrédients, le slot `5` est
l'emplacement de résultat. Le P0 ne produit aucun résultat : le slot 5 est un
emplacement de stockage comme les autres. La condition du minuteur est la règle
P0 littérale : **les six slots doivent être occupés** pour que `cooking_time`
avance.

Le décodage est défensif : aucun indexage avant vérification de la longueur,
aucun `unwrap` sur une valeur du monde, aucun cast non contrôlé. `NaN`, `+inf`,
`-inf`, une chaleur hors `0..=1`, une version inconnue, un type de champ
incorrect, plus de six entrées, un slot hors `0..=5`, un slot dupliqué, un id
non namespacé, un count hors `1..=64`, `cooking_time > total_time` ou un nom trop
long produisent un `Err(String)` lisible. Le zéro négatif de `heat` est normalisé
pour que deux contenus égaux aient le même encodage.

### Choix : inventaire dans le NBT, pas dans `Items`

L'inventaire vit dans le compound du block entity, pas dans le conteneur
`Items` du moteur (`Registrar::block_container` + `ModBlockEntityFields::items`).
Le P0 n'a ni menu ni interaction hopper ; une seule source de vérité garde
`/cookingpot info`, le tick et le tag client d'accord. La conséquence est
assumée : la capability `ITEMS` ne voit pas ces slots, et hoppers/comparateurs
ne les comptent pas. Une phase ultérieure qui veut l'interaction devra déplacer
les slots dans `ModBlockEntityFields::items` et garder ce compound pour les
métadonnées.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au premier tick, `block_entity_tick` écrit le marqueur : six slots vides,
   `cooking_time = 0`, `total_time = 0`, `heat = 0.0`, `recipe_id = ""`,
   `name = ""`. Réponse `Changed`.
3. Aux ticks suivants, le payload est décodé et **seul** `cooking_time` peut
   changer. Un NBT invalide est laissé octet pour octet intact : `/cookingpot
   info` rapporte l'erreur exacte, pas de réparation silencieuse.
4. Un tick qui n'avance pas répond `Unchanged`, donc un pot inactif ne salit pas
   le chunk. Un tick qui avance écrit le payload et répond `Changed`.
5. `block_entity_update_tag` renvoie le payload canonique aux clients lors de
   l'envoi du chunk ou d'un changement de bloc. Le client le stocke dans sa
   copie de `nbt` ; aucun renderer ne le dessine.

L'initialisation au premier tick, et non dans le hook `block_entity`, est
volontaire : `BlockEntityEvent` ne porte que `block` et `state`, pas la position.
Le premier tick est le premier point où `event.pos` est disponible.

## 5. Commandes

| Usage | Niveau | Comportement |
| --- | --- | --- |
| `/cookingpot info` | 0 | Affiche slots, temps, chaleur et recette sous les pieds |
| `/cookingpot info <x> <y> <z>` | 0 | Idem aux coordonnées, dimension d'exécution |
| `/cookingpot insert <item> <count>` | 2 | Insère `count` items dans le premier slot libre sous les pieds |
| `/cookingpot heat <0..1>` | 2 | Règle la chaleur sous les pieds |
| `/cookingpot start <recipe_id> <total_ticks>` | 2 | Lance une recette, total borné à `1..=1200` |

« Sous les pieds » est exactement `floor(x)`, `floor(y) - 1`, `floor(z)` dans le
niveau du joueur. `info` sans coordonnées exige un joueur ; avec `<x> <y> <z>`,
la dimension d'exécution est utilisée, donc `execute in` est respecté.
`insert`, `heat` et `start` exigent toujours un joueur ; console et command
blocks sont refusés. Les coordonnées sont bornées à `±30_000_000` avant tout
accès au monde.

`<item>` est un argument `id` : un identifiant d'item complet
(`minecraft:carrot`) résolu dans le registre par `Host::item_key`. Le P0 ne
conserve que l'id et le count, pas le patch de composants d'un stack. `<recipe_id>`
est aussi un argument `id` ; il est canonicalisé en `namespace:path`.

`insert` valide avant d'écrire :

- l'id existe dans le registre (`host.item_key`) ;
- `count` est un entier dans `1..=64` **et** `<= max_stack_size` de l'item ;
- l'inventaire n'est pas plein ;
- le block entity existe, est du bon type, et son NBT non vide est valide.

`heat` refuse une valeur non finie ou hors `0..=1`. `start` refuse un
identifiant vide/invalide ou un argument manquant, puis borne le total à
`1..=1200` (les valeurs hors bornes sont ramenées, pas refusées, conformément à
la consigne P0). Changer de recette remet `cooking_time` à zéro ; relancer la
même recette conserve la progression, bornée au nouveau total.

`info` imprime une ligne du type :

```
cooking pot at 10 63 5: heat=0.500 time=12/200 recipe=farmersdelight:cooking/stew name="" slots=[0:minecraft:carrot x2, 1:minecraft:potato x1, 2:empty, 3:empty, 4:empty, 5:empty]
```

Refus, avec feedback et sans panic :

- aucun block entity à la position, ou block entity d'un autre type ;
- NBT absent, vide (non initialisé) ou invalide, avec le message exact ;
- item inconnu, count nul/négatif/trop grand, inventaire plein ;
- chaleur non finie ou hors `0..=1`, total manquant ;
- arguments partiels pour `info` ;
- console/command block sans coordonnées, ou pour `insert`/`heat`/`start` ;
- coordonnées hors bornes ou coordonnée joueur non finie.

La commande ne pose pas le bloc : il faut d'abord placer un
`farmersdelight:cooking_pot`.

## 6. Sémantique du minuteur

À chaque tick serveur, après décodage du payload :

```text
si heat > 0
et recipe_id non vide
et total_time > 0
et cooking_time < total_time
et les six slots sont occupés
alors cooking_time = min(cooking_time + 1, total_time)
```

Sinon rien ne change et la réponse est `Unchanged`. Le compteur ne recule
jamais et ne dépasse jamais `total_time`. Il n'y a **aucun** matching de
recette, aucune consommation d'ingrédient, aucune production de résultat et
aucun effet. Un pot chargé mais sans recette, sans chaleur ou avec un slot vide
reste immobile. `start` borne `total_ticks` à `1..=1200` (60 s à 20 tps) ; la
borne est un garde-fou P0, pas une spécification de parité Farmer's Delight.

## 7. Tests

`cargo test` : **15 tests, 0 échec**.

```
test tests::a_foreign_block_entity_is_refused_by_type ... ok
test tests::a_loaded_tick_advances_and_rewrites_the_payload ... ok
test tests::a_missing_recipe_or_total_blocks_the_timer ... ok
test tests::command_arguments_parse_and_refuse_bad_values ... ok
test tests::console_without_coordinates_is_refused_without_touching_a_block_entity ... ok
test tests::first_tick_initialises_and_later_ticks_are_read_only_when_idle ... ok
test tests::info_without_a_block_entity_reports_where_to_place_one ... ok
test tests::insert_fills_the_first_empty_slot_and_refuses_a_full_pot ... ok
test tests::insert_refuses_bad_counts_and_ids ... ok
test tests::invalid_nbt_is_left_untouched_by_the_tick ... ok
test tests::malformed_schemas_are_refused_without_panicking ... ok
test tests::nbt_round_trip_keeps_every_field ... ok
test tests::start_clamps_the_total_and_resets_only_a_changed_recipe ... ok
test tests::the_timer_advances_only_for_a_heated_loaded_pot_and_stops_at_total ... ok
test tests::update_tag_publishes_the_canonical_payload ... ok

test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Les quinze tests couvrent explicitement les huit catégories demandées :

| Exigence | Test(s) |
| --- | --- |
| round-trip NBT | `nbt_round_trip_keeps_every_field` |
| insertion et refus | `insert_fills_the_first_empty_slot_and_refuses_a_full_pot`, `insert_refuses_bad_counts_and_ids` |
| chaleur et avance du minuteur | `the_timer_advances_only_for_a_heated_loaded_pot_and_stops_at_total`, `a_missing_recipe_or_total_blocks_the_timer` |
| clamp de `start` | `start_clamps_the_total_and_resets_only_a_changed_recipe` |
| remise à zéro de recette | `start_clamps_the_total_and_resets_only_a_changed_recipe` |
| premier tick / ticks suivants | `first_tick_initialises_and_later_ticks_are_read_only_when_idle`, `a_loaded_tick_advances_and_rewrites_the_payload` |
| parsing et refus de commande | `command_arguments_parse_and_refuse_bad_values`, `console_without_coordinates_is_refused_without_touching_a_block_entity`, `a_foreign_block_entity_is_refused_by_type`, `info_without_a_block_entity_reports_where_to_place_one` |
| tag de mise à jour | `update_tag_publishes_the_canonical_payload` |

Deux tests supplémentaires couvrent les schémas malformés
(`malformed_schemas_are_refused_without_panicking`) et le NBT invalide laissé
intact (`invalid_nbt_is_left_untouched_by_the_tick`).

Six tests utilisent `FakeHost` : console sans coordonnées, block entity
étranger, absence de block entity, premier tick, tick chargé et NBT invalide. Le `FakeHost` du SDK ne fournit
pas de stockage NBT de block entity (`block_entity_data`/`replace_data`), donc
le chemin succès de `info`/`insert`/`heat`/`start` n'est pas couvert par un faux
monde. Le codec, le tick, la publication et les refus le sont ; `replace_data`
réel ne l'est qu'au niveau API. C'est une limite du double de test, pas du mod.

`cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` sont verts.
Aucun `unwrap`, `expect`, `panic!` ou indexage non vérifié dans le code de
production ; le seul `unwrap_or` est l'accès sûr à `max_stack_size` avec le
plafond P0 `64` en repli.

## 8. Validation

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.23s
Checking mod-farmersdelight v0.1.0 (/work/farmersdelight-p0)
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.23s
Farmer's Delight uses 236 items of the API (3 Part kinds, 1 capability, 51
fields or variants, 9 hooks, 14 hook arguments, 2 macros, 76 methods, 18
traits, 62 types). Made for 0b14f8a.
```

L'outil signale trois constructions champ par champ dans les tests
(`BlockEntityTickEvent`, `BlockEntityUpdateTagEvent`, `RunModCommandEvent`) :
un champ ajouté dans un futur build cassera ces lignes, comportement attendu et
documenté.

### `cargo test`

```
running 15 tests
test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/farmersdelight.hmod
```

### `cargo horizon-mod check target/horizon-mod/farmersdelight.hmod`

```
farmersdelight 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  27952 bytes, SHA-256 6f0ee77ff2f8c272c5702564863eae445ecceeb376216dccc353675d90a9880e, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

Le paquet contient 11 entrées (`horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, les quatre fichiers `assets/`, le fichier `data/` et
`uses.json`) pour **27 952 octets** et 107 144 octets décompressés. `README.md`
est embarqué : le digest ci-dessus est donc celui du paquet construit avec le
README final, et le README renvoie au présent rapport au lieu d'inscrire son
propre SHA (référence circulaire).

`cargo horizon-mod fits` répond `f00125f fits` sur le Nightly courant : le
paquet est jugé compatible, tout en restant déclaré « fait pour `0b14f8a` ».

## 9. Ce qui est persisté

- Le compound NBT du block entity, avec le chunk, par le moteur : `version`,
  `items`, `cooking_time`, `total_time`, `heat`, `recipe_id`, `name`.
- Le lien bloc ↔ type est déclaratif : le type natif liste
  `farmersdelight:cooking_pot`, donc un bloc placé recrée le bon block entity au
  chargement.
- Les données client sont un miroir du payload canonique, pas une source
  d'autorité. Elles ne sont pas sauvegardées côté client.

## 10. Ce qui reste bloqué ou hors P0

| Besoin | État | Conséquence dans ce P0 |
| --- | --- | --- |
| Matching de recette, consommation, résultat | hors P0 | `recipe_id` est une chaîne validée, le minuteur ne produit rien |
| Aliments, effets, valeurs nutritionnelles | hors P0 | aucun item enregistré |
| Cultures, graines, planche à découper | hors P0 | aucun bloc ni item supplémentaire |
| Capability `ITEMS`, hoppers, comparateurs, menu | hors P0 | les slots vivent dans le compound, invisibles pour le conteneur du moteur |
| Composants d'item (enchantements, durabilité, nom custom) | hors P0 | `insert` ne garde que l'id et le count |
| Rendu, interface, sons, particules | hors P0 | aucun asset propre, aucun renderer |
| Synchronisation tick par tick | hors P0 | `block_entity_update_tag` n'est appelé qu'à l'envoi du chunk ou au changement de bloc |

Le P0 ne compense pas ces manques par un rendu parallèle, un paquet maison ou
une commande détournée. Il s'arrête à la brique réellement supportée par le SDK
actuel : un pot persistant avec un inventaire de données et un minuteur.

## 11. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/cookingpot`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès des commandes avec `FakeHost`** : le double ne
  stocke pas de NBT de block entity. Les arguments, les refus, le codec, le tick
  et la publication sont testés ; `replace_data` réel ne l'est qu'au niveau API.
- **Argument `<item>` en `id`, pas en `item`** : le P0 stocke un id et un count,
  donc un stack avec composants perdrait son patch. L'argument `id` est résolu
  dans le registre par `Host::item_key` et refuse un item inconnu.
- **`recipe_id` non validé contre un registre de recettes** : il n'existe pas
  encore de recettes Farmer's Delight dans ce port. La chaîne est seulement
  syntaxiquement valide et bornée à 128 caractères.
- **Bornes P0 arbitraires** : 1200 ticks (60 s) et 128 caractères sont des
  garde-fous de persistance, pas une spécification de parité.
- **Chunk sali pendant la cuisson** : `cooking_time` change à chaque tick, donc
  la réponse est `Changed` tant que le minuteur avance. L'API n'offre pas de
  drapeau « sale » séparé.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 12. Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/farmersdelight-p0
# copier mods/farmersdelight/ dans /work/farmersdelight-p0/ (sans .horizon, target, .hmod)
cd /work/farmersdelight-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/farmersdelight.hmod
```

Le premier `cargo horizon-mod check` télécharge le SDK `0b14f8a` dans
`.horizon/sdk/` ; un accès réseau au canal Nightly est nécessaire. Les commandes
`build` et `check` suivantes réutilisent ce SDK.
