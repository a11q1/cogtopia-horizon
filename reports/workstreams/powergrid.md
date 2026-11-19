# Workstream Power Grid — connecteur P0, pont solveur P2 et fils explicites P3

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projets : `/work/powergrid-p0` (historique P0), `/work/powergrid-p2` (P2),
`/work/powergrid-p3` (P3)
Statut : **P3 livré et validé au niveau SDK/paquet. 46 tests verts. Les fils
explicites sont des `WireRecord` du registre, résolubles par
`/powergrid solve` ; bloc de fil, rendu et UI restent hors périmètre.**

> Ce rapport conserve l'historique P0 (§1–§10) et P2 (§11–§19) puis décrit les
> fils explicites P3 (§20–§28). Le code P0 (bloc, NBT, `info`/`set`) et le pont
> P2 (registre, `solve`/`prune`) ne sont pas réécrits ; le registre est étendu
> par une seconde carte `wires` et trois commandes.


## 1. Résumé

> État **P0** au moment de sa livraison, avant le pont P2. Les sections §11–§19
> décrivent l'état courant.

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

---

# Partie P2 — pont registre → solveur

## 11. Résultat

`/powergrid solve <network>` fait désormais un vrai calcul :

1. lecture du registre de niveau (cache dérivé des connecteurs chargés) ;
2. rafraîchissement depuis le NBT de chaque block entity aux positions connues ;
3. construction d'un `Circuit` MNA (nœuds uniques, masse = nœud 0, une
   résistance par paire de connexions, une source idéale par tension non nulle) ;
4. résolution et impression de **chaque tension de nœud** et **chaque courant de
   branche**, avec les erreurs du solveur mot pour mot.

Ce n'est pas la parité Power Grid : le pont ne dessine rien, ne simule pas de
fil, ne publie pas de tension au client et ne résout pas à chaque tick. C'est un
pont de laboratoire, testable hors monde.

## 12. Solveur vendorisé

Le launcher construit le paquet depuis `mods/powergrid/` seul : il ne peut pas
lire `../../crates` chez le joueur. Le solveur est donc copié dans le paquet.

| Fichier | Rôle | Lignes | SHA-256 |
| --- | --- | ---: | --- |
| `src/core/solver.rs` | copie amputée de `crates/powergrid-core/src/lib.rs` | 503 | `cc87bf246b37eba24ea80e1902bdd4104678677a359b71d9a8c3a73247e9da21` |
| `src/core/mod.rs` | module privé, ré-export des types utilisés | 11 | `33ebb6ba4f84cb31555ecc68dd7316be82042d6aa2009f77c6f906e7c0a2f00d` |

- En-tête MIT d'origine conservé : `Copyright (c) 2026 Cogtopia contributors`,
  `SPDX-License-Identifier: MIT`.
- Copie **amputée**, pas fork : `world`, sources de courant, `add_generator` et
  `with_g_min` sont retirés ; l'algorithme MNA, l'élimination de Gauss à pivot
  partiel, `MAX_NODES = 4096`, les conventions de signe et les messages
  d'erreur sont identiques.
- `crates/powergrid-core` n'est **pas modifié** : `src/lib.rs` SHA-256
  `39b2d92821a1ae246039bce3eb7d28adffa25d7dc17ce51e2337e67aeda78f5c`,
  `cargo test -p powergrid-core` → **15 tests + 1 doc-test verts**. La crate
  reste la référence ; les tests du pont exercent la copie locale.
- `src/core/mod.rs` porte `#![allow(dead_code)]` : les éléments conservés pour
  rester fidèle à l'algorithme mais inutilisés par le pont ne doivent pas créer
  de bruit. Le code utilisé est couvert par les tests du pont.

## 13. Registre de niveau

Type déclaré dans `src/lib.rs` :

```rust
static GRID: AttachmentType<GridRegistry> = AttachmentType {
    namespace: "powergrid",
    name: "grid",
    default: GridRegistry::new,
    codec: None,
    copy_on_death: false,
    sync: false,
};
```

