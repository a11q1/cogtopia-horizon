# Workstream Sable P0 — ancre persistante

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/sable-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. Aucune physique, aucun
corps, aucune collision, aucun rendu.**

## 1. Résumé

`mods/sable` n'est plus un dossier de conception : c'est un projet natif
Horizon qui compile, se packe et passe `cargo horizon-mod check` sur le build
épinglé `0b14f8a`. Il contient :

- un block entity natif `sable:subworld_anchor` attaché au bloc du même id ;
- un NBT versionné, validé, sauvegardé avec le chunk ;
- une initialisation au premier tick et une publication client des données ;
- une commande serveur `/sable-anchor set|get` avec refus explicites ;
- huit tests unitaires, dont deux via `mod_api::testing::FakeHost`.

Il ne contient **pas** de corps `sable:body`, de collision, de blocs mobiles ni
de rendu. Ces briques restent bloquées par #18407, #18408 et #18409 ; le README
et ce rapport le disent sans ambiguïté.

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
`/work/sable-p0/.horizon/sdk` uniquement pour le build. Le Vault ne contient ni
`.horizon`, ni `target`, ni `.hmod`.

## 3. Arborescence livrée

```
mods/sable/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs
├── data/sable/horizon/block/subworld_anchor.json
├── assets/sable/blockstates/subworld_anchor.json
├── assets/sable/models/block/subworld_anchor.json
├── assets/sable/models/item/subworld_anchor.json
├── assets/sable/lang/en_us.json
├── DESIGN.md              (mis à jour : P0 livré, P1+ bloqué)
├── README.md
└── .gitignore
```

Le manifeste porte `id = "sable"`, `version = "0.1.0"`, `side = "both"`,
`capabilities = ["registries"]` et le bloc `[native]` épinglé ci-dessus.

### Écart imposé par l'outillage : `namespaces`

La demande initiale était `namespaces = ["sable"]`. Avec `id = "sable"`,
`cargo-horizon-mod` refuse cette ligne :

```
error: horizon-mod.toml: namespace sable is listed twice
```

L'id possède déjà son namespace (`owned_namespaces` = id puis `namespaces`).
La ligne a donc été retirée ; le namespace effectif reste `sable`, et le bloc
comme le type sont bien `sable:subworld_anchor`. Ce n'est pas un contournement :
c'est la seule forme acceptée par l'outil.

## 4. Block entity et NBT

Déclaration dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("subworld_anchor")
    .blocks(&["sable:subworld_anchor"])
    .build();
r.block_entity_part(&kind, AnchorPart)
```

Le type est natif, lié au bloc data `sable:subworld_anchor`. Le bloc data copie
`minecraft:iron_block` et utilise `minecraft:block/obsidian` ; aucune texture
propre.

### Schéma sauvegardé

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `origin` | `IntArray[3]` | trois entiers dans `±30_000_000` |
| `block_count` | `Int` | `>= 0` et égal à `blocks.len()` |
| `blocks` | `List<Compound{x,y,z}>` | 1 à 4096 entrées, coordonnées bornées |
| `body_id` | `Long` | `u64` stocké en bits ; `0` = aucun corps |
| `mass` | `Double` | fini, `>= 0` ; `0` = non assignée |
| `name` | `String` | UTF-16 valide, 128 caractères max |

Le décodage est défensif : aucun indexage avant vérification de la longueur,
aucun `unwrap` sur une valeur du monde, aucun cast non contrôlé. `NaN`, `+inf`,
`-inf`, une masse négative, une version inconnue, un compte incohérent ou une
coordonnée hors bornes produisent un `Err(String)` lisible. Les tests couvrent
ces cas.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au premier tick, `block_entity_tick` écrit le marqueur à `event.pos` :
   `origin = pos`, `blocks = [pos]`, `body_id = 0`, `mass = 0.0`, `name = ""`.
   Réponse `Changed`, donc persistance.
3. Aux ticks suivants, le payload est lu et validé ; la réponse est
   `Unchanged`, ce qui évite de salir le chunk à chaque tick. Aucune physique.
4. Un NBT invalide est laissé intact : `/sable-anchor get` rapporte l'erreur.
   Pas de réparation silencieuse, pas de panic.
5. `block_entity_update_tag` renvoie le payload canonique aux clients lors de
   l'envoi du chunk ou d'un changement de bloc. Le client le stocke dans sa
   copie de `nbt` ; aucun renderer ne le dessine.

L'initialisation au premier tick, et non dans le hook `block_entity`, est
volontaire : `BlockEntityEvent` ne porte que `block` et `state`, pas la
position. Le premier tick est le premier point où `event.pos` est disponible.

## 5. Commande

| Usage | Niveau | Comportement |
| --- | --- | --- |
| `/sable-anchor set` | 2 | Marqueur sur le bloc sous les pieds du joueur |
| `/sable-anchor set <x> <y> <z>` | 2 | Marqueur aux coordonnées, dimension d'exécution |
| `/sable-anchor get` | 0 | Affiche le NBT sous les pieds |
| `/sable-anchor get <x> <y> <z>` | 0 | Affiche le NBT aux coordonnées |

« Sous les pieds » est défini exactement comme `floor(x)`, `floor(y) - 1`,
`floor(z)` dans le niveau du joueur. Sans coordonnées, la source doit être un
joueur ; console et command block doivent fournir `<x> <y> <z>`. Les
coordonnées sont bornées à `±30_000_000` avant l'accès au monde.

`set` utilise `BlockEntityRef::replace_data` : le payload sauvegardé est
remplacé, l'identité et la position du block entity sont conservées, et le
changement est synchronisé. `get` utilise `BlockEntityRef::data` et imprime du
SNBT :

```
NBT at 10 63 5: {version:1,origin:[I;10,63,5],block_count:1,blocks:[{x:10,y:63,z:5}],body_id:0L,mass:0.0d,name:""}
```

Refus, avec feedback et sans panic :

- aucun block entity à la position ;
- block entity d'un autre type (vanilla ou autre mod) ;
- NBT absent ou invalide ;
- coordonnées hors bornes, coordonnée joueur non finie, arguments partiels ;
- console/command block sans coordonnées.

La commande ne pose pas le bloc : il faut d'abord placer un
`sable:subworld_anchor`.

## 6. Validation

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.18s
Sable uses 223 items of the API (3 Part kinds, 1 capability, 50 fields or
variants, 8 hooks, 15 hook arguments, 2 macros, 70 methods, 16 traits, 58
types). Made for 0b14f8a.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. L'outil signale trois
constructions champ par champ dans les tests (`BlockEntityTickEvent`,
`BlockEntityUpdateTagEvent`, `RunModCommandEvent`) : un champ ajouté dans un
futur build cassera ces lignes, comportement attendu et documenté.

### `cargo test`

```
running 8 tests
test tests::explicit_coordinates_are_all_or_nothing ... ok
test tests::a_foreign_block_entity_is_refused_by_type ... ok
test tests::console_without_coordinates_is_refused_without_touching_a_block_entity ... ok
test tests::first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it ... ok
test tests::inconsistent_counts_versions_and_coordinates_are_refused ... ok
test tests::nbt_round_trip_keeps_every_field ... ok
test tests::non_finite_and_negative_mass_are_refused ... ok
test tests::update_tag_publishes_the_canonical_payload ... ok

