# Create — rendu client animé des arbres et engrenages (prototype)

Branche `agent/render`, worktree `/tmp/user/0/opencode/agents/render`.
SDK Horizon `0b14f8a` (API 0.2, jeu 26.3). Aucun test en jeu : le prototype
compile, passe `check`, `fmt`, `test`, `clippy` et `build`.

## Résultat court

L'API **permet** de dessiner un modèle qui tourne autour de l'axe d'un bloc,
côté client seulement, avec interpolation par frame :

- `BlockEntityPart::block_entity_submit` existe et reçoit un
  `BlockEntityDrawContext` ;
- `draw.spin(axe, pivot, degrés_par_tick, phase)` fait tourner la géométrie
  sur l'horloge d'animation du client, partial tick compris ;
- `draw.terrain_model(ModelRef, options)` dessine un modèle standalone ;
- `standalone_models` + `model_baking_completed` + `RenderAssets::model`
  fournissent les `ModelRef` des modèles tournés par axe ;
- `draw.keep()` met la géométrie en cache et le jeu continue à la faire
  tourner sans rappeler le mod.

Implémentation dans `mods/create/src/render.rs`, branchée sur les Parts
`shaft`, `cogwheel` et `large_cogwheel`. Le serveur ne change pas de logique
cinétique ; il gagne un `block_entity_sync(pos)` quand le payload d'un de ces
trois blocs change, sans quoi le client ne verrait le RPM qu'à l'envoi du
chunk.

## Ce qui existe réellement dans 0b14f8a

Vérifié dans `/work/agent-render/.horizon/sdk` (et recoupé avec
`/tmp/user/0/opencode/gsdk/surface.json`, hash de surface
`72aaa95c202eab29e6ae1de93f8179fc`) :

| Élément | Présent | Détail |
|---|---|---|
| `hook:block_entity_submit` | oui | side `client`, contract `listen`, scope `block_entity` clé `block` |
| `BlockEntitySubmitEvent` | oui | `pos`, `block`, `state`, `entity`, `draw` |
| `BlockEntityPart::block_entity_submit` | oui | `(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>)` |
| `BlockEntityDrawContext` | oui | `spin`, `still`, `keep`, `rotate_about`, `translate`, `scale`, `push`/`pop`, `terrain_model`, `model`, `block`, `cube`, `quad`, `item`, `fluid_box`, `text`, `light`, `set_light`, `partial`, `game_time`, `animation_time` |
| `standalone_models` | oui | side `client`, contract `collect`, context `registration`, version 2, `models` + `forms` |
| `ModelRef` / `RenderAssets::model` | oui | handles opaques, à re-résoudre après chaque bake |
| `model_baking_completed` | oui | side `client`, à utiliser pour résoudre les `ModelRef` |
| `WorldRenderView` | oui, mais ailleurs | seulement `submit_custom_geometry`, `render_level_stage`, debug renderers ; pas pour les block entities |
| `EntityRenderer` / `register_entity_renderers` | oui, mais pour les entités | ne s'appliquent pas aux blocs |
| `register_block_entity_renderers` | **non** | le chemin block entity est le hook de Part ci-dessus (contrepartie NeoForge `EntityRenderersEvent.RegisterRenderers`) |
| `native_block_state_property` | **non** | cité dans la doc de `block_entity_submit`, mais aucune méthode de ce nom dans le SDK |
| `BlockProperties.render_shape` / `occludes` | oui | JSON `"render_shape": "ENTITYBLOCK_ANIMATED"` et `"occludes": false` ; le premier retire le modèle du bloc du chunk mesh, le second laisse dessiner les faces voisines |

### Signatures exactes qui comptent

```rust
// horizon-mod-vocab/src/host/draw.rs:334 — l'ordre est axe, pivot, vitesse, phase.
fn spin(&mut self, axis: [f32; 3], pivot: [f32; 3], degrees_per_tick: f32, phase: f32);

// :227 — l'ordre est axe, degrés, pivot.
fn rotate_about(&mut self, axis: [f32; 3], degrees: f32, pivot: [f32; 3]);

fn keep(&mut self);
fn still(&mut self);
fn animation_time(&self) -> f64; // ticks + partial tick
fn terrain_model(&mut self, model: ModelRef, options: TerrainModelOptions<'_>)
    -> Result<(), TerrainModelError>;
```

