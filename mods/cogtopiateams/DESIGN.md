# `mods/cogtopiateams` — design du P0

Statut au **2026-11-19** : **P0 livré — attachement `cogtopiateams:teams` +
commandes `/team`.** Aucun claim, aucun chunk, aucune quête, aucun rang,
aucune interface, aucun bloc ou item. Le détail du build et des tests est dans
`README.md` et `reports/workstreams/cogtopiateams-p0.md`.

## Objectif et non-objectifs

Objectif P0 : prouver qu'un état d'équipes (nom, propriétaire, membres,
invitations, date de création) peut être créé, validé, sauvegardé, relu et
modifié par des commandes, **sans** dépendre des API de claims ou de quêtes.

Non-objectifs explicites :

- revendiquer des chunks ou protéger des blocs ;
- afficher une interface de gestion ;
- synchroniser l'état aux clients ;
- gérer des rangs, des alliages, des invitations par mail ou des quêtes ;
- convertir des données du mod d'origine ;
- transférer la propriété d'une équipe.

## Pourquoi un attachment de niveau

L'état est **partagé par plusieurs joueurs** : il ne peut pas vivre sur
`Holder::Player`. Le SDK n'offre pas de holder serveur global ; le seul holder
de niveau est `Holder::Level`, qui désigne le niveau en place pour le hook. Le
P0 l'utilise et documente la conséquence : sur un serveur multi-dimensions,
l'état est par dimension.

Un block entity aurait imposé un bloc d'ancre, un chunk chargé et une position
pour une donnée qui n'a aucun rapport avec le monde. Un fichier de configuration
n'aurait pas été sauvegardé avec le monde et n'aurait pas eu de cycle de vie
transactionnel. L'attachment est le contrat prévu par le SDK.

`FakeHost` ne conserve qu'une map unique pour tous les holders ; le test
d'isolation utilise donc deux maps distinctes, une par holder, comme le fait le
moteur.

## Modèle

```rust
pub struct TeamsState {
    teams: BTreeMap<String, Team>,
    player_team: BTreeMap<String, String>,
}

pub struct Team {
    name: String,
    owner_uuid: String,
    members: BTreeSet<String>,
    invites: BTreeSet<String>,
    created_at: i64,
}
```

- `BTreeMap` / `BTreeSet` donnent l'ordre déterministe et l'encodage stable.
- `player_team` est l'index inverse UUID -> équipe. Il porte la règle « une
  équipe par joueur » et rend `team_of(uuid)` O(log n).
- `members` contient des UUID canoniques, propriétaire inclus.
- `invites` contient des jetons `uuid:…` ou `name:…` (voir README).
- `created_at` est un `Long` NBT, game time du niveau, jamais négatif.

### Pourquoi des UUID et pas des noms

Un nom de compte peut changer ; l'UUID est stable. Les membres et
`player_team` sont donc entièrement en UUID. Les noms n'apparaissent que dans
les jetons d'invitation hors ligne, faute d'API de résolution de profil hors
ligne.

### Bornes

| Borne | Valeur | Raison |
| --- | --- | --- |
| Équipes | 256 | payload NBT borné, commande lisible |
| Membres par équipe | 64 | au-delà, une équipe n'est plus gérable à la main |
| Invitations par équipe | 64 | évite un payload d'invitations illimité |
| Longueur d'un nom d'équipe | 32 | tient dans une ligne de chat |
| Longueur d'un nom de joueur | 16 | borne vanilla |

## Flux des commandes

