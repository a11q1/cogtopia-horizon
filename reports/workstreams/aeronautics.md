# Aeronautics — noyau de vol (`aeronautics-core`)

Date : 18 novembre 2026 ; mise à jour contrat v0.2 le 19 novembre 2026.

Périmètre : **couche moteur uniquement**. Ce rapport ne déclare aucun mod porté
au sens de `PORTING_PLAN.md` §2. Il n'y a ni bloc, ni item, ni entité, ni HUD,
ni réseau, ni sauvegarde, ni validation en jeu. Le noyau ne connaît ni
Minecraft, ni les touches, ni le rendu : il reçoit des `FlightInput` et ne
communique que par `ForceSink`.

## 1. Livré

| Fichier | Rôle |
| --- | --- |
| `crates/aeronautics-core/src/lib.rs` | modèle de vol déterministe, 28 tests |
| `crates/aeronautics-core/examples/step_cost.rs` | mesure du coût par pas |
| `crates/aeronautics-core/Cargo.toml` | inchangé : API gelée + `glam` + `serde` |

`approx` reste déclaré en `dev-dependencies` par le squelette d'origine ; il
n'est pas utilisé. Aucune dépendance Rapier, aucun accès Minecraft, aucun
`unsafe` (`#![forbid(unsafe_code)]`).

API publique :

- `AeroSurface { local_position, normal, area, kind }` avec
  `SurfaceKind::{Wing, Control, BluffBody, Float}` ;
- `ControlAxis::{Pitch, Roll, Yaw}` ;
- `Propeller { local_position, axis, radius, max_rpm, thrust_coeff, torque_coeff, spin }`
  avec `Propeller::new(..)` (signature inchangée, `spin = +1.0` par défaut) et
  le builder `Propeller::with_spin(f64)` ;
- `Aircraft { body, surfaces, propellers, mass, reference_area, submerged_fraction }` ;
- `FlightInput { throttle, pitch, roll, yaw }` et `FlightInput::sanitized()` ;
- `Aircraft::step(&FlightInput, &dyn Environment, &mut dyn ForceSink, dt) -> FlightTelemetry` ;
- `Aircraft::step_with_wind(...)` et le trait local `WindEnvironment` ;
- `FlightTelemetry { speed, aoa, lift, drag, thrust, submerged_fraction, stalled }` ;
- constantes documentées `SEA_LEVEL_AIR_DENSITY`, `CONTROL_DRAG_GAIN`,
  `STALL_FALLOFF_SPAN`, `SUBMERGED_DRAG_COEFF`.

## 2. Repères, unités, hypothèse de base

- 1 bloc = 1 m, positions `f64`, temps en secondes.
- Repère corps : `+X` avant, `+Y` haut, `+Z` tribord, main droite.
  Une rotation positive autour de `+X` incline à droite, autour de `+Y` fait
  partir le nez à bâbord, autour de `+Z` fait cabrer.
- `BodyState::translation` est traité comme le centre de masse. L'API gelée
  n'expose pas de COM séparé ; `RecordingSink` calcule déjà
  `(point - translation) × force`. Si Sable utilise l'origine du corps comme
  `translation`, les couples seront faux : convention à verrouiller.
- Le modèle est **quasi-statique, par surface**. La vitesse relative est celle
  du corps entier, `v_body - vent` ; la contribution `ω × r` au point de la
  surface n'est pas incluse (voir §13). Les couples naissent uniquement du point
  d'application des forces.
- `dt` ne met pas les forces à l'échelle : le `ForceSink` accumule des newtons
  pour le prochain pas fixe. Un `dt` non fini ou `<= 0` est rejeté et aucune
  force n'est soumise.

## 3. Équations aérodynamiques

Pour une surface au point monde `p`, de normale monde unitaire `n` :

```text
v_rel = v_body - vent(p)                 (vent nul dans step())
q     = 0.5 * rho * |v_rel|²
d     = v_rel / |v_rel|
alpha = asin(clamp(-d · n, -1, 1))
```

