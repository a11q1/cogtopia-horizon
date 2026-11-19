# Workstream AppleSkin — HUD client P0

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/appleskin-p0`
Statut : **P0 livré et validé au niveau SDK/paquet. 15 tests verts.**

Ce P0 est volontairement une seule brique client : un panneau HUD
hunger/saturation, un toggle de session et une commande client. Il ne contient
ni item, ni bloc, ni registre, ni mixin, ni hook serveur, ni asset, ni police ou
texture propre.

## 1. Résumé

`mods/appleskin` est un projet natif Horizon **client-only** (`side = "client"`)
qui compile, se packe et passe `cargo horizon-mod check` sur le build épinglé
`0b14f8a`. Il contient :

- un hook `render_gui_post` qui dessine un panneau dans le coin supérieur gauche ;
- les vraies valeurs `Hunger n/20`, `Saturation x.x` et `Exhaustion x.x` lues par
  `PlayerRef::food` sur le joueur local ;
- une barre de faim proportionnelle à `level / 20` ;
- un placeholder honnête si le joueur local ou l'accesseur n'est pas disponible,
  avec le symbole exact dans le texte ;
- `/appleskin on|off|toggle|status`, commande **client** qui ne part jamais au
  serveur ;
- un toggle statique, actif par défaut, remis à `on` au redémarrage du jeu ;
- quinze tests unitaires.

Le paquet pèse **11 474 octets** (SHA-256
`db668a00e1f65ab73fe25f2a133e879b83ceeb764a27fb062f08119995aecd32`).

## 2. Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (copié du spike, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK a été copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk` vers
`/work/appleskin-p0/.horizon/sdk` uniquement pour le build. Le Vault ne contient
ni `.horizon`, ni `target`, ni `.hmod`, ni `Cargo.lock`.

## 3. Arborescence livrée

```
mods/appleskin/
├── horizon-mod.toml          id = appleskin, side = client, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── .gitignore
└── src/lib.rs                HUD, toggle, commande client, tests
```

Aucun fichier `assets/`, `data/`, police ou texture. `capabilities` vaut
`["registries"]` parce que le validateur de manifeste actuel l'exige pour tout
paquet natif, même un mod client qui ne déclare aucun contenu ; c'est une
permission, pas une déclaration. Le namespace `appleskin` n'est pas répété dans
`namespaces` : l'id le possède déjà.

## 4. Hook client et rendu

### Hook utilisé

`Hooks::render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent)`

C'est le hook HUD après le HUD vanilla et la minimap, côté client uniquement. Il
n'est pas appelé sous F1. Le panneau est placé avec
`event.corners.place(Corner::TopLeft, width, height)` : les boîtes s'empilent
sous ce qui occupe déjà le coin, donc aucun autre extra HUD n'est recouvert.

### Ce qui est dessiné

| Élément | Contenu |
| --- | --- |
| Fond | rectangle `0xC0101010` (translucide sombre) |
| Titre | `AppleSkin P0`, or `0xFFFFD27F` |
| Barre | fond `0xFF3A2A16`, remplissage `0xFFE0A030`, largeur `level / 20` |
| Ligne 1 | `Hunger 17/20` |
| Ligne 2 | `Saturation 8.5` |
| Ligne 3 | `Exhaustion 1.5` |

Largeur minimale 104 px GUI, hauteur calculée à partir du nombre de lignes et de
la barre. Toutes les chaînes sont dessinées avec `DrawContext::text` (ombre
activée), les rectangles avec `DrawContext::fill`, et la largeur du texte avec
`DrawContext::text_width`.

### Valeurs réelles ou placeholder

`FoodSource::from_host` suit ce chemin :

1. `ClientHost::local_player()` (méthode `MenusClientHost`, client) ;
2. `PlayerRef::food(&dyn Host) -> Option<PlayerFood>` ;
3. lecture de `level`, `saturation` et `exhaustion`, puis normalisation
   (`level` borné à `0..=20`, saturation bornée à `0..=level`, exhaustion
   finie et positive).

