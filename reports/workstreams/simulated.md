# S2 — `simulated-core` : rapport de workstream

Statut : **noyau moteur compilé, testé et déterministe**. Ce n'est pas un mod
porté : le Lot 6 « Simulated » de `PORTING_PLAN.md` reste non coché (adaptateur
Create, interaction blocs/objets, démontage, persistance, réseau, passagers).
Aucune revendication de pourcentage ni de « port terminé ».

Périmètre touché : `crates/simulated-core/**` uniquement. `cogtopia-physics-api`,
les autres crates, le `Cargo.toml` d'espace et les documents de tête n'ont pas
été modifiés. Dépendances réelles : `cogtopia-physics-api`, `glam`, `serde`
(`serde_json` et `approx` restent en `dev-dependencies`). Aucun Rapier, aucun
type Create, aucun enregistrement de jeu. `#![forbid(unsafe_code)]`.

## 1. Ce qui est livré

| Fichier | Lignes | Contenu |
| --- | ---: | --- |
| `src/lib.rs` | 65 | documentation, ré-exports, marqueur de workstream |
| `src/plan.rs` | 382 | `AssemblyPlan`, `AttachmentPoint`, `BlockPlacement`, masses, faces |
| `src/constraint.rs` | 254 | `ConstraintId`, `ConstraintKind`, `ConstraintSpec` |
| `src/motor.rs` | 334 | `HingeMotor`, servo d'angle sur l'axe libre d'un hinge |
| `src/solver.rs` | 1212 | `ConstraintSolver`, `SolveStats`, lignes de contrainte, cache de warm start |
| `src/control.rs` | 139 | `ControlState` et bornage |
| `src/assembly.rs` | 647 | `Assembly` (plan + corps + contraintes + moteurs + `step`) |
| `src/source.rs` | 72 | `ContraptionSource`, `SimpleContraption` |
| `tests/core.rs` | 1643 | 34 tests d'intégration, monde de test à inertie scalaire, COM décalable et gravité |

API publique principale :

- `AssemblyPlan::from_blocks(origin, blocks, subworld, translation, rotation)` et
  `from_blocks_with_density`, `from_source`, `with_pose`, `to_body_desc`,
  `mean_inertia_about_com`, `attachments_of`, `exposed_face_count`, `mass_kg`,
  `volume`, `contains`, `is_valid`.
- `AttachmentPoint { block, centre, normal, area }` avec `world_centre` et
  `world_normal`.
- `BlockPlacement { block, centre, rotation }`.
- `ConstraintSpec::{fixed, fixed_at, hinge, slider}` + `with_stiffness`,
  `with_damping`, `axis`, `limits`, `connects`, `involves`, `is_valid`.
- `ConstraintSolver { stiffness, damping, max_iterations, position_slop,
  max_correction_velocity, radius_of_gyration, inertias, warm_start }` +
  `set_inertia`, `inertia_of`, `solve` renvoyant `SolveStats`, et
  `clear_warm_start`, `forget_constraint`, `warm_start_snapshot`. Le cache
  d'impulsions lui-même est privé et `#[serde(skip)]`.
- `HingeMotor { constraint, target_angle, stiffness, damping, max_torque }` +
  `new`, `with_target_angle`, `with_stiffness`, `with_damping`,
  `with_max_torque`, `is_valid`, `torque`, et `DEFAULT_MOTOR_MAX_TORQUE`
  (10 MN·m, plafond de sécurité).
- `Assembly { plan, body, constraints, motors, solver }` + `attach`, `detach`,
  `constraint`, `constraint_ids`, `bodies`, `register_inertia`, `attach_motor`,
  `detach_motor`, `motors`, `hinge_angle`, `step`.
- `signed_twist(q_rel, axis)` public : la projection exacte que le moteur
  pilote, réexportée par `simulated_core`.
- `ControlState { throttle, steer, pitch, roll, yaw, brake }` + `sanitized`,
  `is_finite`, `is_neutral`, `combined`, `neutral`, `forward`.
- `ContraptionSource { blocks, origin, local_transform }` et
  `SimpleContraption`.
- Tout est `Serialize`/`Deserialize` sauf les helpers de trait.

## 2. Géométrie et masse

`from_blocks` trie les blocs par `(x, y, z)` puis déduplique : l'ordre d'entrée
n'a aucun effet. Chaque bloc unique produit un `BlockCollider::cube`, donc une
masse de `1000 kg` par bloc plein (densité par défaut) et une inertie exacte par
`MassProperties::from_blocks` (théorème de Huygens).

Une face sans voisin devient un `AttachmentPoint` : centre sur la face,
normale sortante entière, aire `1 m²`. L'ordre est contractuel : blocs triés,
puis `FACE_DIRECTIONS` (`+X, -X, +Y, -Y, +Z, -Z`). Les faces ne sont pas
fusionnées en rectangles plans ; un mur de 2×2 blocs expose quatre points
d'attache de 1 m², pas un de 4 m².

Valeurs vérifiées : 1 bloc → 6 faces, 2 blocs adjacents → 10, cube 2×2×2 →
24 faces et `8000 kg` pour `8 m³`. Un plan vide n'a pas de masse et
`to_body_desc` renvoie `None`.

`ContraptionSource::local_transform` est appelée une fois par bloc unique et son
résultat est conservé dans `placements`. Une transformation non finie retombe sur
le placement identité, sans empoisonner le plan. Les placements tournés ne
modifient ni l'AABB, ni la masse, ni l'inertie : le contrat gelé ne transporte
que des boîtes alignées.

## 3. Modèle de contraintes

Chaque contrainte relie deux corps avec une ancre `DVec3` locale à chacun. Les
axes hinge/slider sont locaux au corps A et normalisés à la construction ; les
limites sont triées.