| Aspect | Choix | Conséquence |
| --- | --- | --- |
| Support | `AttachmentType<GridRegistry>` sur `Holder::Level` | un registre par dimension courante du host |
| Codec | `None` | cache de session, jamais sauvegardé, jamais synchronisé |
| Structure | `BTreeMap<network_id, BTreeMap<node_id, ConnectorRecord>>` | ordre déterministe, un nœud par réseau |
| Écriture | `block_entity_tick` upsert si `network_id != 0` et `node_id != 0` | les connecteurs non assignés ne polluent pas le registre |
| Invalide | NBT invalide, auto-connexion, valeur non finie, hors bornes | enregistrement retiré (le NBT reste intact pour `info`) |
| Repos | comparaison avant `set` | aucun write d'attachment par tick quand rien ne change |
| Doublon `(network, node)` | dernier tick gagnant | pas d'arbitrage physique entre deux blocs |
| Bloc cassé | pas de hook inscriptible (`remove_block` est en lecture seule) | purge par `solve`/`prune`, qui relisent chaque position |
| Chunk non chargé | enregistrement conservé, `solve` refuse le réseau | jamais de réseau partiel résolu en silence |

Le registre n'est **pas** une seconde persistance : le NBT du connecteur reste
la seule source d'autorité. Un redémarrage repart d'un registre vide ; chaque
connecteur le reconstruit à son premier tick.

## 14. Construction du circuit

`src/registry.rs` (1 122 lignes avec ses tests, SHA-256
`7037ff8a4176508e3a21dd1cd6505ee142b8ea0d03b121f0fd6699cbcd59c522`) contient
toute la traduction topologie → `Circuit`, sans type SDK.

| Règle | Détail |
| --- | --- |
| Nœuds | ids `u64` uniques du réseau, mappés dans l'ordre croissant vers `NodeId` |
| Masse | `node_id = 0` = `NodeId::GROUND` ; une **connexion** à `0` est une résistance vers la masse |
| Branches | une paire non ordonnée = une résistance ; les doublons de `connections` sont triés/dédupliqués |
| Résistance | celle du plus petit id qui déclare la paire, sinon celle de l'autre extrémité |
| Source | `voltage != 0` → source idéale nœud → masse, résistance série `0` |
| `voltage == 0` | aucune source (sinon le connecteur par défaut court-circuiterait son nœud) |
| Voisin inconnu | ignoré avec `warning: connection N-M skipped: node M is not registered` |
| Auto-connexion | réseau refusé (`node N connects to itself`) |
| `0 Ω` | branche refusée par le solveur, message verbatim ; aucune substitution |
| Flottant | `SingularMatrix`, `g_min = 0.0`, jamais 0 V inventé |
| Déterminisme | `BTreeMap`/`BTreeSet`, deux solves comparés bit à bit |

Les erreurs de construction portent le contexte et gardent le message du
solveur :

```
branch 1-2 at 0.0 Ω: resistance must be finite and greater than zero, got 0
circuit has no unique solution at matrix pivot 1
```