`alpha` est positif quand le vent relatif vient du côté opposé à `n`
(dessous de l'aile pour une normale vers le haut).

```text
lift_dir = normalize(n - d * (n · d))
F_lift   = q * area * Cl * lift_dir
F_drag   = -q * area * Cd * d
```

Les forces de portance et de traînée sont soumises ensemble avec
`apply_force_at(body, F_lift + F_drag, p)`. Un `BluffBody` ne produit que la
traînée. Une surface `Float` ne produit pas de traînée aérodynamique.

### 3.1 Courbe de décrochage

```text
Cl_stall = lift_slope * stall_aoa

|alpha| <= stall_aoa :
    Cl = lift_slope * alpha

|alpha| > stall_aoa :
    u  = clamp((|alpha| - stall_aoa) / STALL_FALLOFF_SPAN, 0, 1)
    Cl = sign(alpha) * Cl_stall * cos²(pi * u / 2)
```

`STALL_FALLOFF_SPAN = 30°`. La branche post-décrochage vaut `Cl_stall` en
`u = 0`, décroît en cosinus carré et atteint exactement zéro à
`stall_aoa + 30°`, puis reste à zéro. La valeur est continue au point de
décrochage ; la pente passe de `lift_slope` à zéro, ce saut est la rupture de
décrochage elle-même. À 10° après le décrochage (`u = 1/3`), le rapport vaut
`cos²(30°) = 0.75` : c'est la valeur vérifiée par le test.

## 4. Commandes

Déflexion appliquée :

```text
Pitch : delta = pitch * max_deflection
Roll  : delta = -sign(z_local) * roll * max_deflection
Yaw   : delta = yaw * max_deflection

n_eff = rotation(hinge, delta) * n_local
Cd    = Cd_0 + CONTROL_DRAG_GAIN * |delta|
```

La charnière est l'axe nominal projeté perpendiculairement à la normale, donc
toujours dans le plan de la surface :

| Canal | Axe nominal | Entrée positive | Mixage |
| --- | --- | --- | --- |
| `Pitch` | `-Z` | cabré pour un elevator en queue | aucun |
| `Roll` | `+Z` | inclinaison à droite | `-sign(z_local)` |
| `Yaw` | `+Y` | nez à tribord pour un rudder de normale `+Z` | aucun |

Si la normale est parallèle à l'axe nominal, l'axe du corps le moins aligné est
utilisé en secours ; une surface mal formée ne panique pas.

**Écart assumé par rapport à la lettre de la mission.** Une déflexion identique
sur deux ailerons en miroir est un aérofrein : couple de roulis nul, portance
non nulle. Le noyau ne fait pas cela, sinon un canal `roll` unique ne pourrait
jamais faire rouler l'avion. Le mixage `-sign(z_local)` est donc appliqué. Les
tests couvrent l'invariant réellement utile : entrée nulle → couple nul ;
paire en miroir → portance nette nulle et couple `+X` ; aileron seul → signe
correct. Une surface à `z_local == 0` est traitée comme tribord.

## 5. Propulsion

```text
n = max_rpm * throttle / 60                 (tr/s)
D = 2 * radius
T = thrust_coeff * rho * n² * D⁴
Q = torque_coeff * rho * n² * D⁵

F_thrust = T * axe_monde                    (au point de l'hélice)
tau      = -Q * axe_monde * spin            spin ∈ {+1, -1}
```

`spin` est stocké brut par `with_spin` puis normalisé à l'usage : toute valeur
négative vaut `-1`, toute autre valeur (`0`, `NaN`, positif) vaut `+1`. La
poussée ne dépend pas de `spin` ; seul le couple de réaction change de signe,
donc deux hélices identiques en sens opposé produisent la même poussée et des
couples exactement opposés. Le champ est sérialisé avec
`#[serde(default = "…")]` : les scènes JSON écrites avant v0.2 se relisent avec
`spin = +1.0`.

La poussée est appliquée avec `apply_force_at` au moyeu : une hélice excentrée
produit donc un couple. Le couple de réaction est soumis séparément avec
`apply_torque`. Aucun modèle d'inflow, de blocage, de pas variable ni de
gyroscopie.

## 6. Flottabilité

Pour chaque `Float` dont le point monde renvoie un `FluidSample` :

```text
F_buoy = -gravity * rho_fluid * volume * f
F_drag = -0.5 * rho_fluid * SUBMERGED_DRAG_COEFF * A * |v_f| * v_f * f
A      = volume^(2/3)
v_f    = v_body - fluid.velocity
```

`f` est `Aircraft::submerged_fraction`, dans `0..=1`, par défaut `1.0`
(y compris en désérialisation). C'est un estimateur global : Sable devra
fournir une fraction par flotteur, ou une hauteur/normale de surface d'eau,
quand sa requête de volume immergé existera. `telemetry.submerged_fraction`
rapporte la plus grande fraction effective parmi les flotteurs qui ont rencontré
un fluide.

## 7. Constantes

| Constante | Valeur | Usage |
| --- | --- | --- |
| `SEA_LEVEL_AIR_DENSITY` | `1.225 kg/m³` | référence doc/tests ; la densité vient toujours de `Environment` |
| `CONTROL_DRAG_GAIN` | `0.5` par radian | `Cd = Cd_0 + 0.5·\|delta\|` |
| `STALL_FALLOFF_SPAN` | `π/6` (30°) | largeur du décrochage |
| `SUBMERGED_DRAG_COEFF` | `1.0` | traînée quadratique des flotteurs |
| `MIN_FLOW_SPEED` | `1e-9 m/s` | en dessous, la direction du flux est indéfinie |
| charnières | Pitch `-Z`, Roll `+Z`, Yaw `+Y` | projections sur la normale |

## 8. Tests

`28` tests, `0` ignoré, `0` `unsafe`. Tous passent en local et sur le nœud de
build CT 152 (`tools/ct_test.sh aero aeronautics-core`).

| # | Test | Résultat vérifié |
| --- | --- | --- |
| 1 | `symmetric_wing_at_zero_aoa_produces_no_lift` | portance exactement nulle ; traînée `49 N` à 20 m/s, `A=10`, `Cd=0.02` |
| 2 | `lift_grows_linearly_with_aoa_below_stall` | `2° → 4°` : rapport `2.000` à `1e-12`, valeur absolue `q·A·a·alpha` |
| 3 | `lift_drops_past_the_stall_angle` | `stall+10°` : `0.75 × Cl_max`, `stalled = true` |
| 4 | `drag_scales_with_speed_squared` | `10 → 20 m/s` : rapport `4.000` à `1e-12` |
| 5 | `thrust_scales_with_rpm_squared` | `throttle 0.5 → 1.0` : rapport `4.000` ; `1225 N` à 6000 tr/min, `D=1 m`, `Ct=0.1` |
| 6 | `propeller_reaction_torque_opposes_the_axis` | couple `-122.5 N·m` sur `-X`, composantes perpendiculaires nulles |
| 7 | `buoyancy_balances_weight_when_fully_submerged` | `16 000 N` pour `500 kg × 32 m/s²`, `V=0.5 m³`, `rho=1000` |
| 8 | `vacuum_produces_no_aerodynamic_force` | `rho=0` : forces et couples exactement nuls |
| 9 | `mirrored_ailerons_produce_pure_roll_torque` | couple `+X`, portance nette nulle, `Y/Z` nuls |
| 10 | `single_aileron_roll_torque_has_the_expected_sign` | `roll > 0` → `+X`, `roll < 0` → `-X`, des deux côtés |
| 11 | `zero_roll_input_produces_no_roll_torque` | couple total nul, traînée seule |
| 12 | `positive_pitch_on_a_tail_elevator_pitches_nose_up` | `pitch > 0` → couple `+Z` |
| 13 | `positive_yaw_on_a_starboard_rudder_yaws_nose_right` | `yaw > 0` → couple `-Y` (nez à tribord) |
| 14 | `non_finite_flight_input_is_sanitized` | `NaN/±inf` → zéro, forces finies, poussée nulle |
| 15 | `non_finite_geometry_is_ignored` | position/normale/aire/slope non finis → aucune force |
| 16 | `applying_lift_at_the_nose_produces_nose_up_pitch_torque` | couple `+Z = 2 × Fy` à `1e-12` |
| 17 | `telemetry_matches_the_applied_force` | `hypot(lift, drag) = norme(F)` à `1e-12`, `speed` et `aoa` exacts |
| 18 | `partial_submersion_scales_buoyancy_linearly` | `f=0.5` → `8 000 N` |
| 19 | `submerged_drag_opposes_motion_and_scales_with_speed_squared` | `2 → 4 m/s` : rapport `4.000` ; `2000 N` puis `8000 N` |
| 20 | `control_deflection_adds_parasitic_drag` | `+49 N` à `delta=0.2 rad`, `A=2`, `q=245 Pa` |
| 21 | `missing_body_state_produces_no_force` | aucun état → télémétrie par défaut, aucune force |
| 22 | `invalid_dt_submits_nothing` | `NaN`, `inf`, `0`, négatif → rien |
| 23 | `repeated_steps_are_bitwise_deterministic` | forces, couples et télémétrie identiques bit à bit |
| 24 | `wind_reduces_relative_airspeed` | vent = vitesse → vitesse relative nulle, force nulle |
| 25 | `symmetric_lift_on_mirrored_wings_produces_no_roll_torque` | deux ailes à `±Z`, même incidence : couple de roulis nul |
| 26 | `asymmetric_lift_produces_roll_torque_with_the_expected_sign` | aile tribord → `-X`, aile bâbord → `+X` |
| 27 | `opposite_spin_propellers_produce_equal_thrust_and_opposite_torque` | même force et même poussée à `spin = ±1`, couple `tau(-1) = -tau(+1)` exactement |
| 28 | `propeller_spin_is_sanitised_to_a_sign` | `0`, `NaN`, `+inf`, `2.5` → `+1` ; `-0.5`, `-3`, `-inf` → `-1` |

Les valeurs numériques des tests sont **illustratives** : elles vérifient les
lois du modèle, pas les coefficients réels d'Aeronautics 1.3.0.

## 9. Coût mesuré

`examples/step_cost.rs`, profil `release`, 1 000 000 de pas, 8 surfaces
(2 ailes, 2 ailerons, elevator, rudder, bluff body, float) et 2 hélices.
Machine locale : Intel Xeon E5-2640 v4 à 2,40 GHz, 20 vCPU.

| Run | ns/pas | pas/s |
| --- | --- | --- |
| 1 | 917 | 1 090 325 |
| 2 | 933 | 1 071 433 |
| 3 | 954 | 1 048 560 |
| 4 | 979 | 1 020 985 |

Fourchette : **0,92–0,98 µs par pas**, soit environ **1,0–1,1 million de pas/s**
pour cette configuration. À 60 Hz, cela représente 55–59 µs de CPU par seconde
et par aéronef, soit 0,0055–0,0059 % d'un cœur. Le profil debug n'a pas été
mesuré.

Compilation à froid sur CT 152 avec `CT_JOBS=2` : 12,53 s ; exécution des tests :
moins de 0,01 s. Aucune lenteur anormale à 2 jobs.

## 10. Validation exécutée

```sh
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo test -p aeronautics-core
# 28 passed; 0 failed; 0 ignored

CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo clippy -p aeronautics-core --all-targets -- -D warnings

cd /root/vault/20-projects/cogtopia/horizon
CT_JOBS=4 tools/ct_test.sh v02 aeronautics-core
# 28 passed; 0 failed; 0 ignored (run v0.2, 5,94 s)
```

`cargo fmt --all` et `clippy --all-targets -- -D warnings` sont propres, et
`cargo doc -D warnings` passe sur le noyau.

## 11. Écarts avec l'API gelée

Aucune modification de `cogtopia-physics-api` n'a été nécessaire pour les hélices : `spin` est un champ local au noyau. Le correctif contrat v0.2 ajoute `CollisionGroups` à l'API partagée pour Sable, sans impact sur Aeronautics.

1. **Vent absent de `Environment`.** `air_density(point)` et `fluid(point)`
   existent, mais aucun vent. Le noyau ajoute localement `WindEnvironment`
   (`wind(point)`, défaut zéro) et `Aircraft::step_with_wind`. `step()` reste
   dans l'air calme. Proposition pour l'orchestrateur : ajouter
   `fn wind(&self, point: DVec3) -> DVec3` avec défaut zéro à `Environment`.
2. **Immersions partielles non interrogeables.** `fluid(point)` est binaire :
   un point est dans un fluide ou non. Un flotteur à cheval sur la surface ne
   peut pas être intégré. `Aircraft::submerged_fraction` est un champ global
   provisoire ; Sable doit fournir une fraction par flotteur, ou une hauteur de
   surface d'eau.
3. **Centre de masse.** `BodyState` n'a que `translation`. Le noyau suppose
   `translation == COM`, ce que fait aussi `RecordingSink`. Si le backend
   distingue origine et COM, il faut un champ explicite ou une convention
   écrite dans l'API.
4. **Vitesse en un point.** `BodyState` expose `angular_velocity`, donc le
   noyau pourrait calculer `v + ω × r`. Il ne le fait pas : la mission définit
   `v_rel` à partir de la vitesse linéaire du corps. C'est la simplification
   physique la plus importante (§13), pas un blocage d'API. Un helper
   `BodyState::velocity_at(point)` serait utile pour une version ultérieure.
5. **Pas de lecture/remise à zéro du `ForceSink`.** La télémétrie est calculée
   dans le noyau au moment où les forces sont soumises. Un sink de production
   n'expose pas ce qu'il a accumulé ; les tests le font via `RecordingSink`.
6. **Milieu incomplet.** `FluidSample` ne donne ni normale de surface, ni
   hauteur, ni viscosité. L'air n'a ni température, ni pression, ni humidité.
   Le modèle se contente de la densité et de la vitesse du fluide.
7. **Masse dupliquée.** `BodyState.mass` et `Aircraft.mass` coexistent. Le
   noyau n'utilise que `Aircraft.mass` (pour `wing_loading` et les oracles),
   jamais `state.mass` ; une divergence silencieuse reste possible.

## 12. Ce qui exige encore un oracle Java

Aucun oracle Java n'a été exécuté dans ce workstream. Les coefficients des tests
sont synthétiques. Pour comparer au JAR Aeronautics 1.3.0 (sans décompiler si la
licence l'interdit, uniquement par scènes observables) :

- **Ailes et gouvernes** : `lift_slope` par type de bloc, `stall_aoa`, forme
  exacte de la courbe post-décrochage, `drag_coeff`, effet de l'allongement.
- **Hélices** : `thrust_coeff`, `torque_coeff`, rayon, `max_rpm`, mapping
  bloc → hélice, dépendance au vent relatif (advance ratio) et au pas.
- **Commandes** : `max_deflection`, axes de charnière, signes réels, mixage
  aileron, éventuelles limites de vitesse de débattement.
- **Flottabilité** : volumes par bloc, densité de l'eau, amortissement immergé,
  comportement à l'interface air/eau.
- **Masse et géométrie** : masse, COM, inertie et `reference_area` d'un
  assemblage réel ; notre modèle ne les déduit pas des blocs.
- **Environnement** : gravité utilisée par Aeronautics (l'API impose `32 m/s²`,
  le Java peut utiliser `9,81`), densité en fonction de l'altitude, vent/météo.
- **Aérodynamique avancée** : traînée induite, ombrage entre surfaces,
  interférence, effet de sol, décrochage asymétrique.
- **Scènes de comparaison** : vol en palier trimé, balayage d'angle d'attaque
  autour du décrochage, échelon de roulis, montée, amerrissage, inversion de
  poussée.

## 13. Limites connues

- Modèle quasi-statique par surface, sans aérodynamique instationnaire.
- **Pas de traînée induite** : le rapport portance/traînée est optimiste.
- Pas de compressibilité, de Reynolds, d'effet de sol, d'ombrage ou
  d'interférence entre surfaces.
- Pas d'inflow, de blocage ni de pas variable ; le sens de rotation est modélisé
  par `Propeller::spin`, le couple gyroscopique d'hélice ne l'est pas.
- `ω × r` ignoré : l'amortissement en rotation est sous-estimé.
- Commandes instantanées, sans moment de charnière, sans rate limit ni
  actionneur.
- Courbe de décrochage placeholder documentée, pas mesurée sur Aeronautics.
- Mixage roulis par `z_local` ; une surface à `z = 0` est traitée comme tribord.
- Déterminisme bit à bit vérifié sur une même machine et un même binaire. Les
  fonctions `asin`, `cos` et `powf` ne sont pas garanties identiques au bit près
  entre plateformes ; un rejeu multi-OS devra fixer la libm ou tolérer un écart.
- Le noyau ne fait aucune intégration : il soumet des forces pour le pas
  suivant. Il n'est ni un mod, ni un système de sauvegarde, ni une couche
  réseau.

## 14. Conclusion honnête

Le noyau compile, passe 28 tests analytiques et se comporte de façon
déterministe pour un coût inférieur à la microseconde par pas. Il fournit une
base saine pour Sable et Simulated. Il ne prouve pas la parité avec
Aeronautics 1.3.0 : les coefficients, les signes de commande et la courbe de
décrochage réels restent à confronter au JAR Java avec des scènes
reproductibles. Le mod `mods/aeronautics` (blocs, items, entités, HUD, réseau,
persistance, validation deux clients) n'existe pas encore.