| Type | Degrés de liberté bloqués | Degrés libres |
| --- | --- | --- |
| `Fixed` | 3 translations + 3 rotations | aucun |
| `Hinge` | 3 translations + 2 rotations (swing) | twist autour de l'axe |
| `Slider` | 2 translations radiales + 3 rotations | translation axiale dans les limites |

Le solveur transforme une contrainte en au plus 6 lignes scalaires (3 linéaires,
3 angulaires). Chaque ligne est un ressort-amortisseur entre les deux points
d'ancrage monde. Pour une ligne d'axe `n`, d'erreur signée `C` et de vitesse
relative `v` :

```text
v_cible = (v - dt·k·C) / (1 + dt·d + dt²·k)
λ       = (v_cible - v) / k_hard
k_hard  = 1/m_A + 1/m_B + |r_A×n|²/I_A + |r_B×n|²/I_B
```

avec `r_A`, `r_B` les bras depuis le centre de masse, `k` la raideur en `1/s²`
et `d` l'amortissement en `1/s`. `BodyState::translation` est l'origine du repère
du corps, pas le COM : les ancres restent locales au repère, et les bras sont
mesurés depuis `ForceSink::centre_of_mass` (repli sur `translation` quand le sink
ne les distingue pas). `apply_force_at` reçoit le point monde et le backend
calcule le couple autour du COM. L'amortissement est **implicite** (au
dénominateur) : il amortit la vitesse *nouvelle* au lieu d'inverser la vitesse
d'approche comme le ferait un terme `-d·v` explicite. C'est ce point qui a
stabilisé les cas à grand bras de levier pendant la mise au point.

Les itérations sont des passes de Gauss-Seidel sur les lignes, dans l'ordre
`(ConstraintId, body_a, body_b)`, avec un cache de vitesse interne au pas. Les
impulsions accumulées sont converties en forces (`λ/dt`) et appliquées **une
seule fois par contrainte** : `apply_force_at` sur les deux ancres pour la partie
linéaire, `apply_torque` pour la partie angulaire. Le solveur n'utilise que
`state`, `apply_force_at` et `apply_torque` ; il ne touche jamais à
`apply_force` ni à l'intégration.

Depuis le warm start (§4.1), chaque ligne reçoit en plus l'impulsion accumulée
de l'étape précédente, amortie par un facteur de fuite. Cette impulsion est un
terme **feed-forward** : elle s'ajoute au total appliqué mais pas à la vitesse
de travail, donc la passe de Gauss-Seidel reste exactement le problème froid
évalué sur l'état courant du sink. Les impulsions totales (feed-forward +
correction) sont appliquées comme ci-dessus.

Les limites sont des lignes unilatérales « spéculatives » : la vitesse
d'approche autorisée vaut `(limite - s)/dt`, donc le corps est arrêté dans le
pas courant au lieu de dépasser d'un pas entier. L'impulsion accumulée est
bornée au signe légal (`λ ≥ 0` pour un minimum, `λ ≤ 0` pour un maximum), ce qui
empêche la limite de tirer un corps encore dans sa plage.

## 4. Stabilité

Condition intuitive documentée : `dt·ω ≪ 1` avec `ω = √k`. À 60 Hz
(`dt = 1/60`), `k = 400` donne `dt·ω = 0.33` ; `k = 3600` donne `1.0`, la
limite pratique. Le dénominateur implicite repousse la limite mais ne la
supprime pas, car l'erreur de position est échantillonnée une fois par pas.
Réglages recommandés : `d ≈ 2√k` (amortissement critique), `k ≤ 1/dt²`,
`dt·d < 1`.

Valeurs mesurées :

| Mesure | Valeur |
| --- | ---: |
| Écart de 0.538 m ramené sous 1 cm | 21 pas (0.35 s) |
| Écart final après 600 pas | `8.0 × 10⁻⁷ m` |
| Vitesse et impulsion au repos, 1 000 pas | `< 10⁻⁶` (test) |
| Limite de slider, dépassement | `≤ 0.28 mm` théorique (`F·dt²/m`), borne de test 1 mm |
| Limite de hinge, dépassement | `≤ 0.56 mrad` théorique, borne de test 1 mrad |
| Décalage des ancres de hinge après perturbation | `< 1 mm` |

Sans warm start, une contrainte portante atteint un équilibre où le biais
positionnel compense la charge. Sous gravité `g`, l'écart statique vaut
`C_froid = g·(1 + dt·d + dt²·k)/k`, soit **14,22 cm** pour les réglages par
défaut (`k = 400`, `d = 40`, `dt = 1/60`, `g = 32 m/s²`), indépendamment de la
masse. Le test `warm_start_reduces_static_sag_under_gravity` mesure les deux
valeurs dans le même monde : **3,56 cm avec warm start**, 14,22 cm sans.

### 4.1 Warm start : impulsions accumulées

**Clé de cache.** Une entrée par ligne scalaire, `(ConstraintId, RowSlot)`. Le
`RowSlot` est un rôle stable (`LinearX`, `SwingU`, `LimitMin`, …) et non l'indice
de ligne : une limite de hinge/slider peut apparaître ou disparaître entre deux
pas, et une ligne suivante ne doit pas hériter de son impulsion. Le cache est un
`Vec` trié par `(id, slot)` ; l'ordre des lignes produites par le solveur est
déjà trié par `(id, body_a, body_b)` puis par slot, donc la recherche se fait
par une marche linéaire, sans `HashMap`, et le cache réutilise sa capacité d'un
pas à l'autre.

**Pas de temps.** Pour chaque ligne, la graine vaut `q · λ_précédent`, bornée
par `[lo, hi]` (utile aux limites unilatérales). La graine est ajoutée à
l'accumulateur mais **pas** à la vitesse de travail : la correction
Gauss-Seidel reste la résolution froide sur l'état courant. La force appliquée
est `(graine + correction)/dt`. Le contrôleur est donc un intégrateur à fuite :
`λ_n = q·λ_{n-1} + λ_froid(état_n)`.

