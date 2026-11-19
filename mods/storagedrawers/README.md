# `mod/storagedrawers` — tiroir persistant (P0)

Projet natif Horizon du workstream Storage Drawers. Ce P0 livre **une brique
réelle** : le block entity `storagedrawers:drawer`, son NBT versionné, son
inventaire de quatre slots et les commandes serveur `/drawers`. Il ne dessine
rien, ne fournit ni upgrade, ni contrôleur, ni comparateur, ni compatibilité
Create.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Block entity `storagedrawers:drawer` | **livré** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| Inventaire de 4 slots | **livré** | codec `ItemStack` du SDK, capacité par slot |
| `/drawers info\|insert\|extract\|lock\|void` | **livré** | `register_commands` + `run_mod_command` |
| Publication client des données | **livrée** | `block_entity_update_tag` (données seules) |
| Rendu du tiroir / des items | **absent** | hors P0, le bloc utilise `minecraft:block/oak_planks` |
| Upgrades, contrôleur, comparateur | **absents** | hors P0 |
| Compatibilité Create | **absente** | hors P0 |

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
mods/storagedrawers/
├── horizon-mod.toml          id = storagedrawers, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                block entity, commandes, tests
├── src/drawer.rs             NBT, inventaire, capacité, lock/void, tests
├── src/test_support.rs       fixtures FakeHost (items résolus une fois)
├── data/storagedrawers/horizon/block/drawer.json
├── assets/storagedrawers/blockstates/drawer.json
├── assets/storagedrawers/models/block/drawer.json   (cube_all, oak_planks)
├── assets/storagedrawers/models/item/drawer.json
├── assets/storagedrawers/lang/en_us.json
└── README.md
```

Le bloc copie `minecraft:oak_planks` (dureté 2, résistance 3, outil requis,
`map_color` 13) et réutilise `minecraft:block/oak_planks` : aucune texture
propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["storagedrawers:drawer"])` ; le block entity est créé par le moteur
lors du placement.

## NBT persisté

Schéma `version = 1`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `items` | `List<Compound>` | 0 à 4 slots ; un compound vide est un slot vide |
| `capacity` | `Int` | limite par slot, `1..=99`, défaut `32` |
| `locked` | `Byte` | `0`/`1` ; verrouille le tiroir à son contenu |
| `void` | `Byte` | `0`/`1` ; détruit le surplus au lieu de le refuser |
| `name` | `String` | nom du tiroir, vide par défaut, 128 caractères max |

Chaque stack est encodé par le codec du SDK (`ItemStack::to_nbt` /
`ItemStack::from_nbt`) : `id` canonique, `count`, `components` optionnels.
`from_nbt` résout l'id auprès du registre du host et refuse un id inconnu, un
count nul et un patch de composants malformé. Le tiroir ajoute ses propres
contrôles : count `<= capacity` et `<=` la limite effective de l'item
(`max_stack_size` de l'item ou composant `minecraft:max_stack_size`).

Aucun indexage non vérifié, aucun `unwrap` sur une valeur du monde, aucune
réparation silencieuse. Les erreurs sont des `String` lisibles.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` écrit le marqueur : quatre slots
   vides, `capacity = 32`, `locked = 0`, `void = 0`, `name = ""`. La réponse est
   `Changed`, donc le payload est sauvegardé.
3. Aux ticks suivants, le payload est seulement validé ; la réponse est
   `Unchanged` pour ne pas salir le chunk. Aucun NBT invalide n'est réparé.
4. `/drawers info` fait le décodage complet (ids d'items compris) et rapporte
   l'erreur exacte.
5. `block_entity_update_tag` publie le payload sauvegardé aux clients quand le
   chunk est envoyé ou que le bloc change. Le hook n'a pas de host : il valide
   la forme (types, bornes, syntaxe des ids) mais pas l'identité registre des
   items ; le tick et les commandes font ce contrôle.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/drawers info` | 0 | Affiche les réglages, chaque slot, le total et la capacité sous les pieds |
| `/drawers info <x> <y> <z>` | 0 | Idem aux coordonnées, dans la dimension d'exécution (`execute in` respecté) |
| `/drawers insert <item> <count>` | 2 | Insère sous les pieds, dans la limite de la capacité et des règles de stack |
| `/drawers extract <slot> <count>` | 2 | Retire du tiroir sous les pieds et donne au joueur |
| `/drawers lock` | 2 | Bascule `locked` |
| `/drawers void` | 2 | Bascule `void` |

« Sous les pieds » est exactement `floor(x)`, `floor(y) - 1`, `floor(z)` dans le
niveau du joueur. `insert`, `extract`, `lock` et `void` exigent un joueur ; la
console et les command blocks sont refusés. `info` sans coordonnées exige aussi
un joueur ; avec `<x> <y> <z>`, la dimension d'exécution est utilisée. Les
coordonnées sont bornées à `±30_000_000` avant tout accès au monde.

Règles d'insertion :

- les stacks de même item et mêmes composants sont fusionnés d'abord, puis les
  slots vides sont remplis ;
- la limite par slot est `min(capacity, max_stack_size de l'item, composant
  max_stack_size du stack)`, jamais moins de 1 ;
- un tiroir verrouillé n'accepte que les items qu'il contient déjà, y compris
  dans ses slots vides ; un tiroir vide verrouillé refuse donc tout ;
- avec `void`, le surplus est détruit et compté ; sans `void`, il reste dans la
  main et la commande l'indique ;
- `extract` refuse un slot vide ou hors `0..4`, et la transaction est annulée si
  l'inventaire du joueur ne peut pas prendre tout le stack : rien n'est perdu.

Refus explicites, avec feedback et sans panic : aucun block entity à la
position, block entity d'un autre type, NBT absent ou invalide, item inconnu,
count nul/négatif/trop grand, slot hors bornes, console sans coordonnées,
coordonnées hors bornes.

## Validation

Voir `reports/workstreams/storagedrawers-p0.md` pour les sorties exactes, le
SHA-256 et la taille du paquet. Le rapport fait foi ; ce README est embarqué
dans le paquet, donc il n'inscrit pas son propre digest.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/storagedrawers-p0
# copier cette arborescence dans /work/storagedrawers-p0 (sans .horizon, target ni .hmod)
cd /work/storagedrawers-p0
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/storagedrawers.hmod
```

## Namespace

Le manifeste utilise `id = "storagedrawers"` et **ne répète pas**
`namespaces = ["storagedrawers"]` : `cargo-horizon-mod` refuse la répétition
(`namespace storagedrawers is listed twice`), car l'id possède déjà son
namespace. Tous les ids (`storagedrawers:drawer`, type et bloc) sont dans ce
namespace.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu de `/drawers`, le rendu du bloc (texture oak planks) et la
persistance après redémarrage du serveur n'ont **pas** été exercés dans un
monde réel. `cargo horizon-mod check` valide le paquet et ses ids, pas le
chargement en jeu.
