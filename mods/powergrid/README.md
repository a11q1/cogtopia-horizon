# `mods/powergrid` — connecteur persistant et pont solveur DC (P2)

Projet natif Horizon du workstream Power Grid. Le P0 livrait le block entity
`powergrid:connector`, son NBT validé et les commandes `info`/`set`. Le P2 ajoute
le **pont vers le solveur DC extrait** : un registre de réseau par niveau et
`/powergrid solve <network>` qui renvoie de vraies tensions de nœud et de vrais
courants de branche, calculés par le solveur MNA de `crates/powergrid-core`
(vendorisé dans le paquet).

Ce n'est **pas** la parité Power Grid : pas de fils, pas de bornes, pas de rendu,
pas d'entité, pas de machine. C'est un pont de laboratoire, avec des conventions
explicites et des refus visibles.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc + block entity `powergrid:connector` | **livrés** | bloc data + `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v1 validé | **livré** | réseau, nœud, tension, résistance, connexions, nom |
| `/powergrid info [<x> <y> <z>]` | **livrée** | lecture seule, niveau 0 |
| `/powergrid set <network> <node> <voltage> <resistance>` | **livrée** | niveau 2, refus explicites |
| Registre par niveau (`AttachmentType<GridRegistry>`) | **livré** | cache dérivé, non sauvegardé, reconstruit depuis le NBT |
| `/powergrid solve <network>` | **livrée** | niveau 2, tensions de nœud et courants de branche |
| `/powergrid prune` | **livrée** | niveau 2, purge les enregistrements morts |
| Solveur DC | **vendorisé** | copie MIT de `crates/powergrid-core`, pas de dépendance `../../crates` |
| Fils, bornes, rendu | **hors P2** | aucun asset de fil, aucun renderer |
| Entité, énergie Create, machines | **hors P2** | phases ultérieures |
| Parité `powergrid:wire_connector` | **hors P2** | id distinct, aucune revendication |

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
├── src/lib.rs                block entity, NBT, registre, commandes, tests
├── src/registry.rs           GridRegistry, construction du Circuit, tests du pont
├── src/core/mod.rs           module vendorisé
├── src/core/solver.rs        copie MIT du solveur MNA de powergrid-core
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
texture propre, donc aucun asset à licencier.

## Solveur vendorisé

`src/core/solver.rs` est une copie **amputée** de `crates/powergrid-core/src/lib.rs`
(révision `1acd121`, 2026-11-19), avec l'en-tête MIT d'origine conservé :

```text
Copyright (c) 2026 Cogtopia contributors
SPDX-License-Identifier: MIT
```

La copie est nécessaire : le launcher construit le paquet depuis
`mods/powergrid/` seul et ne peut pas lire `../../crates` chez le joueur. La crate
`crates/powergrid-core` reste la source de référence et n'est pas modifiée ; elle
garde ses 10 tests unitaires + 1 doc-test. La copie locale retire les éléments
que le pont n'utilise pas (`world`, sources de courant, `add_generator`,
`with_g_min`) et garde l'algorithme MNA, l'élimination de Gauss à pivot partiel,
`MAX_NODES = 4096` et les messages d'erreur **mot pour mot**. Les tests du pont
(diviseur, parallèle, réseau flottant, déterminisme) exercent cette copie.

## NBT persisté

Schéma `version = 1`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `network_id` | `Long` | id `u64` du réseau ; `0` = non assigné |
| `node_id` | `Long` | id `u64` du nœud ; `0` = non assigné |
| `voltage` | `Double` | fini, dans `±1_000_000` V ; `0.0` = aucune source |
| `resistance` | `Double` | fini, dans `0.0 ..= 1_000_000_000.0` Ω |
| `connections` | `List<Long>` | ids `u64` voisins, 0 à 64 entrées ; `0` = masse |
| `name` | `String` | nom du connecteur, vide par défaut, 128 caractères max |

Le NBT est la **seule** source d'autorité. Le registre est un cache dérivé,
non sauvegardé : un redémarrage le vide, puis chaque connecteur le reconstruit à
son premier tick. Un NBT invalide n'est jamais réparé en silence : le tick retire
l'enregistrement et `/powergrid info` rapporte l'erreur exacte.

## Registre par niveau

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

- Le type est attaché à `Holder::Level`, donc **un registre par dimension
  courante du host**. `Holder::Level` ne permet pas de nommer une autre
  dimension : c'est une limite du SDK, pas un choix du mod.
- `codec: None` : valeur de session uniquement. Aucun NBT de registre, aucun
  paquet client, aucune sauvegarde. Cohérent avec un cache reconstructible.
- `GridRegistry` est un `BTreeMap<network_id, BTreeMap<node_id, ConnectorRecord>>`.
  `ConnectorRecord` porte `position`, `voltage`, `resistance` et `connections`
  (triées et dédupliquées).
- `block_entity_tick` fait un `upsert` si `network_id != 0` et `node_id != 0` ;
  un connecteur non assigné, invalide ou d'un autre type est retiré. Le tick
  compare l'enregistrement avant d'écrire : au repos, aucun `set` d'attachment.
- Un id de nœud est unique **par réseau**. Un déplacement de connecteur déplace
  l'enregistrement et supprime l'ancienne position. Deux blocs qui revendiquent
  le même `(network, node)` : le tick le plus récent gagne ; le registre ne peut
  pas arbitrer entre deux identités électriques identiques, et ce cas n'est pas
  prétendu supporté.
- **Bloc cassé** : le hook `remove_block` du SDK est en lecture seule (il rend
  l'état de remplacement), il ne peut pas écrire l'attachment. Les
  enregistrements morts sont donc purgés par `/powergrid solve` et
  `/powergrid prune`, qui relisent chaque position depuis le block entity avant
  de construire le circuit. `/powergrid solve` refuse aussi un réseau dont un
  nœud est dans un chunk non chargé, au lieu de résoudre un réseau partiel.
- **Coût** : `solve`/`prune` relisent toutes les positions du niveau, pas
  seulement le réseau demandé, et `record_at` est linéaire. C'est un cache de
  laboratoire (dizaines à centaines de nœuds), pas 16 384 connecteurs à 20 TPS.

## Modèle électrique du pont

| Règle | Effet |
| --- | --- |
| `node_id` | nœud unique du réseau ; `0` est réservé à la masse |
| `connections` | chaque paire non ordonnée devient **une** résistance |
| `0` dans `connections` | résistance du nœud vers la masse (retour de courant) |
| résistance d'une paire | celle du plus petit id de nœud qui déclare la paire ; sinon celle de l'autre extrémité |
| `voltage != 0` | source de tension idéale du nœud vers la masse |
| `voltage == 0` | **aucune source** sur ce nœud (sinon tout connecteur par défaut court-circuiterait son nœud) |
| voisin absent du réseau | connexion ignorée avec un `warning:` explicite, jamais assimilée à la masse |
| connexion du nœud à lui-même | réseau refusé (`node N connects to itself`) |
| résistance de branche nulle | branche refusée par le solveur, message verbatim ; aucune petite résistance de remplacement |
| réseau flottant | `SingularMatrix` du solveur, jamais 0 V inventé |
| `g_min` | `0.0` (cœur exact) : un îlot sans ancre est une erreur, pas une fuite |

Un réseau à deux nœuds `5 V` / masse via 10 Ω + 20 Ω donne :

```
network 7: 2 node(s), 2 branch(es)
node 1 at 10 64 5: 5.0 V
node 2 at 12 64 5: 3.333333333333333 V
branch 1-2 (10.0 Ω): 0.16666666666666669 A, 0.27777777777777785 W
branch 2-ground (20.0 Ω): 0.16666666666666666 A, 0.5555555555555555 W
source node 1 -> ground (5.0 V): -0.16666666666666669 A (delivered 0.16666666666666669 A)
```

Les erreurs du solveur sont affichées telles quelles, par exemple
`circuit has no unique solution at matrix pivot 1` ou
`resistance must be finite and greater than zero, got 0`.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/powergrid info` | 0 | Affiche le NBT du connecteur sous les pieds du joueur |
| `/powergrid info <x> <y> <z>` | 0 | Affiche le NBT du connecteur aux coordonnées |
| `/powergrid set <network> <node> <voltage> <resistance>` | 2 | Écrit les quatre valeurs sur le connecteur sous les pieds |
| `/powergrid solve <network>` | 2 | Rafraîchit le registre, construit et résout le réseau, affiche nœuds et branches |
| `/powergrid prune` | 2 | Rafraîchit le registre et supprime les enregistrements morts |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. `solve` et `prune` utilisent la dimension d'exécution, donc `execute in`
est respecté ; la console doit avoir une dimension d'exécution résoluble.

