# Workstream Jade P0 — overlay d'inspection client

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/jade-p0`
Statut : **P0 client livré et validé au niveau SDK/paquet. Aucun changement
serveur, aucun asset. Pas de validation en jeu.**

## 1. Résumé

`mods/jade` est un projet natif Horizon **client uniquement** (`side = "client"`).
Il lit la cible sous le réticule et dessine dans le HUD :

- le titre `Jade P0` (placeholder quand aucune cible n'est visée) ;
- pour un bloc : son id, sa position entière et, si le client possède le block
  entity, un résumé de son NBT synchronisé (nombre de clés + quatre noms) ;
- pour une entité : son id réseau, son type résolu quand le backend le rend, son
  nom synchronisé s'il existe, et sa position ;
- si le type d'entité n'est pas rendu : la ligne exacte
  `type: n/a (EntityRef::kind returned none)`.

La commande **client** `/jade [on|off|toggle|status]` active, désactive ou
interroge l'overlay. Elle est consommée par `Flow::Cancel` et n'envoie aucun
paquet au serveur.

Le projet ne déclare **aucun bloc, item, type de block entity, entité ou
mixin** ; il n'a **aucun asset**. Il ne prétend pas à la parité Jade : pas de
thème, pas de providers, pas d'icônes, pas de panneau de détail.

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | `native-1`, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (extrait à la première commande, jamais dans le Vault) |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK a d’abord été lu depuis `/work/sdk-spike/sable-spike/.horizon/sdk` (surface
`surface.json`, sources des crates `horizon-mod-vocab` et `horizon-mod-api`),
puis récupéré dans `/work/jade-p0/.horizon/sdk` par `cargo horizon-mod check`.
Le Vault ne contient ni `.horizon`, ni `target`, ni `.hmod`.

## 3. Arborescence livrée

```
mods/jade/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs
├── README.md
└── .gitignore
```

`horizon-mod.toml` :

```toml
id = "jade"
name = "Jade"
version = "0.1.0"
api = "0.2"
side = "client"
capabilities = ["registries"]   # seule valeur acceptée par le schéma 0.2
```

`capabilities = ["registries"]` est **obligatoire** dans ce build : le parseur
refuse un manifeste sans ce champ, puis refuse une valeur différente de
`["registries"]` (`a content mod has capabilities = ["registries"]`). Le mod ne
déclare aucun registre ; la capacité est une permission de manifeste, pas un
contenu. Aucune ligne `namespaces` n'est nécessaire : l'id possède déjà son
namespace.

## 4. Hook utilisé et source de la cible

### Hook de rendu : `render_gui_post`

`Hooks::render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>)`
est le hook HUD disponible : l'événement fournit
`draw: &'a mut dyn DrawContext` et `corners: &'a mut Corners`. Le mod dessine
un fond (`DrawContext::fill`) et les lignes (`DrawContext::text`), centrées en
haut du HUD.

`render_frame_pre` et `render_frame_post` ont été inspectés en premier : ils
donnent `elapsed`, `world_partial_tick`, `partial_tick` et un `ClientHost`, mais
**aucun contexte de dessin**. Ils ne peuvent pas dessiner l'overlay. Le choix de
`render_gui_post` n'est donc pas un contournement : c'est le hook prévu pour le
HUD.

### Hit result : `ClientHost::crosshair_target`

```rust
ClientHost::crosshair_target(&self) -> Option<CrosshairTarget>
```

Le SDK expose bien le hit result :

```rust
pub enum CrosshairTarget {
    Block { pos: BlockPos, state: BlockState, hit: BlockHit },
    Entity { entity: EntityRef, point: [f64; 3] },
}
```

`None` sans monde client ou sur un miss. La variante `Entity` ne porte **pas**
le type ; c'est la source du manque décrit au §6.

### Résolution de la cible

| Donnée | Symbole utilisé | Côté |
| --- | --- | --- |
| Niveau client | `PlayerRef::level(&dyn Host) -> Option<LevelRef>` | both |
| Id du bloc | `BlockStatesHost::block_state_string(BlockState) -> Option<String>`, coupé avant `[` | both |
| Block entity | `BlockEntitiesHost::block_entity(LevelRef, [i32; 3]) -> Option<BlockEntityRef>` | both |
| NBT client | `BlockEntityRef::data(&dyn Host) -> Option<Compound>` | both |
| Position entité | `EntityRef::position(&dyn Host) -> Option<[f64; 3]>` | both |
| Nom entité | `EntityRef::name(&dyn Host) -> Option<String>` | both, mais partiel sur client |
| Type entité | `EntityRef::kind(&dyn Host) -> Option<EntityTypeKey>` puis `EntityTypeKey::id(&dyn Host)` | doc « server », backend client présent |
| Id réseau | `EntityRef::id() -> u32` | handle |

Le NBT n'est **jamais** parcouru en profondeur : `summarize_nbt` ne lit que
`len()` et au plus quatre clés, chacune nettoyée et bornée à 24 caractères. Un
gros inventaire (`Items`) ne coûte donc rien au rendu et ne peut pas déborder.

## 5. Commande client

| Usage | Effet |
| --- | --- |
| `/jade` | Bascule et affiche le nouvel état |
| `/jade toggle` | Identique à `/jade` |
| `/jade on` | Active (idempotent) |
| `/jade off` | Désactive (idempotent) |
| `/jade status` | Affiche l'état courant |
| tout autre argument | Refus, usage, état inchangé |

Les usages sont enregistrés par `register_client_commands` avec
`Command::new(usage)` (niveau 0). `command` reçoit la ligne sans slash, la
consomme avec `Flow::Cancel`, et le feedback passe par
`ClientHost::chat_line(Text::literal(...))`. Aucun paquet n'est envoyé au
serveur. `jadefoo` et les commandes du jeu ne sont pas consommées.

## 6. Manque d'API

### 6.1 Le seul écart réel : le contrat du type d'entité

```
EntityRef::kind(&dyn Host) -> Option<EntityTypeKey>
```

- La documentation du build épinglé le déclare **`Side: server`**
  (`crates/horizon-mod-vocab/src/host/entities.rs`, autour des lignes 164-168).
- `CrosshairTarget::Entity` ne porte que `{ entity: EntityRef, point: [f64; 3] }` :
  aucun type résolu dans l'événement de hit.
- Pourtant le client implémente la lecture :
  `horizon-client/src/game/modding/native_entity_kind.rs` et
  `native_entity_refs.rs::entity_kind`. Le backend de l'API la sert donc sur le
  client de ce build.

Jade appelle `EntityRef::kind` et affiche `EntityTypeKey::id`. Si un futur
backend la refuse (ou si la cible est une entité générale sans type résolu),
l'overlay affiche :

```
type: n/a (EntityRef::kind returned none)
```

**Demande amont** : documenter `EntityRef::kind` `Side: both`, ou ajouter le
type résolu à `CrosshairTarget::Entity` (`kind: Option<EntityTypeKey>`). C'est
un écart de contrat, pas un symbole absent : le code compile et le backend
client de ce build répond.

### 6.2 Écarts secondaires, non bloquants

- `EntityRef::name` est `Side: both`, mais sur client il ne rend que le nom
  custom synchronisé ou le nom de profil d'un joueur ; il ne retombe pas sur le
  nom du type. Sans nom custom, la ligne entité montre type + position.
- `LevelHost::state_block` existe, mais sur `LevelHost` (le trait de niveau
  séparé de `ClientHost`) et non sur `LevelRef` ; le chemin client propre est
  `BlockStatesHost::block_state_string`, utilisé ici.
- `render_frame_pre/post` n'ont pas de `DrawContext` ; ce n'est pas un manque,
  `render_gui_post` est le hook HUD prévu.

### 6.3 Ce qui est complet

- hit result : `ClientHost::crosshair_target` ;
- block id : `BlockStatesHost::block_state_string` ;
- NBT block entity client : `BlockEntityRef::data` ;
- texte et fond HUD : `DrawContext::text`, `DrawContext::fill` ;
- commande client : `register_client_commands`, `command` ;
- niveau client : `PlayerRef::level`.

## 7. Tests

`cargo test` : **13 tests, 13 passés, 0 échec**.

| Test | Couverture |
| --- | --- |
| `client_command_registration_lists_every_jade_usage` | `FakeHost`, cinq usages, niveau 0 |
| `bare_jade_toggles_and_reports_state` | bascule + message |
| `explicit_on_and_off_set_state_idempotently` | `on`/`off` répétés |
| `invalid_arguments_are_refused_without_changing_state` | argument invalide, état intact |
| `status_reports_the_current_state` | `status` on/off |
| `another_command_is_not_consumed` | `time set day`, `jadefoo` |
| `disabled_overlay_draws_nothing` | overlay off : aucune ligne |
| `block_target_shows_id_position_and_nbt_summary` | format bloc + NBT |
| `entity_target_shows_type_id_position_and_name` | format entité complet |
| `missing_entity_type_reports_the_exact_accessor` | fallback `EntityRef::kind` |
| `missing_target_leaves_only_the_placeholder` | cible absente → `Jade P0` |
| `nbt_summary_is_bounded_to_four_keys` | 6 clés → 4 noms + `...` |
| `long_and_control_character_names_are_bounded` | nom/NBT key long ou avec `\n` |

Un test utilise `mod_api::testing::FakeHost` pour l'enregistrement des
commandes. Le `FakeHost` du SDK ne fournit ni `crosshair_target`, ni
`DrawContext`, ni `chat_line` : les chemins de cible et de rendu sont couverts
par les fonctions pures, pas par un faux client complet. C'est une limite du
double de test, pas du mod. Aucun `unwrap` ni `panic!` dans le code de
production ; les tests peuvent utiliser `assert_eq!`.

## 8. Validation sur CT 152

Projet `/work/jade-p0`, commandes exactes :

### `cargo horizon-mod check`

```
    Checking mod-jade v0.1.0 (/work/jade-p0)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.14s
    Checking mod-jade v0.1.0 (/work/jade-p0)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.14s
Jade uses 131 items of the API (2 Part kinds, 1 capability, 26 fields or
variants, 4 hooks, 4 hook arguments, 1 macro, 45 methods, 15 traits, 33 types).
Made for 0b14f8a.
`RegisterClientCommandsEvent`: built field by field (src/lib.rs:374). A new
field in a later game build will break this line.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. La note
`RegisterClientCommandsEvent` est attendue : le test construit l'événement
champ par champ ; un champ ajouté dans un futur build cassera cette ligne.

### `cargo test`

```
running 13 tests
test tests::another_command_is_not_consumed ... ok
test tests::bare_jade_toggles_and_reports_state ... ok
test tests::block_target_shows_id_position_and_nbt_summary ... ok
test tests::disabled_overlay_draws_nothing ... ok
test tests::entity_target_shows_type_id_position_and_name ... ok
test tests::explicit_on_and_off_set_state_idempotently ... ok
test tests::invalid_arguments_are_refused_without_changing_state ... ok
test tests::long_and_control_character_names_are_bounded ... ok
test tests::missing_entity_type_reports_the_exact_accessor ... ok
test tests::missing_target_leaves_only_the_placeholder ... ok
test tests::nbt_summary_is_bounded_to_four_keys ... ok
test tests::client_command_registration_lists_every_jade_usage ... ok
test tests::status_reports_the_current_state ... ok

test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/jade.hmod
```

### `cargo horizon-mod check target/horizon-mod/jade.hmod`

```
jade 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  16081 bytes, SHA-256 7d464b12e1aace1a786e03231decdc77a30ab53c32f139af5f16fa4389166b1b, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

`cargo horizon-mod fits` répond `f00125f fits` sur le Nightly courant.

## 9. Paquet

| Élément | Valeur |
| --- | --- |
| Fichier | `target/horizon-mod/jade.hmod` |
| Taille | **16 081 octets** |
| SHA-256 | `7d464b12e1aace1a786e03231decdc77a30ab53c32f139af5f16fa4389166b1b` |
| Signature | unsigned |
| Contenu | `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`, `src/lib.rs`, `uses.json` |

Aucun dossier `assets/` ni `data/` : le P0 ne déclare aucun contenu et ne
dessine que du texte. Le `README.md` est embarqué : le SHA ci-dessus est celui
du paquet construit avec le README final ; le README renvoie au présent rapport
au lieu d’inscrire son propre digest (référence circulaire).

## 10. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. Le rendu réel, la position du HUD, la lecture de
  `crosshair_target` dans un vrai monde et la synchronisation NBT du block
  entity n'ont pas été exercés. `check` valide le paquet et les ids, pas le
  chargement.
- **Contrat `EntityRef::kind`** : le backend client l'implémente dans ce build,
  mais la doc le déclare `Side: server`. Le fallback HUD nomme le symbole ; la
  demande amont est de documenter `Side: both` ou d'ajouter le type à
  `CrosshairTarget::Entity`.
- **Nom d'entité partiel** : `EntityRef::name` ne rend pas le nom du type sur
  client ; sans nom custom ni profil joueur, seule la ligne type + position
  s'affiche.
- **NBT résumé, pas complet** : nombre de clés + quatre noms, aucune valeur,
  aucun SNBT, aucun arbre. C'est volontaire pour un P0 qui ne doit pas parcourir
  un inventaire complet à chaque frame.
- **Pas de serveur** : aucune commande serveur, aucun registre, aucun item,
  aucun mixin, aucun asset. Le mod est inerte sur un serveur dédié.
- **`capabilities = ["registries"]`** : imposé par le schéma 0.2 ; aucun
  registre n'est déclaré. À revoir si le manifeste gagne une capacité
  « hooks only ».
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 11. Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/jade-p0
# copier mods/jade/ dans /work/jade-p0 (sans .horizon, target ni .hmod)
cd /work/jade-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/jade.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.
