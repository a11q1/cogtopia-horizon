# Create — slices cinétiques P0/P3

Deux slices sur le SDK Horizon courant (API 0.2) : un moteur créatif, des
arbres, des engrenages, une boîte de vitesses, un réseau RPM/stress tické, du
NBT persistant et des commandes de diagnostic. Ce n'est pas le port complet de
Create : ni contraptions, ni rendu complet ; le rendu animé des arbres et
engrenages est un prototype client (voir « Rendu client »).

## Contenu

| Élément | Id | Rôle |
|---|---|---|
| Creative Motor | `create:creative_motor` | source de rotation, RPM réglable 0–256 |
| Shaft | `create:shaft` | transmet le long de son `axis` |
| Cogwheel | `create:cogwheel` | petit engrenage (taille 1) |
| Large Cogwheel | `create:large_cogwheel` | grand engrenage (taille 2) |
| Gearbox | `create:gearbox` | couple deux faces à 1:1, virage 90° |
| Clutch | `create:clutch` | transmet tant qu'elle n'est pas alimentée en redstone |
| Gearshift | `create:gearshift` | inverse le sens du réseau quand elle est alimentée |
| Mechanical Press | `create:mechanical_press` | machine terminale : presse un item quand le réseau tourne |
| Belt | `create:belt` | tapis 8 slots, transfère vers un autre tapis ou un conteneur |
| Mechanical Mixer | `create:mechanical_mixer` | nœud terminal, anime le bassin situé dessous |
| Basin | `create:basin` | 6 entrées + 1 sortie, recettes de mélange en 60 ticks |
| Mechanical Saw | `create:mechanical_saw` | nœud terminal : scie un item quand le réseau tourne |
| Encased Fan | `create:encased_fan` | machine terminale, 1 entrée + 1 sortie, modes wash/smoke/blast |

Le moteur entraîne les nœuds de ses six faces. Un arbre ou un engrenage
continue le long de son `axis`. Deux engrenages de même axe se maillent
latéralement, avec un rapport `taille_moteur / taille_menée` : petit → grand
divise par 2, grand → petit double. Un virage à 90° exige une boîte de
vitesses. Une clutch se comporte comme un arbre tant qu'aucun signal redstone
ne l'alimente ; alimentée, elle ouvre le réseau (les nœuds en aval tombent en
`idle`). Une gearshift transmet toujours, mais inverse le sens de rotation en
aval quand elle est alimentée. Les RPM sont signés : un maillage d'engrenages
inverse aussi le sens. Une presse est un **nœud terminal** : elle prend la
rotation mais ne la transmet pas, et n'usine que si le réseau tourne. Elle
expose une capacité `horizon:items` à deux slots (0 = entrée, 1 = sortie) :
un tapis peut l'alimenter, un hopper peut prélever la sortie. Un tapis a besoin d'un réseau en
marche : si un de ses voisins est un moteur ou un nœud cinétique `running` à
RPM non nul, il avance d'un slot toutes les 5 ticks dans sa direction `facing`
et livre au bloc devant (autre tapis ou conteneur vanilla). La puissance se
propage le long de la ligne de tapis ; sans source, les tapis retiennent leurs
items. Un bassin mélange si le mixer juste au-dessus est `running` : 6 slots
d'entrée, 60 ticks par lot, capacité `ITEMS` de 7 slots (0–5 entrées, 6
sortie). Un ventilateur encastré (`encased_fan`) est aussi un nœud terminal :
il usine si son réseau est `running` à RPM non nul, avec un slot d'entrée, un
slot de sortie (64 par slot), 40 ticks par pièce, et trois modes persistés
(`wash`, `smoke`, `blast`). Sa capacité `ITEMS` expose 0 = entrée, 1 = sortie.
Changer de mode remet la progression partielle à zéro.

## Réseau cinétique

- jusqu'à **4 096** nœuds par moteur ;
- **8 SU** par arbre, clutch, gearshift, petit engrenage ou boîte ; **16 SU**
  par grand engrenage, presse, mixer, scie ou ventilateur ;
- capacité **64 SU par RPM** ;
- à 16 RPM : 1 024 SU ; au-delà, `overstressed` et **0 RPM** ;
- un moteur arrêté est `idle`, pas surchargé ;
- un nœud qu'aucun moteur n'atteint est remis à `idle` (source effacée).

