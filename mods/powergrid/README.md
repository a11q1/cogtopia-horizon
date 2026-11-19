# `mods/powergrid` — connecteur persistant (P0)

Projet natif Horizon du workstream Power Grid. Ce P0 livre **une seule brique
réelle** : le block entity `powergrid:connector`, son NBT validé et les
commandes serveur `/powergrid info` et `/powergrid set`. Il ne contient **ni
solveur DC, ni fils, ni rendu, ni entité**.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc + block entity `powergrid:connector` | **livrés** | bloc data + `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v1 validé | **livré** | réseau, nœud, tension, résistance, connexions, nom |
| `/powergrid info [<x> <y> <z>]` | **livrée** | lecture seule, niveau 0 |
| `/powergrid set <network> <node> <voltage> <resistance>` | **livrée** | niveau 2, refus explicites |
| Publication client des données | **livrée** | `block_entity_update_tag` (données seulement) |
| Solveur DC / topologie de réseau | **hors P0** | aucun appel, aucune prétention |
| Fils, bornes, rendu | **hors P0** | aucun asset de fil, aucun renderer |
| Entité, énergie Create, machines | **hors P0** | phases ultérieures |

Le bloc s'appelle volontairement `powergrid:connector` : ce n'est pas encore
l'id de parité du mod Java (`wire_connector`). Ce P0 est un socle de
persistance, pas une revendication de gameplay.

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
mods/powergrid/
├── horizon-mod.toml          id = powergrid, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                block entity, NBT, commandes, tests
├── data/powergrid/horizon/block/connector.json
├── assets/powergrid/blockstates/connector.json
├── assets/powergrid/models/block/connector.json   (cube_all, texture copper_block)
├── assets/powergrid/models/item/connector.json
├── assets/powergrid/lang/en_us.json
├── README.md
└── .gitignore
```

Le bloc data copie `minecraft:copper_block` (dureté 3, résistance 6, outil
requis, `map_color` 30) et réutilise `minecraft:block/copper_block` : aucune
texture propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["powergrid:connector"])` ; le block entity est créé par le moteur
lors du placement du bloc.

## NBT persisté

Schéma `version = 1`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `network_id` | `Long` | id `u64` du réseau ; `0` = non assigné |
| `node_id` | `Long` | id `u64` du nœud ; `0` = non assigné |
| `voltage` | `Double` | fini, dans `±1_000_000` V ; le signe est conservé |
| `resistance` | `Double` | fini, dans `0.0 ..= 1_000_000_000.0` Ω |
| `connections` | `List<Long>` | ids `u64` voisins, 0 à 64 entrées |
| `name` | `String` | nom du connecteur, vide par défaut, 128 caractères max |

Les ids `u64` sont stockés en bits dans des `Long` (comme `body_id` dans Sable).
Le décodage ne panique jamais : chaque champ est testé avant usage, et les
erreurs sont des messages lisibles. `NaN`, `±inf`, une tension hors bornes, une
résistance négative ou trop grande, une version inconnue, un type de champ
incorrect, plus de 64 connexions ou un nom trop long produisent un `Err(String)`.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur : `network_id = 0`, `node_id = 0`, `voltage = 0.0`,
   `resistance = 0.0`, `connections = []`, `name = ""`. La réponse reste
   `Changed`, donc le payload est sauvegardé.
3. Aux ticks suivants, le payload est **lu et validé** ; la réponse est
   `Unchanged` pour ne pas salir le chunk chaque tick. Aucun solveur, aucune
   écriture périodique.
4. Si le NBT est invalide (par exemple après un `/data merge block`), il est
   laissé intact : `/powergrid info` rapporte l'erreur exacte. Il n'est ni
   réparé silencieusement ni source de panic.
5. `block_entity_update_tag` publie le payload canonique aux clients quand le
   chunk est envoyé ou que le bloc change. Le client le stocke dans sa copie de
   `nbt` ; rien ne le dessine.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/powergrid info` | 0 | Affiche le NBT du connecteur sous les pieds du joueur |
| `/powergrid info <x> <y> <z>` | 0 | Affiche le NBT du connecteur aux coordonnées |
| `/powergrid set <network> <node> <voltage> <resistance>` | 2 | Écrit les quatre valeurs sur le connecteur sous les pieds du joueur |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. `set` exige un joueur : la console et les command blocks sont refusés.
`info` sans coordonnées exige aussi un joueur ; avec `<x> <y> <z>`, la dimension
d'exécution est utilisée, donc `execute in` est respecté.

`set` refuse, avec feedback et sans panic :

- un id `network` ou `node` négatif (les ids persistés sont non signés) ;
- une tension `NaN`/infinie ou hors de `±1_000_000` V ;
- une résistance `NaN`/infinie, négative ou supérieure à `1_000_000_000` Ω ;
- un block entity absent ou d'un autre type ;
- un NBT existant invalide (il n'est pas écrasé) ;
- l'absence de joueur.

`set` ne touche pas aux champs qu'il ne possède pas : `connections` et `name`
sont conservés. `info` affiche du SNBT :

```
NBT at 10 63 5: {version:1,network_id:7L,node_id:9L,voltage:240.0d,resistance:0.5d,connections:[11L,12L],name:"bus"}
```

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/powergrid-p0`, SDK copié depuis le spike et jamais poussé dans le Vault.

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 38.93s
Power Grid uses 214 items of the API (2 Part kinds, 1 capability, 48 fields or
variants, 8 hooks, 13 hook arguments, 2 macros, 67 methods, 16 traits, 57
types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil signale
trois constructions champ par champ dans les tests (`BlockEntityTickEvent`,
`BlockEntityUpdateTagEvent`, `RunModCommandEvent`) : une addition de champ dans
un futur build cassera ces lignes, comportement attendu.

### `cargo test`

```
running 11 tests
...
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Les tests couvrent le round-trip NBT, le refus des valeurs non finies/hors
bornes, les schémas malformés, l'initialisation au premier tick, le fait qu'un
NBT invalide reste intact, la publication `block_entity_update_tag`,
l'allocation des coordonnées de `info`, la validation des arguments de `set`,
la conservation de `connections`/`name`, le refus console et le refus d'un block
entity étranger via `FakeHost`.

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
  ... bytes, SHA-256 ..., unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

La taille et le SHA-256 exacts sont dans
`reports/workstreams/powergrid-p0.md` : le README est lui-même embarqué dans le
paquet, donc y inscrire son propre digest créerait une référence circulaire.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/powergrid-p0
# copier cette arborescence dans /work/powergrid-p0 (sans .horizon, target ni .hmod)
cd /work/powergrid-p0
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/powergrid.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.

## Namespace

Le manifeste utilise `id = "powergrid"` et **ne répète pas**
`namespaces = ["powergrid"]` : `cargo-horizon-mod` refuse la répétition
(`namespace powergrid is listed twice`), car l'id possède déjà son namespace.
Le namespace effectif reste `powergrid`, et le bloc comme le type sont bien
`powergrid:connector`.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu de `/powergrid`, le rendu du bloc (texture cuivre) et la
persistance après redémarrage du serveur n'ont **pas** été exercés dans un
monde réel. `cargo horizon-mod check` valide le paquet et ses ids, pas le
chargement en jeu. Ces points restent à faire sur le client de laboratoire
avant toute conclusion de gameplay.
