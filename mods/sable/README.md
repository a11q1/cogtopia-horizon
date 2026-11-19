# `mod/sable` — ancre de sous-monde persistante (P0)

Projet natif Horizon du workstream Sable. Ce P0 livre **une seule brique
réelle** : le block entity `sable:subworld_anchor`, son NBT validé et la
commande serveur `/sable-anchor`. Il ne simule aucune physique, ne spawne
aucun corps et ne dessine rien.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Block entity `sable:subworld_anchor` | **livré** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| Commande `/sable-anchor set\|get` | **livrée** | `register_commands` + `run_mod_command` |
| Publication client des données | **livrée** | `block_entity_update_tag` (données seulement) |
| Corps `sable:body` | **bloqué** | spawn programmatique — #18407 |
| Colliders composés, joints, CCD, blocs mobiles | **bloqué** | #18408 |
| Transformation client / interpolation | **bloqué** | #18409 |
| Rendu du sous-monde | **bloqué** | dépend de #18408/#18409 |

Aucun contournement n'est présenté comme du gameplay : il n'y a ni entité,
ni collision, ni rendu, ni prétention de parité Sable.

## Build épinglé

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Toolchain Rust épinglée par le SDK | 1.99.1 |
| Toolchain du nœud CT 152 | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK est extrait dans `.horizon/sdk/` par la première commande
`cargo horizon-mod` ; il n'est jamais versionné dans le Vault.

## Arborescence

```
mods/sable/
├── horizon-mod.toml          id = sable, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                block entity, NBT, commande, tests
├── data/sable/horizon/block/subworld_anchor.json
├── assets/sable/blockstates/subworld_anchor.json
├── assets/sable/models/block/subworld_anchor.json   (cube_all, texture obsidian)
├── assets/sable/models/item/subworld_anchor.json
├── assets/sable/lang/en_us.json
├── DESIGN.md                 architecture et blocages amont
└── README.md
```

Le bloc copie `minecraft:iron_block` (dureté 6, résistance 12, outil requis,
`map_color` 29) et réutilise `minecraft:block/obsidian` : aucune texture
propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["sable:subworld_anchor"])` ; le block entity est créé par le moteur
lors du placement du bloc.

## NBT persisté

Schéma `version = 1`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `origin` | `IntArray` de 3 | position du bloc ancre |
| `block_count` | `Int` | doit égaler `blocks.len()` |
| `blocks` | `List` de `Compound{x:Int,y:Int,z:Int}` | blocs revendiqués, 1 à 4096 |
| `body_id` | `Long` | id du corps ; `0` = aucun corps assigné |
| `mass` | `Double` | fini, `>= 0` ; `0` = non assignée |
| `name` | `String` | nom du sous-niveau, vide par défaut, 128 caractères max |

Toutes les coordonnées (`origin` et chaque bloc) doivent être dans
`±30_000_000`. `mass` refuse `NaN`, `±inf` et les valeurs négatives. Le décodage
ne panique jamais : chaque champ est testé avant usage, et les erreurs sont des
messages lisibles.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur à `event.pos` : `origin = pos`, `blocks = [pos]`, `body_id = 0`,
   `mass = 0.0`, `name = ""`. La réponse reste `Changed`, donc le payload est
   sauvegardé.
3. Aux ticks suivants, le payload est **lu et validé** ; la réponse est
   `Unchanged` pour ne pas salir le chunk chaque tick. Aucune physique.
4. Si le NBT est invalide (par exemple après un `/data merge block`), il est
   laissé intact : `/sable-anchor get` rapporte l'erreur exacte. Il n'est ni
   réparé silencieusement ni source de panic.
5. `block_entity_update_tag` publie le payload canonique aux clients quand le
   chunk est envoyé ou que le bloc change. Le client le stocke dans sa copie de
   `nbt` ; rien ne le dessine.

## Commande

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/sable-anchor set` | 2 (gamemaster) | Écrit un marqueur sur le block entity **sous les pieds du joueur** |
| `/sable-anchor set <x> <y> <z>` | 2 | Écrit un marqueur aux coordonnées entières, dans la dimension d'exécution (`execute in` respecté) |
| `/sable-anchor get` | 0 | Affiche le NBT stocké sous les pieds du joueur |
| `/sable-anchor get <x> <y> <z>` | 0 | Affiche le NBT stocké aux coordonnées données |

