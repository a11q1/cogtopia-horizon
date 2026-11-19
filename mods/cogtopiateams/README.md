# `mods/cogtopiateams` — équipes persistantes (P0)

Projet natif Horizon du workstream **Cogtopia Teams**. Ce P0 remplace la
fonction « équipes » du mod d'origine par une implémentation propre, sans
reprendre ni son code ni ses assets. Il livre **le stockage des équipes, les
invitations et les commandes `/team`**. Il ne contient aucun claim, aucune
protection de chunk, aucune quête, aucun rang, aucune interface et aucun bloc
ou item.

## État honnête

| Brique | État | Détail |
| --- | --- | --- |
| Attachment `cogtopiateams:teams` sur `Holder::Level` | **livré** | `AttachmentType` + codec NBT versionné |
| Modèle `TeamsState` / `Team` | **livré** | noms validés, propriétaire, membres, invitations, horodatage |
| Commandes `/team create\|invite\|join\|leave\|info\|kick\|disband` | **livrées** | niveau 0, permissions portées par l'état |
| Commande opérateur `/team admin disband <name>` | **livrée** | niveau 2, sans joueur (console acceptée) |
| Claims / chunks / protections | **hors P0** | workstream FTB Chunks |
| Quêtes / rangs / alliages / GUI | **hors P0** | aucun modèle ni écran |
| Transfert de propriété | **absent** | le propriétaire doit dissoudre son équipe |
| Validation en jeu / redémarrage réel | **non faite** | aucun client Horizon sur CT 152 |

## Build épinglé

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud CT 152 | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK est extrait dans `.horizon/sdk/` par `cargo horizon-mod` et n'est jamais
versionné dans le Vault.

## Arborescence

```
mods/cogtopiateams/
├── horizon-mod.toml      id = cogtopiateams, version = 0.1.0, side = both
├── Cargo.toml            dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs            modèle, NBT, commandes, tests
├── DESIGN.md             architecture, invariants, limites
└── README.md
```

Le manifeste ne répète pas `namespaces = ["cogtopiateams"]` : l'id possède déjà
son namespace et `cargo-horizon-mod` refuse la répétition. Le namespace effectif
reste `cogtopiateams`.

## Modèle de données

```rust
pub struct TeamsState {
    teams: BTreeMap<String, Team>,        // nom affiché -> équipe
    player_team: BTreeMap<String, String>, // UUID -> nom d'équipe
}

pub struct Team {
    name: String,
    owner_uuid: String,
    members: BTreeSet<String>,   // UUID canoniques, propriétaire inclus
    invites: BTreeSet<String>,   // jetons uuid:… ou name:…
    created_at: i64,
}
```

Les champs sont privés : les constructeurs et le décodeur sont les seuls à
pouvoir écrire l'état, ce qui garde les invariants.

### NBT version 1

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `teams` | `Compound` | nom d'équipe -> compound d'équipe |
| `player_team` | `Compound` | UUID canonique -> nom d'équipe |

Un compound d'équipe contient :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `name` | `String` | nom affiché, identique à la clé dans `teams` |
| `owner_uuid` | `String` | UUID canonique minuscule `8-4-4-4-12` |
| `members` | `List<String>` | UUID canoniques, propriétaire inclus, 1 à 64 |
| `invites` | `List<String>` | jetons triés, 0 à 64 |
| `created_at` | `Long` | game time du niveau à la création, jamais négatif |

`Compound` est un `BTreeMap` et chaque liste est encodée depuis un `BTreeSet` :
l'encodage est trié et déterministe. Les noms, UUID et jetons acceptés sont
ASCII ; l'ordre UTF-16 de Java et l'ordre octet y coïncident.

### Invariants vérifiés

- Nom d'équipe : 1 à 32 caractères, ASCII lettres/chiffres et `_ - . +`.
- Unicité des noms **sans tenir compte de la casse** (`Alpha` interdit `alpha`).
- Un joueur appartient à **une seule** équipe (`player_team` est la source de
  vérité de cette règle).
- Le propriétaire est toujours membre et ne peut être ni exclu ni « leave ».
- 64 membres maximum par équipe, propriétaire inclus.
- 256 équipes maximum.
- 64 invitations en attente maximum par équipe.
- `player_team` et `teams` doivent être **bidirectionnellement cohérents** :
  chaque membre a une entrée qui pointe vers son équipe, et chaque entrée pointe
  vers une équipe qui liste ce membre. Un payload incohérent est refusé.
- Un payload invalide est **signalé**, jamais réparé ni remplacé par le défaut.
  Les commandes refusent alors d'écrire.

### Invitations et noms hors ligne

Le SDK `0b14f8a` ne fournit **aucune résolution de profil pour un joueur hors
ligne** : `player_by_name` ne voit que les joueurs connectés et il n'existe pas
d'équivalent de `GameProfileCache.get(name)`. Le P0 stocke donc deux formes de
jeton dans `invites` :

