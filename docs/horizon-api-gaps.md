# Horizon mod API — manques bloquants pour les véhicules

Constat daté du **2026-11-18**, build `nightly-2026-11-18-0b14f8a`
(`0b14f8acfd97fa2c750e42795249dcc981178ca4`), format 6, mixins
`e59da9094f0c2fdda6c627fe9eff22dec6a906f0`, outil `cargo-horizon-mod`
`413ef02f`. Source : `mods/sable-spike/`, rapport
`reports/workstreams/sdk-spike.md`.

Ces manques ne sont pas des bugs du pack Cogtopia : ils expliquent pourquoi la
couche mod de Sable ne peut pas être écrite proprement aujourd'hui, et pourquoi
le travail se concentre sur `crates/sable-core` (indépendant du SDK).

## 1. Spawn programmatique d'une entité générale

État : **manquant**. `Registrar::declare_general_entity(...)` et
`EntityPart::general_entity_tick(...)` existent, mais aucun
`LevelRef::spawn_general_entity(level, kind, pos, payload) -> Option<EntityRef>`.
`LevelRef::spawn_mob(...)` documente `None` pour « a kind that isn't a mob ».
Contournement actuel : `EntityRef::run_command(host, "summon …")`, donc une
commande, des permissions et du NBT — fragile.

Demande : `mod API: spawn a declared general entity from code`.
Suivi amont : [issue #18407](https://github.com/horizon-rust/horizon/issues/18407), ouverte le 2026-11-19.

## 2. Colliders composés, joints, CCD, blocs mobiles

État : **lecture seule**. `LevelRef::collision_boxes`, `LevelRef::clip`,
`LevelRef::block_shape` permettent d'interroger le terrain. `Hooks::entity_size`
ne règle qu'une AABB. Aucun handle `set_collider`, `add_joint`, `attach_body`,
`add_constraint` dans les 1 765 handles du build. Aucune API ne lie un ensemble
de blocs à un corps mobile (`set_block` écrit un bloc, sans attachement).

Conséquence : un véhicule ne peut pas exposer ses colliders composés au moteur,
ni déléguer ses contraintes au solveur du jeu. Le solveur reste dans
`sable-core`/`simulated-core`, avec les limites connues.

Demande : `mod API: compound colliders, joints and CCD for mod entity bodies`
et `mod API: attach a block set to a moving body (contraption)`.
Suivi amont : [issue #18408](https://github.com/horizon-rust/horizon/issues/18408), ouverte le 2026-11-19 (colliders composés, joints, CCD) ; l'attachement de blocs reste à ouvrir séparément.

## 3. Transformation client et interpolation des entités custom

État : **partiel**. `EntityRenderer::submit(&EntityRenderState, …)` fournit
`partial()` et une pose stack, mais `EntityRenderState` n'a **pas** de position
(id, partial, age, yaw, pitch, living). Aucun hook ne donne
prev/current/partial pour une entité custom. `DisplayRef` a une interpolation,
mais seulement pour les entités display vanilla. `entity_move` précise que le
client ne prédit pas un mouvement custom.

Conséquence : chaque véhicule doit envoyer ses poses et interpoler lui-même,
sans réconciliation client.

Demande : `mod API: client transform access and interpolation control for
custom entities`.
Suivi amont : [issue #18409](https://github.com/horizon-rust/horizon/issues/18409), ouverte le 2026-11-19.

## 4. Entity Parts en WebAssembly

État : **natif uniquement**. `Registrar::entity_part(...)` provoque
`E0599: no method named 'entity_part'` sur `wasm32-unknown-unknown` ; la doc dit
« Native mods only: entity parts do not cross to wasm yet ».
`declare_general_entity` compile en wasm, mais sans comportement attachable.

Conséquence : pas de distribution sandboxée pour Sable ; un seul artefact natif.

Demande : `mod API: entity parts on WebAssembly`.

## 5. IDs de contenu non validés à la construction

État : **outillage incomplet**. Un template `minecraft:not_a_block` passe
`cargo horizon-mod check` et `build`, en natif comme en contenu. L'erreur
n'apparaît qu'au chargement du jeu.

Conséquence : le spike est structurellement valide mais son template n'est pas
prouvé résolvable.

Demande : `mod API: validate content ids in native packages`.

## 6. Identité de l'outil

`cargo horizon-mod --version` et `new --help` affichent l'usage global au lieu
d'une version ou d'une aide de sous-commande. L'identité se lit dans le log
d'installation. Gêne la reproductibilité des rapports, pas le jeu.

## 7. Create : ce que l'audit des 114 injections ajoute

Audit du **2026-11-20** sur le candidat `4206494`, surface SDK `0b14f8a`
(rapport `reports/workstreams/create-candidate-4206494.md`) : 71 injections
tombent sur l'API publique directe, 16 sur un hook renommé, 16 sur un
remplacement architectural et **11 restent des manques moteur**, regroupés en
trois causes :

1. **Prédiction client exacte** — `remote_can_place`, `remote_block_reacts`,
   `remote_use_item_on`, `remote_use_entity` : aucun point d'extension avant
   l'envoi au serveur.
2. **Streaming de colonnes** — `take_resent_column`, `Streaming::replace_remote` :
   une scène mobile ne peut pas remplacer une colonne distante.
3. **Collision et mouvement contre géométrie transformée** —
   `player_entity_collisions`, `item_entity_collisions`, `tick_items` : les
   entités ne collisionnent pas une contraption et les items n'y circulent pas.

S'y ajoutent deux cas isolés : `place_state` (aucun hook avant un remplacement
de bloc par commande) et `lan_guest_packet` (aucune interception d'un paquet
d'invité LAN côté hôte).

Ces manques recoupent les demandes #18407, #18408 et #18409. La demande
« attach a block set to a moving body (contraption) » reste à ouvrir
séparément.

## Ce qui existe et suffit

- tick serveur : `server_tick`, `level_tick_pre/post`, `general_entity_tick` ;
- persistance : `AttachmentType<T>` + `Holder::{Entity, Player, BlockEntity,
  Chunk, Level}`, codecs NBT ;
- réseau : `PayloadRegistrar::{play_to_client_typed, play_to_server_typed}`,
  `ToClient`/`ToServer`, `PayloadCodec`, budgets de lecture ;
- rendu custom : `register_entity_renderers` + `EntityRenderer::submit`,
  `terrain_model`, `cube`, `partial()` ;
- commandes : `register_commands`, `run_mod_command` ;
- monde : `collision_boxes`, `clip`, `block_shape` pour les requêtes.

## Recommandation

1. Continuer `sable-core` et `cogtopia-physics-api` (aucune dépendance SDK).
2. Ouvrir les demandes ci-dessus en amont, une par une, avec le spike comme
   repro minimal.
3. Ne brancher `mods/sable` qu'après le spawn programmatique et l'accès client
   à la transformation ; sinon le mod serait un ensemble de contournements
   `/summon` + paquets maison, impossible à valider proprement.
4. Rejouer le spike à chaque Nightly : `cargo horizon-mod fits` et
   `cargo horizon-mod check`.
