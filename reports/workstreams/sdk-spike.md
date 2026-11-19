# Workstream K1 — Spike SDK Horizon (Sable)

Date : 2026-11-18
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`, 8 cœurs, 24 Gio)
Statut : **spike terminé, toolchain prouvée, parité Sable non atteignable en l'état.**
Aucune affirmation de physique : le mod livré ne simule rien.

## Résumé

Le SDK courant compile, packe et valide un vrai mod natif contenant à la fois du
code (commande serveur) et du contenu data (`sable:subworld_anchor`). Les hooks
de tick serveur, les attachements persistants et les paquets réseau typés
existent. En revanche, trois briques nécessaires à Sable manquent au niveau API :
**spawn programmatique d'une entité déclarée**, **colliders composés / joints /
CCD**, et **accès à la transformation client / interpolation des entités
custom**. Le renderer custom, lui, existe.

## 1. Build exact et SDK

### Outil

`cargo-horizon-mod` installé depuis `https://github.com/horizon-rust/horizon` :

```
Installed package `cargo-horizon-mod v0.1.0 (https://github.com/horizon-rust/horizon#413ef02f)`
```

- commit outil : `413ef02fddfac06ece3d318e88f0764fbd7d268c` (2026-11-18 21:35 UTC)
- installation : `cargo install --locked --git ... cargo-horizon-mod`, 8 min 00 s
  de compilation release sur 8 cœurs.
- `cargo horizon-mod --version` n'existe pas : l'outil répond par son usage
  global. C'est une lacune d'outillage à signaler, pas un échec.
- `cargo horizon-mod new --help` fait la même chose : il exige un chemin et
  affiche l'usage global.

### Build Horizon épinglé

Résolu par `cargo horizon-mod new` depuis le canal Nightly, puis figé dans
`horizon-mod.toml` :

| Élément | Valeur |
| --- | --- |
| Nom Nightly | `nightly-2026-11-18-0b14f8a` |
| Commit complet | `0b14f8acfd97fa2c750e42795249dcc981178ca4` |
| Date du build | 2026-11-18 |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6 |
| API de contenu | 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Toolchain Rust épinglée par le SDK | 1.99.1 |
| Toolchain du nœud (hôte) | 1.100.0 |

Le SDK est extrait dans `.horizon/sdk/` (jamais versionné, jamais copié dans le
Vault). `sdk.json` confirme le commit, la date, le format et les hashes des
artefacts.

### Crates du SDK (`0.1.0` chacune)

| Crate | Rôle |
| --- | --- |
| `horizon-mod-api` (lib `mod_api`) | hooks, hosts, handles, Parts — le seul crate dont un mod dépend |
| `horizon-mod-vocab` (lib `mod_vocab`) | vocabulaire, contrats d'hôte, tables de dispatch ; ré-exporté par `mod_api` |
| `horizon-mod-runtime` | stockage indépendant du moteur, index d'attachements, tables de slots de registre |
| `horizon-core` | fondations de simulation (NBT, géométrie, hashCode Java, etc.) |
| `horizon-mod-api-macros` | `#[horizon_mod]`, `#[horizon_part]`, dérive `Wire` |
| `horizon-mod-point-shape` | forme d'un point d'injection, partagée par `#[point]` et le générateur |

Surface exportée par `surface.json` pour ce build : **749 hooks**, **1 765
handles**, **215 traits**, **1 647 types**, **63 fonctions libres**, **6 Parts**,
**12 capabilities**. Les 729 fichiers `crates/horizon-mod-vocab/src/hooks/*.rs`
déclarent ces hooks (certains fichiers en déclarent deux).

## 2. Projet et commandes

### Arborescence livrée

```
sable-spike/
├── horizon-mod.toml          id = sable_spike, side = both, capabilities = ["registries"]
│                             namespaces = ["sable"]  (revendication de spike, voir plus bas)
│                             [native] game = "26.3", horizon = 0b14f8a…, mixins = e59da90…
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                /sable-spike + enregistrement de la commande
├── data/sable/horizon/block/subworld_anchor.json
├── assets/sable/blockstates/subworld_anchor.json
├── assets/sable/models/block/subworld_anchor.json      (parent cube_all, texture obsidian)
├── assets/sable/models/item/subworld_anchor.json
├── assets/sable/lang/en_us.json
└── .gitignore
```

Le bloc copie `minecraft:iron_block` (dureté 6, résistance 12, outil requis,
`map_color` 29) et réutilise la texture vanilla `minecraft:block/obsidian` :
aucune texture propre, donc aucun asset à licencier.

Le mod est **natif + data dans un seul `.hmod`** : c'est supporté. Le paquet
contient bien `data/` et `assets/` à côté de `src/` et `Cargo.toml`.

### Commandes qui ont marché

```sh
cargo horizon-mod new sable-spike --template native
# Created sable-spike (native mod id sable_spike)
# SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4)

cargo horizon-mod check                    # hôte + wasm
cargo horizon-mod check --uses             # table d'usage complète
cargo horizon-mod build                    # paquet natif
cargo horizon-mod check target/horizon-mod/sable_spike.hmod
cargo horizon-mod fits
```

### Commandes qui ont échoué (et pourquoi)

```sh
cargo horizon-mod build --wasm
# error: /work/sdk-spike/sable-spike: native mod in wasm group
```

Un projet `[native]` ne peut pas être construit en wasm : il faut un second
projet avec `--template wasm` (même source possible, manifeste et
`[package.metadata.horizon] sdk` différents). Ce n'est pas un bug, mais cela
signifie **deux artefacts** si l'on veut les deux cibles.

## 3. Validation

### `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 37.02s
Sable Spike uses 82 items of the API (1 Part kind, 1 capability, 13 fields or
variants, 3 hooks, 4 hook arguments, 1 macro, 22 methods, 9 traits, 28 types).
Made for 0b14f8a.
```

Les deux passes (`x86_64-unknown-linux-gnu` et `wasm32-unknown-unknown`) sont
vertes. `check --uses` liste les 82 symboles avec leur ligne source ; c'est une
table d'usage indicative (elle infère des accès « through », par exemple
`PlayerRef::dimension`).

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/sable_spike.hmod
```

Contenu du paquet (zip plat, 7 873 octets) :

```
     579  horizon-mod.toml
   8 836  Cargo.lock
     415  Cargo.toml
      75  assets/sable/blockstates/subworld_anchor.json
      55  assets/sable/lang/en_us.json
      96  assets/sable/models/block/subworld_anchor.json
      46  assets/sable/models/item/subworld_anchor.json
     182  data/sable/horizon/block/subworld_anchor.json
   2 252  src/lib.rs
  12 378  uses.json
```

`uses.json` est la table d'usage scannée contre la surface du build : elle rend
le paquet « fait pour 0b14f8a » et permet à `fits` de répondre.

### `cargo horizon-mod check` sur le paquet

```
sable_spike 0.1.0 (native-mod, format native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0, for 26.3)
  7873 bytes, SHA-256 c0824c1a692169e4a7e03f81189ca03ac8efe4ab1b3cd1c6a3264b9f8e2afa92, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

### `cargo horizon-mod fits`

```
Sable Spike:
0b14f8a  made for
```

« Cannot tell » n'apparaît pas : le mod n'utilise ni table `[native.*]` imbriquée
ni interne de jeu, donc il est jugeable et tient sur le Nightly courant.

### Ce qui n'a pas pu être validé

Aucun client Horizon ni `horizon-launcher` sur CT 152. Donc :

- la sortie exacte de `/sable-spike` en jeu,
- le rendu du bloc `sable:subworld_anchor`,
- le chemin `/summon` d'une entité générale,

n'ont **pas** été exercés dans un jeu. Le `check` de paquet ne valide pas les
identifiants de template : un test négatif avec
`"template": "minecraft:not_a_block"` passe `check` **et** `build` sans erreur,
pour un mod natif comme pour un mod de contenu. Les erreurs de data ne
apparaissent qu'au chargement, dans le log du jeu. C'est une limite du packer à
documenter, pas une preuve que le bloc est correct.

## 4. Recherche `cargo horizon-mod hooks` (résultats utiles)

Les recherches demandées ont été lancées telles quelles. L'outil cherche dans le
nom, la description et les équivalents NeoForge/Fabric/Paper, donc il renvoie
beaucoup de bruit ; voici les identifiants pertinents, avec leur signature
générée exacte.

| Recherche | Hooks retenus |
| --- | --- |
| entity spawn | `hook:entity_join_level`, `hook:entity_constructing`, `hook:mob_spawned`, `hook:finalize_spawn` |
| entity despawn | `hook:entity_leave_level`, `hook:item_despawn` |
| entity tick | `hook:entity_tick_pre`, `hook:entity_tick_post`, `hook:general_entity_tick`, `hook:block_entity_tick` |
| level/world tick | `hook:level_tick_pre`, `hook:level_tick_post`, `hook:server_tick` |
| block placement | `hook:entity_place`, `hook:on_block_placed_by`, `hook:state_for_placement` |
| player join | `hook:player_logged_in`, `hook:player_client_loaded_world`, `hook:datapack_sync` |
| command | `hook:register_commands`, `hook:run_mod_command`, `hook:player_command`, `hook:command` (client) |
| collision | `hook:entity_move`, `hook:entity_size`, `hook:bounce_restitution`, `hook:block_path_type` |
| render | `hook:register_entity_renderers`, `hook:render_frame_pre/post`, `hook:render_living_pre/post`, `hook:block_entity_submit` |
| client interpolation | **aucun hook d'interpolation** ; seulement `hook:entity_entering_section`, `hook:register_json_animation_types`, `hook:render_frame_*` |

Signatures générées (fichier
`target/debug/build/horizon-mod-vocab/*/out/mod_api_generated.rs`) :

```rust
fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>);
fn level_tick_pre(&self, host: HostSide, event: &mut LevelTickPreEvent);
fn level_tick_post(&self, host: HostSide, event: &mut LevelTickPostEvent);
fn entity_tick_pre(&self, host: &mut dyn ServerHost, event: &mut EntityTickPreEvent<'_>) -> Flow;
fn entity_tick_post(&self, host: &mut dyn ServerHost, event: &mut EntityTickPostEvent<'_>);
fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow;
fn entity_leave_level(&self, host: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>);
fn entity_move(&self, context: &dyn LoopContext, event: &mut EntityMoveEvent<'_>) -> Flow;
fn entity_size(&self, host: &dyn Host, event: &mut EntitySizeEvent<'_>);
fn register_commands(&self, host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>);
fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow;
fn register_entity_renderers(&self, context: &RegistrationContext, event: &mut RegisterEntityRenderersEvent<'_>);
```

Champs d'événement utiles :

```rust
struct LevelTickPreEvent { level: LevelRef }
struct ServerTickEvent<'_> { context: &LifecycleContext, phase: ServerTickPhase }
enum ServerTickPhase { ServerTickStart, ServerTickEnd }
struct EntityMoveEvent<'_> { entity: u32, kind: &str, cause: MoveCause,
                             delta: &mut [f64; 3], cancelled: bool }
struct EntitySizeEvent<'_> { entity: EntityRef, pose: Pose, old_size: [f32; 3],
                             size: &mut [f32; 3] }
struct EntityJoinLevelEvent<'_> { dimension: &str, entity: u32, kind: &str,
                                  pos: [f64; 3], loaded_from_disk: bool, cancelled: bool }
struct GeneralEntityTickEvent<'_> { kind: &str, entity: EntityRef }
```

## 5. Tableau des six besoins Sable

| Besoin | Verdict | Preuve / symbole exact |
| --- | --- | --- |
| **(a) Spawn d'une entité/corps custom** | **Partiel** | Déclaration : `Registrar::declare_general_entity(&mut self, &str, GeneralEntityCategory, f64, f64, GeneralSavePolicy, bool, i32, i32, u16, &[&str]) -> Result<(), GeneralEntityRegistrationError>`. Comportement : `Registrar::entity_part(&str, P)` + `EntityPart::general_entity_tick(&self, &mut dyn ServerHost, &mut GeneralEntityTickEvent<'_>)`. Tick serveur autoritaire OK. **Spawn programmatique absent** : `LevelRef::spawn_mob(level, kind, pos, SpawnReason)` documente `None` pour « a kind that isn't a mob ». Contournement : `summonable = true` puis `EntityRef::run_command(host, "summon <id> x y z", PermissionLevel)` (le jeu crée un `Target::General`), non testé en jeu. |
| **(b) Collision custom / blocs mobiles** | **Partiel (lecture seule)** | Lecture : `LevelRef::collision_boxes(&dyn Host, [f64; 6]) -> Option<Vec<[f64; 6]>>`, `LevelRef::clip(&dyn Host, [f64; 3], [f64; 3], ClipBlock, ClipFluid) -> Option<ClipHit>`, `LevelRef::has_collisions`, `LevelRef::block_shape(&dyn Host, BlockState, [i32; 3], BlockShapeKind) -> Option<Vec<[f64; 6]>>`. Taille d'entité : `Hooks::entity_size` ne règle qu'une **AABB** (`[f32; 3]`). `EntityRef::set_collision_exclusions` ne fait que masquer des boîtes côté client pour les joueurs. **Absent** : colliders composés/rotatifs, joints/contraintes, CCD, et toute API de blocs mobiles (contraption). `LevelRef::set_block` écrit un bloc, il n'attache rien à un corps. |
| **(c) Tick serveur** | **Existe** | `Hooks::server_tick(&mut dyn ServerHost, &mut ServerTickEvent<'_>)` avec `ServerTickPhase::{ServerTickStart, ServerTickEnd}` ; `Hooks::level_tick_pre(HostSide, &mut LevelTickPreEvent { level })` et `level_tick_post` ; `EntityPart::general_entity_tick` ; `BlockEntityPart::block_entity_tick(&mut dyn ServerHost, &mut BlockEntityTickEvent<'_>)`. `entity_tick_pre/post` ne couvre que les familles vanilla (mobs, items, minecarts, bateaux), pas les entités générales. |
| **(d) Rendu et interpolation client** | **Partiel** | Rendu : `Hooks::register_entity_renderers(&RegistrationContext, &mut RegisterEntityRenderersEvent)` → `EntityRenderers::register(String, Arc<dyn EntityRenderer>)` ; `EntityRenderer::submit(&EntityRenderState, &mut dyn BlockEntityDrawContext) -> Result<(), String>`. Le contexte de dessin fournit `partial()`, `push/pop`, `cube/quad/model/terrain_model/light` ; la pose stack part de la position de l'entité. `EntityRenderState` = `{ id, partial, age, yaw, pitch, living }`, **sans position**. **Absent** : hook/API de transformation interpolée côté client, politique d'interpolation pour une entité custom (`DisplayRef::set_interpolation_duration` / `set_teleport_duration` ne concernent que les entités display vanilla), prédiction/réconciliation client. `entity_move` est serveur seulement et précise : « the client does not predict a custom movement ». |
| **(e) Attachements persistants** | **Existe** | `AttachmentType<T> { namespace, name, default, codec, copy_on_death, sync }` + `get/get_existing/set/remove/has/sync_data/with_decoded` ; `Holder::{Entity, Player, BlockEntity, Chunk, Level}`. Codec NBT pour la sauvegarde et la synchro. `GeneralSavePolicy::{Save, NoSave}` pour la ligne d'entité. Données de block entity via `ModBlockEntity`. |
| **(f) Paquets réseau** | **Existe** | `PayloadRegistrar::{play_to_client_typed<T>, play_to_server_typed<T>, common_bidirectional_typed<T>}` (aussi `configuration_*`) ; `ToClient::send(&mut dyn ServerHost, PlayerRef, &T)` et `ToServer::send(&mut dyn ClientHost, &T)` ; `PayloadCodec::{encode, decode, schema}` ; `encode_payload`/`decode_payload` ; `PlayerRef::send_payload` pour le brut. Lecteurs/écrivains avec budget (`PayloadReader::with_budget`). |

### Détail des erreurs qui prouvent les manques

- Entité custom en wasm :
  `cargo check --target wasm32-unknown-unknown` sur un projet qui appelle
  `r.entity_part("entity_probe:body", Body)` →
  `error[E0599]: no method named 'entity_part' found for mutable reference '&mut dyn Registrar'`.
  Le même projet passe en hôte. La doc de `EntityPart::register_behaviors` le
  dit : « Native mods only: entity parts do not cross to wasm yet. »
- `declare_general_entity` seul compile en hôte **et** en wasm : un mod wasm
  peut déclarer le type, il ne peut pas lui attacher de comportement.
- Aucun handle `LevelRef::spawn_general_entity`, `spawn_entity`, `set_collider`,
  `add_joint` ou `attach_body` dans les 1 765 handles du build.
- Aucun hook dont l'identifiant ou la doc parle d'interpolation d'entité : la
  recherche `cargo horizon-mod hooks "client interpolation"` ne renvoie que
  `entity_entering_section`, `register_json_animation_types` et
  `render_frame_pre/post`.

## 6. Chemin d'intégration recommandé

### Natif, pas wasm

- Les Entity Parts sont natifs seulement (E0599 en wasm).
- Le rendu custom est utilisable des deux côtés, mais le corps a besoin des
  parts.
- Le mod natif est compilé par le launcher sur la machine du joueur, non
  sandboxé. Le paquet reste du source : `native-mod`, format
  `native-1/<build>/<mixins>`.

Conséquence : **un seul artefact natif** pour Sable, et pas de variante wasm
tant que les entity parts n'y passent pas.

### Architecture en deux couches

1. `crates/sable-core` : physique pure Rust, aucun import `mod_api`. C'est le
   travail déjà prévu (S1) et il reste valable.
2. `mods/sable` : adaptateur natif mince :
   - un bloc **block entity** `sable:subworld_anchor` par assemblage, qui porte
     l'id du corps, la liste des blocs et l'origine dans son NBT
     (`BlockEntityPart::block_entity_tick`, `ModBlockEntity`) ;
   - une **entité générale déclarée** `sable:body` par corps mobile, tickée par
     `EntityPart::general_entity_tick` ; le pas fixe et l'accumulateur sont dans
     `sable-core` ;
   - application du transform : `EntityRef::teleport_to` /
     `set_velocity` / `set_rotation`, ou le gate `entity_move` pour un
     déplacement qui doit encore passer par les restrictions vanilla ;
   - collision terrain : `LevelRef::collision_boxes` et `LevelRef::clip` pour
     les requêtes, mais le solveur de contacts reste dans `sable-core` ;
   - attachements `Holder::Entity(id)` pour masse, inertie, état de contraintes ;
   - paquets typés `play_to_client_typed` pour les snapshots de pose, au rythme
     de `tracking_chunks` / `update_interval` déclarés sur le type ;
   - renderer custom `EntityRenderer::submit` qui dessine le bloc set avec
     `terrain_model`/`cube` et `partial()`.
3. Bloc `sable:subworld_anchor` : le bloc data est déjà dans le spike ; pour la
   version réelle, il devra être un block entity (donc déclaré par le mod natif,
   pas seulement par `data/`).

### Ce que ce chemin ne donne pas

- Pas de collider composé : le corps ne peut être qu'une AABB, ou une somme de
  requêtes gérées par le mod. Pas de joints, pas de CCD, pas de contacts
  persistants.
- Pas de blocs réellement mobiles : le rendu peut suivre, la collision des blocs
  du véhicule contre le terrain n'est pas fournie par le moteur.
- Pas d'interpolation client contrôlée : le renderer reçoit `partial()` et la
  pose stack, mais pas l'état précédent/courant. Il faut envoyer les poses et
  interpoler soi-même, ou passer par des entités `display` vanilla (une par
  bloc, coûteux) qui, elles, ont `set_interpolation_duration`.
- Pas de spawn programmatique : il faut passer par `/summon` via
  `EntityRef::run_command`, ce qui est fragile (permissions, NBT, ordre).

**Recommandation :** ne pas commencer la couche mod de Sable avant que les
points 1–3 ci-dessous soient upstreamés. Continuer `sable-core` (S1) et
`cogtopia-physics-api`, qui ne dépendent pas du SDK, puis brancher l'adaptateur
natif quand les contrats existent. C'est cohérent avec `PORTING_PLAN.md` §5
(« les véhicules ne doivent pas commencer avant la stabilisation des contrats »).

## 7. Issues `mod API:` à ouvrir en amont

1. **`mod API: spawn a declared general entity from code`**
   `declare_general_entity` existe, `EntityPart::general_entity_tick` existe,
   mais aucun `LevelRef::spawn_general_entity(level, kind, pos, payload) ->
   Option<EntityRef>`. `spawn_mob` refuse explicitement les non-mobs. Le seul
   chemin est `/summon`, donc une commande, donc des permissions et du NBT.
2. **`mod API: compound colliders, joints and CCD for mod entity bodies`**
   Aujourd'hui : une seule AABB via `entity_size`, des lectures de collision via
   `collision_boxes`/`clip`. Il manque : liste de colliders par corps, joints
   (fixed/hinge/slider), CCD, et un moyen de déplacer un bloc set avec le corps.
3. **`mod API: client transform access and interpolation control for custom entities`**
   `EntityRenderState` n'a pas de position ; aucun hook ne donne
   prev/current/partial pour une entité custom ; aucune politique
   d'interpolation (les display entities vanilla ont la leur). Sans cela, chaque
   véhicule doit réimplémenter son lissage par paquets.
4. **`mod API: entity parts on WebAssembly`**
   `entity_part` est absent du `Registrar` wasm (E0599). Tant que c'est le cas,
   Sable ne peut pas être un mod wasm, donc pas de distribution sandboxée.
5. **`mod API: attach a block set to a moving body (contraption)`**
   Aucune API de blocs mobiles : `set_block` écrit un bloc, il ne le lie pas à
   une entité. Nécessaire pour l'assemblage/démontage et le rendu d'un véhicule.
6. **`mod API: validate content ids in native packages`** (outillage)
   `build`/`check` acceptent `"template": "minecraft:not_a_block"` sans erreur,
   en natif comme en contenu. Le packer devrait résoudre les templates ou
   refuser un id inconnu avant le chargement en jeu.

## 8. Blocages et limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La commande, le rendu du bloc et le chemin `/summon` sont
  prouvés au niveau API et au niveau paquet, pas en jeu. À refaire sur le client
  de laboratoire (`cogtopia-rust-lab`) avant toute conclusion de gameplay.
- **`--wasm` impossible pour un projet natif** (`native mod in wasm group`). Le
  même source demanderait un second projet wasm, et les entity parts y
  échoueraient de toute façon.
- **`--version` absent** de `cargo-horizon-mod` : l'identité de l'outil se lit
  dans le log d'installation (commit `413ef02f`), pas via une commande.
- **Data non validée au build** : le test négatif `minecraft:not_a_block` passe
  `check` et `build`. Le contenu du spike est donc structurellement correct
  (fichiers attendus, manifeste accepté) mais son template n'est pas prouvé
  résolvable.
- **Namespace `sable` revendiqué par le spike** : `namespaces = ["sable"]` est
  nécessaire pour obtenir exactement `sable:subworld_anchor`, mais le vrai mod
  Sable devra posséder ce namespace. Le paquet n'est pas destiné à publication.
- **Pas de `.horizon/sdk` ni de `target/` dans le Vault** : seuls le source, le
  manifeste et les data du spike y sont. Le SDK reste sur le nœud de build.
- **Pas de test unitaire** : `mod_api::testing::FakeHost` existe et permettrait
  de tester la commande hors jeu ; le spike ne l'a pas fait, faute de temps. À
  ajouter dans le vrai mod.
- **Le paquet fait 7 873 octets** et inclut `uses.json`, ce qui le rend
  « fait pour 0b14f8a ». Toute montée de Nightly exige `cargo horizon-mod
  update` puis une revalidation.

## 9. Reproductibilité

Sur le nœud de build :

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/sdk-spike && cd /work/sdk-spike
cargo horizon-mod new sable-spike --template native
cd sable-spike
# remplacer src/lib.rs, horizon-mod.toml, data/ et assets/ par ceux du Vault
cargo horizon-mod check
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/sable_spike.hmod
```

Le détail des commandes, du paquet et des sorties est aussi dans
`mods/sable-spike/README.md`.
