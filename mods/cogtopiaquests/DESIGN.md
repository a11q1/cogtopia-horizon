# DESIGN — Cogtopia Quests P0

## 1. Objectif et périmètre

Remplacer **la progression de quêtes** de FTB Quests par un état natif
persistant, propre au serveur Horizon, sans copie de code ni d'asset FTB.

Livré :

- un attachment `cogtopiaquests:quests` sur `Holder::Player` ;
- un état `QuestsState` validé (actives, terminées, réclamées, progression) ;
- un catalogue Rust compilé de trois quêtes ;
- cinq commandes `/quest` de niveau 0.

Hors périmètre :

- GUI, livre de quêtes, HUD ;
- convertisseur de données FTB Quests ;
- récompenses en item ou en monnaie ;
- hooks de gameplay automatiques.

## 2. Pourquoi un attachment joueur

Les quêtes sont une donnée **de joueur**, pas de niveau : deux joueurs ont des
progressions différentes, et la donnée doit suivre le joueur qui change de
dimension. `Holder::Player(uuid)` est le seul holder qui exprime cela
directement. `copy_on_death = true` conserve la progression au respawn, comme
`polymorph` conserve les choix de recettes. `sync = false` : P0 n'a pas de
client à alimenter.

Le SDK ne fournit pas de holder serveur global ; ce choix évite aussi le piège
d'un état de niveau dupliqué par dimension.

## 3. Catalogue compilé, état générique

`QuestDef` et `QUEST_TABLE` sont des constantes Rust. Aucun fichier n'est lu :
P0 n'a ni data pack, ni chargeur, ni convertisseur. Les champs sont privés, donc
seul le tableau peut créer une définition, et une cible nulle ou absurde ne
peut pas entrer par accident.

`QuestsState` ne stocke **pas** les cibles : le NBT ne contient que des ids et
des valeurs de progression. La cible est résolue à chaque commande via
`quest_def(id)`. Deux conséquences voulues :

1. Le catalogue peut évoluer sans migrer les sauvegardes ; seules les valeurs
   des quêtes encore définies sont vérifiées contre leur cible.
2. `QuestsState` reste une structure générique et testable : la limite de 256
   actives est prouvable avec des ids synthétiques, sans inventer 256 entrées
   dans le catalogue.

La couche commande est la seule à appliquer « id défini par le catalogue ».
`start`, `set_progress`, `complete` et `claim` valident la syntaxe, les bornes
et la cohérence d'état ; ils ne connaissent pas la table.

## 4. Machine à états

```
(absent) --start--> active --complete--> completed --claim--> claimed
                       |                     |
                       +--- claim refusé ---+
```

- `start` : refuse un id invalide, une cible invalide, un doublon actif, une
  quête déjà terminée et un 257e actif. La progression démarre à `0`.
- `set_progress` : réservé à une quête active, valeur bornée à `0..=cible`.
  Une valeur négative côté commande devient `0` ; une valeur trop grande est
  plafonnée. C'est le hook de laboratoire, pas une récompense de gameplay.
- `complete` : exige une quête active et `progress >= cible`, retire l'id de
  `active`, l'ajoute à `completed` et force la progression à la cible.
- `claim` : exige `completed` et absence de `claimed`. Écrit `claimed` et
  retourne le texte de récompense ; **aucun item n'est créé**.

`completed` et `active` sont disjoints. Un id terminé ne peut pas redémarrer :
P0 ne gère pas les quêtes répétables. `claimed` est toujours un sous-ensemble de
`completed`, ce qui rend impossible une récompense sans complétion.

## 5. Schéma NBT et validation

```text
version   Int
active    List<String>
completed List<String>
claimed   List<String>
progress  Compound<String, Int>
```

Règles de décodage, dans l'ordre :

1. `version` présent, de type `Int`, égal à `1`.
2. `active`, `completed`, `claimed` : listes de chaînes, ids valides, sans
   doublon, bornées (256 / 1024 / 1024).
3. `active` et `completed` disjoints.
4. `claimed` inclus dans `completed`.
5. `progress` : compound d'`Int` non négatifs, ids valides, au plus
   `MAX_ACTIVE + MAX_COMPLETED` entrées.
6. Pour un id du catalogue : valeur `<= cible`, et `= cible` si terminé.
7. `progress` a exactement une entrée par id actif ou terminé, et aucune autre.

Toute erreur retourne un message lisible et devient `AttachmentError::Decode`
dans le codec. Aucune valeur n'est réparée en silence : une sauvegarde
incohérente doit être visible, pas écrasée.