Si `local_player()` répond `None`, le panneau affiche :

```
AppleSkin P0
Hunger --/20
Saturation --
food: no local player
```

Si l'accesseur répond `None`, il affiche :

```
AppleSkin P0
Hunger --/20
Saturation --
food: mod_api::PlayerRef::food -> None
```

Les valeurs sont bornées avant formatage : aucune barre négative, aucun `NaN`
ou infini dans le texte. Aucun `unwrap`, `expect` ou `panic!` dans le code de
production.

## 5. Commande client

| Usage | Effet | État après |
| --- | --- | --- |
| `/appleskin` | affiche l'état (équivalent `status`) | inchangé |
| `/appleskin status` | affiche `AppleSkin overlay is on/off` | inchangé |
| `/appleskin on` ou `enable` | active | `on` |
| `/appleskin off` ou `disable` | désactive | `off` |
| `/appleskin toggle` | inverse | inversé |
| argument inconnu ou surplus | affiche `usage: /appleskin [on|off|toggle|status]` | inchangé |

La commande est enregistrée avec cinq usages `Command::new` dans
`register_client_commands`, puis traitée dans le hook `command`. Ce hook reçoit
la ligne sans slash ; le parseur accepte aussi un slash initial et la casse pour
être tolérant. Toute ligne traitée renvoie `Flow::Cancel`, ce qui met
`event.cancelled = true` et empêche l'envoi au serveur. Une ligne étrangère
renvoie `Flow::Continue` et poursuit son chemin normal. Le feedback est ajouté
avec `ClientHost::chat_line(Text::literal(...))` ; un échec d'affichage est
ignoré, jamais paniqué.

Le toggle est un `AtomicBool` statique initialisé à `true`. Il n'est pas
persisté : `Registrar::register_setting` exige des clés de traduction de label
et de tooltip, et ce P0 n'embarque aucun asset. Le toggle revient donc à `on`
au redémarrage.

## 6. Tests

**15 tests unitaires**, tous verts :

| Test | Couverture |
| --- | --- |
| `default_overlay_is_enabled` | état par défaut et `/appleskin` sans argument |
| `off_disables_the_overlay_and_reports_it` | `/appleskin off`, message, état |
| `on_enables_the_overlay_and_reports_it` | `/appleskin on`, message, état |
| `toggle_flips_the_overlay` | deux bascules successives |
| `status_reports_without_changing_the_overlay` | `status` dans les deux états |
| `invalid_arguments_are_refused_without_changing_the_overlay` | argument inconnu et surplus, état préservé |
| `command_parser_ignores_other_commands_and_accepts_a_slash_and_case` | ligne étrangère, slash, casse, `enable` |
| `hud_plan_formats_hunger_saturation_and_exhaustion` | formatage exact des trois valeurs |
| `hud_plan_clamps_out_of_range_food_values` | bornes, saturation négative, `NaN` |
| `hud_plan_names_the_accessor_in_the_placeholder` | placeholder et symbole `mod_api::PlayerRef::food` |
| `draw_hud_places_a_panel_a_bar_and_all_lines` | panneau, barre partielle, quatre lignes, ombre |
| `draw_hud_without_food_draws_only_the_placeholder_panel` | un seul rectangle sans valeur |
| `register_client_commands_advertises_every_usage` | cinq usages, niveau 0, via `FakeHost` |
| `command_hook_ignores_other_commands` | `Flow::Continue` sur `time set day`, via `FakeHost` |
| `render_gui_post_returns_early_when_disabled` | aucun dessin quand le toggle est `off`, via `FakeHost` |

`FakeHost` sert aux tests qui n'ont pas besoin du backend client : enregistrement
des commandes, commande étrangère et rendu désactivé. Le double n'a pas de
backend client (`local_player` et `player_food` ne sont pas fournis), donc le
chemin HUD avec de vraies valeurs est testé par le plan pur et un
`DrawContext` enregistreur, pas par `FakeHost`.