**Facteur de fuite.** Pour `k > 0` et `d ≥ 2√k` :
`q = 1 / (1 + max(3·dt²·k, 0.3))`. Les contraintes sous-amorties
(`d < 2√k`), les purs amortisseurs (`k = 0`) et les lignes de limite restent
froids. Un accumulateur intégral pur (`q = 1`) forme un double intégrateur avec
le biais positionnel et diverge avec l'ordre « solveur puis gravité » des
backends ; la fuite place le pôle supplémentaire dans le cercle unité. À
`k = 400`, `d = 40`, `dt = 1/60`, `q = 0.75` ; à `k = 10 000`, `d = 200`,
`q = 0.107`.

**Valeurs mesurées** (monde de test, gravité `-32 m/s²` appliquée après le
solveur comme le fait Sable/Rapier) :

| Mesure | Valeur |
| --- | ---: |
| Écart statique froid, `k=400`, `d=40`, 600 pas | **14,22 cm** |
| Écart statique warm, mêmes réglages | **3,56 cm** |
| Écart entre masse 1 kg et 1000 kg | identique aux 6 décimales affichées (test < 1 cm) |
| Vitesse au repos chargé, 1 000 pas | `4,8 × 10⁻¹⁶ m/s` |
| Impulsion au repos sans gravité | `0` (comme avant) |
| `q = 1` (intégral pur) | pôle hors du cercle unité (analyse), non retenu |

Le hovercraft du testkit (`k = 10 000`, `d = 200`) devrait passer d'environ
2,28 cm à 2,03 cm de sag (prédiction par la formule ; le testkit n'a pas été
rejoué ici). Son contrat de 5 cm reste tenu. Une charge qui apparaît ou change
n'est pas anticipée : la mémoire est apprise, et la convergence prend quelques
pas (facteur `q` par pas).

**Invalidation du cache.**

- `Assembly::detach` appelle `ConstraintSolver::forget_constraint(id)` : les
  entrées de l'id disparaissent immédiatement, pas au pas suivant.
- À chaque `solve`, la spec complète (`anchors`, `kind`, `stiffness`, `damping`,
  `body_a`, `body_b`) est comparée à celle du pas précédent. Toute différence
  efface les impulsions de l'id avant la résolution.
- Le cache est reconstruit à partir des seules lignes produites dans le pas :
  une contrainte absente de l'entrée, une contrainte invalide, un corps manquant
  ou une ligne de limite disparue sont éliminés. Aucune entrée ne survit à un
  changement de l'ensemble des contraintes résolues.
- Un changement de `plan` ou un téléport qui garde les mêmes specs n'est pas
  détecté par le solveur : appeler `clear_warm_start()` si la mémoire ne doit
  pas traverser la discontinuité. Le cache est par solveur, jamais global.
- Une impulsion exactement nulle n'est pas stockée : « absent » et « zéro » sont
  équivalents, ce qui garde le cache vide au repos et le chemin froid aussi
  rapide qu'avant.
- `warm_start = false` efface le cache au début de chaque `solve` et reproduit
  la trace de forces froide. `clear_warm_start()` et `forget_constraint(id)`
  sont publics.

**Sérialisation et égalité.** `warm_start` est sérialisé (défaut `true`). Les
deux champs de cache sont `#[serde(skip)]` : un `ConstraintSolver` désérialisé
repart froid, car la mémoire appartient à un état de corps précis.
`PartialEq` compare la configuration seulement et ignore le cache ; `Clone`
copie le cache (utile pour un replay déterministe).

**Déterminisme.** L'ordre `(ConstraintId, body_a, body_b)` est inchangé, les
slots sont stables, le cache est trié et la marche linéaire ne dépend pas de
l'ordre d'insertion. Le test `warm_start_is_deterministic_and_order_independent`
compare deux exécutions identiques et une exécution avec contraintes insérées
dans l'ordre inverse : trace de forces JSON et snapshot de cache JSON
identiques.

## 5. Contrôles

`ControlState` est une donnée pure, sans touches ni HUD. `sanitized()` borne
`throttle` et `brake` dans `0..=1`, `steer/pitch/roll/yaw` dans `-1..=1`, et
remplace NaN/±∞ par 0. `combined` additionne deux frames puis assainit, pour un
siège conducteur et un siège passager. Le core ne lit jamais les touches : le
mod devra fournir la frame, la valider côté serveur et la sérialiser.

## 6. Tests

