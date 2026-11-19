# `mods/powergrid` — connecteur persistant, fils explicites et pont solveur DC (P3)

Projet natif Horizon du workstream Power Grid. Le P0 livrait le block entity
`powergrid:connector`, son NBT validé et les commandes `info`/`set`. Le P2 a
ajouté le **pont vers le solveur DC extrait** : un registre de réseau par niveau
et `/powergrid solve <network>` qui renvoie de vraies tensions de nœud et de
vrais courants de branche, calculés par le solveur MNA de `crates/powergrid-core`
(vendorisé dans le paquet).

Le P3 ajoute les **fils explicites** : un enregistrement `WireRecord` par paire
de nœuds, stocké dans le registre de niveau, et trois commandes
`/powergrid wire`, `/powergrid unwire`, `/powergrid wires`. Un fil explicite est
une résistance de branche, prioritaire sur une `connection` implicite de même
paire ; une paire n'est jamais comptée deux fois.

Ce n'est **pas** la parité Power Grid : pas de bloc de fil, pas de borne, pas de
rendu, pas d'entité, pas de machine, pas d'UI. C'est un pont de laboratoire, avec
des conventions explicites et des refus visibles. Les fils ajoutés par commande
vivent dans le cache de session du niveau : ils ne sont pas sauvegardés.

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
| `/powergrid wire <network> <node_a> <node_b> <resistance>` | **livrée** | niveau 2, fil explicite, paire unique |
| `/powergrid unwire <network> <node_a> <node_b>` | **livrée** | niveau 2, ordre des extrémités indifférent |
| `/powergrid wires <network>` | **livrée** | niveau 2, liste triée par paire |
| Solveur DC | **vendorisé** | copie MIT de `crates/powergrid-core`, pas de dépendance `../../crates` |
| Persistance des fils | **hors P3** | `WireRecord` vit dans le registre de session, pas dans le NBT |
| Bloc de fil, bornes, rendu, UI | **hors P3** | aucun asset de fil, aucun renderer, aucun écran |
| Entité, énergie Create, machines | **hors P3** | phases ultérieures |
| Parité `powergrid:wire_connector` | **hors P3** | id distinct, aucune revendication |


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
garde ses 15 tests unitaires + 1 doc-test. La copie locale retire les éléments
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
  paquet client, aucune sauvegarde. Les nœuds sont reconstructibles depuis le
  NBT des connecteurs ; les fils explicites, eux, sont dans ce même cache et ne
  survivent pas à un redémarrage du serveur.
- `GridRegistry` garde deux cartes : `networks`, un
  `BTreeMap<network_id, BTreeMap<node_id, ConnectorRecord>>`, et `wires`, un
  `BTreeMap<network_id, BTreeMap<(a, b), WireRecord>>`. `ConnectorRecord` porte
  `position`, `voltage`, `resistance` et `connections` (triées et dédupliquées) ;
  `WireRecord` porte `network_id`, `a`, `b` (triés) et `resistance`.
- `block_entity_tick` fait un `upsert` si `network_id != 0` et `node_id != 0` ;
  un connecteur non assigné, invalide ou d'un autre type est retiré. Le tick
  compare l'enregistrement avant d'écrire : au repos, aucun `set` d'attachment.
- Un id de nœud est unique **par réseau**. Un déplacement de connecteur déplace
  l'enregistrement et supprime l'ancienne position. Deux blocs qui revendiquent
  le même `(network, node)` : le tick le plus récent gagne ; le registre ne peut
  pas arbitrer entre deux identités électriques identiques, et ce cas n'est pas
  prétendu supporté.
- **Fils et disparition de nœud** : retirer le dernier connecteur d'un réseau ne
  supprime pas ses fils. Le réseau reste une entrée vide (aucun nœud) tant qu'il
  a des fils, donc `/powergrid wires` peut encore les lister et `unwire` les
  retirer. `solve` répond alors `network N is registered but has no node`.
  Retirer le dernier fil supprime l'entrée.