`cargo test` :

```
running 15 tests
...
test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

`cargo fmt -- --check` et `cargo clippy --all-targets -- -D warnings` sont
également verts.

## 7. Validation du paquet

### `cargo horizon-mod check`

```
AppleSkin uses 77 items of the API (1 capability, 15 fields or variants,
3 hooks, 5 hook arguments, 1 macro, 20 methods, 10 traits, 22 types).
Made for 0b14f8a.
```

L'outil signale trois constructions champ par champ dans les tests
(`CommandEvent`, `RegisterClientCommandsEvent`, `RenderGuiPostEvent`) : un champ
ajouté dans un futur build cassera ces lignes, comportement attendu et
documenté.

### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/appleskin.hmod
```

### `cargo horizon-mod check target/horizon-mod/appleskin.hmod`

```
appleskin 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  11474 bytes, SHA-256 db668a00e1f65ab73fe25f2a133e879b83ceeb764a27fb062f08119995aecd32, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

| Élément | Valeur |
| --- | --- |
| Fichier | `target/horizon-mod/appleskin.hmod` |
| Taille | **11 474 octets** |
| SHA-256 | `db668a00e1f65ab73fe25f2a133e879b83ceeb764a27fb062f08119995aecd32` |
| Entrées | 5 (`horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `uses.json`) |
| Format | `native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0`, pour 26.3 |
| Signature | aucune (`unsigned`) |

`cargo horizon-mod fits target/horizon-mod/appleskin.hmod` répond
`f00125f fits` sur le Nightly courant ; ce n'est pas le build épinglé, seulement
un contrôle de compatibilité d'outillage.

## 8. Manques d'API constatés

### Ce qui existe et suffit au P0

| Besoin | Symbole | État |
| --- | --- | --- |
| Hook HUD client | `Hooks::render_gui_post` / `RenderGuiPostEvent` | présent, `side = client` |
| Dessin texte | `DrawContext::text`, `text_width` | présent |
| Dessin rectangle | `DrawContext::fill` | présent |
| Placement sans chevauchement | `Corners::place` | présent |
| Joueur local | `ClientHost::local_player` (`MenusClientHost`) | présent |
| Faim/saturation | `PlayerRef::food -> Option<PlayerFood>` (`level`, `saturation`, `exhaustion`) | présent, `side = both` |
| Feedback chat | `ClientHost::chat_line` (`NetworkClientHost`) | présent |
| Commande client | `register_client_commands`, `Command::new`, hook `command` | présents |

La lecture réelle est confirmée par le source moteur du checkout Horizon
`413ef02` :

- `crates/horizon-client/src/game/modding/native_server.rs:1105` :
  `player_food` appelle `player_read_both(player)?.food()` ;
- `PlayerRead::food` (même fichier, ligne 373) lit
  `body.health.food` pour le joueur `Acting` ;
- `crates/horizon-client/src/game/network/remote/mod.rs:5916-5917` recopie
  `food` et `saturation` du paquet santé serveur dans le corps local.

Le client expose donc bien les deux valeurs au HUD. Aucun symbole HUD/text
bloquant n'est manquant pour ce P0.

### Lacunes réelles, non bloquantes

1. **`native_corner_shown` est cité mais absent.**
   La doc de `render_gui_post` dit « Skip a corner `native_corner_shown` says is
   taken », mais aucune fonction `native_corner_shown` n'existe dans la surface
   ni dans les sources du SDK. Il n'y a donc pas de requête publique
   « ce coin est-il occupé ? ». Contournement : `Corners::place` empile les
   boîtes sous le coin, donc le panneau ne recouvre pas les autres extras.
   C'est le manque le plus visible ; il est documentaire et sans impact sur le
   rendu de ce P0.

2. **`PlayerFood` n'est pas constructible.**
   `PlayerFood` est `#[non_exhaustive]` avec `constructible = false` : un test ne
   peut pas fabriquer une réponse `Some(PlayerFood)` pour un faux host. Le mod
   normalise donc les valeurs dans son propre `FoodSnapshot`, ce qui rend le
   formatage testable sans le type API.