## 15. Commandes et exemple

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/powergrid solve <network>` | 2 | rafraîchit, construit, résout, imprime nœuds/branches/sources/warnings |
| `/powergrid prune` | 2 | rafraîchit et retire les enregistrements morts |

`solve` refuse, avant toute résolution : `network` manquant/nul/négatif, réseau
inconnu ou vide, nœud dans un chunk non chargé, valeur non finie, auto-connexion,
branche nulle, source invalide, matrice singulière. Le message du solveur n'est
jamais remplacé par `0 V`.

Exemple résolu, réseau `7` à deux nœuds (source 5 V, 10 Ω série, 20 Ω vers la
masse) :

```
network 7: 2 node(s), 2 branch(es)
node 1 at 10 64 5: 5.0 V
node 2 at 12 64 5: 3.333333333333333 V
branch 1-2 (10.0 Ω): 0.16666666666666669 A, 0.27777777777777785 W
branch 2-ground (20.0 Ω): 0.16666666666666666 A, 0.5555555555555555 W
source node 1 -> ground (5.0 V): -0.16666666666666669 A (delivered 0.16666666666666669 A)
```

La division parallèle est couverte par
`parallel_split_solves_through_the_bridge` : deux nœuds 10 Ω et 20 Ω vers la
masse sur une source 5 V donnent 0,25 A et 0,125 A, soit 0,375 A délivrés.

## 16. Tests

**34 tests unitaires**, tous verts :

| Origine | Nombre | Détail |
| --- | ---: | --- |
| P0 conservés | 11 | NBT, valeurs invalides, schémas malformés, ticks, `info`, `set`, console, block entity étranger |
| `src/registry.rs` | 17 | upsert, déplacement, doublon, déduplication, suppression multi-réseau, refus d'enregistrement, réseaux 2–3 nœuds, diviseur série, division parallèle, vide/inconnu, flottant, non fini, auto-connexion, voisin inconnu, `0 Ω`, déterminisme |
| `src/lib.rs` (pont) | 6 | tick upsert/retrait, NBT invalide, parsing de `solve`, réseau inconnu, format de rapport, purge d'un block entity étranger |

Frontière du double de test : `FakeHost` ne peut pas créer un
`BlockEntityTypeKey` enregistré, donc un connecteur valide simulé est toujours
« étranger » pour `refresh_registry`. Les tests purs couvrent le chemin
« conserver » ; le test `refresh_drops_a_record_whose_block_entity_is_not_a_connector`
couvre le chemin « retirer ». Le tick, qui n'a pas besoin du type, est testé de
bout en bout avec `FakeHost` et `Holder::Level`.

## 17. Validation P2

Projet `/work/powergrid-p2`, SDK copié depuis
`/work/sdk-spike/sable-spike/.horizon/sdk`, `CARGO_TARGET_DIR=/work/target/pg2`,
`CARGO_BUILD_JOBS=2`.

```
cargo fmt --check                                  ok
cargo clippy --all-targets -- -D warnings          ok
cargo horizon-mod check                            ok (host + wasm32)
cargo test                                         34 passed, 0 failed
cargo horizon-mod build                            ok
cargo horizon-mod check target/horizon-mod/powergrid.hmod   ok
```

`cargo horizon-mod check` :

```
Power Grid uses 254 items of the API (2 Part kinds, 1 capability, 65 fields or
variants, 8 hooks, 14 hook arguments, 2 macros, 77 methods, 18 traits, 67
types). Made for 0b14f8a.
```

L'outil signale `AttachmentType` construit champ par champ (`src/lib.rs:65`),
plus les trois événements construits champ par champ dans les tests. C'est
attendu : un champ ajouté dans un futur build cassera ces lignes.

Paquet final :

| Élément | Valeur |
| --- | --- |
| Fichier | `target/horizon-mod/powergrid.hmod` |
| Taille | **44 128 octets** |
| SHA-256 | `09f4513fe6d2e3956ac38eb99cd24708981a6a5af0d59323b65ee11551605634` |
| Entrées | 14 |
| Format | `native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0`, pour 26.3 |
| Signature | aucune (`unsigned`) |

Le paquet contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
`uses.json`, les quatre assets, le fichier data, `src/lib.rs`,
`src/registry.rs`, `src/core/mod.rs` et `src/core/solver.rs`. Le README est
embarqué : son digest est donc inclus dans le SHA ci-dessus, et il renvoie au
présent rapport au lieu d'inscrire son propre SHA.

## 18. Limites restantes et prochaine étape

| Manque | État | Conséquence |
| --- | --- | --- |
| `WorldGrid` (fils durables, bornes, îlots) | non branché | le pont construit son `Circuit` depuis les seuls connecteurs |
| Fils, câbles, rendu | hors P2 | aucun asset, aucun renderer |
| Résolution par tick / cache de solution | hors P2 | `solve` est explicite ; aucun calcul automatique |
| Publication client des tensions | hors P2 | `block_entity_update_tag` ne publie que le NBT du connecteur |
| Multi-dimension | limité par le SDK | `Holder::Level` = dimension courante du host, pas d'id de dimension |
| Doublons `(network, node)` | dernier tick gagnant | pas d'arbitrage physique |
| Chunk non chargé | refus explicite | pas de réseau partiel |
| `0 Ω` | refus | le connecteur P0 l'autorise, le solveur non |
| Commande de connexion | absente | `connections` se règle par `/data merge block` |
| Coût du cache | linéaire | `solve`/`prune` relisent tout le niveau ; pas 16 384 connecteurs à 20 TPS |
| Test en jeu | non fait | CT 152 n'a ni client Horizon ni launcher |
| Parité `wire_connector` | non revendiquée | id P0 distinct |

`reports/workstreams/README.md` et `STATUS.md` mentionnent encore 11 tests et
23 265 o pour `mods/powergrid` : ces index de haut niveau ne sont pas mis à jour
ici (hors périmètre de la mission). Le présent rapport et le README du mod font
foi pour le P2.

Prochaine étape logique : brancher `WorldGrid` pour que les fils durables
deviennent les branches, puis publier les lectures par
`block_entity_update_tag` (voltmètre/ampèremètre), et seulement ensuite un
adaptateur générateur (`add_generator`, déjà présent dans la crate de référence).

## 19. Reproductibilité P2

```sh
mkdir -p /work/powergrid-p2
# copier mods/powergrid/ dans /work/powergrid-p2/ (sans .horizon, target, .hmod)
cd /work/powergrid-p2
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/powergrid.hmod
```

Le premier `check` télécharge le SDK épinglé ; les suivants réutilisent
`.horizon/sdk`. Aucun `.horizon`, `target` ou `.hmod` n'est présent dans le
Vault.

---

# Partie P3 — fils explicites

## 20. Résultat

`/powergrid solve <network>` ne construit plus seulement ses branches depuis
`connections` : le registre de niveau porte une seconde carte de **fils
explicites** (`WireRecord`), alimentée par trois commandes.

| Brique | État P3 | Effet |
| --- | --- | --- |
| `WireRecord` | livré | `{ network_id, a, b, resistance }`, paire triée, unique par réseau |
| `/powergrid wire <network> <node_a> <node_b> <resistance>` | livré | ajoute un fil, niveau 2 |
| `/powergrid unwire <network> <node_a> <node_b>` | livré | retire un fil, ordre indifférent, niveau 2 |
| `/powergrid wires <network>` | livré | liste triée, niveau 2 |
| `/powergrid solve <network>` | étendu | inclut les fils explicites, une seule branche par paire |
| Persistance, bloc de fil, rendu, UI | hors P3 | les fils sont un cache de session, pas un block entity |

Ce n'est pas la parité Power Grid. Un fil P3 n'a ni position, ni block state, ni
modèle, ni texture, ni renderer, ni écran. C'est une arête de solveur nommée par
deux ids de nœuds. Le P3 rend le **modèle électrique** testable ; il ne rend pas
les fils visibles ou durables.

## 21. Modèle de données

```rust
pub(crate) struct WireRecord {
    pub(crate) network_id: u64,
    pub(crate) a: u64,          // trié : a < b
    pub(crate) b: u64,
    pub(crate) resistance: f64, // finie, 0 < r <= 1_000_000_000 Ω
}
```

`WireRecord::new` trie les extrémités (`(2, 1)` devient `(1, 2)`) et normalise
`-0.0` en `0.0`. Le stockage est :

```rust
pub(crate) struct GridRegistry {
    networks: BTreeMap<u64, BTreeMap<u64, ConnectorRecord>>,
    wires: BTreeMap<u64, BTreeMap<(u64, u64), WireRecord>>,
}
```

| Invariant | Vérifié par | Message / conséquence |
| --- | --- | --- |
| `network_id != 0` | `WireRecord::validate` | `network_id is 0 (unassigned)` |
| `a != b` | `WireRecord::validate` | `node N cannot be wired to itself` |
| `resistance` finie | `WireRecord::validate` | `wire resistance is not finite: NaN` |
| `0 < resistance <= 1 GΩ` | `WireRecord::validate` | `wire resistance must be greater than 0 and at most 1000000000 Ω, got 0` |
| réseau existant | `GridRegistry::add_wire` | `network N is not registered; ...` |
| extrémités existantes | `GridRegistry::add_wire` | `network N has no node X; assign it with /powergrid set` |
| paire unique | `GridRegistry::add_wire` | `network N already has a wire A-B at R Ω; unwire it first` |
| `<= 4096` fils/réseau | `GridRegistry::add_wire` | `network N would have 4097 wires; maximum is 4096` |

Précisions :

- **Masse** : `0` est une extrémité valide même si aucun connecteur ne possède
  `node_id = 0`. Un fil `0-2` est une résistance du nœud 2 vers la masse.
- **Extrémités** : les deux ids non nuls doivent être enregistrés dans **ce**
  réseau. Un id d'un autre réseau est inconnu ici.
- **4096** : `MAX_WIRES_PER_NETWORK` est une borne de session, distincte de
  `MAX_NODES = 4096` du solveur. Un réseau peut avoir 4096 fils et jusqu'à
  4095 nœuds non-masse.
- **Une paire, un fil** : deux fils en parallèle sur `1-2` sont refusés. Le
  parallèle se fait par deux paires (`1-2` et `1-3`) ou par une connexion
  implicite sur une paire distincte.
- **Cycle de vie** : retirer un nœud ne supprime pas les fils. Un réseau dont
  tous les nœuds sont partis reste une entrée vide tant qu'il a des fils, donc
  `wires` et `unwire` fonctionnent encore ; `solve` répond `EmptyNetwork`.
  Retirer le dernier fil supprime l'entrée de réseau.
- **Persistance** : aucune. `GridRegistry` est un `AttachmentType` à
  `codec: None`. Un redémarrage perd les fils ; les connecteurs reviennent par
  leur NBT et le tick reconstruit les nœuds, pas les fils. La carte `wires`
  n'est jamais écrite dans le NBT d'un connecteur.
- **Refresh** : `wire`/`unwire`/`wires` lisent le registre tel que le tick l'a
  laissé. Elles ne relisent pas les block entities, contrairement à `solve` et
  `prune`. Un connecteur posé dans le même tick peut demander une seconde
  tentative. Ce choix garde les commandes de fils testables sur un registre
  pré-rempli et évite qu'un scan de niveau ne purge un réseau avant l'ajout.

## 22. Priorité fil explicite / connexion implicite

La construction du circuit dans `GridRegistry::build` procède en deux temps :

1. **Fils explicites** : pour chaque `WireRecord`, validation défensive du
   réseau, de la paire et des extrémités, puis insertion dans
   `branches_by_pair` avec la résistance du fil.
2. **Connexions implicites** : chaque paire non ordonnée de `connections` est
   collectée. Si la paire est déjà dans `branches_by_pair`, la connexion est
   ignorée et un `BuildWarning::SupersededConnection` est produit. Sinon la
   résistance P2 est calculée (plus petit id déclarant la paire, sinon l'autre
   extrémité) et la branche est ajoutée.

Conséquences :

- une paire non ordonnée = **une** branche, jamais deux résistances en
  parallèle par double déclaration ;
- un fil à 30 Ω sur une paire déclarée à 10 Ω donne une branche de 30 Ω et
  `warning: connection 1-2 is also an explicit wire; the wire resistance is used` ;
- `branch_count` reste 2 pour un réseau `1-2` + `2-ground` même si `1-2` est
  déclarée des deux façons ;
- l'ordre des branches reste celui de P2 : les paires de masse sont orientées
  `nœud -> ground` et le `BTreeMap` trie les paires, donc le rapport est
  déterministe ;
- une extrémité de fil disparue **refuse** le solve :
  `wire 1-2 at 10.0 Ω: network 7 has no node 2`. Contrairement à une connexion
  implicite (warning + skip), un fil est une intention explicite : le pont ne
  le supprime pas en silence.

Erreurs typées ajoutées à `SolveError` :

```rust
SolveError::Wire { a: u64, b: u64, resistance: f64, error: WireError }
```

Le message du solveur reste verbatim pour une branche invalide ; `WireError` ne
remplace jamais un `CircuitError`.

## 23. Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/powergrid wire <network> <node_a> <node_b> <resistance>` | 2 | `WireRecord` ajouté au registre de niveau |
| `/powergrid unwire <network> <node_a> <node_b>` | 2 | fil retiré, ordre des extrémités indifférent |
| `/powergrid wires <network>` | 2 | liste `network N: K wire(s)` puis une ligne par fil |
| `/powergrid solve <network>` | 2 | rafraîchit les connecteurs, inclut les fils, résout |

