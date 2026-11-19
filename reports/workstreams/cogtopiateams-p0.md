# Workstream Cogtopia Teams P0 — équipes persistantes + commandes `/team`

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/cogtopiateams-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. Aucun claim, chunk, quête,
rang ou GUI. Aucun code ni asset du mod d'origine.**

## 1. Résumé

`mods/cogtopiateams` est un projet natif Horizon qui compile, se packe et passe
`cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il remplace la
fonction « équipes » par une implémentation propre :

- un attachment `cogtopiateams:teams` sur `Holder::Level`, avec codec NBT
  versionné et validé ;
- un modèle `TeamsState` / `Team` : propriétaire, membres (UUID), invitations
  (jetons UUID ou nom), date de création, index inverse joueur -> équipe ;
- les commandes serveur `/team create|invite|join|leave|info|kick|disband`
  (niveau 0) et `/team admin disband <name>` (niveau 2) ;
- 16 tests unitaires, dont 5 via `mod_api::testing::FakeHost`.

Il ne contient **pas** de claims de chunks, de protections, de quêtes,
d'alliages, de rangs, de GUI, de blocs ou d'items. Les prochains workstreams
(Claims / Quests) pourront s'appuyer sur ce modèle, mais aucun pont de lecture
inter-mod n'est exposé en P0.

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
`/work/cogtopiateams-p0/.horizon/sdk` uniquement pour le build. Le Vault ne
contient ni `.horizon`, ni `target`, ni `.hmod`.

## 3. Arborescence livrée

```
mods/cogtopiateams/
├── horizon-mod.toml      id = cogtopiateams, version = 0.1.0, side = both
├── Cargo.toml
├── src/lib.rs            modèle, NBT, commandes, tests
├── DESIGN.md             architecture, invariants, limites
├── README.md
└── .gitignore
```

Le manifeste porte `capabilities = ["registries"]` et le bloc `[native]`
ci-dessus. Il ne répète pas `namespaces = ["cogtopiateams"]` : avec
`id = "cogtopiateams"`, `cargo-horizon-mod` refuse la répétition. Le namespace
effectif reste `cogtopiateams`. Aucun asset n'est déclaré.

Le paquet final contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs` et `uses.json`. `DESIGN.md` et `.gitignore` ne sont
pas embarqués par l'outil. Comme `README.md` est embarqué, il ne contient pas
son propre digest : la taille et le SHA-256 sont inscrits ici, pas dans le
paquet.

## 4. Modèle de données

```rust
pub struct TeamsState {
    teams: BTreeMap<String, Team>,         // nom affiché -> équipe
    player_team: BTreeMap<String, String>, // UUID -> nom d'équipe
}

pub struct Team {
    name: String,
    owner_uuid: String,
    members: BTreeSet<String>,   // UUID canoniques, propriétaire inclus
    invites: BTreeSet<String>,   // jetons uuid:… / name:…
    created_at: i64,
}
```

Champs privés, accesseurs en lecture. Seuls `create`, `invite`, `join`,
`leave`, `kick`, `disband`, `force_disband` et le décodeur écrivent l'état.

### NBT version 1

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `teams` | `Compound` | nom d'équipe -> compound d'équipe |
| `player_team` | `Compound` | UUID canonique -> nom d'équipe |

Compound d'équipe :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `name` | `String` | nom affiché, égal à la clé `teams` |
| `owner_uuid` | `String` | UUID canonique minuscule `8-4-4-4-12` |
| `members` | `List<String>` | UUID canoniques, propriétaire inclus, 1..=64 |
| `invites` | `List<String>` | jetons triés, 0..=64 |
| `created_at` | `Long` | game time à la création, jamais négatif |

Bornes et invariants :