**73 tests, 0 ignoré, 0 échec** : 39 tests unitaires dans les modules et 34
tests d'intégration dans `tests/core.rs`. `cargo clippy --all-targets -D
warnings` et `cargo fmt --check` passent. Le total inclut les 6 tests ajoutés
par les correctifs `core-gaps` (§13).

Les 12 cas exigés, tous couverts :

| Exigence | Test |
| --- | --- |
| 1 bloc = 6 faces | `one_block_has_six_exposed_faces` |
| 2 blocs adjacents = 10 | `two_adjacent_blocks_have_ten_exposed_faces` |
| cube 2×2×2 = 24 | `two_by_two_by_two_cube_has_twenty_four_exposed_faces` |
| doublons dédupliqués, ordre indifférent | `duplicate_blocks_are_deduplicated_and_order_independent` |
| masse = blocs × densité × volume | `assembly_mass_matches_block_count_density_and_volume` + `custom_density_scales_mass_linearly` |
| fixed ferme 0.5 m à 1 cm | `fixed_constraint_closes_a_half_metre_gap` + `fixed_constraint_anchors_meet_at_a_point` |
| hinge : ancres confondues, rotation libre | `hinge_keeps_anchors_coincident_and_allows_rotation_about_the_axis` + `hinge_limits_stop_the_twist` |
| slider : limites sans dépassement > 1 mm | `slider_respects_limits_without_overshoot` + `slider_min_limit_holds_under_negative_push` |
| repos : aucune énergie sur 1 000 pas | `resting_assembly_gains_no_energy_over_a_thousand_steps` |
| détachement isolé | `detaching_one_constraint_leaves_the_others_intact` |
| assainissement des contrôles | `control_state_clamps_every_field` |
| déterminisme JSON | `same_plan_produces_identical_force_trace_json` |
| adaptateur `ContraptionSource` | `contraption_source_adapter_builds_a_three_block_plan` |
| 64 contraintes < 1 ms | `sixty_four_constraints_solve_under_one_millisecond` |

Test de repère : `off_centre_com_uses_the_lever_arm_from_the_centre_of_mass`
place le COM à `+0.5 m` sur X du repère du corps, accroche le corps par une hinge
et vérifie après un pas `v_y = -1.125 m/s` et `ω_z = +2.25 rad/s` exactement. Un
solveur qui prendrait `translation` pour le COM trouverait un bras nul, une masse
effective trop grande et `ω_z = 4.5 rad/s` : le test échoue.

Tests supplémentaires : aller-retour serde des plans, contraintes et configuration
du solveur, corps manquant ou statique, centres/normales/aires des faces, inertie
moyenne.

Le test de déterminisme compare 120 pas × 3 corps de forces et couples, encodés
en JSON : deux exécutions identiques donnent la même chaîne, et l'ordre
d'insertion des contraintes dans `Assembly` ne change rien (le solveur trie par
id avant de résoudre et d'appliquer les forces).

Les 6 tests d'intégration et 2 tests unitaires ajoutés pour le warm start :

| Exigence | Test |
| --- | --- |
| sag statique warm < 5 cm, froid ≈ 14 cm | `warm_start_reduces_static_sag_under_gravity` |
| indépendance de la masse à 1 cm | `warm_start_sag_is_mass_independent` |
| pas de gain d'énergie, 1 000 pas | `warm_start_resting_assembly_gains_no_energy` |
| déterminisme trace + cache, ordre indifférent | `warm_start_is_deterministic_and_order_independent` |
| détachement : cache de l'id supprimé, les autres tiennent | `detaching_a_constraint_prunes_its_warm_start_cache` |
| changement d'ancres/stiffness : pas d'impulsion périmée | `changed_constraint_spec_resets_the_warm_start_cache` |
| cache non sérialisé, `PartialEq` config-only | `warm_start_cache_is_not_serialized` |
| garde sous-amorti : pas de warm start | `underdamped_constraints_stay_cold` |

Le test `same_plan_produces_identical_force_trace_json` existant tourne
maintenant avec le warm start actif et passe sans modification.

## 7. Coût mesuré

Machine de build CT 152, build **debug** (`cargo test`), 64 contraintes fixes
en chaîne (65 corps, 384 lignes), 4 itérations par pas, meilleur de 5 essais :

```text
64 constraints: best 0.747 ms (CT 152)
                0.790 ms (local)
