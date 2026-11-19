# Workstream Cogtopia Scripts P0 — inventaire KubeJS, data et deux règles natives

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projet : `/work/cogtopiascripts-p0` (source recopié dans
`mods/cogtopiascripts/` du Vault)
Statut : **P0 livré, aucune prétention de gameplay en jeu.**

## 1. Résumé

Le pack Java embarque **16 scripts KubeJS** (12 dans `server_scripts/`,
4 dans `startup_scripts/`, **1 036 lignes** au total). Ce P0 en **porte 3** dans
un mod natif/data `cogtopiascripts 0.1.0` et documente les 13 autres, sans
Rhino, sans JavaScript et sans recopier de code ou d'asset KubeJS.

| Résultat | Nombre |
| --- | ---: |
| Scripts portés | **3** |
| — en data pur (tags) | 2 |
| — en règle native | 1 |
| Scripts abandonnés (`drop`) | **2** |
| Scripts bloqués | **11** |
| Fichiers de tags livrés | 2 |
| Règles natives livrées | 2 (`stop_endermen` + `light_fix`) |
| Tests unitaires | **16/16** |
| `cargo horizon-mod check` | **vert** (176 items d'API, 6 hooks) |
| Paquet `.hmod` | **21 724 octets** |
| SHA-256 du paquet | `6c9198c6a7fae23a08bcbe8b6133b68f2d8b31692d9b04f6547f6984cec158bc` |

Le script `stop_endermen.js` est compté **une fois** dans « portés » (côté
data) ; sa garde native est la deuxième règle native, en plus du fichier de
tag. Les 3 portés sont donc : deux scripts data (`stop_endermen`, `tags`) et
un script natif (`light_fix`).

La conclusion honnête : seuls 3 scripts sur 16 pouvaient être portés dans la
cible Horizon courante. Les 11 autres dépendent d'items, de types de recettes
ou de mods qui n'existent pas encore dans le port (Create, Create Deco,
DnDesor, Railways, Create SA, Easy Villagers, Sophisticated Backpacks, LootJS,
`simplemagnet`, `justcreatepop`). Aucune recette n'a été inventée pour
contourner un item manquant : ces scripts sont marqués `blocked` avec l'item
ou le mod exact qui manque.

## 2. Méthode et critères

1. Lecture des 16 `.js` dans
   `agency_tools/cogtopia-pack/kubejs/` et comptage réel (1 036 lignes).
2. Lecture de `PORTING_PLAN.md` Lot 10 et de
   `reports/workstreams/sdk-spike.md` (build épinglé, limites du packer).
3. Vérification des hooks dans le SDK `0b14f8a` :
   `entity_mob_griefing`, `entity_place`, `break_block`, `player_break_speed`,
   `item_tooltip`, `entity_join_level`, `ender_entity_teleport`,
   `on_block_placed_by`, `register_commands`, `run_mod_command`.
4. Vérification du chargeur de tags d'Horizon
   (`horizon-items/src/items.rs`, `horizon-client/src/mod_content/load_conditions.rs`) :
   un mod peut écrire sous `data/minecraft/tags/` et `data/c/tags/`
   (`content::check_namespace`), `values` puis `remove` sont appliqués,
   `replace` coupe les couches inférieures.
5. Vérification des types de recettes : le parseur de `horizon-client` accepte
   les types vanilla (`crafting_shaped`, `crafting_shapeless`, …) et les
   composants d'items ; il n'existe aucun type `create:*` dans la cible.
6. Verdict par script selon quatre valeurs seulement :
   `port-data`, `port-native`, `drop`, `blocked`.

Un script n'est déclaré porté que si ses identifiants existent réellement
dans la cible et si la livraison est auto-suffisante (un fichier de tag, ou
une règle native avec ses refus). Un script dont le seul effet restant est
« supprimer des recettes d'un mod absent » est `drop`, pas `port-data` : il
n'y a rien à supprimer.

### 2.1 Fichier data annexe audité

Le pack contient aussi un fichier data hors scripts :
`kubejs/data/minecraft/loot_tables/blocks/light.json`. Il donne à
`minecraft:light` un loot de composants (`block_state` niveau 15,
`custom_data.light_level`, `custom_name` « Light Level 15 »). Il appartient au
même ensemble que `light_drop.js` et `light_swap.js` et reste **bloqué** :