- nom d'équipe : 1 à 32 caractères, ASCII lettres/chiffres et `_ - . +` ;
- unicité **insensible à la casse** (`Alpha` interdit `alpha`) ;
- un joueur dans une seule équipe, via l'index `player_team` ;
- propriétaire toujours membre, jamais kickable, ne peut pas `leave` ;
- 64 membres maximum (propriétaire inclus), 256 équipes maximum ;
- 64 invitations en attente maximum ;
- cohérence bidirectionnelle `teams` <-> `player_team` exigée au décodage ;
- UUID canoniques, listes sans doublon, jetons validés ;
- payload invalide signalé, jamais réparé ni remplacé par le défaut ;
- encodage déterministe : `BTreeMap`/`BTreeSet` triés, ASCII donc ordre UTF-16
  Java == ordre octet.

### Invitations hors ligne

Le SDK ne fournit aucune résolution de profil hors ligne : `player_by_name` ne
voit que les joueurs connectés. Le P0 stocke donc :

| Jeton | Sens |
| --- | --- |
| `uuid:<uuid>` | invitation liée au compte (cible connectée ou UUID fourni) |
| `name:<nom minuscule>` | invitation liée au nom (cible hors ligne) |

Une invitation `name:` est acceptée par le premier joueur qui se connecte avec
ce nom. C'est la seule option avec l'API disponible ; c'est documenté dans
`README.md` et `DESIGN.md`. `/team kick` résout un nom connecté ou un UUID ;
pour un membre hors ligne, l'owner utilise l'UUID affiché par `/team info`.

### Portée du holder

`Holder::Level` désigne le niveau en place pour le hook, et le SDK n'expose
aucun holder serveur global. Sur un monde mono-dimension, c'est l'état global ;
sur un serveur multi-dimensions, chaque dimension a son propre état. Cette
limite est le principal manque d'API restant (voir § 8).

## 5. Commandes et permissions

| Usage | Niveau | Permission métier | Effet |
| --- | --- | --- | --- |
| `/team create <name>` | 0 | joueur sans équipe | crée l'équipe, owner = exécutant, premier membre |
| `/team invite <player>` | 0 | owner | invite un nom connecté, un nom hors ligne ou un UUID |
| `/team join <name>` | 0 | invité, sans équipe | consomme l'invitation, ajoute le membre |
| `/team leave` | 0 | membre non owner | retire le membre et son index |
| `/team info` | 0 | joueur | affiche sa propre équipe |
| `/team info <name>` | 0 | joueur | affiche une équipe nommée (casse ignorée) |
| `/team kick <player>` | 0 | owner | exclut un membre non owner (nom connecté ou UUID) |
| `/team disband` | 0 | owner | dissout l'équipe, libère tous les membres |
| `/team admin disband <name>` | 2 | opérateur | override sans joueur, console acceptée |

Refus explicites, avec feedback et sans panic : console/command block/fonction
sans joueur, nom invalide ou déjà pris, joueur déjà dans une équipe, invitation
absente ou déjà consommée, équipe pleine, non-owner, kick de l'owner, cible hors
ligne sans UUID, payload sauvegardé invalide.

`/team info` affiche owner et membres avec leur nom s'ils sont connectés,
l'UUID sinon. Seul l'owner voit la liste des jetons d'invitation ; les autres
voient leur nombre.

## 6. Tests (16/16)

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

| Test | Ce qu'il prouve |
| --- | --- |
| `default_encodes_the_documented_empty_schema` | schéma vide, version 1, compounds vides, round-trip |
| `create_records_the_owner_and_refuses_duplicates` | owner/membre/horodatage, doublon de casse, double appartenance |
| `invite_join_and_leave_consume_the_invitation` | invitation UUID, no-op, join, consommation, leave, jeton `name:` |
| `join_requires_an_invitation_and_respects_the_member_limit` | refus sans invitation, 64 membres, 65e refusé, invitation conservée |
| `kick_and_disband_are_owner_only` | non-owner, kick de l'owner, outsider, disband, réutilisation du nom |
| `the_team_limit_is_enforced` | 256 équipes, 257e refusée, état inchangé |
| `nbt_round_trip_keeps_every_field_and_order` | égalité après decode, ordre des équipes/membres, déterminisme |
| `decode_refuses_invalid_payloads` | version/type, clé-nom, doublon de casse, owner non membre, UUID/jeton, index manquant/en trop, 65 membres, date négative |
| `player_team_index_is_isolated_and_holder_scoped` | deux équipes disjointes, index par joueur, holder `Level` non visible sur `Player` |
| `invalid_names_and_tokens_are_refused` | noms d'équipe/joueur et jetons invalides |
| `order_is_deterministic_for_teams_members_and_tokens` | ordre trié et encodage stable |
| `command_cycle_create_invite_join_leave_kick_disband` | cycle complet par commandes, feedback, état relu |
| `commands_refuse_the_wrong_actor_and_console` | console, non-owner, équipe inconnue, kick hors ligne, nom invalide, admin disband |
| `an_offline_member_can_be_kicked_by_uuid` | kick hors ligne par UUID |
| `command_tree_uses_level_zero_and_the_level_two_operator_override` | 8 usages niveau 0 + 1 usage niveau 2 |
| `info_shows_only_the_owner_the_invitation_list` | jetons visibles par l'owner seulement |