```

Soit environ `0.49 µs` par passe de ligne, application des forces incluse. Le
budget de 1 ms est respecté avec une marge d'environ 20 %. Le surcoût du warm
start (marche linéaire sur le cache + reconstruction des lignes non nulles) est
d'environ `0.14 ms` par rapport aux `0.650 ms` d'avant ; au repos sans charge,
le cache reste vide (les impulsions nulles ne sont pas stockées) et la graine
est ignorée. Le coût reste dominé par les 256 appels
`apply_force_at`/`apply_torque` vers le `RecordingSink` (BTreeMap en debug) et
par la construction des 384 lignes, pas par les itérations. Il n'y a pas de
`cargo test --release` dans la validation imposée.

## 8. Ce que l'adaptateur Create doit encore fournir

1. **Implémenter `ContraptionSource`** sur la contraption Create : liste des
   blocs, ancre/origine, transformation locale par bloc (y compris les blocs
   tournés par un roulement ou un piston).
2. **Traduire les liaisons Create** (super-glue, roulements, pistons, essieux)
   en `ConstraintSpec`, avec ancres, axes et limites corrects. Le contrat actuel
   n'a pas de pose de référence : voir §9.
3. **Spawn Sable** : construire le `BodyDesc` depuis `to_body_desc`, spawn,
   réveiller les corps endormis, filtrer les collisions entre corps liés.
4. **Persister et synchroniser** les plans, les ids de contraintes et les
   frames de contrôle ; réassembler au chargement et après un démontage.
5. **Démontage/interaction** : casser un bloc, séparer une contrainte, rendre
   les blocs, garder les inventaires montés. Rien de tout cela n'est dans le
   core.
6. **Valider en jeu** : deux clients, sauvegarde/restart, chunk unload, wrap
   Earth. Aucun de ces points n'est couvert par les tests unitaires.

## 9. Manques de l'API gelée

1. **Pas de tenseur d'inertie dans `BodyState`** (seulement `mass`). Le solveur
   utilise une inertie scalaire par corps : `mean_inertia_about_com` du plan,
   sinon `masse × (0.5 m)²`. Les effets gyroscopiques et les axes d'inertie
   différents ne sont pas représentés. Un champ `inertia: DMat3` ou
   `inverse_inertia_diagonal` réglerait le problème.
2. **`ForceSink` n'expose pas les forces externes déjà accumulées** et n'a pas
   de `wake`. Le warm start apprend une charge constante *a posteriori* (§4.1),
   mais le solveur ne peut pas lire la gravité du pas courant : une charge
   variable garde un retard d'un pas, et le premier pas d'une chute n'est pas
   pré-compensé. Sable doit réveiller les corps endormis. `ForceSink::body_kind`
   expose désormais le type du corps (`Static`, `Kinematic`, `Dynamic`) et clôt
   la détection d'immobilité (§13).
3. **Pas de pose de référence dans les contraintes**. `Fixed` aligne les
   orientations relatives sur l'identité, pas sur la pose au moment de la
   création ; les limites hinge/slider partent de la rotation relative nulle.
   Un `frame_a`/`frame_b` ou un `reference_angle`/`rest_length` est nécessaire
   pour un vrai assemblage Create.
4. **Moteur d'angle de hinge** : `HingeMotor` (§12) ajoute le servo
   `setMotor` de Simulated sur l'axe libre d'un hinge. Il reste : pas de moteur
   de slider (le degré libre est une longueur), pas de consigne de vitesse, et
   le hinge lui-même reste soft. Les roues motrices et les essieux
   Simulated/Aeronautics peuvent utiliser ce moteur sur un hinge, ou ajouter un
   couple via `apply_torque` côté mod.
5. **Repère du corps et COM** (règle du contrat, plus un manque) :
   `BodyState::translation` est l'origine du repère du corps ; le COM se lit via
   `ForceSink::centre_of_mass`, avec repli sur `translation` si le sink ne les
   distingue pas. Les ancres stockées restent locales au repère. Le solveur
   applique cette règle pour les bras et les vitesses d'ancrage.
6. **Pas de requête d'inertie inverse** : le solveur doit être configuré
   explicitement (`set_inertia`), sinon il retombe sur la gyration.
7. **Compatibilité de `ConstraintSolver`** : le cache ajoute deux champs privés
   (`warm_impulses`, `warm_specs`). Les littéraux de structure exhaustifs
   externes ne compilent plus ; utiliser `ConstraintSolver::new()` ou `Default`,
   puis les champs publics. Les signatures `ConstraintSolver::solve` et
   `Assembly::step` sont inchangées, et le crate d'API n'a pas été modifié.
   `warm_start` est un champ public additif (serde : défaut `true`).

## 10. Limitations connues

- Solveur **soft avec warm start amorti** : le sag résiduel à `k = 400`,
  `d = 40`, `g = 32` est de 3,56 cm, pas zéro. La mémoire est une estimation
  de charge à fuite, pas une contrainte rigide ; pour un assemblage réellement
  rigide, il faut monter `k` ou accepter le résidu. Ce n'est pas un solveur de
  structure.
- Warm start **désactivé** pour `d < 2√k`, `k = 0` et les lignes de limite.
  Ces cas restent froids et gardent leur sag/comportement d'avant.
- La mémoire de charge a un **retard d'un pas** : une charge qui apparaît ou
  change brutalement n'est pas anticipée ; il faut quelques pas pour que
  l'accumulateur converge (facteur `q` par pas).
- Une correction **transitoire** (impact, arrachement) est partiellement rejouée
  au pas suivant (`q · λ`) : la fuite l'éteint en quelques pas, mais un choc
  violent peut produire un petit rebond. Le test de repos ne couvre pas ce cas ;
  un test d'impact avec mesure d'énergie reste à ajouter.
- Le cache de warm start **n'est pas sérialisé** (`#[serde(skip)]`) : un
  restore/reload repart froid. Les impulsions ne sont pas un format stable et
  n'ont pas de sens hors de l'état de corps qui les a produites.
- L'impulsion scalaire d'une ligne est réutilisée le long de la base courante.
  Pour une hinge/slider dont l'axe ou la base `(u, v)` tourne vite, la magnitude
  est brièvement périmée ; le solveur la corrige dans le même pas, mais un
  mouvement très rapide peut produire un petit transitoire.
- Inertie scalaire, pas de tenseur ; les couples gyroscopiques sont ignorés.
- Un corps `Static`/`Kinematic` n'est immobile que si le sink surcharge
  `ForceSink::body_kind` ; un sink qui garde le défaut `Dynamic` doit rapporter
  `mass <= 0`, règle historique. `SableWorld` surcharge la méthode.
- `Fixed` aligne sur l'identité, pas sur la pose de création.
- Les limites de hinge s'enroulent à ±π (extraction du twist en arc court).
- Les points d'attache sont par face, non fusionnés en surfaces.
- Les placements tournés ne changent pas l'AABB ni la masse.
- Aucune persistance de corps ni d'état runtime : seuls les plans, les
  contraintes et la configuration du solveur sont sérialisables. Le cache de
  warm start est explicitement exclu (voir ci-dessus).
- Aucun filtre de collision, aucun dégât, aucun bloc/objet/fluide.
- Aucune comparaison à l'oracle Java de Simulated 1.3.0 : les tests valident
  des invariants physiques, pas la parité de comportement avec le JAR.
- Le moteur de hinge est **explicite** (couple calculé sur la pose de début de
  pas) et n'entre pas dans le warm start ; sa stabilité demande
  `dt²·k + 2·dt·d < 4`, plus stricte que `k <= 1/dt²` du solveur.
- Le moteur n'existe que pour les **hinges** ; un slider n'a pas de moteur
  d'angle (son degré libre est une longueur). L'inertie du moteur est scalaire
  et réduite entre les deux corps, sans tenseur ni plancher comme le Java.

## 11. Validation

```sh
# local
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/simulated cargo test -p simulated-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/simulated cargo fmt -p simulated-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/simulated cargo clippy -p simulated-core --all-targets -- -D warnings

# nœud de build (CT 152), 2 jobs pour ne pas gêner les autres workstreams
cd /root/vault/20-projects/cogtopia/horizon
CT_JOBS=2 tools/ct_test.sh simulated simulated-core
```

Résultats : **73 tests** passent en local, `fmt --check` et
`clippy -D warnings` propres. Aucun `#[ignore]`, aucun `unsafe`, aucun
`cargo test --workspace`. Mesures reproduites sur CT 152 : sag warm 3,56 cm,
sag froid 14,22 cm, vitesse au repos chargé `4,8 × 10⁻¹⁶ m/s`, 64 contraintes
en 0,75 ms (debug, 0,747–0,790 selon la machine et le run), 100 moteurs en
1,008 ms par pas (§12).

