# Workstream Polymorph P0 — choix de recette persistants par joueur

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/polymorph-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. Aucun hook d'artisanat,
aucune interface, aucun matching de recettes.**

## 1. Résumé

`mods/polymorph` est un projet natif Horizon qui compile, se packe et passe
`cargo horizon-mod check` sur le build épinglé `0b14f8a`. Il contient :

- un attachment `polymorph:recipe_choices` sur `Holder::Player`, avec codec NBT
  versionné et validé ;
- une map déterministe `sortie -> recette` + `updated_at` (game time) ;
- les commandes serveur `/polymorph choose|list|clear`, niveau 0, pour le
  joueur qui exécute ;
- un stub de commande client `/polymorph-client` ;
- 12 tests unitaires, dont 4 via `mod_api::testing::FakeHost`.

Il ne contient **pas** de hook de résultat d'artisanat, de détection de
conflits, de matching de recettes, d'interface de sélection ni de registre
serveur. Ces briques restent bloquées par l'absence d'API de crafting-screen /
menu vanilla ; le README et ce rapport le disent sans ambiguïté.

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
`/work/polymorph-p0/.horizon/sdk` uniquement pour le build. Le Vault ne contient
ni `.horizon`, ni `target`, ni `.hmod`.

## 3. Arborescence livrée

```
mods/polymorph/
├── horizon-mod.toml      id = polymorph, version = 0.1.0, side = both
├── Cargo.toml
├── src/lib.rs            attachment, NBT, commandes, stub client, tests
├── DESIGN.md             architecture, invariants, blocages amont
├── README.md
└── .gitignore
```

Le manifeste porte `capabilities = ["registries"]` et le bloc `[native]`
ci-dessus. Il ne répète pas `namespaces = ["polymorph"]` : avec
`id = "polymorph"`, `cargo-horizon-mod` refuse la répétition
(`namespace polymorph is listed twice`). Le namespace effectif reste
`polymorph`.

Le paquet final contient `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`,
`README.md`, `src/lib.rs` et `uses.json`. `DESIGN.md` et `.gitignore` ne sont
pas embarqués par l'outil.

## 4. Attachment et NBT

Clé déclarée une fois :

```rust
static CHOICES: AttachmentType<RecipeChoices> = AttachmentType {
    namespace: "polymorph",
    name: "recipe_choices",
    default: RecipeChoices::empty,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: true,
    sync: false,
};
```

Schéma `version = 1`, sauvegardé par le moteur dans le NBT du joueur
(`horizon:attachments`) :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `1` ; toute autre valeur est refusée |
| `choices` | `Compound` | id d'item de sortie -> id de recette choisie |
| `updated_at` | `Long` | game time du niveau au dernier changement ; `0` avant tout |

Bornes et invariants :

- 256 choix max par joueur ;
- id `namespace:path` minuscule valide, 256 caractères max ;
- la sortie doit être un item connu du registre ;
- la recette doit être dans `minecraft:crafting` quand la table est lisible ;
  une table vide donne `None` (pas de validation sémantique) au lieu de refuser
  toutes les recettes ;
- rechoisir la même recette et `clear` d'une sortie absente sont des no-op qui
  ne bougent pas `updated_at` ;
- un payload invalide est signalé et laissé intact, jamais réparé ni remplacé
  par le défaut ;
- `copy_on_death = true` conserve le choix au respawn ; `sync = false` car le
  P0 n'a pas de client à alimenter.

`Compound` étant un `BTreeMap`, l'encodage est trié par ordre UTF-16 de Java.
Les ids acceptés sont ASCII minuscules, où l'ordre UTF-16 et l'ordre octet
coïncident : l'ordre est déterministe.

## 5. Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/polymorph choose <output_id> <recipe_id>` | 0 | Enregistre la recette choisie pour la sortie du joueur qui exécute |
| `/polymorph list` | 0 | En-tête + une ligne par choix, ordre trié |
| `/polymorph clear` | 0 | Efface tous les choix du joueur |
| `/polymorph clear <output_id>` | 0 | Efface le choix de cette sortie |

Refus explicites, avec feedback et sans panic : console/command block/fonction
sans joueur, item de sortie inconnu, recette absente de la table crafting, id
vide/mal formé/majuscule/non-ASCII/trop long, payload sauvegardé invalide.

Le stub client `/polymorph-client` (nom distinct pour ne pas masquer l'arbre
serveur) affiche : « recipe choices live on the server; use /polymorph list
there. »

## 6. Tests (12/12)