Le bloc sous les pieds est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le
niveau du joueur. Sans coordonnées, la source doit être un joueur ; le console
et les command blocks doivent fournir `<x> <y> <z>`. Les coordonnées sont
bornées à `±30_000_000` avant tout accès au monde.

`set` remplace le payload sauvegardé par un marqueur neuf (via
`BlockEntityRef::replace_data`, qui conserve l'identité et la position du block
entity et synchronise le changement). `get` lit `BlockEntityRef::data` et
l'imprime sous forme SNBT :

```
NBT at 10 63 5: {version:1,origin:[I;10,63,5],block_count:1,blocks:[{x:10,y:63,z:5}],body_id:0L,mass:0.0d,name:""}
```

Refus explicites, avec feedback et sans panic :

- aucun block entity à la position → « no block entity … place a
  sable:subworld_anchor there » ;
- block entity d'un autre type (vanilla ou autre mod) → « is not
  sable:subworld_anchor » ;
- NBT absent ou invalide → message de décodage exact ;
- coordonnées hors bornes, `NaN`/infini côté joueur, ou argument partiel → refus ;
- console/command block sans coordonnées → refus.

La commande ne crée pas le bloc : il faut d'abord poser un
`sable:subworld_anchor`.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/sable-p0`, SDK copié depuis le spike et jamais poussé dans le Vault.

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.18s
Sable uses 223 items of the API (3 Part kinds, 1 capability, 50 fields or
variants, 8 hooks, 15 hook arguments, 2 macros, 70 methods, 16 traits, 58
types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil signale
trois constructions champ par champ dans les tests (`BlockEntityTickEvent`,
`BlockEntityUpdateTagEvent`, `RunModCommandEvent`) : une addition de champ dans
un futur build cassera ces lignes, ce qui est le comportement attendu.

### `cargo test`

```
running 8 tests
...
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Les tests couvrent le round-trip NBT, le refus de `mass` non finie/négative,
les versions/counts/coordonnées incohérents, l'allocation des arguments
`<x> <y> <z>`, l'initialisation au premier tick, la publication
`block_entity_update_tag`, le refus console sans coordonnées et le refus d'un
block entity étranger via `FakeHost`.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/sable.hmod
```

### `cargo horizon-mod check target/horizon-mod/sable.hmod`

La vérification passe :

```
sable 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

Le paquet contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, les quatre fichiers `assets/`, le fichier `data/` et
`uses.json`. La taille et le SHA-256 exacts sont dans
`reports/workstreams/sable-p0.md` : le README est lui-même embarqué dans le
paquet, donc y inscrire son propre digest créerait une référence circulaire.
`cargo horizon-mod fits` répond `dd67b76 fits` sur le Nightly courant.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/sable-p0
# copier cette arborescence dans /work/sable-p0 (sans .horizon, target ni .hmod)
cd /work/sable-p0
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/sable.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.

## Namespace

Le manifeste utilise `id = "sable"` et **ne répète pas**
`namespaces = ["sable"]` : `cargo-horizon-mod` refuse la répétition
(`namespace sable is listed twice`), car l'id possède déjà son namespace. Le
namespace effectif reste `sable`, et tous les ids (`sable:subworld_anchor`,
type et bloc) sont dans ce namespace.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La
sortie exacte en jeu de `/sable-anchor`, le rendu du bloc (texture obsidian) et
la persistance après redémarrage du serveur n'ont **pas** été exercés dans un
monde réel. `cargo horizon-mod check` valide le paquet et ses ids, pas le
chargement en jeu. Ces trois points restent à faire sur le client de
laboratoire avant toute conclusion de gameplay.