```
/team create <name>
  → source joueur ?                      sinon refus
  → nom valide et unique (casse ignorée) sinon refus
  → joueur sans équipe ?                 sinon refus
  → moins de 256 équipes ?               sinon refus
  → teams[name] = Team { owner, members = {owner}, created_at }
  → player_team[owner] = name
  → save

/team invite <player>
  → source joueur, joueur dans une équipe, owner ?   sinon refus
  → cible = UUID (argument) | joueur connecté | nom hors ligne validé
  → jeton = uuid:<uuid> | name:<nom minuscule>
  → cible déjà membre ?                 refus
  → jeton déjà présent ?                no-op
  → moins de 64 invitations ?           sinon refus
  → invites.insert(jeton) ; save

/team join <name>
  → source joueur, joueur sans équipe ? sinon refus
  → équipe existante (casse ignorée) ?  sinon refus
  → équipe non pleine ?                 sinon refus
  → invitations contient uuid:<uuid> ou name:<nom> ? sinon refus
  → retire le(s) jeton(s), ajoute le membre et player_team ; save

/team leave
  → membre non propriétaire ?           sinon refus
  → retire le membre et player_team ; save

/team kick <player>
  → source joueur, équipe, owner ?      sinon refus
  → cible = UUID | nom connecté        sinon refus explicite (hors ligne)
  → cible membre et non propriétaire ?  sinon refus
  → retire le membre et player_team ; save

/team disband
  → owner ?                             sinon refus
  → retire l'équipe et toutes les entrées player_team ; save
```

`/team info` ne modifie rien. `/team admin disband` saute la vérification
d'owner : le dispatcher a déjà exigé le niveau 2.

## Validation NBT

`TeamsState::decode` ne fait jamais confiance au payload :

1. `version` doit être un `Int` égal à 1.
2. `teams` et `player_team` doivent être des compounds sous les bornes.
3. Chaque clé d'équipe est un nom valide et chaque enregistrement porte le même
   `name`.
4. Les noms sont uniques sans tenir compte de la casse.
5. Chaque UUID est canonique minuscule ; chaque liste est sans doublon.
6. Le propriétaire est membre ; une invitation `uuid:` ne vise pas un membre.
7. Chaque membre a une entrée `player_team` vers son équipe, et chaque entrée
   pointe vers une équipe qui le liste.
8. `created_at` est un `Long` non négatif.

Toute erreur renvoie un message lisible ; le codec la transforme en
`AttachmentError::Decode`. La commande affiche un refus et n'écrit pas.

## Commandes et permissions

Les usages sont enregistrés au niveau 0 ; les permissions métier sont dans
l'état, pas dans Brigadier :

| Action | Qui |
| --- | --- |
| create | tout joueur sans équipe |
| invite | propriétaire de l'équipe |
| join | joueur invité, sans équipe |
| leave | membre non propriétaire |
| info | tout joueur (sa propre équipe ou une équipe nommée) |
| kick | propriétaire, sur un membre non propriétaire |
| disband | propriétaire |
| admin disband | opérateur niveau 2 (console acceptée) |

Ce choix évite de donner le niveau 2 à un owner d'équipe (ce qui serait une
escalade) et garde les commandes joueur accessibles.

## Déterminisme

Les noms d'équipe, UUID et jetons acceptés sont ASCII. `BTreeMap` et
`BTreeSet` trient par octets ; l'ordre UTF-16 de Java coïncide avec l'ordre
octet sur ASCII. Deux encodages du même état sont égaux, et le décodage
conserve l'ordre.

## Tests

16 tests unitaires, dont 5 via `mod_api::testing::FakeHost` (cycle complet,
refus, info, kick hors ligne, enregistrement des usages). Les autres couvrent
le modèle, les bornes, le NBT, l'isolation des holders et le déterminisme.

`FakeHost` n'a pas d'horloge de niveau : une couture `#[cfg(test)]` fournit un
game time réglable. Le chemin de production lit `LevelRef::game_time` et est
compilé par `cargo horizon-mod check`.

## Limites assumées

- **Multi-dimensions** : un état par dimension, faute de holder global.
- **Invitations hors ligne** : liées au nom, pas au compte.
- **Kick hors ligne** : par UUID seulement.
- **Pas de transfert de propriété** : le propriétaire dissout ou garde.
- **Collision `/team` vanilla** : non exercée en jeu ; à vérifier sur un client.
- **Pas de redémarrage réel** : CT 152 n'a pas de client Horizon.
