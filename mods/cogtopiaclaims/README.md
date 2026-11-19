# `mods/cogtopiaclaims` — registre de claims persistant (P0)

Projet natif Horizon du workstream **Cogtopia Claims**. Ce P0 livre **une seule
brique réelle** : l'attachment `cogtopiaclaims:claims` sur `Holder::Level`, son
codec NBT validé, et les commandes `/claim`. Il **ne protège encore aucun
bloc** : casser ou poser dans un claim reste autorisé par le jeu. Aucun code ni
asset FTB Chunks n'est utilisé, et il n'y a ni GUI, ni carte, ni bloc, ni item.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Attachment `cogtopiaclaims:claims` sur `Holder::Level` | **livré** | `AttachmentType` + `AttachmentCodec`, sauvegardé avec le niveau |
| NBT versionné et validé | **livré** | `version`, `claims`, bornes et refus explicites |
| `/claim here\|unclaim\|info\|list\|transfer` | **livré** | `register_commands` + `run_mod_command`, niveau 0 |
| `/claim admin unclaim <x> <z>` | **livré** | niveau 2, retrait sans contrôle de propriétaire |
| Protection des blocs (break/place) | **bloqué** | aucun hook de casse/pose de bloc dans ce build |
| Équipe de claim (team) | **partiel** | `team_name` persisté et vérifié, mais aucun pont de lecture avec `cogtopiateams` |
| GUI, carte, rendu des frontières | **hors P0** | aucune API d'écran/carte pour les claims |
| Import de données FTB Chunks | **hors P0** | licence ARR, réimplémentation propre uniquement |

