# Intégration des agents — Create (20 novembre 2026)

Trois agents travaillent en parallèle depuis `main` `f92b82a`, chacun sur son
worktree et sa branche. Aucun ne pousse ; l'intégration et la validation en jeu
restent centralisées.

| Agent | Branche | Worktree | Périmètre |
|---|---|---|---|
| saw | `agent/saw` | `/tmp/user/0/opencode/agents/saw` | `create:mechanical_saw`, recettes de sciage, capacité ITEMS |
| fan | `agent/fan` | `/tmp/user/0/opencode/agents/fan` | `create:encased_fan`, modes wash/smoke/blast, capacité ITEMS |
| render | `agent/render` | `/tmp/user/0/opencode/agents/render` | prototype de rendu client (rotation), plan d'API |

## Règles communes imposées

- Build et tests sur CT152 dans `/work/agent-<nom>` uniquement.
- `cargo horizon-mod check`, `fmt --check`, `test`, `clippy -D warnings`,
  `build` doivent passer.
- Pas d'export serveur, pas de test en jeu, pas de push, pas de modification de
  `main`.

## Points de conflit attendus dans `mods/create/src/lib.rs`

1. imports `mod_api` ;
2. `PartKind` (variantes Saw/Fan) et `Part::kind` ;
3. `Motor` (compteurs `saws`, `fans`) ;
4. `node_at` et `part_kind_at` ;
5. `level_tick_pre` (appels de tick) ;
6. `register` (types de block entity, Parts, capacités) ;
7. `register_commands` et `run_mod_command` ;
8. `info` (impression des nouveaux blocs) ;
9. data : `minecraft/tags/block/mineable/pickaxe.json`, `lang/en_us.json`.

`src/kinetic.rs` : chacun ajoute un `Kind` et un `Node`, et traite sa feuille
dans `edges` et `Edge::ratio`. Les ajouts sont indépendants mais le `match`
commun devra être fusionné à la main.

## Ordre d'intégration

1. `agent/saw` : le plus proche du modèle press, conflits simples.
2. `agent/fan` : même modèle, réutilise les ajouts de saw.
3. `agent/render` : optionnel, dernier, ne doit pas changer le serveur.

Après chaque fusion : `cargo fmt`, `cargo test`, `cargo clippy`, puis build du
paquet sur CT152. En cas d'échec, corriger sur la branche de l'agent avant de
passer au suivant.

## Validation finale (une seule fois, après fusions)

- tests workspace du mod ≥ 27 + tests des agents ;
- `cargo horizon-mod check` et `build` ;
- export serveur `create-server14` (Horizon `5ef7734`) ;
- test en jeu : scie alimentée par tapis, ventilateur en mode wash avec sortie
  hopper, redémarrage ;
- `STATUS.md`, `targets.json`, `mods/queue.json`, `mods/README.md`,
  `docs/PORTING_TARGETS_EN.md` et le rapport de workstream mis à jour ;
- commit unique sur `main`, puis push.

## Repli

Chaque branche est indépendante : une fonctionnalité qui ne passe pas les tests
ou qui casse le serveur est abandonnée sans bloquer les autres. Le worktree
correspondant peut être supprimé après décision.