Feedbacks réels :

```text
/powergrid wire 7 2 1 10
wired 1-2 in network 7 at 10.0 Ω; 1 wire(s)

/powergrid wires 7
network 7: 1 wire(s)
wire 1-2: 10.0 Ω

/powergrid unwire 7 2 1
unwired 1-2 in network 7 (10.0 Ω); 0 wire(s) remain
```

Refus :

- `network` manquant, nul ou négatif (`0` = non assigné) ;
- réseau inconnu (aucun connecteur enregistré) ;
- nœud inconnu du réseau, `0` excepté ;
- auto-fil `a == b` ;
- résistance `NaN`, `±inf`, `0`, négative ou `> 1 GΩ` ;
- paire déjà câblée, ou fil absent à retirer ;
- 4097e fil d'un réseau ;
- dimension d'exécution non résoluble (console sans dimension chargée).

Les commandes sont toutes de niveau 2, y compris `wires` (lecture) : la mission
P3 demande ce niveau pour le groupe. `wire`/`unwire`/`wires` valident la
dimension d'exécution pour refuser une dimension non résoluble, mais le registre
reste un attachment `Holder::Level`, donc la dimension courante du host :
`execute in` ne sélectionne pas un autre registre. Ce n'est pas un registre
adressable par id de dimension.

