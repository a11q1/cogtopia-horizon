# Workstream Going Nuclear P0 — contrôleur de réacteur persistant

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/goingnuclear-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. Aucune cinétique, aucun
rayonnement, aucun multibloc, aucune entité, aucun rendu.**

## 1. Résumé

`mods/goingnuclear` n'est plus un dossier de conception : c'est un projet natif
Horizon qui compile, se packe et passe `cargo horizon-mod check` sur le build
épinglé `0b14f8a`. Il contient :

- le bloc data `goingnuclear:reactor_controller` et son block entity natif ;
- un NBT versionné, borné et validé, sauvegardé avec le chunk ;
- une initialisation au premier tick et une publication client des données ;
- une commande serveur `/goingnuclear info|set` avec refus explicites ;
- douze tests unitaires, dont quatre via `mod_api::testing::FakeHost`.

Il ne contient **pas** de cinétique à six groupes, de rayonnement, de cycle du
combustible, de multibloc, de canaux, de barres de contrôle physiques, de
turbine, d'entité ni de rendu. Le cœur numérique six-groupes existe déjà dans
`upstream/create-horizon/mixins/create/engine/src/core/going_nuclear.rs`, mais
il n'est ni une dépendance de ce mod ni appelé par ce P0.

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
`/work/goingnuclear-p0/.horizon/sdk` uniquement pour le build. Le Vault ne
contient ni `.horizon`, ni `target`, ni `.hmod`.

## 3. Arborescence livrée

```
mods/goingnuclear/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs
├── data/goingnuclear/horizon/block/reactor_controller.json
├── assets/goingnuclear/blockstates/reactor_controller.json
├── assets/goingnuclear/models/block/reactor_controller.json
├── assets/goingnuclear/models/item/reactor_controller.json
├── assets/goingnuclear/lang/en_us.json
├── README.md
└── .gitignore
```

Le manifeste porte `id = "goingnuclear"`, `version = "0.1.0"`,
`side = "both"`, `capabilities = ["registries"]` et le bloc `[native]` épinglé
ci-dessus. `namespaces` n'est pas listé : avec `id = "goingnuclear"`, l'outil
refuse la répétition (`namespace goingnuclear is listed twice`). Le namespace
effectif reste `goingnuclear` via l'id.

### Bloc et block entity

Le bloc est une déclaration de contenu (`data/goingnuclear/horizon/block/`),
pas une déclaration en code :

```json
{
  "template": "minecraft:iron_block",
  "properties": {
    "hardness": 6.0,
    "explosion_resistance": 12.0,
    "requires_tool": true,
    "map_color": 29
  },
  "item": true
}
```

Il copie `minecraft:iron_block` et réutilise `minecraft:block/iron_block` dans
le modèle `cube_all` : aucune texture propre, donc aucun asset à licencier. Le
type natif est déclaré dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("reactor_controller")
    .blocks(&["goingnuclear:reactor_controller"])
    .build();
r.block_entity_part(&kind, ReactorPart)
```

Le type effectif est `goingnuclear:reactor_controller`; le moteur crée le block
entity au placement du bloc et le recrée au chargement du chunk.

## 4. Block entity et NBT

### Schéma sauvegardé, version 1

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `reactor_id` | `Long` | `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | fini, `0.0..=1_000_000.0` |
| `fuel` | `Double` | fini, `0.0..=1.0` |
| `control_rod` | `Double` | fini, `0.0..=1.0` (`0` retirées, `1` insérées) |
| `temperature` | `Double` | fini, `0.0..=5_000.0` (degrés Celsius) |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max, vide par défaut |

Le décodage est défensif : aucun indexage avant vérification de la longueur,
aucun `unwrap` sur une valeur du monde, aucun cast non contrôlé. `NaN`, `+inf`,
`-inf`, une valeur hors bornes, une version inconnue, un mode inconnu, un nom
trop long ou un type NBT incorrect produisent un `Err(String)` lisible. Le zéro
négatif est normalisé en zéro positif pour que deux contenus égaux aient le
même encodage. `reactor_id` est imprimé en non signé dans le SNBT.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur à `event.pos` : `reactor_id` dérivé de la position (FNV-1a des
   trois coordonnées), flux `0.0`, combustible `1.0`, barres `1.0` (insérées),
   température `20.0`, mode `SIMPLE`, nom vide. Réponse `Changed`, donc
   persistance.
3. Aux ticks suivants, le payload est **lu et validé** ; la réponse est
   `Unchanged`, ce qui évite de salir le chunk à chaque tick. Aucune cinétique,
   aucune écriture périodique.
4. Un NBT invalide est laissé intact : `/goingnuclear info` rapporte l'erreur
   exacte. Pas de réparation silencieuse, pas de panic.