- un mod ne peut pas écrire `data/minecraft/loot_tables/` (seuls les tags
  vanilla sont autorisés par la clôture de contenu) ;
- le format de composants est celui de 1.21.1 (`custom_name` en chaîne JSON),
  pas la forme texte 26.3 vérifiée ;
- `minecraft:light` comme item à composants n'est pas prouvé dans la cible.

Il n'est pas compté comme un 17ᵉ script, mais il est nommé ici pour que le
prochain lot ne le redécouvre pas.

## 3. Tableau des 16 scripts

Légende : **data** = fichier de tag ; **native** = règle serveur ; **drop** =
plus d'effet dans le pack ; **blocked** = dépendance absente, nommée.

| # | Script | Rôle | Verdict | Livraison / cause |
|---:|---|---|---|---|
| 1 | `server_scripts/create_wrench.js` | Ajoute des blocs vanilla/Create/Deco/DnDesor à `create:wrench_pickup` | **blocked** | `create`, `createdeco`, `dndecor` absents ; le namespace `create` n'appartient pas à ce mod |
| 2 | `server_scripts/json_recipes.js` | Recettes Create : copper filling/deploying/sandpaper, item_application, splashing, haunting, compacting, mechanical_crafting, crushing, sequenced_assembly | **blocked** | types `create:*` et items `create:*`/`railways:*` absents |
| 3 | `server_scripts/light/light_drop.js` | Casse de `minecraft:light` → air + item light à composants | **blocked** | budget natif P0 épuisé ; demande `block_drops` + stack `block_state`/`custom_data`/`custom_name` |
| 4 | `server_scripts/light/light_swap.js` | 16 recettes shapeless : light 15 puis cycles 1→15 | **blocked** | `#c:glass_blocks` vide dans la cible nue ; composants 1.21.1 non vérifiés en 26.3 |
| 5 | `server_scripts/recipes_add.js` | 2 recettes 3×3 : 4× `create:refined_radiance_casing`, 4× `create:shadow_steel_casing` | **blocked** | `create:refined_radiance`, `create:shadow_steel` et leurs casings absents |
| 6 | `server_scripts/recipes_remove.js` | Supprime des recettes Sophisticated Backpacks / Create SA / Easy Villagers | **drop** | ces mods sont absents : aucune recette à supprimer |
| 7 | `server_scripts/simplemagnet/simplemagnet.js` | Aimant : sneak-use, tick joueur, attraction des items < 10 blocs | **blocked** | `simplemagnet:simple_magnet` absent ; item use + tick joueur + motion |
| 8 | `server_scripts/simplemagnet/simplemagnet_recipe.js` | Recette shaped de `simplemagnet:simple_magnet` | **blocked** | item de sortie, `create:brass_ingot`, `create:polished_rose_quartz` absents |
| 9 | `server_scripts/stop_endermen.js` | Vide `minecraft:enderman_holdable` | **data + native** | `data/minecraft/tags/block/enderman_holdable.json` + garde `entity_mob_griefing` |
| 10 | `server_scripts/tags.js` | Retire `minecraft:moss_block` de `minecraft:dirt` | **data** | `data/minecraft/tags/item/dirt.json` (`values` vide + `remove`) |
| 11 | `server_scripts/tooltips.js` | Tooltip sur `@justcreatepop` et `create:blaze_burner` | **blocked** | `justcreatepop` et Create absents : un tooltip sur un item absent n'a aucun effet |
| 12 | `server_scripts/trial_pops.js` | LootJS : 15 pops dans les coffres d'essai | **blocked** | LootJS et `justcreatepop` absents ; un mod ne peut pas écrire les loot tables de `minecraft` |
| 13 | `startup_scripts/justcreatepop/justcreatepop.js` | Déclare 15 blocs « pop » (cardinal, cutout, son candle, boîte 2/0/2→14/16/14) | **blocked** | contenu P1 : 15 blocs + blockstates + modèles + textures + cutout |
| 14 | `startup_scripts/light_fix.js` | `minecraft:light` : `destroySpeed=0`, `requiresTool=false` | **native** | `light_fix` : `check_light` à la pose et à la casse ; l'override `destroySpeed` est refusé (API blocs vanilla) |
| 15 | `startup_scripts/modid_change.js` | Renomme KubeJS/Create Deco/Create Encased dans l'écran des mods | **drop** | cosmétique, sans équivalent SDK ; les mods cibles sont absents |
| 16 | `startup_scripts/simplemagnet/simplemagnet.js` | Déclare l'item `simplemagnet:simple_magnet` | **blocked** | l'item et son comportement doivent arriver ensemble (scripts 7 et 8) |