## 24. Exemple de solve avec fils

Réseau `7`, deux connecteurs `node_id = 1` et `2`, tous deux à
`resistance = 0` et `connections = []`, puis :

```text
/powergrid set 1 ... (nœud 1, tension 5 V, résistance 0)
/powergrid set 2 ... (nœud 2, tension 0 V, résistance 0)
/powergrid wire 7 1 2 10
/powergrid wire 7 2 0 20
/powergrid solve 7
```

Sortie exacte du test `series_wires_solve_without_any_connection` :

```text
network 7: 2 node(s), 2 branch(es)
node 1 at 0 64 0: 5.0 V
node 2 at 2 64 0: 3.333333333333333 V
branch 1-2 (10.0 Ω): 0.16666666666666669 A, 0.27777777777777785 W
branch 2-ground (20.0 Ω): 0.16666666666666666 A, 0.5555555555555555 W
source node 1 -> ground (5.0 V): -0.16666666666666669 A (delivered 0.16666666666666669 A)
```

Les deux connecteurs n'ont aucune connexion : les deux branches viennent
uniquement des `WireRecord`. Le diviseur 10/20 Ω donne 5/30 A et une tension
médiane de 10/3 V.

Le cas parallèle (`parallel_wires_solve_through_explicit_branches`) utilise
quatre fils : `1-2` 10 Ω, `1-3` 20 Ω, `2-ground` 10 Ω, `3-ground` 20 Ω. Il
donne 0,25 A dans `1-2`, 0,125 A dans `1-3`, et 0,375 A délivrés par la source.