- **Bloc cassé** : le hook `remove_block` du SDK est en lecture seule (il rend
  l'état de remplacement), il ne peut pas écrire l'attachment. Les
  enregistrements morts sont donc purgés par `/powergrid solve` et
  `/powergrid prune`, qui relisent chaque position depuis le block entity avant
  de construire le circuit. `/powergrid solve` refuse aussi un réseau dont un
  nœud est dans un chunk non chargé, au lieu de résoudre un réseau partiel.
- **Commandes de fils** : `wire`, `unwire` et `wires` lisent le registre tel que
  le tick l'a laissé ; elles ne relisent pas les block entities. Un réseau
  fraîchement posé mais pas encore tické peut donc être inconnu : attendre un
  tick et réessayer. `solve` et `prune`, eux, rafraîchissent les connecteurs
  avant de répondre.
- **Coût** : `solve`/`prune` relisent toutes les positions du niveau, pas
  seulement le réseau demandé, et `record_at` est linéaire. C'est un cache de
  laboratoire (dizaines à centaines de nœuds), pas 16 384 connecteurs à 20 TPS.

## Fils explicites (P3)

Un fil explicite est une arête de résistance entre deux nœuds d'un même réseau.
Il est créé par commande et stocké dans le registre de niveau, pas dans le NBT
d'un connecteur.

```rust
pub(crate) struct WireRecord {
    pub(crate) network_id: u64,
    pub(crate) a: u64,          // trié : a < b
    pub(crate) b: u64,
    pub(crate) resistance: f64, // finie, 0 < r <= 1_000_000_000 Ω
}
```

| Invariant | Refus |
| --- | --- |
| réseau non nul et déjà enregistré | `network N is not registered` |
| les deux extrémités existent dans ce réseau (0 = masse, toujours valide) | `network N has no node X` |
| paire non ordonnée unique par réseau | `network N already has a wire A-B at R Ω; unwire it first` |
| pas d'auto-fil | `node N cannot be wired to itself` |
| résistance finie et strictement positive | `wire resistance must be finite` / `greater than 0` |
| au plus 4096 fils par réseau | `network N would have 4097 wires; maximum is 4096` |

`WireRecord { a, b }` est normalisé à l'insertion : `wire 7 2 1 10` et
`wire 7 1 2 10` désignent le même fil. Une paire ne peut porter qu'un seul fil
explicite : deux fils en parallèle sur la même paire sont refusés. Pour mettre
deux résistances en parallèle, utiliser deux paires distinctes (par exemple
`1-2` et `1-3`) ou une `connection` implicite sur une autre paire.

### Priorité fil explicite / connexion implicite

`connections` reste la déclaration implicite : une paire déclarée seulement par
un connecteur devient une branche avec la résistance du plus petit id (règle P2).
Si la même paire est aussi un fil explicite :

- **le fil gagne** : la branche utilise sa résistance ;
- la connexion implicite est ignorée, pas additionnée ;
- le solve affiche
  `warning: connection 1-2 is also an explicit wire; the wire resistance is used` ;
- le nombre de branches reste 1 pour cette paire.

Ainsi une paire n'est jamais comptée deux fois, et un fil à 30 Ω sur une paire
déclarée à 10 Ω ne crée pas deux résistances en parallèle.

### Exemple de session

```text
/powergrid wire 7 1 2 10
/powergrid wire 7 2 0 20
/powergrid wires 7
network 7: 2 wire(s)
wire 1-2: 10.0 Ω
wire 2-ground: 20.0 Ω
```

Avec le nœud 1 à 5 V et aucun autre champ, `/powergrid solve 7` donne :

```text
network 7: 2 node(s), 2 branch(es)
node 1 at 0 64 0: 5.0 V
node 2 at 2 64 0: 3.333333333333333 V
branch 1-2 (10.0 Ω): 0.16666666666666669 A, 0.27777777777777785 W
branch 2-ground (20.0 Ω): 0.16666666666666666 A, 0.5555555555555555 W
source node 1 -> ground (5.0 V): -0.16666666666666669 A (delivered 0.16666666666666669 A)
```

Les deux connecteurs peuvent avoir `resistance = 0` et `connections = []` :
toutes les branches viennent des fils.

## Modèle électrique du pont

| Règle | Effet |
| --- | --- |
| `node_id` | nœud unique du réseau ; `0` est réservé à la masse |
| `connections` | chaque paire non ordonnée devient **une** résistance implicite |
| fil explicite | chaque paire non ordonnée devient **une** résistance, prioritaire sur `connections` |
| fil + connexion sur la même paire | le fil gagne, la connexion est ignorée avec un `warning:` ; une seule branche |
| `0` dans `connections` ou dans un fil | résistance du nœud vers la masse (retour de courant) |
| résistance d'une paire implicite | celle du plus petit id de nœud qui déclare la paire ; sinon celle de l'autre extrémité |
| résistance d'un fil | exactement `WireRecord::resistance`, jamais remplacée |
| `voltage != 0` | source de tension idéale du nœud vers la masse |
| `voltage == 0` | **aucune source** sur ce nœud (sinon tout connecteur par défaut court-circuiterait son nœud) |
| voisin absent du réseau | connexion ignorée avec un `warning:` explicite, jamais assimilée à la masse |
| extrémité de fil absente | `solve` refuse le réseau : `wire A-B at R Ω: network N has no node X` |
| connexion du nœud à lui-même | réseau refusé (`node N connects to itself`) |
| fil du nœud à lui-même | refusé à l'insertion (`node N cannot be wired to itself`) |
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
| `/powergrid wire <network> <node_a> <node_b> <resistance>` | 2 | Ajoute un fil explicite entre deux nœuds du réseau |
| `/powergrid unwire <network> <node_a> <node_b>` | 2 | Retire le fil de la paire, dans n'importe quel ordre |
| `/powergrid wires <network>` | 2 | Liste les fils explicites, triés par paire |
| `/powergrid solve <network>` | 2 | Rafraîchit le registre, construit et résout le réseau, affiche nœuds et branches |
| `/powergrid prune` | 2 | Rafraîchit le registre et supprime les enregistrements morts |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. `solve`, `prune`, `wire`, `unwire` et `wires` valident la dimension
d'exécution (une console doit avoir une dimension résoluble), mais le registre
reste un attachment `Holder::Level` : c'est la dimension courante du host, pas un
registre choisi par `execute in`.

`connections` reste réglable avec
`/data merge block <x> <y> <z> {connections:[2L,0L]}` (vanilla) ; c'est la voie
implicite. Les commandes `wire`/`unwire` ne modifient pas le NBT des connecteurs :
elles ajoutent ou retirent un `WireRecord` dans le registre de session. `solve`
ne devine aucune connexion et ne relie pas deux connecteurs voisins par leur
position.

Refus de `wire` / `unwire` / `wires` :

- `network` manquant, nul ou négatif (0 signifie « non assigné ») ;
- réseau inconnu (aucun connecteur enregistré) ;
- nœud inconnu du réseau (0 = masse est accepté) ;
- auto-fil `a == b` ;
- résistance non finie, nulle, négative ou supérieure à 1 GΩ ;
- fil déjà présent sur la paire, ou fil absent à retirer ;
- 4097e fil d'un réseau.

Refus de `solve` :

- `network` manquant, nul ou négatif (0 signifie « non assigné ») ;
- réseau inconnu (aucun connecteur enregistré) ou vide ;
- réseau dont un nœud est dans un chunk non chargé ;
- valeur non finie ou hors bornes dans un enregistrement corrompu ;
- connexion d'un nœud à lui-même ;
- fil dont une extrémité n'est plus enregistrée dans le réseau
  (`wire A-B at R Ω: network N has no node X`) ;
- branche à résistance nulle ou source invalide ;
- réseau sans solution unique.

## Tests

**46 tests unitaires**, dont les 34 tests P2 conservés sans modification :

| Groupe | Nombre | Ce qui est prouvé |
| --- | ---: | --- |
| P0 (NBT, tick, `set`, `info`, FakeHost) | 11 | inchangés |
| Registre P2 | 6 | upsert, déplacement, doublon, déduplication, suppression multi-réseau, refus de valeurs invalides |
| Construction / résolution P2 | 11 | réseaux 2–3 nœuds, diviseur série, division parallèle, réseau vide/inconnu, flottant, non fini, auto-connexion, voisin inconnu, résistance nulle, déterminisme bit-identique |
| Adaptateur host / commande P2 | 6 | tick upsert/retrait, NBT invalide, parsing de `solve`, réseau inconnu, format de rapport, purge d'un block entity étranger |
| Fils explicites | 10 | ajout/retrait, doublon dans les deux ordres, auto-fil, nœud/réseau inconnu, résistance non finie/nulle/négative/trop grande, série, parallèle, priorité sur `connections`, limite 4096, extrémité disparue, déterminisme bit-identique |
| Commandes de fils | 2 | parsing et refus des arguments ; parcours `wire` → `wires` → `unwire` avec feedback, doublon, réseau inconnu et liste vide |

Les tests P3 couvrent explicitement :

- `wire_add_and_remove_round_trip` : la paire est triée, l'ordre inverse la
  retrouve, `unwire` ne touche pas aux connecteurs ;
- `wire_duplicate_pair_is_refused_in_both_orders` : une seule résistance par
  paire ;
- `wire_self_and_unknown_endpoints_are_refused` : auto-fil, nœud absent, réseau
  absent, masse acceptée ;
- `wire_resistance_must_be_positive_and_finite` : `NaN`, `±inf`, `0`, `-0`,
  négatif, `> 1 GΩ` ;
- `series_wires_solve_without_any_connection` : toutes les branches viennent de
  fils, diviseur 10/20 Ω ;
- `parallel_wires_solve_through_explicit_branches` : deux chemins parallèles,
  0,25 A + 0,125 A, 0,375 A délivrés ;
- `an_explicit_wire_supersedes_the_connection_on_the_same_pair` : une branche,
  résistance du fil, warning, pas de double comptage ;
- `wire_limit_is_enforced_per_network` : 4096 fils acceptés, le 4097e refusé ;
- `a_wire_whose_node_disappeared_refuses_the_solve` : erreur `wire`, réseau sans
  nœud mais avec fils, puis `EmptyNetwork` ;
- `wired_solves_are_bit_identical` : deux solves comparés bit à bit ;
- `wire_arguments_parse_and_refuse_bad_values` et
  `wire_commands_add_list_and_remove_a_wire` : parsing et commandes via
  `FakeHost`.

Limite du double de test : `FakeHost` ne fournit pas de `BlockEntityTypeKey`
enregistré, donc un connecteur **valide** simulé est toujours traité comme
étranger par `refresh_registry`. Le chemin « conserver » est couvert par les
tests purs du registre ; le chemin « retirer » est couvert via `FakeHost`. Le
tick, lui, n'a pas besoin du type et est testé de bout en bout sur le registre
du niveau. Les commandes de fils ne rafraîchissent pas les block entities, ce
qui permet de les tester sur un registre pré-rempli.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/powergrid-p3`, SDK copié depuis le spike et jamais poussé dans le Vault.

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 50.80s
Power Grid uses 268 items of the API (2 Part kinds, 1 capability, 66 fields or
variants, 8 hooks, 14 hook arguments, 3 macros, 85 methods, 19 traits, 70
types). Made for 0b14f8a.
```

L'outil signale `AttachmentType` construit champ par champ (attendu : un champ
ajouté dans un futur build cassera la ligne), plus les trois événements de test
déjà signalés par le P0. Les passes hôte et `wasm32-unknown-unknown` sont vertes.

