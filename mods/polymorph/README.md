# `mods/polymorph` — choix de recette persistants par joueur (P0)

Projet natif Horizon du workstream Polymorph. Ce P0 livre **une seule brique
réelle** : l'attachment `polymorph:recipe_choices` sur `Holder::Player`, son
codec NBT validé, et les commandes `/polymorph choose|list|clear`. Il ne
sélectionne encore aucune recette au moment de l'artisanat, n'ouvre aucune
interface et ne remplace pas Polymorph.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Attachment `polymorph:recipe_choices` sur `Holder::Player` | **livré** | `AttachmentType` + `AttachmentCodec`, sauvegardé dans le NBT du joueur |
| NBT versionné et validé | **livré** | `version`, `choices`, `updated_at`, bornes et refus explicites |
| Commandes `/polymorph choose\|list\|clear` | **livrées** | `register_commands` + `run_mod_command`, niveau 0 |
| Stub de commande client | **livré** | `/polymorph-client`, nom distinct pour ne pas masquer `/polymorph` |
| Hook d'artisanat (choisir la recette d'une grille) | **bloqué** | aucune API de crafting-screen / menu vanilla |
| Interface de sélection de recette | **bloquée** | aucune API de widget/écran pour un menu vanilla |
| Détection de conflits et matching de recettes | **bloquée** | aucun hook de résultat d'artisanat ni de choix de recette |
| Registre serveur des choix | **hors P0** | l'état par joueur suffit pour cette brique |

Aucun contournement n'est présenté comme du gameplay : le mod stocke et
affiche un choix réel, mais ne l'applique pas encore à l'établi.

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
mods/polymorph/
├── horizon-mod.toml      id = polymorph, side = both, capabilities = [registries]
├── Cargo.toml            dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs            attachment, NBT, commandes serveur, stub client, tests
├── DESIGN.md             architecture, invariants, blocages amont
└── README.md
```

Le manifeste ne répète pas `namespaces = ["polymorph"]` : `cargo-horizon-mod`
refuse la répétition (`namespace polymorph is listed twice`), car l'id possède
déjà son namespace. Le namespace effectif reste `polymorph`.

## NBT persisté

Schéma `version = 1`, sauvegardé par le moteur avec le NBT du joueur dans
`horizon:attachments` :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `choices` | `Compound` | id d'item de sortie -> id de recette choisie |
| `updated_at` | `Long` | game time du niveau lors du dernier changement ; `0` avant tout choix |

`choices` est un `BTreeMap` encodé en `Compound`, donc trié par ordre UTF-16 de
Java. Tous les ids acceptés sont ASCII minuscules, où l'ordre UTF-16 et l'ordre
octet coïncident : l'encodage est déterministe.

### Invariants

- Un id est un `namespace:path` minuscule valide, de **256 caractères max**.
- Un joueur peut stocker **256 choix max**.
- La sortie doit être un item connu du registre d'items.
- La recette doit appartenir à la table `minecraft:crafting` du serveur quand
  cette table est lisible ; une table vide n'est pas interprétée comme « toutes
  les recettes sont inconnues ».
- Rechoisir la même recette est un no-op : `updated_at` ne bouge pas.
- `clear` d'une sortie absente est un no-op : `updated_at` ne bouge pas.
- Un payload sauvegardé invalide est **signalé**, jamais réparé silencieusement
  ni remplacé par la valeur par défaut. Les commandes refusent alors d'écrire.

### Cycle de vie

1. À la première lecture, l'attachment absent renvoie `RecipeChoices::default()`
   (map vide, `updated_at = 0`) sans écrire dans le joueur.
2. Le premier `choose` ou `clear` effectif écrit la valeur ; le codec produit le
   compound ci-dessus et le moteur le sauvegarde avec le joueur.
3. `copy_on_death = true` : le choix est copié sur le joueur respawné.
4. `sync = false` : P0 n'a pas d'interface client à alimenter. Un futur écran
   devra soit activer `sync`, soit envoyer un payload typé.
5. Au redémarrage, le moteur relit le compound et le codec le revalide. Toute
   entrée invalide fait échouer la lecture avec `AttachmentError::Decode` ; la
   commande affiche un refus explicite.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/polymorph choose <output_id> <recipe_id>` | 0 | Enregistre la recette choisie pour la sortie, pour le joueur qui exécute |
| `/polymorph list` | 0 | Affiche l'en-tête puis une ligne par choix, dans l'ordre trié |
| `/polymorph clear` | 0 | Efface tous les choix du joueur |
| `/polymorph clear <output_id>` | 0 | Efface le choix de cette sortie |

Refus explicites, avec feedback et sans panic :

- console, command block, minecart de command block ou fonction sans joueur :
  « run this as a player; recipe choices are per player » ;