Le cas « même paire » (`an_explicit_wire_supersedes_the_connection_on_the_same_pair`)
utilise une connexion `1-2` à 10 Ω et un fil `1-2` à 30 Ω. Le solve construit
deux branches (1-2 à 30 Ω et 2-ground à 20 Ω), pas trois, et affiche le warning
de remplacement.

## 25. Tests P3

**46 tests unitaires** : les **34 tests P2 sont conservés sans modification**,
12 tests sont ajoutés.

| Origine | Nombre | Détail |
| --- | ---: | --- |
| P0 conservés | 11 | NBT, valeurs invalides, schémas malformés, ticks, `info`, `set`, console, block entity étranger |
| P2 conservés | 23 | 17 registre/construction + 6 adaptateur host/commande |
| `src/registry.rs` P3 | 10 | fils : ajout/retrait, doublon, auto-fil, extrémités, résistance, série, parallèle, priorité, limite, extrémité disparue, déterminisme |
| `src/lib.rs` P3 | 2 | parsing/refus des arguments ; parcours `wire`/`wires`/`unwire` via `FakeHost` |

Nouveaux tests :

| Test | Ce qui est prouvé |
| --- | --- |
| `wire_add_and_remove_round_trip` | paire triée, retrait dans l'autre ordre, nœuds intacts |
| `wire_duplicate_pair_is_refused_in_both_orders` | une seule résistance par paire |
| `wire_self_and_unknown_endpoints_are_refused` | auto-fil `1-1` et `0-0`, nœud absent, réseau absent, masse acceptée |
| `wire_resistance_must_be_positive_and_finite` | `NaN`, `±inf`, `0`, `-0`, `-1`, `MAX + 1` |
| `series_wires_solve_without_any_connection` | deux branches issues de fils, diviseur 10/20 Ω |
| `parallel_wires_solve_through_explicit_branches` | deux chemins parallèles, 0,25 + 0,125 A |
| `an_explicit_wire_supersedes_the_connection_on_the_same_pair` | une branche, warning, pas de double comptage |
| `wire_limit_is_enforced_per_network` | 4096 acceptés, 4097e refusé, 92 nœuds |
| `a_wire_whose_node_disappeared_refuses_the_solve` | `SolveError::Wire`, réseau sans nœud mais avec fils, `EmptyNetwork` |
| `wired_solves_are_bit_identical` | deux solves comparés bit à bit (tensions, courants, puissances) |
| `wire_arguments_parse_and_refuse_bad_values` | parsing pur : réseau/nœuds/self/résistance, masse acceptée |
| `wire_commands_add_list_and_remove_a_wire` | feedback, doublon, réseau inconnu, liste, retrait, liste vide |

