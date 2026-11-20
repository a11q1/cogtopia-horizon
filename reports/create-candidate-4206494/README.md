# Create candidate — afbe607 + 4206494

Archive privée du candidat Create `cogtopia-create-current-20261120`, prise le
20 novembre 2026.

## Contenu

| Fichier | Rôle |
|---|---|
| `0001-4206494-format-cross-chunk-contraption-test.patch` | commit rustfmt 4206494 au format `git am` |
| `archive.json` | commits, arbres, hashes, pins et preuves |
| `horizon-mixin.toml` | manifeste exact audité (77 modules, 114 injections) |
| `create-injections.md` / `.json` | audit des 114 injections contre le SDK `0b14f8a` |
| `candidate-tests.log` | sortie complète des 322 tests |
| `launcher-build.log` | build natif legacy (lignes de progression dédupliquées) |

## Origine exacte

- dépôt : `https://github.com/Delete228/create-horizon`
- base : `afbe607f5bb7f476f4662005190644b0bd7bccf8` (dernier commit public)
- tête : `420649435f9081a518cc2e911762123be83461d8` (commit local, non poussé)
- arbre de tête : `79a7c926d3dcd5d32ed95a77ad8efb2376499432`
- patch : SHA-256 `d78142c7cbdbf958b7a7471fa2329dcaf3e88b59e65e07b0b05a59316271d630`

## Ce que le commit change

Un seul fichier, `mixins/create/engine/src/core/contraption/tests.rs` :
7 insertions, 2 suppressions, uniquement du `rustfmt`. Aucun comportement de
jeu modifié. Il corrige l'unique échec CI public de `afbe607`, qui était un
problème de formatage.

## Reproduire

```sh
git clone https://github.com/Delete228/create-horizon.git create-horizon
cd create-horizon
git checkout afbe607f5bb7f476f4662005190644b0bd7bccf8
git am /root/vault/20-projects/cogtopia/horizon/reports/create-candidate-4206494/0001-4206494-format-cross-chunk-contraption-test.patch
git rev-parse HEAD   # 420649435f9081a518cc2e911762123be83461d8
```

## Limites

- Le candidat épingle toujours le moteur legacy `9f42064`, pas le SDK courant.
- Le pin déployé reste `b99cab5` : ce patch n'a jamais été promu.
- Le build natif legacy du 20 novembre a réussi (`horizon-engine`
  `d86e8b8e…`, 15 min 8 s), mais le binaire n'a pas été lancé ni installé sur
  CT137.
- L'état exact des tests est consigné dans `archive.json` ; le détail est dans
  `../workstreams/create-candidate-4206494.md`.