3. **`FakeHost` n'a pas de backend client.**
   `FakeHost` implémente `ClientHost`, mais `local_player` et `player_food` ne
   sont pas fournis par le double. Un test qui appellerait le chemin HUD réel
   paniquerait dans la méthode par défaut. Les tests utilisent donc `FakeHost`
   pour les hooks qui ne lisent pas le joueur, et un `DrawContext` enregistreur
   pour le dessin.

4. **`capabilities = ["registries"]` est obligatoire.**
   Le validateur de manifeste actuel refuse `capabilities = []` pour un paquet
   natif, même un mod client qui ne déclare aucun bloc, item, effet ou entité.
   Le manifeste porte donc la permission `registries` sans l'utiliser. Ce n'est
   pas un symbole d'API, mais une contrainte d'outillage à corriger si un jour
   les mods purement client doivent être déclarés sans permission de contenu.

5. **Pas de réglage client persistant sans asset.**
   `register_setting` exige un label et un tooltip sous forme de clés de
   traduction ; sans `assets/appleskin/lang/...`, la ligne de réglage
   afficherait des clés brutes. Le toggle reste donc une valeur statique de
   session, remise à `on` au redémarrage. Ce n'est pas un manque de symbole,
   c'est une limite assumée du P0 « sans asset ».

### Conclusion sur l'écart d'API

**Aucun symbole bloquant pour le HUD P0.** Le hook `render_gui_post`, le dessin
`DrawContext` et l'accès `PlayerRef::food` existent et sont utilisables côté
client. Le manque principal est `native_corner_shown`, absent alors que la doc
du hook le cite ; il est contourné par `Corners::place`. Les manques secondaires
sont la non-constructibilité de `PlayerFood` pour les tests et l'absence de
backend client dans `FakeHost`.

## 9. Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. Le rendu exact du panneau, la lisibilité de la barre, le
  comportement de `Corners` avec d'autres extras et la sortie réelle de
  `/appleskin` n'ont pas été exercés dans un monde. `check` valide le paquet et
  ses ids, pas le chargement.
- **Valeurs réelles non observées** : le chemin `PlayerRef::food` est confirmé
  par le source moteur, mais aucune capture en jeu ne prouve que le panneau
  affiche 17/20 au bon moment. À rejouer sur le client de laboratoire.
- **Pas de persistance du toggle** : le choix est perdu au redémarrage ; c'est
  documenté et volontaire pour un P0 sans asset.
- **Pas de tooltip d'item** : AppleSkin original affiche aussi la nourriture et
  la saturation d'un item tenu. Ce P0 ne le fait pas ; il ne lit que le joueur
  local. Les hooks `item_tooltip` et `ItemsHost::item_default_component` existent
  pour une phase suivante, mais ne sont pas exercés ici.
- **Aucune parité AppleSkin** : le nom du mod et le panneau sont une extension
  HUD minimale, pas un port de l'original. Aucun item, effet, icône ou texture
  d'AppleSkin n'est copié.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## 10. Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/appleskin-p0
# copier mods/appleskin/ dans /work/appleskin-p0/ (sans .horizon, target, .hmod)
cd /work/appleskin-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/appleskin.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.

## 11. Prochaines étapes hors P0

1. Ajouter le tooltip d'item (nourriture/saturation) via `item_tooltip` et
   `ItemsHost::item_default_component`, avec un vrai codec de composant
   `minecraft:food`.
2. Persister le toggle avec `register_setting` et les clés de traduction, ou un
   fichier de configuration propre au mod.
3. Ajouter un overlay sur la barre de faim vanilla (`health_hud` ou
   `gui_layer_pre/post`) au lieu d'un panneau séparé, pour se rapprocher de
   l'original.
4. Valider en jeu sur un client Horizon, puis comparer les valeurs affichées à
   `/effect` ou à la barre vanilla.