Note : `docs/contract-known-limits.md` contient encore la ligne « solveur soft
sans warm start … warm start à ajouter ». Elle est périmée ; le coordinateur
doit la mettre à jour (les docs de tête n'ont pas été touchés par ce
workstream). Le testkit du hovercraft utilise `k = 10 000`, `d = 200` : son sag
devrait passer d'environ 2,28 cm à 2,03 cm (prédiction), et ses seuils restent
tenus, mais l'autre workstream doit rejouer ses tests de trajectoire.

## 12. Moteur d'angle de hinge (`HingeMotor`)

Date : 19 novembre 2026. Le servo du swivel bearing mesuré sur le banc Java
(`k = 1600 s⁻²`, `d = 40 s⁻¹`, `java-joints.md` §5) agit sur l'**axe libre**
d'un hinge rotatif. Le solveur Rust n'avait aucun moteur sur cet axe : un
`Hinge` avec `k = 1600` applique la raideur aux lignes **bloquées**, pas au
twist. `HingeMotor` comble ce manque sans modifier le `ConstraintSolver` :
c'est une donnée additive, appliquée **après** la résolution des contraintes.

### 12.1 API

```rust
pub struct HingeMotor {
    pub constraint: ConstraintId, // hinge uniquement
    pub target_angle: f64,        // rad, signé
    pub stiffness: f64,           // 1/s², défaut 1600
    pub damping: f64,             // 1/s, défaut 40
    pub max_torque: f64,          // N·m, défaut 1e7 (plafond de sécurité)
}

pub const DEFAULT_MOTOR_MAX_TORQUE: f64 = 1.0e7;

impl HingeMotor {
    pub fn new(constraint: ConstraintId, target_angle: f64) -> Self;
    pub fn with_target_angle(self, target_angle: f64) -> Self;
    pub fn with_stiffness(self, stiffness: f64) -> Self;
    pub fn with_damping(self, damping: f64) -> Self;
    pub fn with_max_torque(self, max_torque: f64) -> Self;
    pub fn is_valid(&self) -> bool;
    pub fn torque(&self, effective_inertia: f64, angle: f64,
                  angular_velocity: f64) -> f64;
}

impl Assembly {
    /// Twist signé du hinge, dans [-π, π], même convention que le moteur.
    pub fn hinge_angle(&self, constraint: ConstraintId,
                       world: &dyn ForceSink) -> Option<f64>;
}

pub fn signed_twist(q_rel: DQuat, axis: DVec3) -> f64;
```

- `Assembly::attach_motor(spec) -> bool` refuse : valeur non finie, `k`/`d`
  négatifs, `max_torque <= 0`, id inconnu, contrainte non-hinge, contrainte
  invalide, ou doublon pour le même hinge. Un seul moteur par hinge.
- `Assembly::detach_motor(constraint) -> Option<HingeMotor>` ;
  `Assembly::motors() -> &[HingeMotor]` trié par `ConstraintId` ;
  `Assembly::detach(id)` retire aussi le moteur de la contrainte.