Le P2 n'ajoute pas de commande de câblage : `connections` se règle avec
`/data merge block <x> <y> <z> {connections:[2L,0L]}` (vanilla), ou une future
commande dédiée. `solve` ne devine aucune connexion et ne relie pas deux
connecteurs voisins par leur position.

Refus de `solve` :

- `network` manquant, nul ou négatif (0 signifie « non assigné ») ;
- réseau inconnu (aucun connecteur enregistré) ou vide ;
- réseau dont un nœud est dans un chunk non chargé ;
- valeur non finie ou hors bornes dans un enregistrement corrompu ;
- connexion d'un nœud à lui-même ;
- branche à résistance nulle ou source invalide ;
- réseau sans solution unique.

## Tests

**34 tests unitaires**, dont les 11 tests P0 conservés sans modification :

| Groupe | Nombre | Ce qui est prouvé |
| --- | ---: | --- |
| P0 (NBT, tick, `set`, `info`, FakeHost) | 11 | inchangés |
| Registre | 6 | upsert, déplacement, doublon, déduplication, suppression multi-réseau, refus de valeurs invalides |
| Construction / résolution | 11 | réseaux 2–3 nœuds, diviseur série, division parallèle, réseau vide/inconnu, flottant, non fini, auto-connexion, voisin inconnu, résistance nulle, déterminisme bit-identique |
| Adaptateur host / commande | 6 | tick upsert/retrait, NBT invalide, parsing de `solve`, réseau inconnu, format de rapport, purge d'un block entity étranger |