Le calcul tourne au `level_tick_pre` côté serveur. Chaque block entity écrit
son NBT seulement quand la valeur change, puis le publie aux clients via
`block_entity_update_tag`. Les arbres et les deux engrenages sont en plus
resynchronisés par `block_entity_sync` à chaque changement de payload, pour que
le rendu client voie le nouveau RPM.

## Rendu client (prototype)

`src/render.rs` dessine un rotor qui tourne sur le client, sans changer le
réseau cinétique :

- les modèles sources `create:block/{shaft,cogwheel,large_cogwheel}_rotor` sont
  enregistrés par `standalone_models` (une forme tournée par axe) avec le moyeu
  `create:block/rotor_hub`, puis résolus dans `model_baking_completed` ;
- `block_entity_submit` lit `kind`, `axis` et `rpm` dans le NBT répliqué,
  dessine le moyeu statique puis le rotor avec `terrain_model` ;
- `spin(axe, pivot, rpm * 0.3, phase)` fait tourner la géométrie sur l'horloge
  d'animation du client, partial tick compris ; `keep` met le résultat en
  cache et le jeu continue à la faire tourner ;
- les trois blocs déclarent `render_shape: ENTITYBLOCK_ANIMATED` et
  `occludes: false` : leur modèle blockstate n'est pas dans le chunk mesh, le
  block entity renderer dessine tout le bloc, et les faces des voisins sont
  dessinées. Sans le renderer, le bloc est invisible ;
- les icônes d'item gardent les anciens modèles pleins.

Le sens vient du signe de `rpm` (`direction` déjà appliqué par le serveur).
Aucun test en jeu n'a encore été fait pour ce prototype.

## NBT (version 2)

Moteur : `rpm`, `status`, `shafts`, `cogs`, `gearboxes`, `presses`, `mixers`,
`saws`, `usage`, `capacity`.

Nœud : `kind` (`shaft`, `clutch`, `gearshift`, `cog_small`, `cog_large`,
`gearbox`, `press`, `mixer`, `saw`, `fan`), `axis`, `powered` (0/1,
clutch/gearshift), `direction` (-1/0/1), `status`, `rpm` (signé),
`ratio_num`/`ratio_den`, `usage`, `capacity`, `source` (IntArray[3] ou vide),
`distance`.