```
running 12 tests
test tests::clear_removes_one_or_all_choices ... ok
test tests::choose_records_a_choice_and_bumps_updated_at ... ok
test tests::client_stub_is_registered_and_only_takes_its_own_command ... ok
test tests::default_encodes_the_documented_empty_schema ... ok
test tests::invalid_ids_are_refused ... ok
test tests::list_summary_is_deterministic_and_sorted ... ok
test tests::nbt_round_trip_keeps_every_field ... ok
test tests::oversized_ids_are_refused ... ok
test tests::two_player_holders_keep_separate_choices ... ok
test tests::commands_refuse_console_and_unknown_ids ... ok
test tests::player_command_choose_list_clear ... ok
test tests::decode_refuses_invalid_entries ... ok

test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Couverture :

| Test | Ce qu'il prouve |
| --- | --- |
| `default_encodes_the_documented_empty_schema` | défaut vide, version 1, `updated_at = 0`, round-trip |
| `choose_records_a_choice_and_bumps_updated_at` | choose, no-op du même choix, changement de recette |
| `list_summary_is_deterministic_and_sorted` | ordre trié de la map et du compound encodé |
| `clear_removes_one_or_all_choices` | clear un/tous, no-op sans changement d'horodatage |
| `invalid_ids_are_refused` | vide, namespace/path manquant, majuscule, espace, non-ASCII, `:` multiple |
| `oversized_ids_are_refused` | ids de 266 caractères refusés |
| `nbt_round_trip_keeps_every_field` | 3 choix + `updated_at` 123, égalité après encode/decode |
| `decode_refuses_invalid_entries` | version, type `choices`, valeur non-string, clé invalide, recette invalide, 257 entrées, `updated_at` invalide/absent |
| `two_player_holders_keep_separate_choices` | deux joueurs FakeHost, deux maps de holder, choix différents |
| `player_command_choose_list_clear` | cycle complet par commandes, feedback, attachment relu |
| `commands_refuse_console_and_unknown_ids` | console, item inconnu, recette inconnue, id texte invalide, aucune écriture |
| `client_stub_is_registered_and_only_takes_its_own_command` | enregistrement du stub et filtrage de la commande |

`FakeHost` n'a ni horloge de niveau ni table de recettes. Deux coutures
`#[cfg(test)]` fournissent une horloge réglable et un set de recettes réglable ;
le chemin de production (`LevelRef::game_time` et
`recipes_of_type("minecraft:crafting")`) est compilé par
`cargo horizon-mod check`, qui n'active pas `cfg(test)`.

## 7. Validation

### `cargo horizon-mod check`

```
Polymorph uses 209 items of the API (1 Part kind, 1 capability, 52 fields or
variants, 5 hooks, 8 hook arguments, 1 macro, 67 methods, 15 traits, 59
types). Made for 0b14f8a.
```

Les deux passes (hôte et `wasm32-unknown-unknown`) sont vertes. L'outil signale
six constructions champ par champ (`AttachmentCodec`, `AttachmentType`,
`CommandEvent`, `RegisterClientCommandsEvent`, `RegisterCommandsEvent`,
`RunModCommandEvent`) : une addition de champ dans un futur build cassera ces
lignes, ce qui est attendu.

### `cargo test`

12 tests, 0 échec, 0 ignoré.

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

### Paquet final

| Élément | Valeur |
| --- | --- |
| Taille | **23 596 octets** |
| SHA-256 | `92dc70434d7ab4c72a7193b04bff162e0bd01918d416968b1384690c1230b8c1` |
| Contenu | `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `src/lib.rs`, `uses.json` |
| Signature | non signé (`unsigned`) |

## 8. Manques d'API pour un vrai Polymorph

1. **Établi inaccessible.** `PlayerRef::container_menu` refuse explicitement
   « crafting tables, merchants, workstations, lecterns, mounts and menus with
   hidden slots ». Impossible de lire la grille ou le menu de l'établi.
2. **Aucun hook de résultat d'artisanat.** Pas d'événement
   `crafting_result` / `recipe_selected` pour remplacer la recette retenue par
   le calcul de la grille. `LevelRef::recipe_for` matche des entrées mais ne
   choisit pas parmi plusieurs recettes valides et ne s'insère pas dans
   `CraftingMenu`.
3. **Aucune API d'écran/widget pour un menu vanilla.** `MenuPart` concerne les
   menus possédés par un mod, pas l'ajout d'un sélecteur à l'établi vanilla.
4. **Aucun canal « ouvrir le sélecteur ».** L'état est côté serveur ; un futur
   écran devra recevoir les recettes en conflit et renvoyer le choix par un
   payload typé, non défini en P0.
5. **`place_recipe` est client et limité au livre de recettes.** Il ne résout
   pas un conflit de sorties.

Demande amont à ouvrir : `mod API: crafting result override / recipe selection
hook`, avec le menu d'établi lisible et un moyen d'afficher un sélecteur.

## 9. Limites honnêtes

Aucun client Horizon ni `horizon-launcher` n'est installé sur CT 152. La sortie
exacte en jeu de `/polymorph`, la persistance après redémarrage, la copie après
mort/respawn et le comportement avec deux recettes en conflit n'ont **pas** été
exercés dans un monde réel. `cargo horizon-mod check` valide le paquet et ses
ids, pas le chargement en jeu.

## 10. Prochaines étapes

1. Ouvrir la demande amont ci-dessus avec ce mod comme repro minimal.
2. Brancher le choix dans le futur hook de résultat, avec repli vanilla si la
   recette choisie n'est plus valide.
3. Ajouter l'écran seulement après une API d'écran/menu ; activer `sync = true`
   ou un payload typé à ce moment-là.
4. Valider en jeu : deux recettes pour une sortie, deux joueurs, redémarrage,
   mort/respawn, puis `/reload` d'un datapack.