test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Deux tests utilisent `FakeHost` : le refus d'une console sans coordonnées et le
refus d'un block entity étranger. Le `FakeHost` du SDK ne fournit pas de
stockage NBT de block entity (`block_entity_data`/`replace_data`), donc le
chemin succès de la commande est couvert par les tests purs du codec et du tick,
pas par un faux monde. C'est une limite du double de test, pas du mod.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/sable.hmod
```

### `cargo horizon-mod check target/horizon-mod/sable.hmod`

```
sable 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  22314 bytes, SHA-256 bd9c73cd93249a318acb57eb3f9c885a6737ed0a7faec29f0b554cb070fce002, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

Le paquet contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, les quatre fichiers `assets/`, le fichier `data/` et
`uses.json` — 22 314 octets. `README.md` est embarqué : le digest ci-dessus est
donc celui du paquet construit avec le README final, et le README renvoie au
présent rapport au lieu d'inscrire son propre SHA (référence circulaire).

`cargo horizon-mod fits` répond `dd67b76 fits` sur le Nightly courant : le
paquet est jugé compatible, tout en restant déclaré « fait pour `0b14f8a` ».

## 7. Ce qui est persisté

- Le compound NBT du block entity, avec le chunk, par le moteur :
  `version`, `origin`, `block_count`, `blocks`, `body_id`, `mass`, `name`.
- Le lien bloc ↔ type est déclaratif : le type natif liste
  `sable:subworld_anchor`, donc un bloc placé recrée le bon block entity au
  chargement.
- Les données client sont un miroir du payload canonique, pas une source
  d'autorité. Elles ne sont pas sauvegardées côté client.
- Aucune donnée de physique, de corps ou de collision n'existe : `body_id = 0`
  et `mass = 0.0` signifient « non assigné », pas « corps de masse nulle ».

## 8. Ce qui reste bloqué

| Besoin | Issue | Conséquence dans ce P0 |
| --- | --- | --- |
| Spawn programmatique d'une entité déclarée | #18407 | pas de `sable:body` ; `body_id` reste à 0 |
| Colliders composés, joints, CCD, blocs mobiles | #18408 | aucune collision, aucun bloc déplacé |
| Transformation client et interpolation | #18409 | aucun rendu, aucune pose interpolée |

Le P0 ne compense pas ces manques par des paquets maison, des commandes
détournées ou un rendu parallèle. Il s'arrête à la brique qui est réellement
supportée : une ancre de données persistante.

## 9. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/sable-anchor`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès avec `FakeHost`** : le double ne stocke pas de
  NBT de block entity. Le codec, le tick et les refus sont testés ; le
  `replace_data` réel ne l'est qu'au niveau API.
- **`namespaces` retiré** : voir §3 ; le namespace reste `sable` via l'id.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 10. Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/sable-p0
# copier mods/sable/ dans /work/sable-p0/ (sans .horizon, target, .hmod)
cd /work/sable-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/sable.hmod
```

Le premier `cargo horizon-mod check` télécharge le SDK `0b14f8a` dans
`.horizon/sdk/` ; un accès réseau au canal Nightly est nécessaire. Les commandes
`build` et `check` suivantes réutilisent ce SDK.