Compteurs compilés dans `SCRIPT_TABLE` et vérifiés par les tests :
`data = 2`, `native = 1`, `drop = 2`, `blocked = 11`.

## 4. Fichiers data portés

Les deux scripts data modifient des tags **vanilla**. La clôture de contenu
d'Horizon autorise explicitement un mod à écrire sous `data/minecraft/tags/` et
`data/c/tags/`, et seulement là pour un namespace qu'il ne possède pas. C'est
pourquoi il n'y a **aucun** fichier sous `data/cogtopiascripts/` : un tag
`cogtopiascripts:…` ne serait lu par personne, alors que les deux scripts
d'origine ciblent `minecraft:enderman_holdable` et `minecraft:dirt`. Écrire ces
tags sous notre propre namespace aurait changé leur identifiant et donc leur
effet.

### 4.1 `data/minecraft/tags/block/enderman_holdable.json`

```json
{
  "replace": true,
  "values": []
}
```

`replace: true` jette les entrées vanilla et celles des packs inférieurs ;
`values: []` ne laisse aucune entrée. C'est exactement
`event.removeAll('minecraft:enderman_holdable')` du script. Le chargeur
d'Horizon journalise un avertissement (« replaces … vanilla's entries are left
out ») : c'est attendu et voulu.

### 4.2 `data/minecraft/tags/item/dirt.json`

```json
{
  "values": [],
  "remove": [
    "minecraft:moss_block"
  ]
}
```

`values` est vide : on n'ajoute aucun item. `remove` est la liste de retrait du
chargeur (`TagLoader.EntryWithSource.remove`) ; elle s'applique **après** les
valeurs du fichier et après celles de vanilla. `replace` est absent : la tag
`minecraft:dirt` garde donc tous ses autres items. C'est exactement
`event.remove('minecraft:dirt', 'minecraft:moss_block')`.

### 4.3 Recettes : rien de porté, volontairement

Aucune recette n'a été créée. Les candidates étaient :

| Recette d'origine | Pourquoi elle n'est pas portée |
| --- | --- |
| `kubejs:light_base_crafting` + 15 `light_cycle_*` | sortie `minecraft:light` à composants `block_state`/`custom_data`/`custom_name` ; entrée `#c:glass_blocks` vide dans la cible nue |
| `recipes_add` (casings) | items `create:refined_radiance`/`shadow_steel` absents |
| `simplemagnet_recipe` | item de sortie et items Create absents |
| `json_recipes` (toutes) | types `create:filling|deploying|sandpaper_polishing|item_application|splashing|haunting|compacting|mechanical_crafting|crushing|sequenced_assembly` absents |

