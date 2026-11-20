# Create — candidat afbe607 + 4206494

État au **20 novembre 2026**. Ce rapport archive le candidat Create, classe ses
114 injections contre le SDK Horizon courant et enregistre le premier build
natif legacy réussi du candidat. **Aucun pin déployé n'a changé.**

## Résultat en une ligne

Le commit `4206494` (rustfmt seul) est archivé, les 114 injections sont
classées sans zone d'ombre, et `afbe607 + 4206494` compile nativement contre
Horizon `9f42064` en 15 min 8 s. Le candidat reste sur le moteur legacy : il
n'est pas migré vers le SDK courant.

## 1. Archive du candidat

| Élément | Valeur |
|---|---|
| Base | `afbe607f5bb7f476f4662005190644b0bd7bccf8` |
| Tête | `420649435f9081a518cc2e911762123be83461d8` |
| Branche | `cogtopia-create-current-20261120` |
| Arbre | `79a7c926d3dcd5d32ed95a77ad8efb2376499432` |
| Patch | `reports/create-candidate-4206494/0001-4206494-format-cross-chunk-contraption-test.patch` |
| SHA-256 du patch | `d78142c7cbdbf958b7a7471fa2329dcaf3e88b59e65e07b0b05a59316271d630` |
| Archive source | SHA-256 `70e139e5e580f8a17aa2cf0f1ca7f486e2e6fcf423c8ce7c1bbb6a21cbc5f5bb` |

Le commit ne touche qu'un fichier, `mixins/create/engine/src/core/contraption/tests.rs`
(7 insertions, 2 suppressions), et ne change aucun comportement. Il corrige
l'unique échec CI public de `afbe607`, qui était du formatage.

Le pin déployé reste `b99cab50ffdccdcc827e54d547b39c81a53efe11`.

## 2. Audit des 114 injections

### Méthode

`tools/audit_create_injections.py` lit `mixins/create/horizon-mixin.toml` et la
surface `surface.json` du SDK, puis vérifie **chaque** remplacement annoncé
contre les identifiants réellement présents (hooks, handles, types,
capacités). Une correspondance absente fait échouer l'outil : aucune catégorie
n'est acceptée par defaut.

- Manifeste : SHA-256 `efd39cc94b6266f4cdae61c752cf08487c1bc992e0ed437d94120178c41ff7a3`
- SDK : build `0b14f8acfd97fa2c750e42795249dcc981178ca4` (2026-11-18), surface
  `72aaa95c202eab29e6ae1de93f8179fc`, 749 hooks et 1 765 handles
- Sorties : `create-injections.md` et `create-injections.json`

### Synthèse

| Catégorie | Injections | Part |
|---|---:|---:|
| API publique directe | 71 | 62,3 % |
| Hook renommé ou scindé | 16 | 14,0 % |
| Remplacement architectural | 16 | 14,0 % |
| Manque moteur | 11 | 9,6 % |

77 modules, 68 injections par hook nommé (58 noms uniques), 46 injections sur
cible interne (40 cibles uniques), 2 bridges. Aucune injection non classée.

### Les 12 noms de hooks disparus

| Ancien nom | Remplacement |
|---|---|
| `block_entity_container` | capacité `horizon:items` |
| `destroy_block` | `break_block`, `remove_block` |
| `frame` | `render_frame_pre`, `render_frame_post` |
| `hud` | `render_gui_post`, `gui_layer_draw` |
| `interaction_key` | `interaction_key_mapping_triggered` |
| `net_from_client` | API de payloads typés, `client_packet` |
| `net_from_server` | API de payloads typés |
| `perform_command` | `run_mod_command` |
| `place_block` | `entity_place`, `on_block_placed_by` |
| `player_tick` | `player_tick_pre`, `player_tick_post` |
| `server_data_loaded` | `data_pack_files`, `datapack_sync`, `add_server_reload_listeners` |
| `tick` | `level_tick_pre/post`, `client_tick_pre/post` |

### Les 11 manques moteur

| Manque | Injection(s) | Conséquence |
|---|---|---|
| Prédiction client du placement | `remote_can_place` | Le Super Glue ne peut pas filtrer le placement avant l'envoi |
| Réaction de bloc prédite | `remote_block_reacts` | La prédiction du dépôt reste côté serveur |
| Utilisation d'item prédite | `remote_use_item_on`, `remote_use_entity` | Le Blaze Burner ne peut pas prédire son interaction |
| Remplacement de bloc par commande | `place_state` | Le réservoir perd son contenu si une commande remplace le bloc |
| Paquet d'invité LAN | `lan_guest_packet` | Le clic de menu d'une contraption n'est pas interceptable côté hôte |
| Streaming de colonnes | `take_resent_column`, `Streaming::replace_remote` | Les scènes de contraption ne peuvent pas remplacer une colonne |
| Collisions transformées | `player_entity_collisions`, `item_entity_collisions` | Joueur et items ne collisionnent pas la géométrie mobile |
| Mouvement d'items sur structure | `tick_items` | Le tapis roulant de contraption ne peut pas déplacer les items |

