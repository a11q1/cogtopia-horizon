# `mods/cogtopiaclaims` — design du P0

Statut au **2026-11-19** : **P0 livré — registre de claims persistant
`cogtopiaclaims:claims` + commandes `/claim`.** Aucune protection de bloc,
aucune GUI, aucune carte, aucun import FTB. Le détail du build et des tests est
dans `README.md` et `reports/workstreams/cogtopiaclaims-p0.md`.

## Objectif et non-objectifs

Objectif P0 : prouver que l'état « quel joueur possède quel chunk, depuis quand,
sous quel nom » peut être écrit, validé, sauvegardé et relu **sans** dépendre
d'un hook de protection absent.

Non-objectifs explicites :

- refuser la casse ou la pose d'un bloc dans un claim ;
- filtrer l'ouverture d'un coffre, d'un fourneau ou d'une porte ;
- limiter une explosion aux blocs hors claim ;
- afficher les frontières des claims (particules, carte, GUI) ;
- importer les données d'un monde FTB Chunks existant ;
- tenir un registre global multi-dimension unique.

## Pourquoi un attachment de niveau

Le claim appartient à une **dimension et un chunk**, pas à un joueur ni à un
bloc. `AttachmentType<ClaimsState>` + `Holder::Level` est le contrat du SDK
pour une donnée de niveau sauvegardée avec le monde. Un block entity aurait
imposé un bloc d'ancre, un chunk chargé et une résolution de position pour une
donnée qui n'a aucun rapport avec un bloc.

`Holder::Level` est le niveau **en place** pour le hook, pas un store global du
serveur : il n'existe pas de holder « serveur » dans le SDK. Chaque dimension
garde donc sa propre map, bornée à 1024 claims. Ce n'est pas un problème de
cohérence parce que **chaque clé porte sa dimension** :

- une commande de joueur prend la dimension du joueur
  (`PlayerRef::dimension`) et la position d'exécution ;
- une commande console ou command block prend la dimension d'exécution
  (`CommandInvocation::dimension`) ;
- un `execute in` console lit donc bien le niveau et la clé de la dimension
  visée.

Cas limite assumé : un joueur qui exécute `/execute in <autre dimension> run
/claim here` utilise la dimension du *joueur* pour la clé, alors que le niveau
en place peut être celui de l'exécution. Ce chemin n'est pas supporté en P0 et
est documenté ; les commandes normales et la console sont cohérentes.

## Modèle de données

```rust
pub struct ClaimsState {
    claims: BTreeMap<String, Claim>, // "dimension:x:z" -> claim
}

pub struct Claim {
    owner_uuid: String,  // UUID canonique
    owner_name: String,  // nom de compte au moment du claim
    team_name: String,   // instantané, vide = claim personnel
    created_at: i64,     // game time du niveau
    name: String,        // libellé optionnel
}
```

- `BTreeMap` donne l'ordre déterministe et un encodage NBT stable.
- Le schéma est versionné (`version = 1`). Un payload d'une autre version est
  refusé, jamais interprété.
- `copy_on_death = false` : ce n'est pas une donnée de joueur.
- `sync = false` : le P0 n'a pas de client à alimenter.

### Clé de chunk

`dimension:x:z`. La dimension contient un `:`, donc le parsing découpe **par la
droite** avec `rsplitn(3, ':')`. Une clé valide est canonique :

- dimension `namespace:path` minuscule (`Identifier::parse_namespaced`), et sa
  forme `to_string()` doit être identique au texte ;
- coordonnées décimales sans `+`, sans zéro de tête, sans `-0` ;
- `|x|` et `|z|` <= 1 875 000 chunks (bordure vanilla de 30 000 000 blocs).

Ces règles sont appliquées à l'écriture **et** au décodage : une clé qui ne
serait pas re-générée à l'identique est refusée, donc deux textes ne peuvent
pas désigner le même chunk.

### Pourquoi un `team_name` vide en P0

La règle de retrait est déjà celle de FTB : propriétaire **ou** membre de
l'équipe du claim (`Claim::can_manage`). Mais `cogtopiateams` stocke ses
équipes dans un `AttachmentType<TeamsState>` privé, sur le même holder de
niveau, et le SDK n'expose aucun accès typé inter-mods. Déclarer une deuxième
`AttachmentType` sur `cogtopiateams:teams` avec un type différent produirait un
`TypeMismatch` ou un doublon de codec : c'est refusé par conception.

