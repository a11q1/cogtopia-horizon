# Create — slices cinétiques P0/P1

Deux slices sur le SDK Horizon courant (API 0.2) : un moteur créatif, des
arbres, des engrenages, une boîte de vitesses, un réseau RPM/stress tické, du
NBT persistant et des commandes de diagnostic. Ce n'est pas le port complet de
Create : ni tapis, ni machines, ni contraptions, ni rendu animé.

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

Le moteur entraîne les nœuds de ses six faces. Un arbre ou un engrenage
continue le long de son `axis`. Deux engrenages de même axe se maillent
latéralement, avec un rapport `taille_moteur / taille_menée` : petit → grand
divise par 2, grand → petit double. Un virage à 90° exige une boîte de
vitesses. Une clutch se comporte comme un arbre tant qu'aucun signal redstone
ne l'alimente ; alimentée, elle ouvre le réseau (les nœuds en aval tombent en
`idle`). Une gearshift transmet toujours, mais inverse le sens de rotation en
aval quand elle est alimentée. Les RPM sont signés : un maillage d'engrenages
inverse aussi le sens.

## Réseau cinétique

- jusqu'à **4 096** nœuds par moteur ;
- **8 SU** par arbre, clutch, gearshift, petit engrenage ou boîte ; **16 SU**
  par grand engrenage ;
- capacité **64 SU par RPM** ;
- à 16 RPM : 1 024 SU ; au-delà, `overstressed` et **0 RPM** ;
- un moteur arrêté est `idle`, pas surchargé ;
- un nœud qu'aucun moteur n'atteint est remis à `idle` (source effacée).

Le calcul tourne au `level_tick_pre` côté serveur. Chaque block entity écrit
son NBT seulement quand la valeur change, puis le publie aux clients via
`block_entity_update_tag`.

## NBT (version 2)

Moteur : `rpm`, `status`, `shafts`, `cogs`, `gearboxes`, `usage`, `capacity`.

Nœud : `kind` (`shaft`, `clutch`, `gearshift`, `cog_small`, `cog_large`,
`gearbox`), `axis`, `powered` (0/1, clutch/gearshift), `direction` (-1/0/1),
`status`, `rpm` (signé), `ratio_num`/`ratio_den`,
`usage`, `capacity`, `source` (IntArray[3] ou vide), `distance`.

Les payloads version 1 du premier slice restent lisibles : un nœud sans `kind`
est un arbre, un moteur sans `cogs`/`gearboxes` compte zéro. Ils sont réécrits
en version 2 au tick suivant.

## Commandes

```text
/create info [<x> <y> <z>]
/create setrpm <rpm> [<x> <y> <z>]
```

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

- SDK `0b14f8a` : `check` 261 items d'API, **21 tests**, fmt, clippy, paquet
  `create.hmod` 40 680 o, SHA-256 `cf44805a…`.
- Serveur jetable CT152, Horizon nightly `5ef7734` : même source recompilée
  sans changement d'API, paquet 40 679 o, SHA-256 `f941fdb4…`.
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
- Non testé : deux clients, rendu animé, survie longue, autres machines.

Détail et journaux : `reports/workstreams/create-mod-p0.md`.