### `cargo test`

```
running 46 tests
...
test result: ok. 46 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

`cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` passent
également sans warning.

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
mkdir -p /work/powergrid-p3
# copier cette arborescence dans /work/powergrid-p3 (sans .horizon, target ni .hmod)
cd /work/powergrid-p3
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
  La sortie réelle de `/powergrid wire`/`solve`, le tick d'un vrai block entity
  et la persistance après redémarrage n'ont pas été exercés dans un monde.
- **Fils non persistés** : `WireRecord` vit dans l'attachment de niveau
  (`codec: None`). Un redémarrage du serveur vide les fils ; les connecteurs, eux,
  reviennent par leur NBT. Un bloc de fil ou un format de sauvegarde dédié reste
  à écrire.
- **Pas de bloc de fil** : aucun item, aucun bloc `powergrid:wire`, aucune
  connexion visuelle entre connecteurs. Les fils n'existent que comme arêtes de
  solveur.
- **Pas de rendu ni d'UI** : aucun câble, aucun voltmètre, aucun ampèremètre,
  aucun écran de réseau. `/powergrid wires` est la seule vue.
- **Pas de `WorldGrid`** : la crate expose `WorldGrid` (fils durables, îlots,
  bornes), mais le pont construit son `Circuit` depuis le registre de
  connecteurs et ses `WireRecord`. Les bornes multiples et la topologie durable
  restent à raccorder.
- **Pas de fil parallèle sur une même paire** : la paire est unique par réseau.
  Deux résistances en parallèle passent par deux paires distinctes.
- **`Holder::Level` est la dimension courante du host** : pas de registre
  adressable par id de dimension, pas de résolution multi-dimension dans une
  même commande.
- **Pas de résolution par tick** : `solve` est une commande explicite ; aucun
  calcul à chaque tick, aucun cache de solution, aucune publication client des
  tensions.
- **Commandes de fils sans refresh** : elles lisent le registre tel que le tick
  l'a laissé. Un connecteur posé dans le même tick peut demander une seconde
  tentative.
- **Doublons de nœud** : dernier tick gagnant, sans arbitrage physique.
- **Chunk non chargé** : un réseau qui traverse un chunk non chargé est refusé
  par `solve`, pas résolu partiellement.
- **0 Ω** : valeur légale du connecteur P0 mais branche invalide pour le
  solveur ; le pont refuse, il ne remplace pas par une petite résistance. Un fil
  explicite, lui, exige strictement `r > 0`.
- **Bornes P0** : 1 MV et 1 GΩ restent des garde-fous de persistance, pas une
  spécification de parité Power Grid. La résistance d'un fil est bornée à 1 GΩ.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- Toute montée de Nightly exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.