Les ids sont restreints à `[a-z0-9_.-]`, 1 à 64 caractères. C'est plus strict
que « 1 à 64 caractères » mais garantit un encodage déterministe et évite les
ids qui ressemblent à des identifiants namespacés ou à des commandes.

## 6. Commandes et permissions

Toutes les commandes sont de niveau 0, mais elles exigent une source joueur :
la console, un command block et une fonction sans joueur sont refusés. Aucune
commande n'accepte de cible : on ne peut pas modifier la progression d'un autre
joueur. Il n'y a pas de commande opérateur en P0 ; un opérateur qui veut tester
utilise `/execute as <joueur> run quest …` si le dispatcher le permet, ou le
joueur lui-même.

`/quest progress` est ouvert à tous **par choix de workstream** : sans hook de
gameplay, c'est le seul moyen de faire avancer une quête, et le plafonnement
empêche de dépasser la cible. Ce n'est pas une API de triche : `complete` et
`claim` gardent leurs règles.

## 7. Déterminisme et concurrence

`BTreeSet` et `BTreeMap` donnent un ordre stable. Les ids ASCII sont le seul
contenu des clés, donc l'ordre UTF-16 Java et l'ordre octet coïncident. Un même
état produit toujours le même payload.

Chaque commande fait lire-modifier-écrire sur un seul holder joueur, dans le
thread serveur. Le SDK ne signale pas de write concurrent sur un même holder
dans ce modèle d'exécution ; P0 ne fait aucun accès inter-joueur.

## 8. Manques d'API et dettes assumées

| Besoin | État SDK `0b14f8a` | Conséquence P0 |
| --- | --- | --- |
| Événement « poser/utiliser un bloc » avec joueur | absent | `first_steps` et `power_on` ne se valident pas seuls |
| Événement d'équipe inter-mods | absent (attachments privés) | `team_player` ne se valide pas à la création d'équipe |
| Écran / livre de quêtes | absent | pas de GUI, seulement `/quest list` |
| Paiement d'une récompense | hors périmètre | `claim` écrit l'état, n'émet aucun item |
| Format de données FTB Quests | non implémenté | aucun convertisseur, catalogue compilé |

Le pont avec `cogtopiateams` est volontairement absent : le SDK n'expose pas de
lecture typée d'un attachment appartenant à un autre mod. Déclarer une seconde
`AttachmentType` sur la même clé produirait un conflit de type ou de codec.

## 9. Tests

16 tests unitaires, dont 5 passent par `FakeHost` ; l'isolation des holders
est en plus vérifiée avec un store local (`PerHolderStore`) :

- schéma vide et types NBT ;
- cohérence du catalogue (ids uniques, cibles non nulles, textes présents) ;
- démarrage : doublon, quête terminée, id majuscule, cible nulle ;
- bornage de la progression (2/3, 9→3, retour à 0) et refus hors quête active ;
- complétion trop tôt puis à la cible ;
- réclamation avant complétion, réclamation unique ;
- aller-retour NBT avec actif + terminé + réclamé ;
- refus de payloads incohérents (version, types, chevauchement, claimed sans
  completed, progression manquante, hors cible, négative, 257 actifs) ;
- isolation de deux joueurs et absence de fuite sur `Holder::Level` ;
- limite de 256 actives puis réutilisation d'un slot libéré ;
- bornes d'id (vide, 65 caractères, espace, `/`, `:`, cible trop grande) ;
- cycle complet par commandes et relecture de l'attachment ;
- refus console, id inconnu, doublon, complétion trop tôt, argument de mauvais
  type, argument manquant, sous-commande inconnue, aucune écriture sur refus ;
- bornage négatif par `/quest progress` ;
- contenu de `/quest list` (actif, terminé réclamé/non réclamé, disponible) ;
- arbre de commandes : cinq usages, tous niveau 0.

Le code de production n'utilise ni `unwrap`, ni `expect`, ni `panic!`. Les
`expect`/`panic!` sont limités aux fixtures de test.

## 10. Évolution prévue

1. Brancher les hooks de gameplay quand ils existent, sans changer le schéma
   NBT : ils appelleront `set_progress`/`complete` avec la cible du catalogue.
2. Ajouter une récompense réelle derrière `claim`, avec un journal
   d'idempotence (l'état `claimed` est déjà la clé).
3. Écrire un convertisseur FTB Quests séparé, en clean-room, qui produit le
   catalogue compilé ou un format de données natif — pas dans ce crate P0.
4. Ajouter une GUI quand une API d'écran existera ; elle lira le même
   `QuestsState` et n'aura pas à modifier le codec.