| Jeton | Quand | Sens |
| --- | --- | --- |
| `uuid:<uuid canonique>` | la cible est connectée, ou la commande reçoit un UUID | invitation liée au compte |
| `name:<nom minuscule>` | la cible est hors ligne et la commande reçoit un nom | invitation liée au **nom**, pas au compte |

Conséquence assumée : une invitation `name:` peut être acceptée par le premier
joueur qui se connecte avec ce nom. C'est la seule option avec l'API disponible.
Inversement, `/team kick` ne peut résoudre que les noms des joueurs connectés ;
pour exclure un membre hors ligne, l'owner utilise l'UUID affiché par
`/team info` (`/team kick <uuid>`). Le message de refus le dit explicitement.

### Portée du holder

L'attachement est posé sur `Holder::Level`. Le SDK ne propose **aucun holder
serveur global** : `Holder::Level` désigne le niveau en place pour le hook. Sur
un monde à une seule dimension, c'est l'état global ; sur un serveur
multi-dimensions, chaque dimension a son propre état. Cette limite est
documentée dans `DESIGN.md` et dans les manques d'API ci-dessous. La corriger
proprement demande un holder `Server`/`Global` côté SDK.

## Commandes

Toutes les commandes sont serveur. Le niveau indiqué est celui de l'usage
Brigadier ; les permissions métier (owner, invitation, membre) sont vérifiées
par l'état.

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/team create <name>` | 0 | Crée l'équipe, le joueur qui exécute en est propriétaire et premier membre |
| `/team invite <player>` | 0 | Propriétaire seulement ; accepte un nom connecté, un nom hors ligne ou un UUID |
| `/team join <name>` | 0 | Rejoint uniquement avec une invitation ; consomme le jeton |
| `/team leave` | 0 | Quitte son équipe ; refusé au propriétaire |
| `/team info` | 0 | Affiche sa propre équipe |
| `/team info <name>` | 0 | Affiche une équipe nommée (recherche insensible à la casse) |
| `/team kick <player>` | 0 | Propriétaire seulement ; nom connecté ou UUID hors ligne |
| `/team disband` | 0 | Propriétaire seulement ; libère tous les membres |
| `/team admin disband <name>` | 2 | Override opérateur, sans joueur, pour une équipe abandonnée |

Refus explicites, avec feedback et sans panic :

- console / command block / fonction sans joueur pour les commandes joueur ;
- nom d'équipe vide, trop long, espace, slash, point-virgule, non-ASCII ;
- équipe inconnue, nom déjà pris (casse ignorée), joueur déjà dans une équipe ;
- invitation absente, invitation déjà utilisée, équipe pleine ;
- kick/disband/invite par un non-propriétaire, kick du propriétaire ;
- cible de kick hors ligne sans UUID, nom de joueur invalide ;
- payload sauvegardé invalide : « cannot read the saved teams: … ».

`/team info` montre le propriétaire et les membres avec leur nom s'ils sont
connectés, l'UUID sinon. La liste des jetons d'invitation n'est visible que par
le propriétaire ; les autres voient seulement leur nombre.

## Tests (16/16)

```
running 16 tests
test tests::an_offline_member_can_be_kicked_by_uuid ... ok
test tests::command_cycle_create_invite_join_leave_kick_disband ... ok
test tests::command_tree_uses_level_zero_and_the_level_two_operator_override ... ok
test tests::commands_refuse_the_wrong_actor_and_console ... ok
test tests::create_records_the_owner_and_refuses_duplicates ... ok
test tests::decode_refuses_invalid_payloads ... ok
test tests::default_encodes_the_documented_empty_schema ... ok
test tests::info_shows_only_the_owner_the_invitation_list ... ok
test tests::invalid_names_and_tokens_are_refused ... ok
test tests::invite_join_and_leave_consume_the_invitation ... ok
test tests::join_requires_an_invitation_and_respects_the_member_limit ... ok
test tests::kick_and_disband_are_owner_only ... ok
test tests::nbt_round_trip_keeps_every_field_and_order ... ok
test tests::order_is_deterministic_for_teams_members_and_tokens ... ok
test tests::player_team_index_is_isolated_and_holder_scoped ... ok
test tests::the_team_limit_is_enforced ... ok

test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Couverture :

