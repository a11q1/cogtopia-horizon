# `mods/jade` — overlay d'inspection client (P0)

Première brique réelle du port Jade : un overlay **client uniquement** qui lit
la cible sous le réticule et affiche son type, sa position et, pour un bloc, un
résumé du NBT de son block entity. Une commande client `/jade` l'active, le
désactive ou affiche son état.

Le P0 ne contient **ni registre serveur, ni bloc, ni item, ni block entity, ni
mixin, ni asset**. Il ne prétend pas à la parité Jade : pas de thème, pas de
configuration par joueur, pas de plugins de providers, pas d'icônes, pas de
panneau de détail.

## État honnête

| Brique | État | Détail |
| --- | --- | --- |
| Overlay HUD | **livré** | `render_gui_post`, boîte + texte via `DrawContext` |
| Cible sous le réticule | **livrée** | `ClientHost::crosshair_target` |
| Cible bloc : id + position | **livrée** | id depuis `block_state_string`, position entière |
| Cible bloc : résumé NBT | **livré** | `BlockEntityRef::data`, nombre de clés + 4 noms max |
| Cible entité : id réseau + position | **livrée** | `EntityRef::id`, `EntityRef::position` |
| Cible entité : type | **livré avec réserve** | `EntityRef::kind` répond sur le client mais sa doc dit `Side: server` |
| Cible entité : nom | **partiel** | `EntityRef::name` ne rend que le nom custom synchronisé ou le profil joueur |
| `/jade [on\|off\|toggle\|status]` | **livrée** | commande client, aucun paquet serveur |
| Registre serveur / item / mixin / asset | **absent** | hors P0, volontairement |

## Hook et source de la cible

- **Hook de rendu** : `Hooks::render_gui_post`, qui fournit un
  `&mut dyn DrawContext` et un `&mut Corners`. C'est le seul hook HUD qui
  permet de dessiner du texte et un fond.
- `render_frame_pre` et `render_frame_post` ont été inspectés : ils donnent le
  temps de frame et un `ClientHost`, mais **aucun contexte de dessin**. Ils ne
  peuvent pas dessiner l'overlay.
- **Cible** : `ClientHost::crosshair_target() -> Option<CrosshairTarget>`, avec
  les variantes `Block { pos, state, hit }` et `Entity { entity, point }`.
- **Niveau client** : `PlayerRef::level(&dyn Host) -> Option<LevelRef>`, puis
  `BlockEntityRef::data(&dyn Host) -> Option<Compound>` pour le NBT synchronisé.
- **Commande client** : `register_client_commands` + `command`, tous deux
  `Side: client`. `Flow::Cancel` empêche la ligne d'atteindre le serveur.

## Manque d'API

Le seul écart est un **écart de contrat**, pas un symbole absent :

```
EntityRef::kind(&dyn Host) -> Option<EntityTypeKey>
```

La documentation du build épinglé le déclare `Side: server`, et
`CrosshairTarget::Entity` ne porte que `{ entity, point }`, sans type. Pourtant
le client implémente la lecture (`native_entity_kind_key` dans
`horizon-client`) et le backend la sert. Jade l'appelle donc ; si un futur
backend la refuse, l'overlay affiche la ligne exacte :

```
type: n/a (EntityRef::kind returned none)
```

Demande amont : documenter `EntityRef::kind` `Side: both`, ou ajouter le type
résolu à `CrosshairTarget::Entity`. Le NBT de block entity, le hit result, le
texte HUD et les commandes client sont, eux, complets dans ce build.

## Commande

| Usage | Effet |
| --- | --- |
| `/jade` | Bascule l'overlay et affiche le nouvel état |
| `/jade toggle` | Identique à `/jade` |
| `/jade on` | Active (idempotent) |
| `/jade off` | Désactive (idempotent) |
| `/jade status` | Affiche `Jade P0: overlay on\|off` |
| tout autre argument | Refus, usage affiché, état inchangé |

La commande est enregistrée au niveau 0 (une commande client n'a pas de niveau
opérateur). `jadefoo` et les commandes du jeu ne sont pas consommées.

## Rendu

- Overlay actif par défaut ; désactivé, aucun texte ni fond n'est dessiné et
  aucune lecture de cible n'est faite.
- Sans cible, seul le titre `Jade P0` est dessiné (placeholder de vie du P0).
- Bloc : `minecraft:chest @ 10 64 -3`, puis `NBT: 3 keys: Items, ...` si un
  block entity client existe.
- Entité : `entity#42 minecraft:pig "Boaty" @ 1.5 64.0 -3.2`, ou sans nom si
  aucun nom n'est synchronisé.
- Les noms et clés NBT sont nettoyés (caractères de contrôle) et bornés en
  caractères ; aucune valeur NBT n'est parcourue, donc un gros inventaire ne
  coûte rien au rendu.

## Build épinglé

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | native-1, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Côté | `side = "client"` |
| Capacité | `registries` (seule valeur acceptée par le schéma 0.2 ; aucun registre déclaré) |

Le SDK est extrait dans `.horizon/sdk/` par `cargo horizon-mod` et n'est jamais
versionné.

## Tests

13 tests unitaires, dont un avec `mod_api::testing::FakeHost` pour
l'enregistrement des usages `/jade` :

- enregistrement des cinq usages au niveau 0 ;
- bascule `/jade` et message d'état ;
- `on` / `off` idempotents ;
- argument invalide refusé sans changer l'état ;
- `status` ;
- commande étrangère non consommée ;
- overlay désactivé : aucune ligne ;
- format d'une cible bloc avec NBT ;
- format d'une cible entité avec type et nom ;
- type d'entité absent : ligne nommant `EntityRef::kind` ;
- cible absente : seulement `Jade P0` ;
- résumé NBT borné à quatre clés ;
- noms longs ou avec caractères de contrôle nettoyés.

Le `FakeHost` du SDK ne fournit ni `crosshair_target` ni `DrawContext` ; les
chemins de cible et de rendu sont donc couverts par les fonctions pures, et
l'enregistrement de commande par le faux hôte. Ce n'est pas une validation en
jeu.

## Validation sur CT 152

Nœud `cogtopia-horizon-agents` (`root@10.10.10.60`), projet `/work/jade-p0` :

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/jade.hmod
```

Résultats exacts, taille et SHA-256 dans
`reports/workstreams/jade-p0.md`. Le paquet ne contient que
`horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `src/lib.rs` et
`uses.json` : aucun asset.

## Limites

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. Le rendu réel, la position dans le HUD et le
  comportement de `EntityRef::kind` sur un vrai client n'ont pas été exercés.
  `cargo horizon-mod check` valide le paquet et les ids, pas le chargement.
- **Contrat `EntityRef::kind`** : voir la section « Manque d'API ». Le code
  compile et le backend client de ce build implémente la lecture, mais la doc
  ne la garantit pas.
- **Nom d'entité** : sur client, `EntityRef::name` ne rend pas le nom du type ;
  sans nom custom ni profil joueur, seule la ligne type + position s'affiche.
- **NBT résumé, pas complet** : le P0 ne dessine ni valeurs, ni arbre, ni
  SNBT ; seulement le nombre de clés et quatre noms.