5. `block_entity_update_tag` renvoie le payload canonique aux clients lors de
   l'envoi du chunk ou d'un changement de bloc. Le client le stocke dans sa
   copie de `nbt` ; aucun renderer ne le dessine.

L'identifiant `reactor_id` est un marqueur local déterministe. Il ne dépend pas
de la dimension : deux contrôleurs aux mêmes coordonnées dans deux dimensions
partagent la même valeur. Ce n'est **pas** un lien de multibloc ; aucune
structure n'est cherchée ou revendiquée en P0.

## 5. Commande

| Usage | Niveau | Comportement |
| --- | --- | --- |
| `/goingnuclear info` | 0 | Affiche le NBT sous les pieds du joueur |
| `/goingnuclear info <x> <y> <z>` | 0 | Affiche le NBT aux coordonnées, dimension d'exécution |
| `/goingnuclear set <flux> <fuel> <rod> <temp> [mode]` | 2 | Écrit les valeurs sur le contrôleur sous les pieds |

« Sous les pieds » est défini exactement comme `floor(x)`, `floor(y) - 1`,
`floor(z)` dans le niveau du joueur. Sans coordonnées, `info` exige une source
joueur ; console et command blocks doivent fournir `<x> <y> <z>`. `set` exige
toujours un joueur et n'a pas de forme avec coordonnées.

`set` valide les quatre nombres et le mode **avant** toute écriture, puis
remplace le payload via `BlockEntityRef::replace_data` : l'identité et la
position du block entity sont conservées, et le changement est synchronisé. Un
mode omis conserve le mode stocké. Le mode est accepté en majuscules ou
minuscules sur la commande, puis canonisé en majuscules dans le NBT.

`info` lit `BlockEntityRef::data` et imprime du SNBT :

```
NBT at 10 63 5: {version:1,reactor_id:9223372036854775807L,neutron_flux:321.5d,fuel:0.5d,control_rod:0.25d,temperature:450.0d,mode:"SIMPLE",name:""}
```

Refus, avec feedback et sans panic :

- aucun block entity à la position → « no block entity … place a
  goingnuclear:reactor_controller there » ;
- block entity d'un autre type (vanilla ou autre mod) → « is not
  goingnuclear:reactor_controller » ;
- NBT absent ou invalide → message de décodage exact ;
- NBT vide → signalé comme non initialisé, il le sera au tick suivant ;
- valeur non finie ou hors bornes, mode inconnu, argument manquant → refus
  avant écriture ;
- coordonnées hors bornes, coordonnée joueur non finie, argument partiel →
  refus ;
- console/command block sans coordonnées pour `info`, et console/command block
  pour `set` (aucune forme avec coordonnées) → refus.

La commande ne pose pas le bloc : il faut d'abord placer un
`goingnuclear:reactor_controller` (`/give`, `/setblock` ou placement manuel).

## 6. Tests

`cargo test` : **12 tests, 0 échec**.

| Test | Ce qu'il couvre |
| --- | --- |
| `nbt_round_trip_keeps_every_field` | encode/décode les huit champs, `reactor_id = u64::MAX` inclus |
| `non_finite_and_out_of_range_values_are_refused` | NaN, ±inf, bornes flux/fuel/rod/temp, mode inconnu, nom trop long, version future, compound vide |
| `negative_zero_is_normalised_and_marker_ids_are_stable` | normalisation `-0.0`, stabilité et non-nullité du marqueur de position |
| `first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it` | `Changed` au premier tick, marqueur exact, `Unchanged` et NBT identique ensuite |
| `invalid_nbt_survives_a_tick_untouched` | NBT invalide non réparé, non modifié, réponse `Unchanged` |
| `update_tag_publishes_the_canonical_payload` | payload canonique publié, champ étranger retiré, `None` si invalide |
| `set_arguments_update_values_and_keep_or_replace_the_mode` | quatre valeurs, mode conservé ou remplacé (`chaos` accepté) |
| `set_refuses_non_finite_out_of_range_missing_and_unknown_values` | refus NaN, fuel `1.5`, temp hors bornes, argument manquant, mode `turbo` |
| `command_usages_are_registered_with_the_documented_levels` | quatre usages, niveaux 0 et 2 exacts |
| `explicit_coordinates_are_all_or_nothing` | `info` sans coordonnées, coordonnées partielles, complètes, hors bornes |
| `console_set_is_refused_without_touching_a_block_entity` | source console refusée via `FakeHost`, feedback attendu |
| `a_foreign_block_entity_is_refused_by_type` | block entity étranger refusé via `FakeHost`, feedback attendu |