La surface JSON cache les noms des arguments de `spin` : la signature
`[f32; 3], [f32; 3], f32, f32` ne dit pas que le premier est l'axe et le
deuxième le pivot. C'est un piège : inverser les deux compile et donne une
rotation absurde.

`TerrainModelOptions` est `#[non_exhaustive]` : on part de
`TerrainModelOptions::default()` et on utilise les builders
(`with_material`, `with_shade`, `with_tint`, …).

### Le trou de doc sur les propriétés d'état

La doc de `block_entity_submit` dit de lire `facing` avec
« `native_block_state_property` », mais rien de tel n'existe. Les vrais accès
sont :

- `ClientHost::block_state_string(state) -> Option<String>` (accès Metadata),
  qui rend `minecraft:oak_log[axis=y]` ; il faut parser la chaîne ;
- `BlockState::property(&dyn BlockMetadata, "axis")`, mais un hook de submit
  ne reçoit pas de `&dyn BlockMetadata` directement.

Pour ce prototype, l'axe vient du NBT répliqué (`axis`), que le serveur écrit
déjà. C'est plus simple et évite un parse de chaîne par bloc.

### Remplacer le modèle du bloc : `render_shape`

La déclaration de contenu (`data/<id>/horizon/block/<name>.json`) expose
`properties.render_shape` avec `MODEL`, `ENTITYBLOCK_ANIMATED` ou `INVISIBLE`,
et `properties.occludes`. Le test du jeu
`horizon-client/src/mod_content_tests.rs` au commit `0b14f8a` (lignes 1151 et
1162) confirme les valeurs JSON exactes :

```json
{
  "template": "minecraft:oak_log",
  "properties": {
    "occludes": false,
    "render_shape": "ENTITYBLOCK_ANIMATED"
  }
}
```

`render_shape: ENTITYBLOCK_ANIMATED` laisse le modèle blockstate **hors du
chunk mesh** ; le BER est alors seul à dessiner le bloc. C'est la réponse
officielle à « comment remplacer le modèle d'un bloc » : on ne transforme pas
le modèle blockstate, on le retire et on dessine tout dans
`block_entity_submit`. C'est global à tous les états du bloc, pas conditionnel
à un état ou à une animation. Dans le moteur, `horizon-items/src/blocks.rs:547`
mappe la valeur sur `RenderShape::Animated`, et
`horizon-client-render/src/mesher.rs:1126` ne pose le modèle que si
`render_shape == RenderShape::Model`.

`occludes: false` est nécessaire avec un modèle non plein : sans lui, le
mesher cullerait les faces des voisins tournées vers le bloc, et l'espace
laissé vide par le rotor laisserait voir des trous. Le test du jeu montre
aussi l'effet de bord : `solid_render` devient faux et la dampening de lumière
vaut 1, comme des feuilles.

## Implémentation

### Fichiers

- `mods/create/src/render.rs` — registration, résolution, submit, phase.
- `mods/create/src/lib.rs` — ajout de `mod render;`, du hook
  `block_entity_submit` dans `driven_part!`, de `standalone_models` et
  `model_baking_completed`, et du `block_entity_sync` serveur ciblé.
- `mods/create/assets/create/models/block/` :
  - `shaft_rotor.json` — axe 2×16×2 + croix de 4 ailettes, orienté +Y ;
  - `cogwheel_rotor.json` — axe, disque 8×2×8, 8 dents ;
  - `large_cogwheel_rotor.json` — axe, disque 12×2×12, 8 dents ;
  - `rotor_hub.json` — moyeu statique 4×4×4, dessiné par le BER sous le rotor.
