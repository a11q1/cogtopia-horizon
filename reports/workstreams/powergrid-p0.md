# Workstream Power Grid P0 — connecteur persistant

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/powergrid-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. Aucun solveur, aucun fil,
aucun rendu, aucune entité.**

## 1. Résumé

`mods/powergrid` n'est plus une ligne « P0 in progress » : c'est un projet natif
Horizon qui compile, se packe et passe `cargo horizon-mod check` sur le build
épinglé `0b14f8a`. Il contient :

- un bloc data `powergrid:connector` et son block entity natif du même id ;
- un NBT versionné et validé (`version`, `network_id`, `node_id`, `voltage`,
  `resistance`, `connections`, `name`) ;
- une initialisation au premier tick et une publication client des données ;
- `/powergrid info [<x> <y> <z>]` (niveau 0) et
  `/powergrid set <network> <node> <voltage> <resistance>` (niveau 2) ;
- onze tests unitaires, dont deux via `mod_api::testing::FakeHost`.

Il ne contient **pas** d'appel au solveur DC, de topologie de réseau, de fils,
de bornes, de rendu, d'entité ni de machine. Le bloc est volontairement nommé
`powergrid:connector` et ne revendique pas l'id de parité du mod Java
(`wire_connector`).

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (source extraite, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK a été copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk` vers
`/work/powergrid-p0/.horizon/sdk` uniquement pour le build. Le Vault ne contient
ni `.horizon`, ni `target`, ni `.hmod`.

## 3. Arborescence livrée

```
mods/powergrid/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs
├── data/powergrid/horizon/block/connector.json
├── assets/powergrid/blockstates/connector.json
├── assets/powergrid/models/block/connector.json
├── assets/powergrid/models/item/connector.json
├── assets/powergrid/lang/en_us.json
├── README.md
└── .gitignore
```

Le manifeste porte `id = "powergrid"`, `version = "0.1.0"`, `side = "both"`,
`capabilities = ["registries"]` et le bloc `[native]` épinglé ci-dessus. Comme
pour Sable, `namespaces` n'est pas listé : l'id possède déjà son namespace et
`cargo-horizon-mod` refuse la répétition. Tous les ids restent dans
`powergrid`.

### Bloc et assets

Le bloc data copie `minecraft:copper_block` (dureté 3, résistance 6, outil
requis, `map_color` 30) et le modèle `cube_all` utilise
`minecraft:block/copper_block`. Aucune texture propre, donc aucun asset à
licencier. Le type natif est déclaré avec
`.blocks(&["powergrid:connector"])` ; c'est le moteur qui crée le block entity
au placement.

## 4. Block entity et NBT

Déclaration dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("connector")
    .blocks(&["powergrid:connector"])
    .build();
r.block_entity_part(&kind, ConnectorPart)
```

### Schéma sauvegardé

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `network_id` | `Long` | `u64` stocké en bits ; `0` = non assigné |
| `node_id` | `Long` | `u64` stocké en bits ; `0` = non assigné |
| `voltage` | `Double` | fini, dans `±1_000_000` V ; signe conservé |
| `resistance` | `Double` | fini, dans `0.0 ..= 1_000_000_000.0` Ω |
| `connections` | `List<Long>` | ids `u64` voisins, 0 à 64 entrées |
| `name` | `String` | UTF-16 valide, 128 caractères max |

Le décodage est défensif : aucun indexage avant vérification de la longueur,
aucun `unwrap` sur une valeur du monde, aucun cast non contrôlé. `NaN`, `+inf`,
`-inf`, une tension hors bornes, une résistance négative ou trop grande, une
version inconnue, un type de champ incorrect, plus de 64 connexions ou un nom
trop long produisent un `Err(String)` lisible. Les tests couvrent ces cas.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au premier tick, `block_entity_tick` écrit le marqueur : `network_id = 0`,
   `node_id = 0`, `voltage = 0.0`, `resistance = 0.0`, `connections = []`,
   `name = ""`. Réponse `Changed`, donc persistance.
3. Aux ticks suivants, le payload est lu et validé ; la réponse est
   `Unchanged`, ce qui évite de salir le chunk à chaque tick. Aucun solveur.
4. Un NBT invalide est laissé intact : `/powergrid info` rapporte l'erreur.
   Pas de réparation silencieuse, pas de panic.
5. `block_entity_update_tag` renvoie le payload canonique aux clients lors de
   l'envoi du chunk ou d'un changement de bloc. Le client le stocke dans sa
   copie de `nbt` ; aucun renderer ne le dessine.

L'initialisation au premier tick, et non dans le hook `block_entity`, est
volontaire : `BlockEntityEvent` ne porte que `block` et `state`, pas la
position. Le premier tick est le premier point où `event.pos` est disponible.

## 5. Commandes

| Usage | Niveau | Comportement |
| --- | --- | --- |
| `/powergrid info` | 0 | Affiche le NBT sous les pieds du joueur |
| `/powergrid info <x> <y> <z>` | 0 | Affiche le NBT aux coordonnées, dimension d'exécution |
| `/powergrid set <network> <node> <voltage> <resistance>` | 2 | Écrit les quatre valeurs sous les pieds du joueur |

« Sous les pieds » est exactement `floor(x)`, `floor(y) - 1`, `floor(z)` dans le
niveau du joueur. `set` exige un joueur ; console et command blocks sont
refusés. `info` sans coordonnées exige aussi un joueur ; avec `<x> <y> <z>`, la
dimension d'exécution est utilisée, donc `execute in` est respecté. Les
coordonnées sont bornées à `±30_000_000` avant tout accès au monde.

`set` valide tous les arguments avant d'écrire :

- `network` et `node` sont des entiers `i32` non négatifs, stockés en `u64` ;
- `voltage` est un `number` fini dans `±1_000_000` V ;
- `resistance` est un `number` fini dans `0.0 ..= 1_000_000_000.0` Ω ;
- un NBT existant invalide est refusé, pas écrasé ;
- un block entity absent ou d'un autre type est refusé.

`set` utilise `BlockEntityRef::replace_data` : l'identité et la position du block
entity sont conservées et le changement est synchronisé. Les champs non
possédés par la commande (`connections`, `name`) sont préservés. `info` utilise
`BlockEntityRef::data` et imprime du SNBT :

```
NBT at 10 63 5: {version:1,network_id:7L,node_id:9L,voltage:240.0d,resistance:0.5d,connections:[11L,12L],name:"bus"}
```

Refus, avec feedback et sans panic :

- aucun block entity à la position ;
- block entity d'un autre type (vanilla ou autre mod) ;
- NBT absent ou invalide, avec le message de décodage exact ;
- id négatif, tension/résistance non finie ou hors bornes ;
- arguments partiels pour `info` ;
- console/command block sans coordonnées, ou `set` sans joueur ;
- coordonnées hors bornes ou coordonnée joueur non finie.

La commande ne pose pas le bloc : il faut d'abord placer un
`powergrid:connector`.

## 6. Validation

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 38.93s
Power Grid uses 214 items of the API (2 Part kinds, 1 capability, 48 fields or
variants, 8 hooks, 13 hook arguments, 2 macros, 67 methods, 16 traits, 57
types). Made for 0b14f8a.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. L'outil signale trois
constructions champ par champ dans les tests (`BlockEntityTickEvent`,
`BlockEntityUpdateTagEvent`, `RunModCommandEvent`) : un champ ajouté dans un
futur build cassera ces lignes, comportement attendu et documenté.

### `cargo test`

```
running 11 tests
test tests::a_foreign_block_entity_is_refused_by_type ... ok
test tests::console_without_coordinates_is_refused_without_touching_a_block_entity ... ok
test tests::first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it ... ok
test tests::info_coordinates_are_all_or_nothing ... ok
test tests::invalid_nbt_is_left_untouched_by_the_tick ... ok
test tests::malformed_schemas_are_refused_without_panicking ... ok
test tests::nbt_round_trip_keeps_every_field ... ok
test tests::non_finite_and_out_of_range_values_are_refused ... ok
test tests::set_arguments_refuse_negative_ids_and_bad_numbers ... ok
test tests::set_keeps_connections_and_name ... ok
test tests::update_tag_publishes_the_canonical_payload ... ok

test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Deux tests utilisent `FakeHost` : le refus d'une console sans coordonnées et le
refus d'un block entity étranger. Le `FakeHost` du SDK ne fournit pas de
stockage NBT de block entity (`block_entity_data`/`replace_data`), donc le
chemin succès de `set` est couvert par les tests purs de `read_set_values` et
`SetValues::apply`, pas par un faux monde. C'est une limite du double de test,
pas du mod.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/powergrid.hmod
```

### `cargo horizon-mod check target/horizon-mod/powergrid.hmod`

```
powergrid 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  23265 bytes, SHA-256 ef77520f72b2a2987dc99e1ce48fd7277c8f45d481430ce31003d26073a77ba5, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

Le paquet contient 11 entrées (`horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, les quatre fichiers `assets/`, le fichier `data/` et
`uses.json`) pour **23 265 octets**. `README.md` est embarqué : le digest
ci-dessus est donc celui du paquet construit avec le README final, et le README
renvoie au présent rapport au lieu d'inscrire son propre SHA (référence
circulaire).