Presse en plus : `input` et `output` (compounds d'ItemStack, vides si aucun),
`progress` (0–40), `crafted` (compteur).

Scie : payload version 1, réseau dans le compound imbriqué `net`, plus
`input`/`output` (compounds d'ItemStack), `progress` (0–30) et `crafted`.

Ventilateur en plus : `machine_version` (1), `mode` (`wash`, `smoke`,
`blast`), `input` et `output` (compounds d'ItemStack), `progress` (0–40),
`crafted` (compteur). Ces champs machine suivent leur propre schéma version 1,
stockés à côté du nœud.

Tapis : `facing` (`north`/`south`/`east`/`west`), `slots` (8 compounds
d'ItemStack), `moved` (compteur). La phase de pas est en mémoire de session,
pas dans le NBT.

Les payloads version 1 du premier slice restent lisibles : un nœud sans `kind`
est un arbre, un moteur sans `cogs`/`gearboxes` compte zéro. Ils sont réécrits
en version 2 au tick suivant.

## Commandes

```text
/create info [<x> <y> <z>]
/create setrpm <rpm> [<x> <y> <z>]
/create press insert <item> <count> [<x> <y> <z>]
/create press extract [<x> <y> <z>]
/create belt insert <item> <count> [<x> <y> <z>]
/create belt info [<x> <y> <z>]
/create basin insert <item> <count> [<x> <y> <z>]
/create basin info [<x> <y> <z>]
/create basin extract [<x> <y> <z>]
/create saw insert <item> <count> [<x> <y> <z>]
/create saw info [<x> <y> <z>]
/create saw extract [<x> <y> <z>]
/create fan insert <item> <count> [<x> <y> <z>]
/create fan info [<x> <y> <z>]
/create fan extract [<x> <y> <z>]
/create fan mode <wash|smoke|blast> [<x> <y> <z>]
```

Recettes de presse : cobblestone → stone, stone → stone_bricks, iron_ingot →
iron_block, gold_ingot → gold_block, sand → sandstone. 40 ticks par pièce.

Recettes de bassin (non ordonnées) : 3 wheat → bread, red + brown mushroom +
bowl → mushroom_stew, gold_ingot + apple → golden_apple, 2 sand + gravel →
2 sandstone, cobblestone + gravel → 2 stone. 60 ticks par lot.

Recettes de scie : oak_log → 4 oak_planks, stone → stone_bricks, cobblestone
→ stone. 30 ticks par pièce, une entrée et une sortie de 64.

Recettes du ventilateur, 40 ticks par pièce :
- `wash` : sand → clay_ball ;
- `smoke` : beef → cooked_beef, porkchop → cooked_porkchop ;
- `blast` : iron_ore → iron_ingot, gold_ore → gold_ingot, cobblestone → stone.

`info` lit le moteur ou le nœud sous les pieds du joueur, ou aux coordonnées
données. `setrpm` exige le niveau de permission 2 et ne cible qu'un moteur.
Depuis la console, les coordonnées sont obligatoires.

## Construire et tester

Sur CT152, dans ce dossier :

```sh
cargo horizon-mod check
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/create.hmod
```

Le paquet est un **paquet source natif** : le launcher courant le compile
contre le build Horizon épinglé. Pour l'export serveur :

```sh
horizon-launcher native-build mods/create --version <nightly> \
  --server-output <dir> --trust-native-code --profile optimized
```

## Validation du 20 novembre 2026

- SDK `0b14f8a` : `check` **410 items d'API**, **46 tests**, fmt, clippy,
  paquet `create.hmod` 81 345 o, SHA-256 `0fc84a43…`.
- Serveur jetable CT152, Horizon nightly `5ef7734` : même source recompilée
  sans changement d'API, paquet 81 341 o, SHA-256 `79f3590f…`.
- En jeu : migration v1 → v2 d'un réseau existant ; petit → grand engrenage
  16 → 8 RPM (ratio 1/2) ; arbre après la boîte de vitesses à 8 RPM sur l'axe
  z ; surcharge 72 SU / 64 SU à 1 RPM → 0 RPM ; retrait des nœuds en trop →
  `running` ; arrêt/redémarrage à 32 RPM → ratio et virage conservés.
- Clutch : réseau complet à 3 arbres (24 SU) sans redstone ; redstone dessus →
  moteur seul (8 SU), clutch `powered:true` et aval `idle` ; retrait → réseau
  restauré ; arrêt/redémarrage avec redstone → toujours ouvert.
- Gearshift : +16 en aval sans redstone ; redstone → -16 ; moteur à -16 +
  gearshift alimentée → +16 ; arrêt/redémarrage → `powered:true` et inversion
  conservés. Les RPM signés traversent aussi un maillage d'engrenages.
- Presse : 3 cobblestone insérés, 4 s à 16 RPM → 2 stone, 1 cobblestone restant,
  `crafted:2` ; moteur arrêté → `progress:0` et aucun usinage ; redémarrage →
  entrée/sortie/progression conservées, `crafted:4`.
- Tapis : 8 cobblestone insérés dans le premier tapis ; 2 s plus tard le second
  tapis les porte ; 10 s plus tard le coffre contient les 8 ; redémarrage →
  tapis vides et coffre intact.
- Automatisation : 2 tapis → presse → hopper → coffre ; après 12 s la presse a
  `crafted:4` et le coffre 4 stone ; après redémarrage `crafted:8` et 8 stone.
- Tapis sans moteur : 4 cobblestone restent dans le premier tapis, coffre vide ;
  moteur à 16 RPM → les deux tapis avancent, coffre à 4 ; moteur arrêté → les
  4 suivants restent ; redémarrage → coffre à 8, tapis vide.
- Mixer/bassin : 3 wheat → 1 bread, hopper vers coffre ; moteur arrêté → aucun
  mélange ; redémarrage → `crafted:2`, coffre à 2 bread.
- Scie : 2 oak_log → 8 oak_planks, `crafted:2` ; moteur arrêté → entrée tenue ;
  reprise → 12 planks.
- Ventilateur (wash) : 4 sand → 2 clay en 5 s, puis 5 clay après reprise ;
  moteur arrêté → entrée tenue.
- Rendu client : compile et paquet verts, `block_entity_submit` + `standalone
  models` ; pas de test graphique (pas de client graphique sur CT152).
- Non testé : deux clients, rendu graphique réel, survie longue, autres
  machines.

Détail et journaux : `reports/workstreams/create-mod-p0.md` et
`reports/workstreams/create-render-plan.md`.
