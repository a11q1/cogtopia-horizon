# `mods/cogtopiaquests` — progression de quêtes persistante (P0)

Projet natif Horizon du workstream **Cogtopia Quests**. Ce P0 remplace la
partie « progression de quêtes » de FTB Quests par une implémentation propre,
sans reprendre ni son code ni ses assets. Il livre **l'état de progression par
joueur, un catalogue compilé de trois quêtes et les commandes `/quest`**. Il ne
contient **aucune GUI, aucun convertisseur de données, aucun code ni asset
FTB**, et aucune récompense en item.

## État honnête

| Brique | État | Détail |
| --- | --- | --- |
| Attachment `cogtopiaquests:quests` sur `Holder::Player` | **livré** | `AttachmentType` + codec NBT versionné, `copy_on_death = true` |
| Modèle `QuestsState` | **livré** | actives, terminées, réclamées, progression bornée |
| Catalogue `QuestDef` compilé | **livré** | `first_steps`, `team_player`, `power_on` |
| Commandes `/quest list\|start\|progress\|complete\|claim` | **livrées** | niveau 0, joueur uniquement |
| GUI / écran de quêtes | **hors P0** | aucune API de livre ou d'écran côté serveur |
| Convertisseur de données FTB Quests | **hors P0** | aucun format FTB lu, aucun asset importé |
| Récompense en item | **absente** | `claim` enregistre la réclamation et affiche le texte |
| Intégration équipes (`team_player`) | **manuelle** | la quête existe, mais `/team` ne la valide pas automatiquement |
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
mods/cogtopiaquests/
├── horizon-mod.toml      id = cogtopiaquests, version = 0.1.0, side = both
├── Cargo.toml            dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs            modèle, catalogue, NBT, commandes
├── src/tests.rs          16 tests unitaires
├── DESIGN.md             architecture, invariants, limites
└── README.md
```

Le manifeste ne répète pas `namespaces = ["cogtopiaquests"]` : l'id possède
déjà son namespace et `cargo-horizon-mod` refuse la répétition. Le namespace
effectif reste `cogtopiaquests`.

## Modèle de données

```rust
pub struct QuestsState {
    active: BTreeSet<String>,          // commencées, pas terminées
    completed: BTreeSet<String>,       // terminées
    claimed: BTreeSet<String>,         // terminées et réclamées
    progress: BTreeMap<String, u32>,   // id -> progression, 0..=cible
}
```

Les champs sont privés. Les constructeurs (`start`, `set_progress`, `complete`,
`claim`) et le décodeur sont les seuls à pouvoir écrire l'état, ce qui garde les
invariants.

### NBT version 1

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `active` | `List<String>` | ids actifs, triés, 0 à 256 |
| `completed` | `List<String>` | ids terminés, triés, 0 à 1024 |
| `claimed` | `List<String>` | sous-ensemble de `completed`, trié |
| `progress` | `Compound<String -> Int>` | id -> progression, 0 à la cible |

`Compound` est un `BTreeMap` et chaque liste est encodée depuis un `BTreeSet` :
l'encodage est trié et déterministe. Les ids acceptés sont ASCII minuscules,
où l'ordre UTF-16 de Java et l'ordre octet coïncident.

### Invariants vérifiés

- Id de quête : 1 à 64 caractères, `[a-z0-9_.-]` uniquement.
- Cible : 1 à 1 000 000 ; `0` est refusé (sinon « non commencée » et
  « terminée » seraient indiscernables).
- Progression toujours bornée à `0..=cible` ; la commande `/quest progress`
  plafonne les valeurs négatives à `0` et les valeurs trop grandes à la cible.
- `active ∩ completed = ∅` : une quête terminée ne redevient jamais active
  (P0 sans quête répétable).
- `claimed ⊆ completed` : on ne réclame qu'une quête terminée, et une seule
  fois.
- `progress` contient **exactement** une entrée par quête active ou terminée.
- Pour une quête du catalogue terminée, la progression vaut exactement la
  cible.
- 256 quêtes actives maximum, 1024 terminées maximum (bornes de payload).
- Un payload invalide est **signalé** (`AttachmentError::Decode`), jamais
  réparé ni remplacé par le défaut. Les commandes refusent alors d'écrire.

## Catalogue compilé

Aucun fichier de données n'est lu : le catalogue est une constante Rust.

| Id | Titre | Cible | Récompense (texte) |
| --- | --- | --- | --- |
| `first_steps` | First Steps | 1 | 50 Cogs |
| `team_player` | Team Player | 1 | 150 Cogs |
| `power_on` | Power On | 3 | 300 Cogs |

Chaque entrée porte aussi une description affichée par `/quest start`. La
récompense n'est **pas** payée : `/quest claim` écrit l'id dans `claimed` et
affiche le texte avec la mention « payout is not implemented yet ».

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/quest list` | 0 | Affiche actives (progression), terminées (réclamée ou non) et disponibles |
| `/quest start <id>` | 0 | Démarre une quête du catalogue, non terminée, non déjà active |
| `/quest progress <id> <n>` | 0 | Fixe la progression d'une quête active, bornée à `0..=cible` |
| `/quest complete <id>` | 0 | Termine une quête active dont la progression atteint la cible |
| `/quest claim <id>` | 0 | Réclame une quête terminée, une seule fois |