Aucun identifiant `kubejs:*` n'a été recopié : le namespace `kubejs`
n'appartient pas à ce mod. Si une recette est portée plus tard, son identifiant
devra être `cogtopiascripts:<nom>` (changement d'ID assumé) ou rester
`kubejs:<nom>` uniquement si KubeJS est réellement absent et que le namespace
est cédé par décision explicite — ce n'est pas le cas ici.

## 5. Règles natives

Les deux règles sont dans `src/lib.rs`, avec une fonction de décision pure
(testable sans jeu) et des refus nommés dans `RuleRefusal`.

### 5.1 `stop_endermen` — `entity_mob_griefing`

Le script vidait la tag `minecraft:enderman_holdable`, ce qui empêche un
enderman de **prendre** un bloc (`EndermanTakeBlockGoal.canUse` teste
`can_grief` **puis** la tag). La garde native refuse le grief de
`minecraft:enderman` : le moteur consulte `entity_mob_griefing` pour la prise
**et** pour la pose du bloc déjà porté (`enderman.rs`, lignes 493 et 547).

Décision : `enderman_grief_outcome(Some("minecraft:enderman")) = Applied`,
tout le reste `Refused`.

| Refus explicite | Effet |
| --- | --- |
| `minecraft:endermite`, `minecraft:zombie`, `minecraft:shulker`, `minecraft:player`, chaîne vide | aucun changement de `can_grief` |
| handle d'entité périmé ou type illisible | aucun changement |
| spawn, téléportation, colère, attaques | **non annulés** : ce ne sont pas des actions de grief, et le script d'origine ne les touchait pas |
| `minecraft:enderman` portant déjà un bloc | la pose est refusée aussi : comportement voulu « l'enderman ne modifie plus le monde » |

La version « annuler le spawn ou la téléportation », suggérée dans la consigne,
n'a **pas** été implémentée : elle supprimerait les endermen du monde et
casserait les fermes, alors que le script d'origine ne fait que retirer le
droit de porter un bloc. Le refus est documenté et testé.

### 5.2 `light_fix` — `check_light`

Le script d'origine modifie les propriétés du bloc `minecraft:light` :
`destroySpeed = 0`, `requiresTool = false`. Le SDK n'expose cette surcharge que
pour les blocs qu'un mod **déclare** ; il n'y a pas d'override de propriété
pour un bloc vanilla. Le port garde donc la partie « lumière » :

- `entity_place` : quand l'état placé est `minecraft:light`, la règle résout le
  niveau du `placer` et appelle `LevelRef::check_light(host, pos)`. La
  vérification est mise en file pour la prochaine mise à jour de lumière,
  donc après l'écriture du bloc.
- `break_block` : même chose à la casse ; l'événement précède le retrait, la
  vérification s'applique après, quand la cellule est de l'air.

Décision : `light_fix_outcome(Some("minecraft:light")) = Applied`, tout le
reste `Refused`.

| Refus explicite | Effet |
| --- | --- |
| `minecraft:glowstone`, `minecraft:sea_lantern`, `minecraft:air`, `minecraft:light_block`, chaîne vide | aucune vérification |
| pose sans `placer` | refus (`no_placer`) |
| `placer` sans niveau lisible | refus (`no_level`) |
| casse sans joueur agissant (console, bloc, retrait asynchrone) | refus (`no_acting_player`) |
| `check_light` répond `false` (niveau périmé, chunk non chargé, hors hauteur, client) | refus (`light_check_refused`) |
| `destroySpeed = 0` / `requiresTool = false` | **non porté** : l'API ne surcharge pas les propriétés d'un bloc vanilla |

Conséquence : `light_fix` est porté comme **mise à jour de lumière**, pas comme
« bloc cassable instantanément ». Le rapport ne prétend pas que le bloc
`minecraft:light` se casse en un clic dans Horizon. La suite propose
`player_break_speed` comme extension P1 (le hook existe et donne
`original_speed`/`new_speed`, mais l'événement ne porte qu'un `state: u32` de
jeu, sans conversion directe vers un `BlockState` d'API ; il faudrait retrouver
le niveau par le joueur, puis itérer les niveaux chargés).

### 5.3 Tests des règles

`src/tests.rs` couvre, entre autres :

- `enderman_guard_applies_only_to_endermen` : 5 kinds refusés, enderman accepté,
  handle absent refusé ;
- `light_fix_applies_only_to_minecraft_light` : 5 blocs refusés, light accepté,
  état absent refusé ;
- `enderman_guard_names_its_refusals` et `light_fix_names_its_refusals` :
  chaque variante de `RuleRefusal` a un jeton stable, et les libellés
  `spawn`/`teleport` sont explicitement absents ;
- `refusal_labels_are_stable_tokens` : unicité et forme `[a-z_]`.

## 6. Éléments bloqués, par mod

### Create et addons

- Types de recettes : `create:filling`, `create:deploying`,
  `create:sandpaper_polishing`, `create:item_application`, `create:splashing`,
  `create:haunting`, `create:compacting`, `create:mechanical_crafting`,
  `create:crushing`, `create:sequenced_assembly`.
- Items : `create:refined_radiance`, `create:refined_radiance_casing`,
  `create:shadow_steel`, `create:shadow_steel_casing`,
  `create:powdered_obsidian`, `create:polished_rose_quartz`,
  `create:chromatic_compound`, `create:brass_ingot`, `create:cogwheel`,
  `create:encased_fan`, `create:fluid_tank`, `create:blaze_burner`.
- Tags : `create:wrench_pickup`, `create:seats`.
- `create_sa:brass_jetpack_chestplate` et toutes les sorties
  `create_sa:*` visées par `recipes_remove`.
- `railways:track_phantom`, `railways:track_incomplete_phantom`.
- `createdeco:*` : bars, overlays, hulls, supports, sheet metals et mesh
  fences (la liste complète est dans `create_wrench.js`, lignes 24–56).
- `@dndecor` : tous les blocs DnDesor.

### Simplemagnet

- `simplemagnet:simple_magnet` (item), son tooltip, son clic-droit accroupi,
  son tick joueur et l'appel de motion sur les entités `minecraft:item`.
- La recette dépend en plus de `create:brass_ingot` et
  `create:polished_rose_quartz`.

### Justcreatepop

- 15 items/blocs : `azu_pop`, `beardy_pop`, `block_pop`, `chosen_pop`,
  `dave_pop`, `deo_pop`, `eggs_pop`, `foxy_pop`, `frog_pop`, `kev_pop`,
  `rofo_pop`, `silent_pop`, `stam_pop`, `thro_pop`, `vee_pop`.
- Les deux loot tables
  `minecraft:chests/trial_chambers/reward` et `reward_ominous`
  (LootJS, plus l'écriture hors tags impossible).

### Autres

- `sophisticatedbackpacks:*upgrade*`, `sophisticatedbackpacks:stack_upgrade_tier_4`,
  `sophisticatedbackpacks:stack_downgrade_tier_1..3` (recettes à supprimer).
- `easy_villagers:auto_trader|farmer|breeder|converter|iron_farm|incubator|inventory_viewer`.
- `minecraft:light` à composants `block_state`, `custom_data`, `custom_name`.
- `#c:glass_blocks` (tag de convention vide sans mod de contenu qui la remplit).

## 7. Validation sur CT 152

Toutes les commandes ont été exécutées dans `/work/cogtopiascripts-p0`, avec
le SDK copié depuis le spike (`0b14f8a`, même build) et **aucun** `.horizon`,
`target` ni `.hmod` dans le Vault.

### 7.1 `cargo horizon-mod check`

```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 36.78s
Cogtopia Scripts uses 176 items of the API (2 Part kinds, 1 associated item,
1 capability, 40 fields or variants, 6 hooks, 15 hook arguments, 1 macro,
49 methods, 15 traits, 46 types). Made for 0b14f8a.
```

Deux avertissements d'analyse, non bloquants : `RunModCommandEvent` et
`wire::Refused` sont construits champ par champ (même famille d'avertissement
que `AttachmentType`/`RegisterCommandsEvent` sur `cogtopiaclaims`). Aucun
avertissement de hook manquant.

### 7.2 `cargo test`

```
running 16 tests
test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### 7.3 `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/cogtopiascripts.hmod
```

Taille : **21 724 octets**.

### 7.4 `cargo horizon-mod check target/horizon-mod/cogtopiascripts.hmod`

```
cogtopiascripts 0.1.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/
e59da9094f0c2fdda6c627fe9eff22dec6a906f0, for 26.3)
  21724 bytes, SHA-256
  6c9198c6a7fae23a08bcbe8b6133b68f2d8b31692d9b04f6547f6984cec158bc, unsigned
```

### 7.5 Contenu du paquet

```
     1178  horizon-mod.toml
     8855  Cargo.lock
      830  Cargo.toml
     6308  README.md
       38  data/minecraft/tags/block/enderman_holdable.json
       65  data/minecraft/tags/item/dirt.json
    21437  src/lib.rs
    11204  src/tests.rs
    24857  uses.json
```

Aucun `.horizon`, `target` ou `.hmod` dans le Vault ; `src/tests.rs` est inclus
dans le paquet comme les autres P0, ce qui ne change pas le binaire natif.

## 8. Limites honnêtes

- **Aucune validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. Les deux tags, les deux règles et la commande sont
  prouvés au niveau API, tests et paquet, pas dans un monde.
- **Le packer ne résout pas les IDs de data** : `cargo horizon-mod check`
  accepte le paquet sans vérifier que `minecraft:enderman_holdable` existe
  réellement dans la cible ; les tests locaux valident la structure et le JSON,
  pas le chargement. Limite déjà documentée par le spike SDK.
- **`light_fix` est partiel** : `check_light` oui, `destroySpeed = 0` non.
  L'API ne permet pas de surcharger les propriétés d'un bloc vanilla.
- **`#c:glass_blocks` est vide** dans la cible nue : même si le format de
  recette était validé, `light_swap` ne serait pas utilisable sans un mod de
  contenu qui remplit la tag de convention.
- **`recipes_remove` et `modid_change` sont `drop`**, pas portés : si
  Sophisticated Backpacks, Create SA, Easy Villagers, Create Deco ou Create
  Encased reviennent dans le pack, ces deux scripts devront être réévalués.
- **La cible Horizon actuelle n'a pas Create** : les 10 scripts qui en dépendent
  (1, 2, 5, 8, 11, 16 et une partie de 6) ne peuvent pas être testés avant le
  port Create et de ses types de recettes.

## 9. Suite proposée

1. **P1 simplemagnet** (scripts 7, 8, 16) : déclarer l'item, son `ItemPart`
   (clic-droit accroupi, tooltip), le tick joueur et l'attraction des entités
   `minecraft:item`. La recette attend Create pour `brass_ingot` et
   `polished_rose_quartz`.
2. **P1 justcreatepop** (scripts 11, 12, 13) : 15 blocs content (`cardinal`,
   cutout, boîte, son candle), blockstates/modèles/textures, puis un modifier
   de loot pour les deux coffres d'essai. C'est un lot contenu, pas un lot
   script.
3. **P1 light** (scripts 3, 4 + loot table annexe) : d'abord faire valider par
   le packer/le jeu la forme 26.3 des composants `block_state`/`custom_data`/
   `custom_name` et une variante de recette avec `#c:glass_blocks` ; ensuite
   porter `light_drop` via `block_drops` et `light_swap` via des recettes
   `cogtopiascripts:light_*` (ID changés, documentés). L'override
   `destroySpeed` reste refusé tant que l'API ne l'expose pas.
4. **Create** : quand les types `create:*` et les items de base existent,
   reprendre `json_recipes`, `recipes_add`, `create_wrench` et
   `simplemagnet_recipe`. `create_wrench` restera bloqué par le namespace
   `create` : il faudra soit une API de tag inter-mod, soit une décision
   explicite de céder `create` au port Create, soit que Create lui-même
   déclare la tag.
5. **Validation en jeu** sur le client de laboratoire (`cogtopia-rust-lab`) :
   poser/casser un `minecraft:light` et vérifier `check_light` ; placer un
   enderman avec un bloc et vérifier qu'il ne le pose plus ; casser un bloc
   `minecraft:moss_block` et vérifier la tag `minecraft:dirt`.
6. **Demandes amont** :
   - override de propriétés (`destroySpeed`, `requiresTool`) pour un bloc
     vanilla ;
   - validation des IDs de data au `check`/`build` (le spike l'a déjà signalé) ;
   - forme de recette à composants documentée pour 26.3 ;
   - API de modifier de loot table pour un namespace qui n'est pas
     `minecraft`, afin de remplacer LootJS sans écrire dans les tables
     vanilla.

## 10. Reproductibilité

```sh
# sur CT 152
mkdir -p /work/cogtopiascripts-p0
rsync -a --exclude target --exclude .horizon \
  /root/vault/20-projects/cogtopia/horizon/mods/cogtopiascripts/ \
  root@10.10.10.60:/work/cogtopiascripts-p0/
# SDK du même build (ou `cargo horizon-mod new` pour le télécharger)
cp -a /work/sdk-spike/sable-spike/.horizon /work/cogtopiascripts-p0/.horizon
cd /work/cogtopiascripts-p0
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/cogtopiascripts.hmod
sha256sum target/horizon-mod/cogtopiascripts.hmod
```

Le source seul est dans
`mods/cogtopiascripts/` (manifeste, `Cargo.toml`, `src/`, `data/`, README).
