# Create — P0 vertical slice sur le SDK courant

État au **20 novembre 2026**. Premier mod `create` écrit directement contre
l'API Horizon 0.2, compilé et **validé en jeu** sur un serveur jetable. Ce
n'est pas une migration du port legacy : c'est un slice indépendant qui prouve
la chaîne SDK, le tick, le NBT et les commandes.

## Livrable

| Élément | Valeur |
|---|---|
| Projet | `mods/create/` |
| API | 0.2, SDK `0b14f8acfd97fa2c750e42795249dcc981178ca4` |
| Blocs | `create:creative_motor`, `create:shaft` |
| Tests | **13** (réseau, NBT, commandes, publication) |
| Paquet 0b14f8a | 25 393 o, SHA-256 `4d910c51a386a1c08bf1c86d279954546f350c977c06191bd93e49d90f7e2f81` |
| Paquet 5ef7734 (validation) | 25 391 o, SHA-256 `942d86f0e254a7edec23a9e31ac2b0ef5eafd83ccbae8947d711d5a6cc28764b` |

`cargo horizon-mod check` : **256 items d'API**, 3 Part kinds, 1 capacité,
9 hooks, 62 champs/variantes, 78 méthodes, 17 traits.

## Modèle

Le moteur entraîne les arbres de ses six faces ; un arbre transmet uniquement
vers un arbre colinéaire (même `axis`). Un virage exige un engrenage, absent de
ce slice.

- 4 096 arbres maximum par moteur ;
- 8 SU par arbre, 64 SU par RPM ;
- 16 RPM → 1 024 SU → 128 arbres ;
- surcharge → `overstressed`, RPM délivré **0** ;
- moteur arrêté → `idle` ;
- arbre non atteint → `idle`, source effacée.

Le calcul tourne au `level_tick_pre` serveur, sur un registre de niveau
(`Holder::Level`, session seulement). Chaque block entity reste la source de
vérité persistée : elle écrit son NBT seulement quand une valeur change, et le
publie aux clients par `block_entity_update_tag`.

## Validation en jeu

Serveur jetable sur **CT152**, Horizon nightly `5ef7734`, engine exporté avec
le mod compilé (`native-build --server-output`, profil optimisé, 26 s).

| Scénario | Résultat |
|---|---|
| Moteur 16 RPM + 2 arbres | `running`, 16 SU / 1 024 SU |
| `setrpm 64` | moteur et arbre à 64 RPM, capacité 4 096 SU |
| 10 arbres à 1 RPM | `overstressed`, 80 SU / 64 SU, RPM 0 |
| Casse de l'arbre 5 | réseau de 4 arbres `running` ; arbres 6 à 10 `idle` |
| Arrêt / redémarrage | rpm 32 et réseau de 4 arbres conservés |
| `/create info` console | moteur et arbre décodés depuis le NBT |

Le serveur a démarré à 20 TPS, sans crash (journal
`reports/create-mod-p0/create-evidence.log`). La console exige des coordonnées
explicites ; la cible « sous les pieds » n'a pas été testée avec un joueur.

## Preuves

| Fichier | Contenu |
|---|---|
| `reports/create-mod-p0/create-test.log` | 13 tests |
| `reports/create-mod-p0/create-check.log` | `horizon-mod check`, 256 items |
| `reports/create-mod-p0/create-clippy.log` | clippy `-D warnings` |
| `reports/create-mod-p0/create-evidence.log` | démarrage, mod chargé, commandes après redémarrage |
| `reports/create-mod-p0/create-build3.log` | export serveur, 26 s |
| `reports/create-mod-p0/create-artifact.sha256` | taille et hash du paquet |

## Ce que ce slice ne prouve pas

- Pas de parité Create : ni engrenages, boîtes de vitesses, tapis, bras,
  presse, bassin, trains, ni contraptions.
- Pas de rendu animé : les arbres sont des modèles statiques, aucune rotation
  dessinée.
- Pas de test à deux clients ni de prédiction client.
- Le serveur de validation est un monde jetable sur CT152 ; le pin déployé
  `b99cab5` de CT137 n'a pas bougé.
- Le paquet 0b14f8a n'a pas été lancé ; c'est la même source recompilée sans
  changement d'API contre `5ef7734` qui a été testée.

## Suite

1. Ajouter engrenages et boîtes de vitesses pour les virages et les rapports.
2. Brancher les premières machines déjà portées en legacy (press, belt, basin)
   sur ce réseau.
3. Rendu animé de l'arbre et du moteur, puis validation à deux clients.
4. Étendre la validation au build 0b14f8a du dépôt avant de changer un pin.
