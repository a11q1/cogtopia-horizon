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
| Aérodynamique | `v_rel` sans `ω × r` par surface ; modèle d'hélice `Ct·ρ·n²·D⁴` | mesure Java fiable depuis la 4ᵉ passe : `T` **linéaire en ω**, `T ∝ n_sail^0,664`, loi libre `T = 3,409·ω^1,0598·n^0,6745` (RMSE 5,39 N) ; la forme publiée colle seulement avec `n=2√n_sails` et `C_T_eff=1,2` (RMSE 4,93 N) | ajouter un `SailPropeller` mesuré ; le modèle `D⁴` actuel n'est pas la loi Java |
| Aérodynamique Java | la 3ᵉ passe « rotor gelé » était un artefact de montage : bearing posé **avant** l'assemblage | posé **après** l'assemblage dans un espace libre du plot, le rotor tourne (`Angle` 2,42→93,36° en 11 ticks) ; un joueur construit normalement après l'assemblage | `lift_slope`/`stall_aoa` restent `null` (aucun bloc d'aile) ; terme d'avance non mesuré à V=0 |
| Roues | pas de degré de liberté de rotation ; le défaut reste le modèle de Coulomb | Java mesure une **traînée visqueuse anisotrope** (`λ_roll=0,880 s⁻¹`, `λ_lat=7,624 s⁻¹`), sans plateau de Coulomb jusqu'à 20 m/s ; μ est `null`. Le mode `TyreModel::Viscous` la reproduit à 0,6 % près, mais reste une force au point de contact (pas de dynamique de roue) | `step_with_tyre_model(..., &TyreModel::measured())` ; le rover testkit et `step` restent en Coulomb |
| Suspension | butée rigide à `rest` ; le raycast talonne au rayon du pneu | Java : **k = 400·ScrollValue N/m par roue** (4 007 à S=10), **d ≈ 0,0265·k**, course **0,9687 m**, hauteur d'essieu 1,4662 m (pneu standard). La rentrée Java descend sous le rayon du pneu (0,4975 m), non représentable par un rayon | `Wheel::from_scroll_value` porte la loi mesurée ; `SUSPENSION_TRAVEL_M` documente la course, `suspension_rest` l'extension (0,4662 m) |
| Frottement statique | adhérence nulle à vitesse nulle | rampe lente sur pente | à corriger avec un modèle de pneu |
| Filtre de rayon | `RayFilter::default` inclut désormais static et kinematic | corrigé, testé | — |
| COM | `BodyState::translation` = origine, pas COM | un module qui confond les deux produit un mauvais couple | `ForceSink::centre_of_mass` obligatoire |
| Ergonomie | **corrigé v0.2** : `VehicleTelemetry` implémente `Default` | télémétrie vide sans construction champ par champ | `VehicleTelemetry::default()` dans le testkit avant le premier pas |

## Règle

Toute correction d'une de ces limites doit venir avec un test qui échoue avant
et passe après, et une mise à jour de ce tableau. Aucune limite ne doit être
« corrigée » en changeant un seuil de scénario.
