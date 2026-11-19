# `mods/polymorph` — design du P0

Statut au **2026-11-19** : **P0 livré — attachement persistant par joueur
`polymorph:recipe_choices` + commandes `/polymorph`.** Aucun hook d'artisanat,
aucun matching de recettes, aucune interface. Le détail du build et des tests
est dans `README.md` et `reports/workstreams/polymorph-p0.md`.

## Objectif et non-objectifs

Objectif P0 : prouver que l'état « quelle recette ce joueur préfère pour cette
sortie » peut être écrit, validé, sauvegardé et relu **sans** dépendre d'une
API d'artisanat absente.

Non-objectifs explicites :

- choisir une recette quand plusieurs recettes produisent la même sortie ;
- intercepter le calcul du résultat d'un établi vanilla ;
- détecter les conflits de recettes d'un pack ;
- dessiner un sélecteur ou l'attacher à un menu vanilla ;
- publier l'état aux clients (pas de GUI en P0) ;
- tenir un registre serveur global des choix.

## Pourquoi un attachment et pas un block entity

Le choix appartient au **joueur**, pas à un bloc ni à une dimension. Le NBT du
joueur est sauvegardé avec sa fiche, suit ses changements de dimension et, avec
`copy_on_death = true`, survit à la mort. Un block entity aurait imposé un bloc
d'ancre, un chargement de chunk et une résolution de position pour une donnée
qui n'a aucun rapport avec le monde.

`AttachmentType<RecipeChoices>` + `Holder::Player(uuid)` est exactement le
contrat du SDK pour cela. `FakeHost` ne conserve qu'une map unique pour tous les
holders ; le jeu en tient une par holder. Le test d'isolation utilise donc deux
maps distinctes, une par joueur, comme le fait le moteur.

## Modèle de données

```rust
pub struct RecipeChoices {
    choices: BTreeMap<String, String>, // output item id -> recipe id
    updated_at: i64,                   // level game time of the last change
}
```

- `BTreeMap` donne l'ordre déterministe et l'encodage stable.
- `updated_at` est un `Long` NBT. Il vaut `0` tant qu'aucun changement n'a eu
  lieu ; il est mis à jour uniquement quand `choose` ou `clear` change
  réellement la map.
- Le schéma est versionné (`version = 1`). Un payload d'une autre version est
  refusé, jamais interprété.
- `copy_on_death = true` exige un codec : c'est le cas.
- `sync = false` : le P0 n'a pas de client à alimenter.

### Bornes

| Borne | Valeur | Raison |
| --- | --- | --- |
| Choix par joueur | 256 | payload NBT borné, commande lisible |
| Longueur d'un id | 256 caractères | ids de recette de datapack restent petits |
| Version | 1 | tout autre entier est refusé |

Les ids sont validés par `Identifier::parse_namespaced` : minuscules ASCII,
`namespace:path`, path autorisant `/`, namespace non vide. Cela exclut les
majuscules, les espaces, les ids non namespacés et les caractères non-ASCII.

## Flux des commandes

```
/polymorph choose <output> <recipe>
  → source joueur ?                sinon refus
  → id canonique + bornes          sinon refus
  → item de sortie connu ?         sinon refus
  → recette dans minecraft:crafting ? sinon refus
  → load(holder)                   (payload invalide → refus, aucune écriture)
  → choices.choose(...)            (même choix → no-op)
  → save(holder)                   (codec → NBT joueur)
  → feedback
```

`list` lit le même payload et imprime l'en-tête puis une ligne par choix, dans
l'ordre du `BTreeMap`. `clear` sans argument vide la map ; avec un argument,
elle refuse un id invalide et ne touche à rien si la sortie est absente.

Le stub client `/polymorph-client` est enregistré par
`register_client_commands` et traité par le hook `command`. Il ne fait
qu'afficher une phrase dans le chat local ; il ne modifie aucun état.

## Gestion des erreurs

- Aucun `unwrap`, `expect`, `panic!`, `todo!` ou `unreachable!` dans le code de
  production ; les seuls `expect` sont dans `#[cfg(test)]`.
- Le décodage ne teste jamais un champ avant de connaître son type : version,
  `choices` (compound), chaque clé (UTF-16 puis id), chaque valeur (string puis
  id), `updated_at` (long).
- Un payload invalide n'est ni réparé ni écrasé par un défaut. Les commandes
  échouent avec `AttachmentError::Decode` dans le message.
- Les erreurs d'écriture sont remontées avec `AttachmentError` en `Debug`.

## Coutures de test

`FakeHost` n'a ni horloge de niveau ni table de recettes. Deux fonctions ont
donc une variante `#[cfg(test)]` :

- `now(host, player)` : en production, `LevelRef::game_time` du niveau du
  joueur (0 si indisponible) ; en test, une `Cell<i64>` réglable.
- `known_recipes(host)` : en production, les ids de
  `recipes_of_type("minecraft:crafting")` (ou `None` si la table est vide) ; en
  test, un `RefCell<Option<BTreeSet<String>>>` réglable.

Le chemin de production est compilé et vérifié par `cargo horizon-mod check`
(qui n'active pas `cfg(test)`). Les tests couvrent la logique pure, les
commandes, l'isolation des joueurs et le stub client.

## Intégration future

Quand l'API d'artisanat existera :

1. Le hook de résultat lira `CHOICES` pour le joueur qui craft, avec la sortie
   comme clé.
2. Si la recette choisie est toujours valide pour la grille, elle sera retenue ;
   sinon repli sur le comportement vanilla, sans supprimer le choix stocké.
3. L'écran de sélection sera un client du même état : soit `sync = true` sur
   l'attachment, soit un payload typé listant les recettes en conflit. Le choix
   reviendra par la commande existante ou un payload de retour.
4. Un registre serveur ne sera nécessaire que si un choix doit être partagé
   entre joueurs ou imposé par un admin ; ce n'est pas le cas du P0.

## Blocages amont

Voir `README.md` § « Manques d'API pour un vrai Polymorph » et
`docs/horizon-api-gaps.md`. Les trois plus importants :

- `PlayerRef::container_menu` refuse les établis ;
- aucun hook de résultat/choix de recette dans le calcul de la grille ;
- aucune API d'écran/widget pour attacher un sélecteur à un menu vanilla.

Tant que ces points ne sont pas résolus, `mods/polymorph` est un **stockage de
préférences** honnête, pas un remplacement de Polymorph. Aucune phase suivante
ne doit être déclarée terminée sans validation en jeu (deux recettes pour une
sortie, deux joueurs, redémarrage, mort/respawn).