Le mod stocke et affiche donc de vrais claims, mais ne les applique pas encore.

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
mods/cogtopiaclaims/
├── horizon-mod.toml      id = cogtopiaclaims, side = both, capabilities = [registries]
├── Cargo.toml            dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs            état, NBT, commandes serveur
├── src/tests.rs          17 tests unitaires
├── DESIGN.md             architecture, invariants, limites
└── README.md
```

Le manifeste ne répète pas `namespaces = ["cogtopiaclaims"]` :
`cargo-horizon-mod` refuse la répétition (`namespace ... is listed twice`), car
l'id possède déjà son namespace.

## Modèle de données

Schéma `version = 1`, sauvegardé par le moteur avec le niveau dans
`horizon:attachments` :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `claims` | `Compound` | `dimension:x:z` -> enregistrement de claim |

Un enregistrement de claim :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `owner_uuid` | `String` | UUID canonique `8-4-4-4-12` du propriétaire |
| `owner_name` | `String` | nom de compte au moment du claim |
| `team_name` | `String` | instantané d'équipe, vide pour un claim personnel |
| `created_at` | `Long` | game time du niveau à la création |
| `name` | `String` | libellé optionnel, vide si absent |

`claims` est un `BTreeMap` encodé en `Compound`, donc trié par ordre UTF-16 de
Java. Les clés, UUID, noms et libellés acceptés sont ASCII : l'ordre UTF-16 et
l'ordre octet coïncident, l'encodage est déterministe.

### Format de clé

`dimension:x:z`, par exemple `minecraft:overworld:0:-1`. La dimension contient
elle-même un `:` (`minecraft:the_nether`), donc la lecture découpe les deux
coordonnées **par la droite** (`rsplitn(3, ':')`).

Une clé n'est acceptée que si elle est **canonique** :

- dimension `namespace:path` minuscule valide (`Identifier::parse_namespaced`) ;
- `x` et `z` en décimal canonique : pas de `+`, pas de zéros de tête, pas de
  `-0` ;
- coordonnées dans la bordure vanilla : `-1 875 000..=1 875 000` chunks
  (30 000 000 blocs).

Toute autre forme est refusée au décodage comme à l'écriture.

### Bornes et invariants

| Borne | Valeur | Raison |
| --- | --- | --- |
| Claims par niveau | 1024 | payload NBT borné, commande lisible |
| Coordonnée de chunk | ±1 875 000 | bordure du monde vanilla |
| Longueur d'une clé | 128 octets | dimension + deux entiers restent petits |
| Libellé de claim | 32 caractères | `A-Z a-z 0-9 _ - . +` |
| Nom d'équipe | 32 caractères | même règle que `cogtopiateams` |
| Nom de joueur | 16 caractères | limite vanilla |

Invariants :

- **un chunk = un claim** : une deuxième prise renvoie l'owner existant et
  n'écrit rien ;
- un claim n'est retiré que par son propriétaire, par un membre de son équipe
  (si `team_name` est non vide) ou par un opérateur niveau 2 ;
- un transfert n'est possible que par le propriétaire, vers un autre joueur
  **en ligne**, et conserve `created_at` et `name` ;
- un payload sauvegardé invalide est **signalé**, jamais réparé ni écrasé par
  un défaut : les commandes refusent alors d'écrire.

### Cycle de vie

1. À la première lecture, l'attachment absent renvoie `ClaimsState::default()`
   (map vide) **sans écrire** dans le niveau.
2. Le premier claim effectif écrit la valeur ; le codec produit le compound
   ci-dessus et le moteur le sauvegarde avec le niveau.
3. `copy_on_death = false` et `sync = false` : ce n'est pas une donnée de
   joueur et P0 n'a pas de client à alimenter.
4. **Aucune donnée n'est supprimée à la déconnexion** : le mod n'implémente pas
   `player_logged_out` et ne touche jamais aux attachments de joueur.
5. Au redémarrage, le moteur relit le compound et le codec le revalide. Toute
   entrée invalide fait échouer la lecture ; la commande affiche un refus.

### Portée par niveau

`Holder::Level` est le niveau **en place** pour le hook, pas un store global du
serveur. Chaque dimension garde donc sa propre map bornée à 1024 claims, mais
chaque clé porte sa dimension : le payload reste auto-descriptif. En pratique,
une commande de joueur utilise la dimension du joueur ; une commande console
utilise la dimension d'exécution (`execute in`). Voir `DESIGN.md`.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/claim here [<name>]` | 0 | Revendique le chunk de la position d'exécution |
| `/claim unclaim` | 0 | Libère ce chunk (propriétaire ou équipe) |
| `/claim info` | 0 | Décrit le chunk de la position d'exécution |
| `/claim info <x> <z>` | 0 | Décrit le chunk `(x, z)` de ta dimension (celle d'exécution en console) |
| `/claim list` | 0 | Liste les claims du joueur, dans l'ordre des clés |
| `/claim transfer <player>` | 0 | Transfère ce chunk à un joueur en ligne (propriétaire seul) |
| `/claim admin unclaim <x> <z>` | 2 | Retire n'importe quel claim de la dimension d'exécution |

Refus explicites, avec feedback et sans panic :

- console, command block, minecart de command block ou fonction sans joueur :
  « run this as a player; claims belong to players » ;
- chunk déjà pris : « … is already claimed by Alice (uuid) » ;
- retrait par un non-propriétaire : « … belongs to Alice (uuid), not to you » ;
- transfert par un non-propriétaire, vers soi-même, ou chunk non claimé ;
- coordonnées hors bordure, clé non canonique, argument manquant ou du mauvais
  type ;
- `/claim admin …` exécuté sous le niveau 2 : « needs permission level 2 » ;
- payload sauvegardé invalide : « cannot read the saved claims: … ».

Les commandes de joueur sont au niveau 0 : chacune ne peut modifier que ses
propres claims, il n'y a donc pas de portée globale à protéger. Seul
`/claim admin unclaim` est un override opérateur.

### Libellé et équipe

`name` est un libellé libre (un mot) affiché par `info` et `list`.

`team_name` est un **instantané** : le champ est persisté, validé et déjà
utilisé par la règle de retrait (`can_manage`), mais aucune commande P0 ne le
remplit. Lire l'attachment de `cogtopiateams` depuis ce mod demanderait une API
de lecture partagée entre mods, qui n'existe pas dans le SDK ; le pont est
documenté dans `DESIGN.md`. En attendant, tout claim créé par `/claim here` est
personnel (`team_name = ""`).

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/cogtopiaclaims-p0`, SDK copié depuis le spike et jamais poussé dans le
Vault.

### `cargo horizon-mod check`

```
Cogtopia Claims uses 183 items of the API (1 Part kind, 1 capability, 45 fields
or variants, 1 function, 3 hooks, 6 hook arguments, 1 macro, 68 methods,
15 traits, 42 types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil signale
les constructions champ par champ de `AttachmentCodec`, `AttachmentType`,
`RegisterCommandsEvent` et `RunModCommandEvent` : une addition de champ dans un
futur build cassera ces lignes, ce qui est le comportement attendu.

### `cargo test`

```
running 17 tests
...
test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Les 17 tests couvrent : parsing/formatage des clés (dimensions namespacées,
coordonnées négatives), refus des clés non canoniques, claim et doublon,
permissions propriétaire/équipe, limite de 1024, aller-retour NBT et ordre
déterministe, refus des payloads invalides, filtre `list` propriétaire/équipe,
transfert propriétaire seul, cycle de commandes claim/info/unclaim, refus
console, refus d'un chunk déjà pris et d'un retrait par un tiers, ordre de
`list`, transfert par commande, `admin unclaim` niveau 2, arbre de commandes,
et non-écriture d'un défaut à la lecture.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/cogtopiaclaims.hmod
```

### `cargo horizon-mod check target/horizon-mod/cogtopiaclaims.hmod`

Le paquet est reconnu `cogtopiaclaims 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)` et non signé. La taille et le SHA-256 exacts sont consignés dans
`reports/workstreams/cogtopiaclaims-p0.md` : le README est lui-même embarqué
dans le paquet, donc y écrire son propre digest créerait une référence
circulaire.

Le paquet contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs`, `src/tests.rs` et `uses.json` ; `DESIGN.md` et
`.gitignore` ne sont pas embarqués.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/cogtopiaclaims-p0
# copier cette arborescence dans /work/cogtopiaclaims-p0 (sans .horizon, target ni .hmod)
cd /work/cogtopiaclaims-p0
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/cogtopiaclaims.hmod
```

## Manque d'API pour la protection

Le P0 enregistre les claims mais ne peut pas les faire respecter. Le blocage
constaté sur le SDK `0b14f8a` :

1. **Aucun hook de casse de bloc.** Il n'existe pas d'événement
   `block_break` / `block_place` annulable qui donne le joueur, la dimension et
   la position avant que le bloc change. Sans lui, un claim ne peut pas refuser
   l'action.
2. **Aucun hook d'utilisation.** Les coffres, fourneaux, portes et seaux ne
   peuvent pas être filtrés par claim non plus.
3. **Aucun événement d'explosion modifiable par bloc.** Une explosion qui
   touche un claim ne peut pas être limitée à ses blocs.
4. **Aucun accès partagé aux attachments d'un autre mod.** Le pont
   `cogtopiateams` -> `claims` demanderait soit un registre d'équipes commun,
   soit une API de lecture typée inter-mods. Ni l'un ni l'autre n'est exposé.

Demande amont à ouvrir : `mod API: cancellable block break/place hook with
player, dimension and position` (puis `block use` et `explosion block
filter`). Tant que ce hook n'existe pas, `cogtopiaclaims` est un **registre de
propriété honnête**, pas un remplacement de FTB Chunks.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu de `/claim`, la persistance après redémarrage et le comportement
multi-dimension n'ont **pas** été exercés dans un monde réel.
`cargo horizon-mod check` valide le paquet et ses ids, pas le chargement en
jeu. Ces points restent à faire sur le client de laboratoire.