`/quest progress` est volontairement ouvert au niveau 0 : c'est le point
d'entrée de laboratoire pour tester la progression sans hook de gameplay. Il
n'écrit que sur une quête **active** et ne peut pas dépasser la cible.

Refus explicites, avec feedback et sans panic :

- console, command block, minecart de command block ou fonction sans joueur :
  « run this as a player; quest progress is per player » ;
- id inconnu du catalogue : « unknown quest …; /quest list shows the catalogue » ;
- démarrage en double : « … is already active » ;
- redémarrage d'une quête terminée : « … is already completed; it cannot be
  restarted » ;
- progression sur une quête non commencée : « … is not active; start it with
  /quest start … » ;
- complétion trop tôt : « … needs N progress, you have M » ;
- réclamation avant complétion : « … is not completed; finish it before
  claiming » ;
- réclamation en double : « … is already claimed » ;
- argument manquant ou du mauvais type ;
- payload sauvegardé invalide : « cannot read the saved quests: … ».

## Tests (16/16)

Les tests couvrent : schéma vide, cohérence du catalogue, démarrage (doublon,
quête terminée, id/target invalides), bornage de la progression, complétion,
réclamation unique, aller-retour NBT, payloads incohérents, isolation entre
joueurs, limite de 256 actives, bornes d'id, cycle complet par commandes,
refus console/id inconnu/ordre incorrect, bornage négatif par commande, rendu
de `/quest list`, et enregistrement des cinq usages niveau 0.

`FakeHost` fournit les joueurs et l'horloge des commandes. L'isolation entre
joueurs utilise un `PerHolderStore` local (une map par holder), comme
`polymorph` et `cogtopiaclaims` : le `FakeHost` répond volontairement tous les
holders depuis une seule map.

## Ce que P0 n'est pas

- Pas de GUI, pas de livre de quêtes, pas de HUD.
- Pas de convertisseur de données FTB Quests, pas de lecture de snbt/chapitre.
- Pas de récompense en item, pas de monnaie payée.
- Pas de hook automatique : poser un bloc, utiliser un connecteur ou rejoindre
  une équipe ne valide pas `first_steps`, `power_on` ou `team_player` tout seul.
  Les commandes sont le seul chemin de progression en P0.
- Pas de validation en jeu : `cargo horizon-mod check` valide le paquet, pas le
  chargement dans un monde réel.

## Prochaines étapes

1. Ajouter les hooks de gameplay (pose/utilisation de bloc, événement équipe)
   quand les API correspondantes existent, et valider les quêtes sans commande.
2. Brancher une récompense réelle (éco Cogtopia ou item) sur `claim`.
3. Exposer une GUI quand une API d'écran serveur/client sera disponible.
4. Écrire le convertisseur de données FTB Quests séparément, en clean-room.