Le champ `team_name` est donc un **instantané** prêt pour un pont futur :

1. soit `cogtopiateams` expose un registre d'équipes partagé (module commun,
   crate publique ou attachment lisible) ;
2. soit le SDK ajoute une lecture d'attachment par namespace sans downcast.

Tant que ce pont n'existe pas, `/claim here` écrit `team_name = ""` et la
branche équipe n'est exercée que par les tests de `ClaimsState`. Aucune
permission n'est inventée à partir d'un nom d'équipe fourni par le joueur.

## Flux des commandes

```
/claim here [<name>]
  → source joueur ?                 sinon refus
  → nom de compte lisible ?         sinon refus
  → dimension du joueur + position  → clé canonique
  → libellé valide ?                sinon refus
  → load(holder)                    (payload invalide → refus, aucune écriture)
  → claim_chunk(...)                (doublon/limite → refus, aucune écriture)
  → save(holder)                    (codec → NBT du niveau)
  → feedback
```

`/claim unclaim` suit le même chemin puis applique `can_manage`.
`/claim info` accepte zéro ou deux coordonnées (jamais une seule).
`/claim transfer <player>` exige un argument `player:player` (joueur en ligne,
résolu par le dispatcher) et le propriétaire.
`/claim admin unclaim <x> <z>` vérifie le niveau 2 en plus de l'arbre de
commandes, puis retire sans contrôle de propriétaire.

## Gestion des erreurs

- Aucun `unwrap`, `expect`, `panic!`, `todo!` ou `unreachable!` dans le code de
  production ; les seuls `expect` sont dans `#[cfg(test)]`.
- Le décodage ne teste jamais un champ avant de connaître son type : version,
  `claims` (compound), chaque clé (UTF-16 puis clé canonique), chaque
  enregistrement (UUID, nom, équipe, `created_at`, libellé).
- Un payload invalide n'est ni réparé ni écrasé par un défaut. Les commandes
  échouent avec `AttachmentError::Decode` dans le message.
- Une commande refusée n'écrit rien : `load` puis validation puis `save`.

## Coutures de test

`FakeHost` n'a ni position de joueur ni nom de dimension lisible pendant la
phase `Packages` (les tests unitaires). Deux fonctions ont donc une variante
`#[cfg(test)]` :

- `now(host, player)` : en production, `LevelRef::game_time` du niveau du
  joueur (0 si indisponible) ; en test, une `Cell<i64>` réglable.
- `command_dimension(host, event)` : la branche joueur est la vraie
  (`PlayerRef::dimension`, disponible dans `FakeHost`) ; seule la branche
  console lit une dimension réglable en test.

La position vient de `CommandInvocation::position`, résolue par le dispatcher,
donc aucune couture n'est nécessaire pour les coordonnées.

## Protection future

Quand un hook annulable de casse/pose existera :

1. Lire `ClaimsState` du niveau du joueur (ou du niveau de l'événement).
2. Calculer la clé `dimension:x:z` du bloc visé.
3. Si un claim existe et que l'acteur n'est ni propriétaire ni membre de son
   équipe, annuler l'événement avec un feedback court.
4. Ne jamais charger un chunk ni créer un claim depuis le hook : le registre
   P0 est déjà borné et sauvegardé.

Le même raisonnement vaut pour `block use` (coffres, portes, seaux) et pour un
filtre d'explosion par bloc. Ces trois hooks sont absents du build `0b14f8a`
(voir `docs/horizon-api-gaps.md`).

## Blocages amont

Voir `README.md` § « Manque d'API pour la protection ». Les plus importants :

- aucun hook `block_break` / `block_place` annulable avec joueur, dimension et
  position ;
- aucun hook d'utilisation de bloc ;
- aucun accès partagé aux attachments d'un autre mod (pont équipes).

Tant que ces points ne sont pas résolus, `mods/cogtopiaclaims` est un
**registre de propriété** honnête, pas un remplacement de FTB Chunks. Aucune
phase suivante ne doit être déclarée terminée sans validation en jeu (claim,
redémarrage, deux dimensions, deux joueurs, console).
