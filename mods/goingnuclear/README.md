# `mods/goingnuclear` — contrôleur de réacteur persistant (P0)

Projet natif Horizon du workstream Going Nuclear. Ce P0 livre **une seule brique
réelle** : le block entity `goingnuclear:reactor_controller`, son NBT versionné
et validé, et la commande serveur `/goingnuclear`. Il ne calcule aucune
cinétique, ne produit ni ne déplace d'énergie, n'émet aucun rayonnement, ne
forme aucun multibloc et ne dessine rien.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc `goingnuclear:reactor_controller` | **livré** | déclaration data `data/goingnuclear/horizon/block/reactor_controller.json` |
| Block entity `goingnuclear:reactor_controller` | **livré** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v1 validé | **livré** | codec strict, bornes, aucun `unwrap` |
| Commande `/goingnuclear info\|set` | **livrée** | `register_commands` + `run_mod_command` |
| Publication client des données | **livrée** | `block_entity_update_tag` (données seulement) |
| Cinétique à six groupes | **hors périmètre** | le cœur existe dans `create-horizon`, pas branché ici |
| Rayonnement, cycle du combustible, dangers | **hors périmètre** | phase ultérieure |
| Multibloc, canaux, barres, turbines | **hors périmètre** | phase ultérieure |
| Rendu, interface, sons | **hors périmètre** | phase ultérieure |

Aucun contournement n'est présenté comme du gameplay : le contrôleur est un
support de données persistantes, pas un réacteur simulé.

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
mods/goingnuclear/
├── horizon-mod.toml          id = goingnuclear, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                block entity, NBT, commande, tests
├── data/goingnuclear/horizon/block/reactor_controller.json
├── assets/goingnuclear/blockstates/reactor_controller.json
├── assets/goingnuclear/models/block/reactor_controller.json   (cube_all, texture iron_block)
├── assets/goingnuclear/models/item/reactor_controller.json
├── assets/goingnuclear/lang/en_us.json
├── README.md
└── .gitignore
```

Le bloc copie `minecraft:iron_block` (dureté 6, résistance 12, outil requis,
`map_color` 29) et réutilise `minecraft:block/iron_block` : aucune texture
propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["goingnuclear:reactor_controller"])` ; le block entity est créé par
le moteur lors du placement du bloc.

## NBT persisté

Schéma `version = 1`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `reactor_id` | `Long` | identifiant local, `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | fini, `0.0..=1_000_000.0` |
| `fuel` | `Double` | fini, `0.0..=1.0` (fraction de combustible) |
| `control_rod` | `Double` | fini, `0.0..=1.0` (`0` = barres retirées, `1` = insérées) |
| `temperature` | `Double` | fini, `0.0..=5_000.0` (degrés Celsius) |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max, vide par défaut |

Le décodage ne panique jamais : chaque champ est testé avant usage, et les
erreurs sont des messages lisibles. `NaN`, `+inf`, `-inf`, une valeur hors
bornes, une version inconnue, un mode inconnu ou un nom trop long produisent un
`Err(String)`. Le zéro négatif est normalisé en zéro positif pour que deux
contenus égaux aient le même encodage.

### Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur à `event.pos` : `reactor_id` dérivé de la position, flux `0.0`,
   combustible `1.0`, barres `1.0` (insérées), température `20.0`, mode
   `SIMPLE`, nom vide. La réponse reste `Changed`, donc le payload est
   sauvegardé.
3. Aux ticks suivants, le payload est **lu et validé** ; la réponse est
   `Unchanged` pour ne pas salir le chunk chaque tick. Aucune cinétique.
4. Si le NBT est invalide (par exemple après un `/data merge block`), il est
   laissé intact : `/goingnuclear info` rapporte l'erreur exacte. Il n'est ni
   réparé silencieusement ni source de panic.
5. `block_entity_update_tag` publie le payload canonique aux clients quand le
   chunk est envoyé ou que le bloc change. Le client le stocke dans sa copie de
   `nbt` ; rien ne le dessine.

L'identifiant `reactor_id` est un marqueur local déterministe (FNV-1a des trois
coordonnées, sans la dimension : deux contrôleurs aux mêmes coordonnées dans
deux dimensions partagent la même valeur). Ce n'est **pas** un lien de
multibloc : aucune structure, aucun réacteur et aucun autre bloc n'est cherché
ou revendiqué en P0.

## Commande

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/goingnuclear info` | 0 | Affiche le NBT stocké sous les pieds du joueur |
| `/goingnuclear info <x> <y> <z>` | 0 | Affiche le NBT stocké aux coordonnées entières, dans la dimension d'exécution (`execute in` respecté) |
| `/goingnuclear set <flux> <fuel> <rod> <temp> [mode]` | 2 (gamemaster) | Écrit les valeurs sur le contrôleur sous les pieds du joueur |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. Sans coordonnées, `info` exige un joueur ; console et command blocks
doivent fournir `<x> <y> <z>`. Les coordonnées sont bornées à `±30_000_000`
avant tout accès au monde. `set` exige toujours un joueur : il n'a pas de forme
avec coordonnées.