- item de sortie inconnu : « unknown output item … » ;
- recette absente de `minecraft:crafting` : « unknown recipe … » ;
- id vide, mal formé, majuscule, non-ASCII ou trop long : message précis ;
- payload sauvegardé invalide : « cannot read the saved recipe choices: … ».

Les commandes sont ouvertes au niveau 0 : chaque joueur ne peut modifier que
son propre attachment, il n'y a donc pas de portée globale à protéger.

### Stub client

`/polymorph-client` est une commande **client uniquement**. Elle affiche
« recipe choices live on the server; use /polymorph list there ». Le nom est
volontairement différent de `/polymorph` : une commande client du même nom
masquerait l'arbre serveur dans la boîte de chat.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/polymorph-p0`, SDK copié depuis le spike et jamais poussé dans le Vault.

### `cargo horizon-mod check`

```
Polymorph uses 209 items of the API (1 Part kind, 1 capability, 52 fields or
variants, 5 hooks, 8 hook arguments, 1 macro, 67 methods, 15 traits, 59
types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil
signale les constructions champ par champ de `AttachmentCodec`,
`AttachmentType`, `CommandEvent`, `RegisterClientCommandsEvent`,
`RegisterCommandsEvent` et `RunModCommandEvent` : une addition de champ dans un
futur build cassera ces lignes, ce qui est le comportement attendu.

### `cargo test`

```
running 12 tests
...
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Les 12 tests couvrent : schéma vide par défaut, choose/updated_at, ordre
déterministe, clear un/tous, ids invalides, ids surdimensionnés, round-trip
NBT, refus des entrées NBT invalides, isolation de deux joueurs, cycle
choose/list/clear par commande, refus console/item inconnu/recette inconnue,
et le stub client.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/polymorph.hmod
```

### `cargo horizon-mod check target/horizon-mod/polymorph.hmod`

```
polymorph 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

La taille et le SHA-256 exacts du paquet final sont dans
`reports/workstreams/polymorph-p0.md` : le README est lui-même embarqué dans le
paquet, donc y inscrire son propre digest créerait une référence circulaire.

## Reproduire

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/polymorph-p0
# copier cette arborescence dans /work/polymorph-p0 (sans .horizon, target ni .hmod)
cd /work/polymorph-p0
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/polymorph.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.

## Manques d'API pour un vrai Polymorph

Le P0 stocke le choix, mais ne peut pas l'appliquer. Les blocages constatés sur
le SDK `0b14f8a` :

1. **Menu d'établi inaccessible.** `PlayerRef::container_menu` documente
   qu'il « refuse crafting tables, merchants, workstations, lecterns, mounts
   and menus with hidden slots ». Un mod ne peut donc pas lire la grille de
   l'établi ni le menu ouvert pour y placer un choix.
2. **Aucun hook de résultat d'artisanat.** Il n'existe pas d'événement
   `crafting_result` / `recipe_selected` permettant de remplacer la recette
   retenue par `RecipeManager.getRecipeFor` quand plusieurs recettes produisent
   la même sortie. `LevelRef::recipe_for` sait matcher des entrées, mais ne
   laisse pas un mod choisir parmi plusieurs résultats valides, et ne s'insère
   pas dans le calcul du résultat de la grille.
3. **Aucune API d'écran/widget pour un menu vanilla.** `MenuPart` sert aux
   menus possédés par un mod, pas à ajouter un sélecteur à l'établi vanilla.
   Il n'y a ni bouton, ni liste, ni overlay attaché à un menu existant.
4. **Aucun payload « ouvrir le sélecteur ».** L'état est côté serveur ; un
   futur écran client devra recevoir la liste des recettes en conflit et
   renvoyer le choix par un payload typé. Ce canal n'est pas défini dans le P0.
5. **`place_recipe` est client et limité au livre de recettes.** Il place une
   recette connue, il ne résout pas un conflit de sorties.

Ces points recoupent `docs/horizon-api-gaps.md`. La demande amont à ouvrir est :
`mod API: crafting result override / recipe selection hook` (avec le menu
d'établi lisible et un moyen d'afficher un sélecteur).

## Prochaines étapes

1. Ouvrir la demande amont ci-dessus avec ce mod comme repro minimal.
2. Quand le hook existe, lire `polymorph:recipe_choices` dans le calcul du
   résultat et retenir la recette choisie pour la sortie, avec repli vanilla.
3. Ajouter l'écran de sélection seulement après une API d'écran/menu ; activer
   alors `sync = true` ou un payload typé.
4. Valider en jeu : deux recettes pour une même sortie, deux joueurs avec des
   choix différents, redémarrage, mort/respawn, puis `/reload` d'un datapack.

## Non validé ici

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu de `/polymorph`, la persistance après redémarrage et la copie
après mort n'ont **pas** été exercées dans un monde réel. `cargo horizon-mod
check` valide le paquet et ses ids, pas le chargement en jeu. Ces points
restent à faire sur le client de laboratoire avant toute conclusion de
gameplay.