`cargo horizon-mod fits` répond `dd67b76 fits` sur le Nightly courant : le
paquet est jugé compatible, tout en restant déclaré « fait pour `0b14f8a` ».

## 7. Ce qui est persisté

- Le compound NBT du block entity, avec le chunk, par le moteur :
  `version`, `network_id`, `node_id`, `voltage`, `resistance`, `connections`,
  `name`.
- Le lien bloc ↔ type est déclaratif : le type natif liste
  `powergrid:connector`, donc un bloc placé recrée le bon block entity au
  chargement.
- Les données client sont un miroir du payload canonique, pas une source
  d'autorité. Elles ne sont pas sauvegardées côté client.
- Aucune donnée de réseau, de courant ou d'îlot n'existe : `network_id = 0` et
  `node_id = 0` signifient « non assigné », pas « réseau/nœud zéro ».

## 8. Ce qui reste bloqué ou hors P0

| Besoin | État | Conséquence dans ce P0 |
| --- | --- | --- |
| Solveur DC et topologie de réseau | hors P0 | aucun appel ; le NBT ne contient que des ids |
| Fils, bornes, sélection et rendu | hors P0 | aucun asset de fil, aucun renderer |
| Entité, énergie Create, moteur/générateur | hors P0 | aucune entité déclarée |
| Interaction de réglage en jeu (voltmètre) | hors P0 | commande serveur seulement |
| Parité avec `powergrid:wire_connector` | hors P0 | id P0 distinct, pas de revendication |

Le P0 ne compense pas ces manques par un rendu parallèle, un paquet maison ou
une commande détournée. Il s'arrête à la brique réellement supportée par le SDK
actuel : un connecteur de données persistant.

## 9. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/powergrid`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès de `set` avec `FakeHost`** : le double ne
  stocke pas de NBT de block entity. Les arguments, la conservation des champs
  et le codec sont testés ; le `replace_data` réel ne l'est qu'au niveau API.
- **Bornes P0 arbitraires** : 1 MV et 1 GΩ sont des garde-fous de persistance,
  pas une spécification de parité Power Grid. Elles seront révisées avec le
  solveur et les composants réels.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 10. Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/powergrid-p0
# copier mods/powergrid/ dans /work/powergrid-p0/ (sans .horizon, target, .hmod)
cd /work/powergrid-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/powergrid.hmod
```

Le premier `cargo horizon-mod check` télécharge le SDK `0b14f8a` dans
`.horizon/sdk/` ; un accès réseau au canal Nightly est nécessaire. Les commandes
`build` et `check` suivantes réutilisent ce SDK.