- `Assembly::hinge_angle(id, &sink)` est le **lecteur public** du twist que le
  moteur pilote : même projection, même signe, même enroulement `[-π, π]`.
  `signed_twist` est public pour les lectures hors contrainte (angle absolu
  d'un corps dans le testkit).
- `HingeMotor` est `Serialize`/`Deserialize` (défauts serde pour les quatre
  champs optionnels). `Assembly` est désormais sérialisable et son champ
  `motors` est `#[serde(default)]` : un JSON écrit sans moteurs se désérialise
  toujours, avec une liste vide.
- Le slider n'est pas couvert : son degré libre est une longueur, pas un angle.
  Un moteur de longueur serait un second type, pas une variante de celui-ci.

### 12.2 Convention de signe et modèle

Pour un hinge d'axe `axis_local` (repère A) et `q_rel = q_a⁻¹ · q_b` :

```text
axis_world = normalize(q_a * axis_local)
angle      = wrap(2 · atan2(dot(q_rel.xyz, axis_local), q_rel.w))   ∈ [-π, π]
omega      = (ω_b - ω_a) · axis_world
commande   = k · (target_angle - angle) - d · omega                 (1/s²)
I_eff      = 1 / (1/I_a + 1/I_b)
τ          = clamp(I_eff · commande, ±max_torque)                   (N·m)
apply_torque(b, +τ · axis_world)
apply_torque(a, -τ · axis_world)
```

`τ > 0` fait tourner B dans le sens positif autour de `axis_world`, c'est-à-dire
augmente le twist de `q_a⁻¹ · q_b`. Le couple est un **pur couple** : aucune
force de translation, et `-τ` sur A. Le facteur `I_eff` est ce qui donne à `k`
son unité de `1/s²` : Java passe `k·I` à `setMotor`, donc l'accélération
angulaire vaut `α = k·(target - angle)` et la réponse ne dépend pas de la
masse. Sans ce facteur, `k` serait en N·m/rad et le modèle ne serait plus celui
de l'oracle.

Les **cinq autres degrés de liberté restent pilotés par la contrainte** : trois
translations d'ancres et deux rotations de swing sont toujours des lignes
ressort-amortisseur `k/d` du `ConstraintSolver`. Le moteur n'ajoute aucune
ligne, ne durcit rien et n'entre pas dans le warm start. Les `limits` du hinge
continuent de s'appliquer : la ligne de limite peut ramener le twist en deçà de
la cible.

Cas dégradés : contrainte absente, contrainte non-hinge, corps absent du sink,
état non fini, axe nul ou non fini, moteur non valide → aucun couple, aucun
panic. Un corps `Static` ou `Kinematic` au sens de `ForceSink::body_kind` a une
inertie inverse nulle **même si `BodyState::mass` est réelle** (base de 18 t) ;
un corps de masse `<= 0` reste immobile pour les sinks qui n'exposent pas de
kind. Si les deux corps sont non dynamiques, le moteur est inerte.

### 12.3 Mesures

Banc : `SimWorld` scalaire des tests, `dt = 1/60`, gravité `-32 m/s²` quand
indiquée, corps B de 1 kg et `I = 0.25 kg·m²`.

| Mesure | Résultat |
| --- | ---: |
| Cible 0,3 rad, hinge libre sans gravité, 240 pas | angle **0,30000000000000000 rad**, erreur **0,0** (valeur f64 exacte, < 1 %) |
| Sag statique `k=1600`, `d=40`, couple de gravité 16 N·m | **0,039968 rad** (2,29°) |
| Sag statique `k=400`, `d=40`, même couple | **0,158007 rad** (9,05°), rapport 3,953 |
| Couple à cible 0,4 rad, `I_eff = 0,125` | **80 N·m** sur B, **-80 N·m** sur A, `\|τ\| <= 1e7` |
| Saturation `max_torque = 0,75`, cible 1,0 rad | **0,75 N·m** exactement (200 N·m avant écrêtage) |
| Bras 2 t, `I_eff = 1 809,52`, cible 0,5 rad, défaut | **1 447 619 N·m** non écrêtés, sous le plafond de 1e7 |
| 100 moteurs + 100 hinges + 101 corps, 30 pas, debug | **30,244 ms** CT 152, **30,6 ms** local, **1,008 / 1,021 ms par pas** |

Le sag suit `θ = τ_g/(I_eff · k)` : 16/(0,25 × 1600) = 0,04 rad prédit,
0,039968 mesuré ; à `k=400`, 0,16 prédit, 0,158007 mesuré (l'écart vient du
bras qui tourne de 9°). C'est la même loi que le sag statique Java
(`θ = τ/(k·I_pin)` : 0,002022 rad mesuré pour `τ = 591,354 N·m` et `I = 177`),
sur un banc différent : le couple de gravité du banc Rust est 16 N·m, pas 591.

### 12.4 Tests

**73 tests, 0 ignoré, 0 échec** : 39 tests unitaires et 34 tests d'intégration
(67 avant les correctifs `core-gaps`, +6). Les 7 tests d'intégration du moteur
(ajoutés au workstream précédent) restent inchangés :

| Exigence | Test |
| --- | --- |
| cible atteinte à < 1 %, sans gravité | `hinge_motor_reaches_target_angle_within_one_percent` |
| sag fini et décroissant avec k | `hinge_motor_static_sag_under_gravity_shrinks_with_stiffness` |
| couples opposés, signe lié à la cible, `\|τ\| <= max` | `hinge_motor_torque_is_opposite_and_follows_the_target_sign` |
| saturation réelle | `hinge_motor_torque_clamp_saturates` |
| contrainte/corps manquants, NaN, pose non finie | `hinge_motor_ignores_missing_constraint_body_and_invalid_specs` |
| déterminisme, ordre d'insertion inversé | `hinge_motor_is_deterministic_and_order_independent` |
| 100 moteurs en chaîne, coût debug | `one_hundred_hinge_motors_stay_under_a_reasonable_debug_cost` |

Les 9 tests unitaires couvrent le twist signé et son repli à ±π, la validation
(non fini, négatif, cap nul), l'échelle par l'inertie, l'écrêtage, les défauts
serde, l'attache (hinge seulement, doublon), le tri par id, le détachement, le
couple pur et l'aller-retour JSON de l'`Assembly` (dont un JSON sans `motors`).

Les 6 tests unitaires ajoutés par `core-gaps` :

| Exigence | Test |
| --- | --- |
| `Static`/`Kinematic` ne reçoivent ni force ni couple de contrainte | `solver::tests::static_and_kinematic_bodies_receive_no_constraint_force` |
| deux corps non dynamiques : aucune force, aucune ligne | `solver::tests::two_non_dynamic_bodies_produce_no_force` |
| paire dynamique inchangée (impulsion partagée, opposée) | `solver::tests::dynamic_pairs_still_split_the_impulse` |
| `hinge_angle` : signe, swing ignoré, enroulement à ±π | `assembly::tests::hinge_angle_reads_the_signed_twist_with_wrapping` |
| moteur : base statique de 18 t sans couple, paire statique inerte | `assembly::tests::motor_gives_nothing_to_a_static_body_with_a_real_mass` |
| plafond par défaut non atteint par le bras de 2 t, cap bas écrête | `motor::tests::default_cap_does_not_clamp_a_two_tonne_arm` |

### 12.5 Ce qui reste différent du servo Java

1. **Hinge soft, pas revolute dur.** Java a un hinge rotatif dur : les cinq
   autres degrés de liberté sont des contraintes dures, seul le twist est
   moteur. Notre hinge garde ses cinq lignes bloquées en ressort `k = 400`,
   `d = 40` : sous charge, les ancres peuvent sag et le swing peut bouger. Le
   moteur ne corrige que le twist. Pour un swivel réellement verrouillé, il
   faudrait un hinge dur, ou un `Fixed` (six ressorts) ; le moteur d'angle ne
   change pas ce point.
2. **Intégration explicite.** Le couple est calculé sur la pose du début de pas
   et n'utilise pas le dénominateur implicite du solveur. Il est stable pour
   les réglages mesurés (`dt²·k + 2·dt·d < 4`, soit 1,78 à `k=1600`, `d=40`,
   `dt=1/60`), mais la limite est plus stricte que `k <= 1/dt²` et il n'y a pas
   de plancher d'amortissement numérique comme en Java (~20–30 s⁻¹ à `d=1`).
3. **Inertie scalaire, sans plancher.** Simulated clampa l'inertie effective de
   l'axe à `>= 10` avant de passer `k·I` à Sable ; le Rust utilise
   `I_eff = 1/(1/I_a + 1/I_b)` avec une inertie scalaire par corps. Les unités
   et le sag statique concordent, pas les effets gyroscopiques ni les corps
   très légers.
4. **Échantillonnage.** Le banc Java échantillonne à 0,1 s et ne distingue plus
   `k` et `d` à `k=1600` ; les tests Rust sont à 1/60 s et la réponse est
   résolue. La comparaison dynamique directe au transcript Java reste donc
   limitée, comme documenté dans `java-joints.md` §5.2.

### 12.6 Validation

```sh
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/motor cargo fmt -p simulated-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/motor cargo clippy -p simulated-core --all-targets -- -D warnings
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/motor cargo test -p simulated-core
cd /root/vault/20-projects/cogtopia/horizon && CT_JOBS=4 tools/ct_test.sh motor simulated-core
```

`fmt --check` et `clippy -D warnings` propres, 73 tests verts en local ; le
testkit est validé sur CT 152 (48 tests). Le champ `motors` de `Assembly` est
additif mais un littéral de structure exhaustif externe doit maintenant le
renseigner (utiliser `Assembly::new`, comme pour `warm_start`).

## 13. Correctifs des gaps `hinge-servo` (workstream `core-gaps`, 19 novembre 2026)

Trois manques mesurés par le banc hinge sont fermés sans casser l'API publique.

### 13.1 Corps statiques et cinématiques immobiles

- `ForceSink::body_kind(body) -> Option<BodyKind>` est une méthode **avec
  défaut** : `state(body).map(|_| BodyKind::Dynamic)`. Tous les implémenteurs
  existants compilent et gardent la règle historique « masse nulle =
  statique ».
- `SableWorld` la surcharge depuis `BodyDesc::kind`, seule source fiable :
  `BodyState::mass` d'un corps fixe est la masse inerte de son descripteur
  (18 000 kg pour la base 3 × 1 × 3), pas zéro.
- `ConstraintSolver::solve` calcule `movable = body_kind != Static|Kinematic`
  et construit le `BodyCache` avec `inv_mass = inv_inertia = 0` pour un corps
  immobile. Une paire non dynamique ne produit aucune ligne ; pour une paire
  mixte, le côté dynamique reçoit la totalité de l'impulsion.
- `Assembly::apply_motors` applique la même règle à `I_eff` : une base statique
  de 18 t ne prend aucun couple et le bras voit `I_eff = I_bras`.
- `RecordingSink` gagne un champ additif `kinds` et `with_kind`, pour tester le
  chemin sans Rapier.
- Le rig `HingeRig::anchored` utilise désormais la **vraie base statique
  3 × 1 × 3** (18 000 kg rapportés par `BodyState`), posée 1 m sous le hinge
  pour que le bras qui plonge ne la touche pas. Le sag mesuré est inchangé :
  **0,039968 rad** à `k = 1600`, **0,158007 rad** à `k = 400` (rapport 3,953),
  exactement les valeurs de l'ancienne ancre sans masse. C'est la
  non-régression du correctif : le moteur rend au bras son inertie pleine
  (2 000 kg·m²) malgré la masse réelle de la base, et le solveur ne lui envoie
  aucune force.

### 13.2 Lecture publique de l'angle

- `Assembly::hinge_angle(constraint, &dyn ForceSink) -> Option<f64>` renvoie le
  twist signé de `q_a⁻¹ · q_b` autour de l'axe local A,
  `wrap_to_pi(2 · atan2(dot(q_rel.xyz, axis_local), q_rel.w))`, normalisé dans
  `[-π, π]`. `None` pour une contrainte inconnue ou non-hinge, une spec
  invalide, un corps absent ou une pose non finie.
- `simulated_core::signed_twist` devient public (et réexporté) pour les lectures
  hors contrainte.
- Le testkit n'a plus de copie de la convention : `HingeRig::angle_rad()` appelle
  `hinge_angle` et `absolute_angle_rad` appelle `signed_twist`.
- Test unitaire `hinge_angle_reads_the_signed_twist_with_wrapping` : `+0,35`,
  `-0,6`, `3,5 → -2,783` (enroulement), rotation X seule → 0 (swing ignoré),
  contrainte fixe ou inconnue → `None`.

### 13.3 Plafond de couple par défaut

- `DEFAULT_MOTOR_MAX_TORQUE = 1.0e7` N·m (10 MN·m), documenté comme **plafond
  de sécurité, pas limite physique**.
- Le bras de 2 t à `k = 1600` demande `1 447 619 N·m` au premier pas : l'ancien
  défaut de 1 MN·m écrêtait deux pas. Le test
  `default_cap_does_not_clamp_a_two_tonne_arm` vérifie que la demande passe
  intacte et qu'un cap explicite de 1 MN·m écrête toujours.
- Dans le rapport `hinge.json` la course traquée ne sature plus : angle final
  **0,50000197 rad**, erreur **2,17 × 10⁻⁶ rad**, réaction de base
  **−0,3155 rad**. La saturation reste testée séparément avec
  `CLAMP_MAX_TORQUE_NM = 1 N·m`.

### 13.4 Validation et total

- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` : **242 tests, 0 échec, 0 ignoré** (233 avant, +9).
- `cogtopia-testkit` : **48 tests** (13 unitaires + 35 d'intégration), dont deux
  nouveaux tests d'intégration sur un vrai `SableWorld` :
  `static_sable_base_never_moves_and_the_arm_responds` et
  `two_static_sable_bodies_produce_no_motion`.
- Reste hors périmètre : inertie scalaire (pas de tenseur), warm start absent
  des snapshots, hinge soft, moteur explicite.