| Test | Ce qu'il prouve |
| --- | --- |
| `default_encodes_the_documented_empty_schema` | schéma vide, version 1, deux compounds vides, round-trip |
| `create_records_the_owner_and_refuses_duplicates` | propriétaire/membre/horodatage, doublon de casse, double appartenance |
| `invite_join_and_leave_consume_the_invitation` | invitation UUID, no-op, join, consommation, leave, invitation `name:` hors ligne |
| `join_requires_an_invitation_and_respects_the_member_limit` | refus sans invitation, 64 membres, 65e refusé, invitation conservée |
| `kick_and_disband_are_owner_only` | kick par non-owner, kick de l'owner, outsider, disband, réutilisation du nom |
| `the_team_limit_is_enforced` | 256 équipes, 257e refusée, état inchangé |
| `nbt_round_trip_keeps_every_field_and_order` | égalité après encode/decode, ordre des équipes et des membres, déterminisme |
| `decode_refuses_invalid_payloads` | version, types, clé/nom incohérents, doublon de casse, owner non membre, UUID invalide, jeton invalide, index manquant ou en trop, 65 membres, date négative |
| `player_team_index_is_isolated_and_holder_scoped` | deux équipes disjointes, index par joueur, holder `Level` non visible sur `Player` |
| `invalid_names_and_tokens_are_refused` | noms d'équipe/joueur et jetons invalides |
| `order_is_deterministic_for_teams_members_and_tokens` | ordre trié des équipes, membres et encodage |
| `command_cycle_create_invite_join_leave_kick_disband` | cycle complet par commandes, feedback, état relu |
| `commands_refuse_the_wrong_actor_and_console` | console, non-owner, équipe inconnue, kick hors ligne, nom invalide, admin disband |
| `an_offline_member_can_be_kicked_by_uuid` | kick d'un membre hors ligne par UUID |
| `command_tree_uses_level_zero_and_the_level_two_operator_override` | 8 usages niveau 0 + 1 usage niveau 2 |
| `info_shows_only_the_owner_the_invitation_list` | jetons visibles par l'owner seulement |

`FakeHost` n'a pas d'horloge de niveau. Une couture `#[cfg(test)]` fournit un
game time réglable ; le chemin de production (`LevelRef::game_time`) est compilé
par `cargo horizon-mod check`, qui n'active pas `cfg(test)`.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/cogtopiateams-p0`, SDK copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk`.

### `cargo horizon-mod check`

```
Cogtopia Teams uses 171 items of the API (2 Part kinds, 1 capability, 44 fields
or variants, 4 hooks, 7 hook arguments, 1 macro, 53 methods, 13 traits, 46
types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil signale
quatre constructions champ par champ (`AttachmentCodec`, `AttachmentType`,
`RegisterCommandsEvent`, `RunModCommandEvent`) : une addition de champ dans un
futur build cassera ces lignes, ce qui est attendu.

### `cargo test`

16 tests, 0 échec, 0 ignoré, 0 warning.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/cogtopiateams.hmod
```

### `cargo horizon-mod check target/horizon-mod/cogtopiateams.hmod`

```
cogtopiateams 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

La ligne `bytes, SHA-256` est volontairement omise : le README est embarqué
dans le paquet, donc y inscrire son propre digest créerait une référence
circulaire. La taille et le SHA-256 exacts sont dans
`reports/workstreams/cogtopiateams-p0.md`.

### Paquet final

Contenu : `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
`src/lib.rs`, `uses.json`. Aucun asset. Le paquet ne contient ni `.horizon`,
ni `target`, ni `.hmod`. La taille et le SHA-256 sont dans le rapport, comme
expliqué ci-dessus (le README est lui-même embarqué).

## Manques d'API et limites

1. **Pas de holder serveur global.** `Holder::Level` est le niveau en place ;
   un serveur multi-dimensions aurait un état par dimension. Il manque un
   holder `Server`/`Global` dans `AttachmentType`.
2. **Pas de résolution hors ligne.** Aucun `GameProfile` par nom pour un joueur
   déconnecté : les invitations hors ligne sont liées au nom et le kick hors
   ligne exige l'UUID.
3. **Aucune politique documentée de collision avec `/team` vanilla.** Le P0
   enregistre les usages demandés sous `/team`; la fusion avec l'arbre vanilla
   (`/team join`, `/team leave`) n'a pas pu être exercée en jeu. Si le runtime
   refuse un doublon de littéral, il faudra soit déplacer la racine, soit
   fusionner explicitement avec l'arbre vanilla — décision à prendre après un
   test client.
4. **Pas de transfert de propriété.** Le propriétaire ne peut pas `leave` ;
   il doit dissoudre ou nommer un successeur (non implémenté en P0).
5. **Pas de GUI, pas de sync client.** `sync = false` ; aucun écran de gestion.
6. **Pas de claims ni de quêtes.** Ce sont des workstreams séparés
   (FTB Chunks / FTB Quests) qui dépendront de `cogtopiateams`.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu des commandes, la persistance après **redémarrage du serveur**, le
comportement multi-dimensions et la fusion avec `/team` vanilla n'ont **pas** été
exercés dans un monde réel. `cargo horizon-mod check` valide le paquet et ses
ids, pas le chargement en jeu. Un test de redémarrage est explicitement
impossible sur CT 152 en l'état.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/cogtopiateams-p0
# copier cette arborescence dans /work/cogtopiateams-p0 (sans .horizon, target ni .hmod)
cd /work/cogtopiateams-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/cogtopiateams.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`.
