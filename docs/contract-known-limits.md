# Contrat véhicules — limites connues

État au 2026-11-19, après les cinq workstreams et le correctif **contrat v0.2**.
Ces limites sont assumées et documentées ; elles ne sont pas des bugs cachés.
Les rapports détaillés sont dans `reports/workstreams/`. Les lignes marquées
**corrigé v0.2** restent dans le tableau pour l'historique et citent le test qui
les couvre.

| Sujet | Limite | Impact | Contournement actuel |
|---|---|---|---|
| Intégration | Java Sable tick à 20 Hz avec amortissement explicite ; Rapier 60 Hz symplectique avec sous-pas et amortissement implicite. Profil opt-in livré (`IntegrationProfile` : `substeps` 1..=8, `explicit_damping`) | chute libre : **116,7 mm** d'écart de position après 2,45 s avec le profil explicite (113,8 mm avec le défaut, vitesse 0,147 % contre 0,296 %). Le profil améliore vitesse et impulsion, pas la position | `SableWorld::with_integration(profile)` ; `substeps = 1` est l'optimum mesuré. La règle de position Java (fraction ≈ 0,58, non symplectique) n'est pas exprimable : il faudrait une règle trapézoïdale, hors du profil à deux boutons |
| Précision | une seule scène Rapier `f32` ; 0,49 mm à 10 000 blocs, < 2 mm jusqu'à 65 536, 3,9 mm à 100 000 | les sub-worlds ne récupèrent pas la précision perdue | garder les véhicules sous 65 536 blocs de l'origine physique, ou ajouter une scène locale plus tard |
| Terrain | `WorldSnapshot` ne contient pas le terrain statique | un restore dans un monde neuf n'a pas de sol | réajouter les blocs de terrain avant `restore` (fait par le testkit) |
| Collisions entre corps liés | **corrigé v0.2** : `CollisionGroups` + `PhysicsWorld::set_collision_groups`, appliqués à chaque collider du corps | le filtre porte sur les colliders présents au moment de l'appel ; il n'est pas dans `WorldSnapshot`, donc un restore repart en `ALL` | testkit : charge et châssis sur deux couches qui s'excluent ; coût debug 3,02 → 0,21 ms/pas (`tests/collision_groups.rs`, coût mesuré dans `cogtopia-testkit`) |
| Contraintes | solveur soft avec warm start depuis v0.2 ; `stiffness` en **1/s²**, pas N/m | écart statique 14,2 cm à froid → **3,56 cm** à chaud (k=400, d=40, 32 m/s²). Oracle CT154 : joint `rotary` par défaut rigide (écart 88 µm) ; servo swivel k=1600/d=40 (statique 1652,6, +3,3 %) | warm start activé par défaut ; le servo Java agit sur l'axe libre, l'analogue Rust est `HingeMotor` (k=1600/d=40, plafond de sécurité 10 MN·m) attaché à un `ConstraintSpec::hinge` ; `Assembly::hinge_angle` relit le twist signé |
| Corps non dynamiques | avant le correctif, le solveur et le moteur déduisaient « statique » de `BodyState::mass`, mais un corps `Static` avec géométrie rapporte sa masse réelle (18 t pour la base 3×1×3 du banc hinge) | impulsions et couples calculés pour un corps que Rapier ne bouge pas : la contrainte et le servo étaient faux silencieusement | **corrigé** : `ForceSink::body_kind` (défaut `Dynamic`, donc les sinks existants compilent), `SableWorld` le lit du `BodyDesc`, et solveur + moteur traitent `Static`/`Kinematic` comme masse infinie ; prouvé sur un vrai corps Sable (`tests/hinge.rs::static_sable_base_never_moves_and_the_arm_responds`, `solver::tests::static_and_kinematic_bodies_receive_no_constraint_force`) |
| Inertie Simulated | inertie scalaire par corps, pas de tenseur | pas d'effets gyroscopiques | toléré pour les assemblages actuels |
| Pose de référence | `Fixed` aligne sur l'identité, pas sur la pose de création | un assemblage légèrement incliné revient à l'axe | à corriger avec `frame_a`/`frame_b` |
| Limites hinge | enroulées à ±π | au-delà d'un tour, la limite est ambiguë | documenté, pas utilisé pour l'instant |
| Hélices | **corrigé v0.2** : champ `Propeller::spin` (`+1`/`-1`) et builder `with_spin` | la poussée ne change pas, seul le couple de réaction change de signe | `with_spin(..)` dans le testkit ; couple net nul, inclinaison mesurée 0,0° |
| Aérodynamique | `v_rel` sans `ω × r` par surface ; modèle d'hélice `Ct·ρ·n²·D⁴` | mesure Java à **16 RPM seulement** : Fx moyen 63,4/147,0/221,3 N pour 9/25/49 voiles, force à 45–55° de l'axe, pic de départ ~1,04 kN indépendant des voiles. Aucun modèle publié ne colle (`n^1.5` et `n^2.5` rejetés) | ne pas calibrer sur ce point unique ; `SailPropeller` à ajouter seulement après un build Sable qui sérialise la cinétique |
| Aérodynamique Java | le plot Sable jette l'état cinétique après `/sable assemble area` : speedometer illisible, rapports −8/−32 identiques | impossible de balayer le RPM ; `thrust_coeff`, `saturation_speed`, `lift_slope`, `stall_aoa` restent `null` | `create:white_sail`/`aeronautics:*_propeller` à 0 N (bug #1177), ballon chaud 0 N |
| Roues | pas de degré de liberté de rotation ; modèle de frottement de Coulomb | Java mesure une **traînée visqueuse anisotrope** (`λ_roll=0,880 s⁻¹`, `λ_lat=7,624 s⁻¹`), sans plateau de Coulomb jusqu'à 20 m/s ; μ est `null` | le rover testkit reste en Coulomb ; un mode visqueux est à ajouter pour la parité |
| Suspension | butée rigide à `rest` ; constantes par défaut synthétiques | Java : **k = 400·ScrollValue N/m par roue** (4 007 à S=10), **d ≈ 0,0265·k**, course **0,9687 m**, hauteur d'essieu 1,4662 m (pneu standard) | intégrer les constantes mesurées et une butée de détente réaliste |
| Frottement statique | adhérence nulle à vitesse nulle | rampe lente sur pente | à corriger avec un modèle de pneu |
| Filtre de rayon | `RayFilter::default` inclut désormais static et kinematic | corrigé, testé | — |
| COM | `BodyState::translation` = origine, pas COM | un module qui confond les deux produit un mauvais couple | `ForceSink::centre_of_mass` obligatoire |
| Ergonomie | **corrigé v0.2** : `VehicleTelemetry` implémente `Default` | télémétrie vide sans construction champ par champ | `VehicleTelemetry::default()` dans le testkit avant le premier pas |

## Règle

Toute correction d'une de ces limites doit venir avec un test qui échoue avant
et passe après, et une mise à jour de ce tableau. Aucune limite ne doit être
« corrigée » en changeant un seuil de scénario.