Ces manques sont désormais regroupés sous trois causes : prédiction client
exacte, streaming de colonnes, et collision/mouvement contre géométrie
transformée. Ils correspondent aux blocages amont déjà connus (#18407, #18408,
#18409) et à la demande « attach a block set to a moving body ».

### Ce que l'audit ne prouve pas

Une correspondance dit qu'un point d'extension existe, pas que le port est
fait. Les 16 remplacements architecturaux (capacités items/fluides, payloads,
contenu, renderer) demandent une réécriture et une validation en jeu. Les
classements de cibles internes sont en confiance moyenne : ils indiquent la
voie, pas une équivalence bit à bit.

## 3. Build natif legacy

```sh
horizon-launcher native-build <worktree>/mixins/create \
  --version nightly-2026-11-13-9f42064 \
  --server-output /tmp/user/0/opencode/create-native-server-4206494 \
  --trust-native-code --profile performance
```

| Élément | Valeur |
|---|---|
| Launcher | 0.2.69 (`386eb8ec…`) |
| Horizon | `9f42064c11efe7ef3e5ed2baad7ddc2a3b36eea0` |
| Mixins | `5a64af938ec86b00d53d16a408aabc0038fb3e57`, transformer 0.6.0 |
| Rust | 1.99.1 |
| Profil | performance |
| Durée | 15 min 8 s (premier build) |
| Digest du mod | `1b58604df70da9a09bcca8c2940488311582186014a371eb1802cfa5ddd3cab6` |

| Sortie | Octets | SHA-256 |
|---|---:|---|
| `horizon-engine` | 131 485 080 | `d86e8b8eadb23bd0b53196fd217ea1b48299bf1bfcda21d486d57ce7d929260c` |
| `horizon-server` | 8 882 712 | `5f779d8d689e7f0fdeea49583e6071f9a031bc537ec1ea6487f3eb66bf98f871` |

Journal condensé : `reports/create-candidate-4206494/launcher-build.log`. Sortie
brute : `/tmp/user/0/opencode/create-native-server-4206494` (éphémère).

### Écart de pin Mixins

`compatibility.json` du candidat nomme `e8cd0aa` (PR #25, 3 novembre). Le
launcher 0.2.69 utilise pour ce Nightly son propre transformer épinglé
`5a64af9` (0.6.0, 5 novembre). Le build a appliqué le même manifeste et
compile ; mais la preuve porte sur `5a64af9`, pas sur `e8cd0aa`. Il faudra
aligner `compatibility.json` ou documenter l'écart avant toute release.

## 4. Tests rejoués sur le candidat

Environnement : Rust 1.99.1 portable du dépôt, `cargo test --locked --workspace`.

| Suite | Tests | Résultat |
|---|---:|---|
| `create-assets` | 24 | 0 échec |
| `create-horizon-core` (engine) | 275 | 0 échec |
| `create-schematics` | 23 | 0 échec |
| **Total** | **322** | **0 échec** |

Passent aussi : `cargo fmt --all -- --check`, `cargo clippy --locked
--workspace --all-targets -- -D warnings`, `python3 -m compileall tools`,
`git diff --check`, `python3 tools/check_distribution.py` (214 textures de
repli et notices vérifiées). Journal :
`reports/create-candidate-4206494/candidate-tests.log`.

## 5. Ce que ça prouve, et ce que ça ne prouve pas

Prouvé :

- le candidat complet compile en moteur serveur natif contre `9f42064` ;
- les 322 tests passent sur la tête exacte archivée ;
- les 114 injections ont une classification vérifiée contre la surface SDK.

Pas prouvé :

- aucune migration vers le SDK courant : le manifeste cible toujours
  `horizon_revision = 9f42064` et 46 injections visent des cibles internes ;
- aucun lancement de ce binaire, aucun monde chargé, aucun test à deux
  clients ; le labo CT137 tourne toujours sur `b99cab5` ;
- aucun remplacement architectural n'est implémenté.

## 6. Suite

1. Aligner le pin Mixins (`e8cd0aa` vs `5a64af9`) dans la documentation du
   candidat.
2. Attaquer le vertical slice `mods/create` sur le SDK courant (Creative
   Motor, Shaft, NBT, RPM/stress, commandes, `.hmod`) en réutilisant les
   remplacements directs de l'audit.
3. Ne promouvoir `4206494` qu'après validation en jeu sur CT137, puis mise à
   jour de `targets.json`.
