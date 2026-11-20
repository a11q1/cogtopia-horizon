# Create — slices cinétiques P0/P1 sur le SDK courant

État au **20 novembre 2026**. Deux slices écrits directement contre l'API
Horizon 0.2, compilés et **validés en jeu** sur un serveur jetable. Ce n'est
pas une migration du port legacy : c'est une chaîne SDK indépendante qui prouve
le tick, le NBT, les ratios et les commandes.

## Livrable

| Élément | Valeur |
|---|---|
| Projet | `mods/create/` |
| API | 0.2, SDK `0b14f8acfd97fa2c750e42795249dcc981178ca4` |
| Blocs | `creative_motor`, `shaft`, `cogwheel`, `large_cogwheel`, `gearbox`, `clutch`, `gearshift` |
| Tests | **21** (réseau, ratios, clutch, gearshift, NBT v1→v2, commandes) |
| Paquet 0b14f8a | 40 680 o, SHA-256 `cf44805a2a9d9e168a9ba4b6d5eece16d8dde5a2a01cbaf76ef4590d56c1abef` |
| Paquet 5ef7734 (validation) | 40 679 o, SHA-256 `f941fdb46ba07cba69f7bc2486fadb357c057ec6d95dfd1be6b8edd86095460e` |

`cargo horizon-mod check` : **261 items d'API**, 3 Part kinds, 1 capacité,
9 hooks, 61 champs/variantes, 82 méthodes, 17 traits, 70 types.

## Modèle

- moteur : entraîne les nœuds de ses six faces ;
- arbre / engrenage : continue le long de son `axis` ;
- deux engrenages de même axe se maillent latéralement, rapport
  `taille_moteur / taille_menée` (petit → grand = 1/2, grand → petit = 2) ;
- boîte de vitesses : couple deux faces à 1:1, seul virage 90° du slice ;
- clutch : transmet comme un arbre sans redstone, ouvre le réseau quand elle
  est alimentée ;
- gearshift : transmet toujours, inverse le sens en aval quand elle est
  alimentée ; les RPM sont signés et un maillage d'engrenages inverse aussi le
  sens ;
- 4 096 nœuds maximum ; 8 SU par arbre/clutch/gearshift/petit engrenage/boîte,
  16 SU par grand engrenage, 64 SU par RPM ;
- surcharge → `overstressed`, RPM délivré 0 ; moteur arrêté → `idle` ;
- nœud non atteint → `idle`, source effacée.

Le calcul tourne au `level_tick_pre` serveur, sur un registre de niveau
(`Holder::Level`, session seulement). Chaque block entity reste la source de
vérité persistée : écriture seulement quand une valeur change, publication aux
clients par `block_entity_update_tag`.

## Validation en jeu

Serveur jetable sur **CT152**, Horizon nightly `5ef7734`, engine exporté avec
le mod compilé (`native-build --server-output`, profil optimisé, 21 s).

| Scénario | Résultat |
|---|---|
| Ancien réseau v1 rechargé | migré en v2, 4 arbres, 32 RPM, ratio 1/1 |
| Petit → grand engrenage | 16 → 8 RPM, ratio 1/2 |
| Arbre après la boîte de vitesses | 8 RPM sur l'axe z, distance 6 |
| Surcharge 72 SU / 64 SU à 1 RPM | `overstressed`, RPM 0 |
| Retrait des nœuds en trop | retour à `running`, 56 SU / 64 SU |
| Arrêt / redémarrage à 32 RPM | ratio 1/2 et virage conservés |
| Clutch sans redstone | 3 nœuds, 24 SU, clutch `running` |
| Clutch alimentée | moteur seul (8 SU), clutch `powered:true`, aval `idle` |
| Retrait du redstone | réseau restauré, 24 SU |
| Redémarrage avec redstone | clutch toujours ouverte |
| Gearshift sans redstone | +16 en aval |
| Gearshift alimentée | -16 en aval |
| Moteur -16 + gearshift alimentée | +16 en aval |
| Redémarrage avec gearshift alimentée | `powered:true`, inversion conservée |

Journaux : `s2-server.log`, `cl-server.log`, `gs-server.log` ; transcripts :
`s2-transcript.txt`, `cl-transcript.txt`, `gs-transcript.txt` ; scripts de
test : `s2-in-game-a.sh`, `-b.sh`, `-c.sh`, `cl-in-game.sh`, `gs-in-game-a.sh`,
`gs-in-game-b.sh`.

## Preuves

| Fichier | Contenu |
|---|---|
| `reports/create-mod-p0/create-test.log` | 13 tests du slice 1 |
| `reports/create-mod-p0/s2-test.log` | 18 tests du slice 2 |
| `reports/create-mod-p0/cl-test.log` | 19 tests avec la clutch |
| `reports/create-mod-p0/cl-check.log` | `horizon-mod check`, 261 items |
| `reports/create-mod-p0/cl-server.log` | clutch ouverte/fermée et persistance |
| `reports/create-mod-p0/gs-test.log` | 21 tests avec la gearshift |
| `reports/create-mod-p0/gs-server.log` | inversion et persistance |
| `reports/create-mod-p0/s2-check.log` | `horizon-mod check`, 260 items |
| `reports/create-mod-p0/s2-clippy.log` | clippy `-D warnings` |
| `reports/create-mod-p0/s2-pkg-check.log` | `check` du paquet |
| `reports/create-mod-p0/s2-server.log` | démarrage, mod chargé, surcharge |
| `reports/create-mod-p0/s2-server-build.log` | export serveur, 21 s |
| `reports/create-mod-p0/s2-artifact.sha256` | taille et hash du paquet |

## Ce que ces slices ne prouvent pas

- Pas de parité Create : ni tapis, bras, presse, bassin, trains, ni
  contraptions.
- Pas de rendu animé : les blocs sont des modèles statiques.
- Pas de test à deux clients ni de prédiction client.
- Pas d'engrenages coniques verticaux ni d'axes verticaux complets ; la
  gearshift inverse un réseau existant mais ne change pas de rapport.
- Le serveur de validation est un monde jetable sur CT152 ; le pin déployé
  `b99cab5` de CT137 n'a pas bougé.
- Le paquet 0b14f8a n'a pas été lancé ; c'est la même source recompilée sans
  changement d'API contre `5ef7734` qui a été testée.

## Suite

1. Clutch et gearshift (contrôle redstone, inversion).
2. Brancher les premières machines legacy (press, belt, basin) sur ce réseau.
3. Rendu animé des arbres et engrenages, puis validation à deux clients.
4. Étendre la validation au build 0b14f8a du dépôt avant de changer un pin.