- `mods/create/data/create/horizon/block/{shaft,cogwheel,large_cogwheel}.json` —
  `"render_shape": "ENTITYBLOCK_ANIMATED"` et `"occludes": false` :
  - `ENTITYBLOCK_ANIMATED` laisse le modèle blockstate hors du chunk mesh ; le
    BER dessine tout le bloc. Les blockstates n'ont pas été changés : les
    mêmes modèles pleins servent encore d'icônes d'item via
    `assets/create/items/*.json`, et restent un repli si l'on retire le rendu ;
  - `occludes: false` empêche le mesher de culler les faces des voisins
    tournées vers le bloc (le modèle n'est plus un cube plein). Effet de bord
    assumé : la lumière traverse le bloc et sa dampening vaut 1, comme des
    feuilles. La collision reste celle du template `minecraft:oak_log`.
- Les modèles pleins `block/shaft.json`, `block/cogwheel.json`,
  `block/large_cogwheel.json` restent en place pour les icônes d'item
  (`assets/create/items/*.json`).

### Branchement exact

Dans `driven_part!` (donc pour shaft, les deux cogs, gearbox, clutch,
gearshift, mixer) :

```rust
fn block_entity_submit(
    &self,
    _host: &dyn ClientHost,
    event: &mut BlockEntitySubmitEvent<'_>,
) {
    render::submit(event);
}
```

Dans `impl Hooks for Mod` :

```rust
fn standalone_models(
    &self,
    _context: &RegistrationContext,
    event: &mut StandaloneModelsEvent<'_>,
) {
    render::register_models(event);
}

fn model_baking_completed(
    &self,
    host: &mut dyn ClientHost,
    _event: &mut ModelBakingCompletedEvent,
) {
    render::resolve_models(host);
}
```

`register_models` pousse le moyeu comme id plain et 9 formes (3 familles ×
3 axes) :

```rust
event.models.push("create:block/rotor_hub".to_owned());
StandaloneModelForm::Rotated {
    id: format!("create:block/{name}_rotor_{axis}"),
    model: source.to_owned(), // create:block/shaft_rotor, etc.
    turns,                    // [1,1,0] pour x, [0,0,0] pour y, [1,0,0] pour z
    uvlock: false,
}
```

Les turns reprennent exactement les anciens blockstates : `axis=z` était
`x: 90`, `axis=x` était `x: 90, y: 90`. Le modèle source est donc toujours
dessiné couché sur l'axe du bloc, sans `rotate_about`. Le moyeu, lui, est
dessiné par le BER puisque `render_shape: ENTITYBLOCK_ANIMATED` a retiré le
modèle blockstate du mesh.

### Submit

```rust
pub(crate) fn submit(event: &mut BlockEntitySubmitEvent<'_>) {
    let Ok(part) = Part::decode(&event.entity.nbt) else {
        event.draw.keep();
        return;
    };
    if !matches!(part.kind, PartKind::Shaft | PartKind::SmallCog | PartKind::LargeCog) {
        event.draw.keep();
        return;
    }
    let Some(axis) = Axis::parse(&part.axis) else {
        event.draw.keep();
        return;
    };
    let Some((hub, model)) = models_for(part.kind, axis) else {
        return; // modèles pas encore résolus : ne pas cacher un batch vide
    };
    // 0 RPM est dessiné aussi : moyeu + rotor à l'arrêt, angle figé.
    let speed = part.rpm as f32 * 0.3; // degrés/tick
    let now = event.draw.animation_time();
    let phase = phase_for(event.pos, speed, now);
    let _ = event.draw.terrain_model(hub, TerrainModelOptions::default());
    event.draw.spin(axis_vector(axis), [0.5; 3], speed, phase);
    let drawn = event.draw
        .terrain_model(model, TerrainModelOptions::default())
        .is_ok();
    event.draw.still();
    if drawn {
        event.draw.keep();
    }
}
```

## Axe, angle, interpolation

- **Vitesse** : `rpm * 0.3` degrés par tick. C'est la convention donnée par la
  doc de `spin` (`a shaft at rpm turns rpm * 0.3`), donc 16 RPM = 4,8°/tick,
  un tour en 75 ticks (3,75 s).
- **Sens** : le signe de `rpm`. Le serveur applique déjà `direction` dans
  `Part::driven` (`rpm = ratio.rpm(load.rpm) * direction`) ; deux cogs maillés
  ont donc des `rpm` opposés et tournent en sens inverse. Le sens visuel exact
  autour de +X/+Y/+Z dépend des quarter-turns du baker : il faudra le vérifier
  en jeu et, si un axe tourne à l'envers de la convention Create, inverser le
  signe du turn de cet axe.
- **Axe** : `[1,0,0]`, `[0,1,0]`, `[0,0,1]` selon `axis`.
- **Pivot** : `[0.5, 0.5, 0.5]`, le centre du bloc, en blocs depuis le coin
  nord-ouest bas. `spin` travaille dans l'espace du bloc « whatever the pose ».
- **Interpolation** : `spin` calcule
  `angle = animation_time * degrés_par_tick + phase`, où `animation_time` est
  en ticks **avec le partial tick**. Le jeu tourne la géométrie à chaque frame ;
  le mod n'est pas rappelé tant que le cache `keep` est valide.
- **Continuité de phase** : `phase_for` garde par position
  `(ancienne_vitesse, ancienne_phase)` et renvoie
  `old_speed * now + old_phase - new_speed * now`, pour éviter un saut quand
  le RPM change. À l'arrêt (`speed = 0`), la phase vaut l'angle courant : le
  rotor se fige là où il était, et repart de là au redémarrage. La map est
  bornée à 4096 positions ; au-delà elle est vidée.
- **Cache** : `keep()` est appelé après le dessin. Le hook n'est rappelé que
  si l'état, le block entity, la lumière ou les resource packs changent. Un
  changement de RPM passe par le NBT du block entity, donc par une nouvelle
  révision côté client.

## Sync serveur minimal

`block_entity_update_tag` n'est demandé qu'à l'envoi du chunk et au changement
de bloc. Sans autre appel, le client garde le RPM du moment où il a reçu le
chunk et le rotor est figé. Dans `write_part`, après un `replace_data` réussi
et seulement pour les trois blocs rendus :

```rust
if matches!(
    part.kind,
    PartKind::Shaft | PartKind::SmallCog | PartKind::LargeCog
) {
    host.block_entity_sync(pos);
}
```

`write_part` a déjà un court-circuit `unchanged`, donc l'appel ne part que
quand le payload change réellement. C'est de la réplication de données que le
serveur possède déjà : aucun résultat cinétique n'est modifié. Les packets
partent au début du tick suivant (comportement documenté de
`block_entity_sync`) ; l'interpolation et la phase absorbent ce délai d'un
tick.

## Limites

1. **On ne transforme pas le modèle blockstate ; on le retire.**
   `render_shape: ENTITYBLOCK_ANIMATED` sort le modèle du chunk mesh, et le
   BER dessine tout (moyeu + rotor). Conséquence : sans le renderer
   (ressource manquante, reload raté, modèle non résolu), le bloc est
   **invisible**. C'est le prix du rendu BER-only ; un moyeu statique dans le
   blockstate serait un repli, mais imposerait un second modèle et le problème
   d'occlusion.
2. **`render_shape` est global au bloc.** Il s'applique à tous les états et à
   tout moment ; on ne peut pas garder le modèle blockstate pour certains
   états et l'animer pour d'autres. Un `hide_block_model` conditionnel par
   état serait la plus petite API amont pour ce cas.
3. **Pas de transformation du modèle du bloc lui-même.** Si l'on voulait
   garder le modèle blockstate et le faire tourner, il faudrait un hook de
   transformation du modèle par état (pose appliquée au bake ou au mesh).
   `block_entity_submit` ne dessine que de la géométrie additionnelle ;
   `render_shape` ne fait que retirer le modèle. Pour ce prototype, dessiner
   le rotor en BER suffit.
4. **Pas d'état client par block entity.** `BlockEntityPartState` est
   serveur-only aujourd'hui. La continuité de phase utilise une `RwLock`
   statique bornée, pas un attachment propre.
5. **Pas de lecture directe d'une propriété d'état** dans le hook. On lit le
   NBT `axis`, ou on parse `block_state_string`. La doc mentionne une méthode
   inexistante.
6. **Précision angulaire.** `animation_time` est un `f64`, mais `spin` prend
   des `f32` ; après un très long uptime client, l'angle perd de la précision.
   C'est le même compromis que le reste de l'API de draw.
7. **Horloge locale.** `animation_time` repart de zéro à chaque client et ne
   survit pas à une reconnexion. L'angle est purement visuel, jamais
   autoritaire ; deux joueurs ne voient pas forcément la même phase.
8. **Culling.** Le hook n'est appelé que dans la distance de vue (64 blocs par
   défaut) et pour les chunks chargés/rendus. Le rotor reste dans le bloc, donc
   `block_entity_render_bounding_box` n'a pas besoin d'être élargi.
