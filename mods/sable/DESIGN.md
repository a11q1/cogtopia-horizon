# `mods/sable` — design de la couche mod

Statut au **2026-11-19** : **P0 livré — ancre persistante
`sable:subworld_anchor` (block entity + NBT + commande).** Aucune physique,
aucun corps, aucun rendu : ces trois briques restent bloquées par #18407,
#18408 et #18409. Le détail du P0 est dans `README.md` et
`reports/workstreams/sable-p0.md`. Le spike `mods/sable-spike` prouve la
toolchain ; `mods/sable` est le vrai projet natif.

## Ce qui existe déjà

- `crates/sable-core` : physique Rapier, colliders par bloc, COM réel,
  raycasts, snapshots. Testé.
- `crates/simulated-core`, `aeronautics-core`, `offroad-core` : forces et
  contraintes au-dessus du même contrat.
- `mods/sable-spike` : projet natif Horizon `0b14f8a` qui compile, packe et
  passe `cargo horizon-mod check` ; commande serveur + bloc
  `sable:subworld_anchor` (données seulement).
- `mods/sable` : **P0 réel**. Block entity natif `sable:subworld_anchor` avec
  NBT validé (`origin`, `blocks`, `body_id`, `mass`, `name`), initialisation au
  premier tick, publication client via `block_entity_update_tag`, et commande
  serveur `/sable-anchor set|get`. Toujours aucune physique, aucun corps,
  aucune collision, aucun rendu.

## Blocages amont

| Besoin | Issue | Conséquence |
|---|---|---|
| Spawn programmatique d'une entité déclarée | [#18407](https://github.com/horizon-rust/horizon/issues/18407) | impossible de créer un corps sans passer par `/summon` |
| Colliders composés, joints, CCD, blocs mobiles | [#18408](https://github.com/horizon-rust/horizon/issues/18408) | le corps ne peut être qu'une AABB ; collisions de blocs gérées par le mod |
| Transformation client et interpolation | [#18409](https://github.com/horizon-rust/horizon/issues/18409) | chaque véhicule doit envoyer et lisser ses poses |

Tant que ces trois points ne sont pas résolus, `mods/sable` serait un ensemble
de contournements non validables (commandes, paquets maison, rendu parallèle).
Ce n'est pas acceptable au sens de `PORTING_PLAN.md` §2.

## Architecture cible

1. **Ancre** : un block entity `sable:subworld_anchor` par assemblage, qui
   porte l'id du corps, l'origine, la liste des blocs et les contraintes dans
   son NBT (`BlockEntityPart::block_entity_tick`, `ModBlockEntity`).
2. **Corps** : une entité générale déclarée `sable:body`, tickée par
   `EntityPart::general_entity_tick`, qui possède le pas fixe et
   l'accumulateur de `sable-core`.
3. **Collision** : le solveur reste dans `sable-core` ; le moteur fournit les
   contacts terrain via `LevelRef::collision_boxes` / `clip` et, quand
   #18408 existe, les colliders composés du corps.
4. **Persistance** : attachements `Holder::{Entity, BlockEntity}` + NBT ;
   snapshots Sable pour les corps, plan Simulated pour les contraintes.
5. **Réseau** : paquets typés `play_to_client_typed` pour les poses et les
   événements d'assemblage/démontage ; autorité serveur uniquement.
6. **Rendu** : `EntityRenderer::submit` + `terrain_model` pour les blocs ;
   interpolation fournie par #18409, sinon buffer client documenté.
7. **Interaction** : sièges/passagers, inventaires montés, démontage, drops ;
   rien de tout cela n'est dans les cores.

## Phases

- **P0 — toolchain et ancre** : spike (fait) ; `mods/sable` livre l'ancre
  persistante le 2026-11-19 (fait, voir `README.md` et `sable-p0.md`).
- **P1 — corps** : commande d'assemblage, entité `sable:body`, application des
  transforms, sauvegarde NBT. Bloqué par #18407 pour le spawn propre ; possible
  en `/summon` seulement en laboratoire, pas en release.
- **P2 — collision** : terrain via requêtes, puis colliders composés si #18408.
- **P3 — client** : renderer et interpolation ; #18409 sinon buffer maison.
- **P4 — gameplay** : simulateur de vol, roues, contraintes Simulated,
  passagers, inventaires, démontage.
- **P5 — validation** : deux clients, restart, chunk unload, wrap Earth,
  comparaison aux oracles Java.

## Règle

Aucune phase ne peut être déclarée terminée sans les tests de
`PORTING_PLAN.md` §8 et sans un oracle Java associé. Un `.hmod` qui se charge
ne prouve rien.