Frontière du double de test : `FakeHost` ne peut pas créer un
`BlockEntityTypeKey` enregistré. Un connecteur valide simulé est donc toujours
« étranger » pour `refresh_registry`. Les commandes de fils ne rafraîchissent
pas, ce qui permet de les exercer sur un registre pré-rempli ; `solve` et
`prune` gardent leur couverture P2 (chemin « retirer » via `FakeHost`, chemin
« conserver » via les tests purs).

## 26. Validation P3

Projet `/work/powergrid-p3`, SDK copié depuis
`/work/sdk-spike/sable-spike/.horizon/sdk`, `CARGO_TARGET_DIR=/work/target/pg3`,
`CARGO_BUILD_JOBS=2`.

```
cargo fmt --check                                  ok
cargo clippy --all-targets -- -D warnings          ok
cargo horizon-mod check                            ok (host + wasm32)
cargo test                                         46 passed, 0 failed
cargo horizon-mod build                            ok
cargo horizon-mod check target/horizon-mod/powergrid.hmod   ok
```

`cargo horizon-mod check` :

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 50.80s
Power Grid uses 268 items of the API (2 Part kinds, 1 capability, 66 fields or
variants, 8 hooks, 14 hook arguments, 3 macros, 85 methods, 19 traits, 70
types). Made for 0b14f8a.
```

L'outil signale `AttachmentType` construit champ par champ (`src/lib.rs:72`),
plus les trois événements construits champ par champ dans les tests
(`BlockEntityTickEvent`, `BlockEntityUpdateTagEvent`, `RunModCommandEvent`).
C'est attendu : un champ ajouté dans un futur build cassera ces lignes.

Paquet final :

| Élément | Valeur |
| --- | --- |
| Fichier | `target/horizon-mod/powergrid.hmod` |
| Taille | **53 639 octets** |
| SHA-256 | `d0f0a9a79bce6752f03b4ebf3dcd27c6de5df2d4af35ca773f2512f6f4b0ea49` |
| Entrées | 14 |
| Format | `native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0`, pour 26.3 |
| Signature | aucune (`unsigned`) |

Le paquet contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
`uses.json`, les quatre assets, le fichier data, `src/lib.rs`,
`src/registry.rs`, `src/core/mod.rs` et `src/core/solver.rs` (14 entrées,
218 008 octets décompressés). Le README et le manifeste P3 sont embarqués : le
digest ci-dessus est celui du paquet construit avec le README final. Le README
renvoie au présent rapport au lieu d'inscrire son propre SHA (référence
circulaire).

## 27. Ce qui reste bloqué : bloc, rendu et UI

| Manque | État | Conséquence |
| --- | --- | --- |
| Bloc/item de fil `powergrid:wire` | hors P3 | aucun placement de fil dans le monde, aucun asset |
| Block entity de fil et NBT | hors P3 | les fils ne survivent pas à un redémarrage |
| Rendu des fils | hors P3 | aucun câble, aucun model, aucun renderer |
| UI réseau (voltmètre, ampèremètre, écran) | hors P3 | `/powergrid wires` et le chat sont les seules vues |
| `WorldGrid` (fils durables, bornes, îlots) | non branché | le pont construit depuis `ConnectorRecord` + `WireRecord`, pas depuis une topologie de monde |
| Résolution par tick / cache de solution | hors P3 | `solve` est explicite ; aucun calcul automatique |
| Publication client des tensions | hors P3 | `block_entity_update_tag` ne publie que le NBT du connecteur |
| Multi-dimension | limité par le SDK | `Holder::Level` = dimension courante du host |
| Fils parallèles sur une paire | refusé | paire unique ; utiliser deux paires |
| Doublons `(network, node)` | dernier tick gagnant | pas d'arbitrage physique |
| Chunk non chargé | refus explicite | pas de réseau partiel |
| `0 Ω` | refusé pour une branche | le connecteur P0 l'autorise, le fil exige `r > 0` |
| Test en jeu | non fait | CT 152 n'a ni client Horizon ni launcher |
| Parité `wire_connector` | non revendiquée | id P0 distinct |

La prochaine étape cohérente n'est pas un renderer posé sur le cache : c'est un
**bloc de fil persistant** (ou un block entity de liaison) qui porte les deux
extrémités et la résistance dans son NBT, alimente `GridRegistry::wires` au tick,
puis un renderer et une UI de lecture. Tant que ce bloc n'existe pas, les fils
P3 restent des arêtes de laboratoire, explicites et testées, mais non durables.

## 28. Reproductibilité P3

```sh
mkdir -p /work/powergrid-p3
# copier mods/powergrid/ dans /work/powergrid-p3/ (sans .horizon, target, .hmod)
cd /work/powergrid-p3
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/powergrid.hmod
```

Le premier `check` télécharge le SDK épinglé ; les suivants réutilisent
`.horizon/sdk`. Aucun `.horizon`, `target` ou `.hmod` n'est présent dans le
Vault.