`FakeHost` n'a pas d'horloge de niveau. Une couture `#[cfg(test)]` fournit un
game time réglable ; le chemin de production (`LevelRef::game_time`) est compilé
par `cargo horizon-mod check`, qui n'active pas `cfg(test)`.

## 7. Validation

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
  29667 bytes, SHA-256 a95b7f9d0eafd7e7033fc3b3077b1e5ca118d312ad85939401ae79eefb1db398,
  unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

### Paquet final

| Élément | Valeur |
| --- | --- |
| Taille | **29 667 octets** |
| SHA-256 | `a95b7f9d0eafd7e7033fc3b3077b1e5ca118d312ad85939401ae79eefb1db398` |
| Contenu | `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `src/lib.rs`, `uses.json` |
| Assets | aucun |
| Signature | non signé (`unsigned`) |

## 8. Manques d'API

1. **Holder serveur global absent.** `Holder::Level` est le niveau en place ;
   un serveur multi-dimensions aurait un état par dimension. Il faut un holder
   `Server`/`Global` dans `AttachmentType` pour un état réellement serveur.
2. **Résolution hors ligne absente.** Aucun `GameProfile` par nom pour un
   joueur déconnecté. Les invitations hors ligne sont liées au nom, et le kick
   hors ligne exige l'UUID.
3. **Collision `/team` vanilla non documentée.** Le P0 enregistre les usages
   demandés sous `/team` ; la fusion avec l'arbre vanilla (`/team join`,
   `/team leave`) n'a pas pu être exercée. Si le runtime refuse un doublon de
   littéral, il faudra déplacer la racine ou fusionner explicitement.
4. **Pas de transfert de propriété.** Le propriétaire ne peut pas `leave` ;
   il dissout l'équipe. Un futur `transfer` demanderait une commande et une
   règle de confirmation.
5. **Pas de pont de lecture inter-mod.** `cogtopiaclaims` (workstream voisin)
   ne peut pas lire `cogtopiateams:teams` sans exposer un registre commun ou un
   type partagé. Le P0 garde l'état privé.
6. **Pas de GUI ni de sync client.** `sync = false` ; aucun écran de gestion.

## 9. Limites honnêtes

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu des commandes, la persistance après **redémarrage du serveur**, le
comportement multi-dimensions et la fusion avec `/team` vanilla n'ont **pas** été
exercés dans un monde réel. Un test de redémarrage est explicitement impossible
sur CT 152 en l'état. `cargo horizon-mod check` valide le paquet et ses ids, pas
le chargement en jeu.

## 10. Prochaines étapes

1. Obtenir un holder serveur global (ou un stockage de niveau explicitement
   choisi) pour un état multi-dimensions.
2. Ajouter une API de résolution de profil hors ligne, ou un service de cache
   de noms, pour lier les invitations au compte plutôt qu'au nom.
3. Valider en jeu le cycle complet, deux joueurs, un redémarrage et un monde
   multi-dimensions.
4. Décider de la politique `/team` face à l'arbre vanilla après un test client.
5. Exposer un registre d'équipes en lecture pour les claims et les quêtes.