`set` valide les quatre nombres et le mode **avant** toute écriture, puis
remplace le payload via `BlockEntityRef::replace_data` (identité et position
conservées, changement synchronisé). Un mode omis conserve le mode stocké ; le
mode est accepté en majuscules ou minuscules sur la commande, puis canonisé en
majuscules dans le NBT. `info` lit `BlockEntityRef::data` et imprime du SNBT :

```
NBT at 10 63 5: {version:1,reactor_id:9223372036854775807L,neutron_flux:321.5d,fuel:0.5d,control_rod:0.25d,temperature:450.0d,mode:"SIMPLE",name:""}
```

Refus explicites, avec feedback et sans panic :

- aucun block entity à la position → « no block entity … place a
  goingnuclear:reactor_controller there » ;
- block entity d'un autre type (vanilla ou autre mod) → « is not
  goingnuclear:reactor_controller » ;
- NBT absent, vide ou invalide → message exact (le vide est signalé comme non
  initialisé, il le sera au tick suivant) ;
- valeur non finie ou hors bornes, mode inconnu, argument manquant → refus ;
- coordonnées hors bornes, coordonnée joueur non finie, argument partiel →
  refus ;
- console/command block sans coordonnées pour `info`, ou pour `set` → refus.

La commande ne crée pas le bloc : il faut d'abord poser un
`goingnuclear:reactor_controller` (par exemple `/give
@a goingnuclear:reactor_controller` puis placement, ou `/setblock`).

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/goingnuclear-p0`, SDK copié depuis le spike et jamais poussé dans le
Vault.

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Les sorties exactes, la taille et le SHA-256 du paquet sont dans
`reports/workstreams/goingnuclear-p0.md` : le README est lui-même embarqué dans
le paquet, donc y inscrire son propre digest créerait une référence circulaire.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p0
# copier cette arborescence dans /work/goingnuclear-p0 (sans .horizon, target ni .hmod)
cd /work/goingnuclear-p0
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.

## Namespace

Le manifeste utilise `id = "goingnuclear"` et **ne répète pas**
`namespaces = ["goingnuclear"]` : `cargo-horizon-mod` refuse la répétition
(`namespace goingnuclear is listed twice`), car l'id possède déjà son
namespace. Le namespace effectif reste `goingnuclear`, et tous les ids
(`goingnuclear:reactor_controller`, type et bloc) sont dans ce namespace.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu de `/goingnuclear`, le rendu du bloc (texture iron_block) et la
persistance après redémarrage du serveur n'ont **pas** été exercés dans un
monde réel. `cargo horizon-mod check` valide le paquet et ses ids, pas le
chargement en jeu. Ces trois points restent à faire sur le client de
laboratoire avant toute conclusion de gameplay.