Quatre tests utilisent `FakeHost` : le premier tick, le NBT invalide, le refus
console et le refus d'un block entity étranger. Le `FakeHost` du SDK ne fournit
pas de stockage NBT de block entity (`block_entity_data`/`replace_data`), donc
le chemin succès de `/goingnuclear set` et la lecture de `info` ne sont pas
couverts par un faux monde. Le codec, le tick, la publication et les refus sont
testés ; le `replace_data` réel ne l'est qu'au niveau API. C'est une limite du
double de test, pas du mod.

## 7. Validation

### `cargo horizon-mod check`

```
    Checking mod-goingnuclear v0.1.0 (/work/goingnuclear-p0)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.42s
    Checking mod-goingnuclear v0.1.0 (/work/goingnuclear-p0)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.36s
Going Nuclear uses 215 items of the API (2 Part kinds, 1 capability, 49 fields or variants, 8 hooks, 13 hook arguments, 2 macros, 67 methods, 16 traits, 57 types). Made for 0b14f8a.
`BlockEntityTickEvent`: built field by field (src/lib.rs:732). A new field in a later game build will break this line.
`BlockEntityUpdateTagEvent`: built field by field (src/lib.rs:782). A new field in a later game build will break this line.
`RegisterCommandsEvent`: built field by field (src/lib.rs:889). A new field in a later game build will break this line.
`RunModCommandEvent`: built field by field (src/lib.rs:956). A new field in a later game build will break this line.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. L'outil signale quatre
constructions champ par champ dans les tests (`BlockEntityTickEvent`,
`BlockEntityUpdateTagEvent`, `RegisterCommandsEvent`, `RunModCommandEvent`) :
une addition de champ dans un futur build cassera ces lignes, comportement
attendu et documenté.

### `cargo test`

```
running 12 tests
...
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/goingnuclear.hmod
```

### `cargo horizon-mod check target/horizon-mod/goingnuclear.hmod`

```
goingnuclear 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  23887 bytes, SHA-256 5f2c656b532901a5047d3230432137c9d124b4ac951eb22162fdae1eb447cf37, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

### Paquet

- Taille : **23 887 octets**.
- SHA-256 : **`5f2c656b532901a5047d3230432137c9d124b4ac951eb22162fdae1eb447cf37`**.
- Contenu : `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
  `src/lib.rs`, les quatre fichiers `assets/`, le fichier `data/`, `uses.json`
  — 11 fichiers, 87 725 octets décompressés.

`README.md` est embarqué dans le paquet : le digest ci-dessus est donc celui du
paquet construit avec le README final. Le README renvoie au présent rapport au
lieu d'inscrire son propre SHA (référence circulaire).

### Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p0
# copier source + assets + data + README dans /work/goingnuclear-p0
cd /work/goingnuclear-p0
# réutiliser .horizon/sdk du spike 0b14f8a, ou laisser check le télécharger
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Le premier `cargo horizon-mod check` sans SDK local demande un accès réseau au
canal Nightly. Le build est refait contre le commit épinglé dans
`horizon-mod.toml`, pas contre le Nightly courant.

## 8. Ce qui reste bloqué

| Besoin | État dans ce P0 | Conséquence |
| --- | --- | --- |
| Cinétique ponctuelle six-groupes | cœur Rust existant, non branché | flux, température et barres sont des données bornées, pas une simulation |
| Rayonnement, doses, dangers | absent | aucun effet sur les entités ou le terrain |
| Cycle du combustible, épuisement, rechargement | absent | `fuel` est une fraction passive |
| Multibloc, canaux, barres physiques, turbine | absent | pas de structure, pas de transfert d'énergie |
| Interface, rendu, sons, alarmes | absent | le client ne reçoit que le NBT, rien ne le dessine |
| Validation en jeu | impossible sur CT 152 | pas de client Horizon ni de `horizon-launcher` |
| Résolution des ids de contenu à la construction | non prouvée | `minecraft:iron_block` est valide, mais `check` ne le résout pas (gap #5) |
| Onglet créatif | absent | l'item s'obtient par `/give`, le bloc par `/setblock`, pas dans un onglet dédié |

Le P0 ne compense pas ces manques par des paquets maison, des commandes
détournées ou un rendu parallèle. Il s'arrête à la brique réellement supportée :
un contrôleur de données persistant.

## 9. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/goingnuclear`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès avec `FakeHost`** : le double ne stocke pas de
  NBT de block entity. Le codec, le tick, la publication et les refus sont
  testés ; `replace_data` ne l'est qu'au niveau API.
- **`reactor_id` local** : dérivé des coordonnées seules, pas de la dimension ;
  ce n'est pas un identifiant global ni un lien de multibloc.
- **`namespaces` retiré** : voir §3 ; le namespace reste `goingnuclear` via
  l'id.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.