Limite du double de test : `FakeHost` ne fournit pas de `BlockEntityTypeKey`
enregistré, donc un connecteur **valide** simulé est toujours traité comme
étranger par `refresh_registry`. Le chemin « conserver » est couvert par les
tests purs du registre ; le chemin « retirer » est couvert via `FakeHost`. Le
tick, lui, n'a pas besoin du type et est testé de bout en bout sur le registre
du niveau.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/powergrid-p2`, SDK copié depuis le spike et jamais poussé dans le Vault.

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 50.69s
Power Grid uses 254 items of the API (2 Part kinds, 1 capability, 65 fields or
variants, 8 hooks, 14 hook arguments, 2 macros, 77 methods, 18 traits, 67
types). Made for 0b14f8a.
```

L'outil signale `AttachmentType` construit champ par champ (attendu : un champ
ajouté dans un futur build cassera la ligne), plus les trois événements de test
déjà signalés par le P0.

### `cargo test`

```
running 34 tests
...
test result: ok. 34 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

`cargo clippy --all-targets -- -D warnings` passe également sans warning.

### `cargo horizon-mod build` et `check` du paquet

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/powergrid.hmod
```

```
powergrid 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  <taille> bytes, SHA-256 <digest>, unsigned
  native source: unsandboxed; not executed by the registry check.
```

La taille et le SHA-256 exacts sont dans `reports/workstreams/powergrid.md` :
le README est embarqué dans le paquet, donc y inscrire son propre digest
créerait une référence circulaire.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/powergrid-p2
# copier cette arborescence dans /work/powergrid-p2 (sans .horizon, target ni .hmod)
cd /work/powergrid-p2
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

## Non validé ici / limites restantes

- **Aucun test en jeu** : CT 152 n'a ni client Horizon ni `horizon-launcher`.
  La sortie réelle de `/powergrid solve`, le tick d'un vrai block entity et la
  persistance après redémarrage n'ont pas été exercés dans un monde.
- **Pas de `WorldGrid`** : la crate expose `WorldGrid` (fils durables, îlots,
  bornes), mais le pont P2 construit son `Circuit` depuis le registre de
  connecteurs. Les fils, les bornes multiples et la topologie durable restent à
  raccorder.
- **Pas de rendu** : aucun câble, aucun voltmètre, aucun ampèremètre.
- **`Holder::Level` est la dimension courante du host** : pas de registre
  adressable par id de dimension, pas de résolution multi-dimension dans une
  même commande.
- **Pas de résolution par tick** : `solve` est une commande explicite ; aucun
  calcul à chaque tick, aucun cache de solution, aucune publication client des
  tensions.
- **Doublons de nœud** : dernier tick gagnant, sans arbitrage physique.
- **Chunk non chargé** : un réseau qui traverse un chunk non chargé est refusé
  par `solve`, pas résolu partiellement.
- **0 Ω** : valeur légale du connecteur P0 mais branche invalide pour le
  solveur ; le pont refuse, il ne remplace pas par une petite résistance.
- **Bornes P0** : 1 MV et 1 GΩ restent des garde-fous de persistance, pas une
  spécification de parité Power Grid.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- Toute montée de Nightly exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.