9. **Assets non testés en jeu.** `cargo horizon-mod build` empaquette les
   JSON mais ne les bake pas. Le risque restant est un modèle standalone ou une
   texture non résolue au premier chargement de ressources ; les ids et les
   textures vanilla utilisées sont valides, et les clés
   `occludes`/`render_shape` (`ENTITYBLOCK_ANIMATED`) sont vérifiées dans les
   tests de contenu du source du jeu, mais seul un lancement client confirmera
   le bake des rotors.
10. **Pas de wasm ici.** Le mod est natif (`[native]`). Les mêmes hooks
   existent pour wasm, mais `RenderAssets` y passe par les imports de frame ;
   ce prototype n'a pas été compilé en wasm.
11. **Clutch/gearshift** ne sont pas encore rendus, bien qu'ils soient des
    arbres. Le `block_entity_submit` est déjà branché sur leurs Parts ; il
    suffit d'ajouter leur famille de modèle dans `models_for`.
12. **Maillage visuel des engrenages.** La phase est locale à chaque bloc et
    démarre à 0 ; les deux modèles ont 8 dents alors que le ratio petit/grand
    est 2:1. Les cogs peuvent donc se chevaucher ou « glisser » visuellement.
    Pour un maillage correct il faudra : un modèle de grand cog à 16 dents (ou
    un pas de dent cohérent), et une phase calculée depuis la position et
    l'orientation du voisin (ou une phase/époque synchronisée par le serveur),
    comme le fait Create avec `kineticRotation`.

