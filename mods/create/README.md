# Create — P0 vertical slice

Premier mod `create` sur le SDK Horizon courant (API 0.2) : un moteur créatif,
des arbres, un réseau cinétique tické, du NBT persistant et des commandes de
diagnostic. Ce n'est pas le port complet de Create : ni engrenages, ni
boîtes de vitesses, ni tapis, ni contraptions, ni rendu animé.

## Contenu

| Élément | Id | Rôle |
|---|---|---|
| Creative Motor | `create:creative_motor` | source de rotation, RPM réglable 0–256 |
| Shaft | `create:shaft` | transmet la rotation le long de son `axis` |

Le moteur entraîne les arbres de ses six faces. Un arbre ne transmet que vers
un arbre **colinéaire** : un virage exige un engrenage, absent de ce slice.

## Réseau cinétique

- jusqu'à **4 096** arbres par moteur ;
- **8 SU** par arbre, capacité **64 SU par RPM** ;
- à 16 RPM : 1 024 SU, soit 128 arbres ; au-delà le réseau est
  `overstressed` et délivre **0 RPM** ;
- un moteur arrêté est `idle`, pas surchargé ;
- un arbre qu'aucun moteur n'atteint est remis à `idle` (source effacée).

Le calcul tourne au `level_tick_pre` côté serveur. Chaque block entity écrit
son NBT seulement quand la valeur change, puis le publie aux clients via
`block_entity_update_tag`.

## NBT (version 1)

Moteur : `rpm` (Int), `status` (String), `shafts`, `usage`, `capacity` (Int).

Arbre : `axis` (String), `status`, `rpm`, `usage`, `capacity`,
`source` (IntArray[3] ou vide), `distance` (Int).

## Commandes

```text
/create info [<x> <y> <z>]
/create setrpm <rpm> [<x> <y> <z>]
```

`info` lit le moteur ou l'arbre sous les pieds du joueur, ou aux coordonnées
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
contre le build Horizon épinglé (`cargo horizon-mod build` ne produit pas de
bibliothèque). Pour l'export serveur :

```sh
horizon-launcher native-build mods/create --version <nightly> \
  --server-output <dir> --trust-native-code --profile optimized
```

## Validation du 20 novembre 2026

- SDK `0b14f8a` : `check` 256 items d'API, 13 tests, fmt, clippy, paquet
  `create.hmod` 25 393 o, SHA-256 `4d910c51…`.
- Serveur jetable CT152, Horizon nightly `5ef7734` : source recompilée sans
  aucun changement d'API (les 256 items sont identiques), paquet 25 391 o,
  SHA-256 `942d86f0…`, build launcher 26 s.
- En jeu : moteur 16 RPM + 2 arbres → `running`, 16 SU / 1 024 SU ; `setrpm 64`
  → 64 RPM ; 10 arbres à 1 RPM → `overstressed`, 0 RPM ; casse de l'arbre 5 →
  réseau de 4 arbres `running`, orphelins `idle` ; arrêt/redémarrage →
  rpm 32 et réseau conservés.
- Non testé : deux clients, rendu animé, survie longue, autres machines.

Détail et journaux : `reports/workstreams/create-mod-p0.md`.