## Plus petite API amont nécessaire

Rien n'est bloquant : le prototype est faisable avec 0b14f8a. Les demandes
ci-dessous supprimeraient les contournements :

1. **Lire une propriété d'état depuis un hook client** :
   `ClientHost::block_state_property(state, name) -> Option<&str>` (ou corriger
   la doc de `block_entity_submit` pour pointer `block_state_string` /
   `BlockMetadata`). Aujourd'hui la doc nomme `native_block_state_property`,
   qui n'existe pas.
2. **Un `render_shape` conditionnel par état** : `ENTITYBLOCK_ANIMATED` est
   global au bloc. Un `hide_block_model` par état (ou une variante de
   `block_render_visibility` qui laisse le block entity se dessiner)
   permettrait de garder le modèle statique dans certains états seulement.
   Pas nécessaire pour ce prototype, qui anime tous les états des trois blocs.
3. **Sync automatique du tag** : appeler `block_entity_update_tag` quand
   `replace_data`/`merge_data` change le block entity, ou fournir
   `replace_data_and_sync`. Aujourd'hui l'oubli de `block_entity_sync` est
   silencieux : le rendu se fige sans erreur.
4. **Nommer les arguments dans la surface de `spin`** (axe vs pivot). La
   signature générée les cache, et l'ordre est facile à inverser.
5. **Optionnel** : un état client par block entity (ou un helper de phase
   supporté) pour éviter la map statique ; et un hook de transformation du
   modèle blockstate par état, si l'on veut animer le modèle baked sans le
   retirer.

## Prochaine étape

1. Lancer un client sur CT152 avec un moteur, un shaft, un petit et un grand
   cog : vérifier le bake des 9 formes, la rotation, le sens, les trois axes,
   l'arrêt/redémarrage et un changement de RPM (continuité de phase). Faire
   tourner deux cogs maillés côte à côte pour juger la phase et le nombre de
   dents.
2. Vérifier les logs de chargement de ressources : une forme manquante est
   supprimée en silence côté géométrie (seul un log la nomme).
3. Si le rendu est validé, généraliser `render.rs` en table
   `PartKind -> famille de modèle`, ajouter clutch/gearshift, puis décider si
   le moyeu statique reste, si les rotors gagnent un modèle plus fidèle
   (16 dents pour le grand cog) et si `occludes: false` est acceptable pour la
   lumière.
4. Mesurer le coût réseau du `block_entity_sync` sur un réseau de quelques
   centaines de nœuds : il ne part qu'au changement, mais un réseau qui change
   de RPM à chaque tick en enverrait un par nœud et par tick.
5. Ne pas exporter ce prototype en serveur sans le test client : le serveur
   seul ne charge pas les hooks de rendu, et le `block_entity_sync` ajouté est
   inutile sans client.

## Validation exécutée (CT152, `/work/agent-render`)

```text
cargo horizon-mod check        OK — 398 items d'API, 12 hooks, 27 traits
cargo fmt --all -- --check     OK (après `cargo fmt --all` ; le SDK vendoré
                               demandait deux reformatages de build.rs)
cargo test                     OK — 32 tests, dont 5 dans render.rs
cargo clippy --all-targets -- -D warnings   OK
cargo horizon-mod build        OK — target/horizon-mod/create.hmod
cargo horizon-mod check target/horizon-mod/create.hmod
                               OK — native-mod, 70 133 octets,
                               SHA-256 d4c54c88…cdc014e5
```

Le paquet contient les trois modèles `*_rotor.json` et `rotor_hub.json`.
