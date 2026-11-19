# S4 — `offroad-core` : rapport de workstream

Statut : **noyau moteur compilé, testé et déterministe**. Ce n'est pas un mod
porté : le Lot 6 « Offroad » de `PORTING_PLAN.md` reste entièrement non coché
(blocs, objets, sons, particules, passagers, inventaires, réseau, persistance,
wrap Earth). Aucune revendication de pourcentage ni de « port terminé ».

Périmètre touché : `crates/offroad-core/**` uniquement. Aucune modification de
`cogtopia-physics-api`, des autres crates, du `Cargo.toml` d'espace ni des
documents de tête.

## 1. Ce qui est livré

| Fichier | Lignes | Contenu |
| --- | ---: | --- |
| `src/lib.rs` | 1179 | types publics, modèle physique, `Vehicle::step`, loi mesurée + `TyreModel`, helpers |
| `src/flat_world.rs` | 327 | faux `PhysicsWorld` **de test uniquement** (`#[cfg(test)]`) |
| `src/tests.rs` | 1061 | 27 tests unitaires |

API publique :

- `EngineSpec { max_torque, idle_rpm, max_rpm, final_drive, gear_ratios, wheel_radius }`
  avec `torque_factor`, `torque_at`, `gear_ratio`, `is_reverse`.
- `Wheel { local_mount, radius, suspension_rest, stiffness, damping, friction, steerable, driven, brake_bias }`
  avec `from_scroll_value` (loi Java mesurée) et `ride_height`.
- `Tyre` (`Small`, `Standard`, `Large`, `Monstrous`) avec `radius_m`, `ride_height_m`, `extension_m`.
- `TyreModel` (`Coulomb` par défaut, `Viscous { rolling_lambda, lateral_lambda }`) + `TyreModel::measured()`.
- `Vehicle { body, wheels, mass, engine, rolling_resistance }` avec `validate`,
  `wheelbase`, `static_load_per_wheel`, `steer_angle`, `is_rear_wheel`, `step`,
  `step_with_tyre_model`.
- `DriveInput { throttle, steer, brake, handbrake, gear }` + `sanitised()`.
- `VehicleTelemetry { wheel_contacts, engine_rpm, gear, speed, longitudinal_accel, lateral_accel, slip_ratio }` + `Default` (télémétrie vide, régime 0, rapport 0).
- `WheelContact { wheel, contact, compression, normal_force, friction_force }`.
- `VehicleError` (`ZeroMass`, `NoWheels`, `InvalidEngine`).

Dépendances : `cogtopia-physics-api`, `glam`, `serde` — celles déjà déclarées.
Aucun Rapier, aucun Minecraft, aucun rendu. `#![forbid(unsafe_code)]`.

## 2. Modèle physique

### 2.1 Repères

Repère canonique partagé de `cogtopia-physics-api` : **`+X` avant, `+Y` haut,
`+Z` tribord (droite)**, main droite, `BODY_FORWARD × BODY_UP = BODY_RIGHT`.
Le noyau consomme directement `BODY_FORWARD`, `BODY_UP` et `BODY_RIGHT` pour
construire ses axes, donc il ne peut pas diverger silencieusement d'Aeronautics
ou de Sable. La rotation du corps (`BodyState::rotation`) envoie le local vers le
monde ; une rotation identité est un véhicule nez vers `+X`. Les rayons suivent
l'axe « bas » du corps (`rotation * -Y`).

`steer > 0` tourne **à droite** (tribord), ce qui est une rotation **négative**
autour de `+Y` dans ce repère : un virage à droite produit un couple de lacet
négatif selon `+Y`. `throttle > 0` pousse le long du cap de la roue ;
`gear < 0` inverse la force de traction.

### 2.2 Suspension (raycast)

Pour chaque roue, un rayon part du point d'ancrage monde et parcourt au plus
`suspension_rest + radius`, avec `RayFilter::excluding(body)`.

```text
x      = clamp((rest + radius) - d, 0, rest)
v_comp = (v + ω × (mount - com)) · down
Fz     = max(0, k·x + c·v_comp)
```

- `Fz` est appliquée au point d'impact, le long de la normale de contact
  (verticale sur sol plat), jamais négative.
- `x` sature à `rest` : au-delà, butée rigide (pas de ressort progressif).
- L'amortisseur utilise la vitesse instantanée de fermeture de l'ancrage vers le
  contact, forme continue de `-Δd/Δt`. `step()` étant `&self`, aucun historique
  n'est stocké : le `VehicleTelemetry` précédent expose `compression`, ce qui
  permet au appelant de recalculer la différence arrière si nécessaire. Pour un
  plan statique les deux formulations coïncident, sans retard d'un pas.
- Aucun contact dans la portée ⇒ aucune force, aucun couple, aucune traction.

### 2.3 Pneumatiques

Vitesse au point de contact `v_c`, cap de roue tourné de l'angle de braquage :

```text
v_long = v_c · heading        v_lat = v_c · right_wheel
Fx     = drive + frein service + frein à main + résistance au roulement
Fy     = -μ·Fz·grip·clamp(v_lat / 1 m/s, -1, 1)
|(Fx, Fy)| ≤ μ·Fz             (les deux composantes sont réduites ensemble)
```

La roue n'a **pas** de degré de liberté de rotation : `Fx` est une demande de
force, et le « slip ratio » télémétré est un proxy
`clamp(Fx / (μ·Fz), -1, 1)`. `±1` signifie butée de friction (roue bloquée ou
patinage). Ce n'est pas un slip cinématique.

### 2.4 Freinage

- Service : `-brake · brake_bias · μ·Fz · smooth_sign(v_long, 0.5 m/s)` par
  roue. `brake_bias` est un gain par roue dans `[0,1]` ; à `1.0` partout, le
  freinage sature chaque roue et la décélération vaut `μ·g`.
- Frein à main : essieu arrière défini par `local_mount.x < 0` (si aucune roue
  n'est derrière l'origine, toutes comptent comme arrière). Si la demande de
  frein à main dépasse la demande longitudinale restante d'une roue arrière en
  mouvement, la roue est **verrouillée** : le couple moteur est ignoré, le frein
  agit à `μ·Fz`, le proxy de slip vaut `±1`. Une roue freinée à main perd la
  moitié de son grip latéral, d'où le survirage.
- Résistance au roulement : `-rolling_resistance · Fz · smooth_sign(v_long, 0.2 m/s)`,
  nulle à l'arrêt pour éviter le broutage.

### 2.5 Moteur et transmission

```text
x(rpm)  = clamp((rpm - idle) / (max - idle), 0, 1)
couple  = max_torque · max(0, 1 - ((x - 0.6)/0.9)²)
F_tot   = couple · ratio · final_drive / wheel_radius
```

Pic à 60 % de la plage, 55,6 % du couple max au ralenti, 80,2 % au limiteur.
`F_tot` est répartie à parts égales sur les roues motrices puis limitée par le
cercle de friction de chacune. Vitesses : `gear = 0` neutre, `1..n` avant
(index `gear_ratios[gear-1]`, dernier rapport si hors plage), négatif =
marche arrière avec `gear_ratios[0]` et force inversée. Le régime est déduit de
la vitesse longitudinale signée du corps, du rapport et du pont, borné à
`[idle_rpm, max_rpm]`. Pas d'embrayage, pas de convertisseur, pas de patinage :
le régime ne descend jamais sous le ralenti.

### 2.6 Direction et Ackermann

Ackermann **implémenté** (pas seulement documenté) :

```text
max_angle(speed) = 0.60 rad · (1 - 0.6 · clamp(|speed| / 30 m/s, 0, 1))
R                = empattement / tan(|angle|)      empattement selon +X
roue intérieure  = atan(empattement / (R - |z|))  |z| = voie, +Z tribord
roue extérieure  = atan(empattement / (R + |z|))
```

Braquage parallèle si l'empattement est < 0,1 m ou si le rayon intérieur passe
sous 0,5 m. `Vehicle::steer_angle(roue, steer, vitesse)` est public, donc
réutilisable pour l'animation des roues côté client.

### 2.7 Entrées dégénérées

`DriveInput::sanitised()` : NaN → 0, `±∞` → bornes, `throttle/brake/handbrake`
dans `[0,1]`, `steer` dans `[-1,1]`, `gear` dans `[-8,8]`. `step()` renvoie une
télémétrie nulle (bonne longueur de `wheel_contacts`, `engine_rpm = idle`, gear
sanitisé) si : corps absent du monde, `mass` non finie ou ≤ 0, `dt` non fini ou
≤ 0, état de corps non fini. Aucun chemin ne panique, aucune télémétrie ne
contient de NaN. `Vehicle::validate()` signale en amont masse nulle, absence de
roues, rayon/pont/rapports/RPM invalides.

## 3. Choix explicites

| Sujet | Choix | Raison |
| --- | --- | --- |
| Amortisseur | vitesse instantanée de l'ancrage, pas d'historique | `step(&self)` immuable ; équivalent à `-Δd/Δt` sur sol statique, sans retard |
| Essieu arrière | `local_mount.x < 0` | pas de champ d'essieu dans le contrat ; repli « toutes les roues » documenté |
| Butée de suspension | rigide à `x = rest` | simple, stable ; pas de ressort progressif |
| `brake_bias` | gain par roue `[0,1]` | part de freinage indépendante par roue, sans normalisation fragile |
| Slip longitudinal | proxy force/limite | pas de dynamique de roue ; reste borné et déterministe |
| Ackermann | implémenté | demandé, testé (intérieure > extérieure) |
| Roulement | rampe douce à basse vitesse | évite le jitter et l'inversion de vitesse |

## 4. Tests : 27, tous verts

Exécutés localement et sur CT 152 (`tools/ct_test.sh offroadv offroad-core`,
`CT_JOBS=4`) : **27 passés, 0 échec, 0 ignoré** (run offroadv). Les 22 tests
d'origine sont inchangés et restent verts ; les 5 nouveaux couvrent la loi
mesurée et le mode visqueux.

| # | Test | Ce qui est prouvé |
| ---: | --- | --- |
| 1 | `engine_torque_peaks_near_sixty_percent_rpm` | pic à 60 %, monotonie, bornes, neutral/ratio, NaN |
| 2 | `static_ride_height_matches_wheel_load` | `k·x = m·g/4` à 2 % près, `Fz = m·g/4` à 5 % |
| 3 | `heavier_vehicle_compresses_more` | compression strictement croissante avec la masse |
| 4 | `bump_raises_normal_force` | bosse +5 cm ⇒ +5 cm de compression, `Fz` ×1,2 mini, autres roues intactes |
| 5 | `damping_reduces_oscillation` | pic et vitesse résiduelle réduits, moins de rebonds |
| 6 | `airborne_wheels_apply_no_force` | roue hors portée (5 m, puis 1 mm trop haut) ⇒ force nulle |
| 7 | `acceleration_is_bounded_by_friction` | accélération ≤ `μ·g` à 10 %, slip = 1 |
| 8 | `braking_distance_grows_with_speed` | 20 m/s > 2 × distance de 10 m/s |
| 9 | `higher_friction_shortens_braking` | μ 1,2 arrête plus court que μ 0,6 |
| 10 | `reverse_gear_decelerates_forward_motion` | marche arrière ⇒ accélération longitudinale négative |
| 11 | `steering_produces_yaw_of_expected_sign` | couple de lacet du bon signe (négatif selon `+Y` à droite), puis taux de lacet négatif |
| 12 | `ackermann_turns_the_inner_wheel_more` | intérieure > braquage max > extérieure, fade en vitesse |
| 13 | `handbrake_locks_rear_wheels_and_adds_yaw` | slip > 0,9 et lacet (négatif) accru en magnitude |
| 14 | `zero_speed_and_zero_mass_stay_finite` | arrêt sans NaN, masse nulle ⇒ erreur + télémétrie nulle |
| 15 | `engine_rpm_follows_gear_ratio` | régime au rapport près (< 1 %), neutre = ralenti, limiteur |
| 16 | `force_trace_is_deterministic` | 300 pas + position finale identiques au bit près |
| 17 | `drive_input_is_clamped_and_nan_safe` | NaN/∞/hors bornes maîtrisés jusque dans `step` |
| 18 | `missing_body_returns_zero_telemetry` | corps absent ⇒ télémétrie nulle, pas de panique |
| 19 | `neutral_gear_applies_no_traction` | point mort ⇒ vitesse exactement nulle |
| 20 | `canonical_axes_drive_toward_plus_x_and_steer_starboard` | `BODY_FORWARD/UP/RIGHT` main droite ; roue en `+X` ⇒ force vers `+X`, pas de fuite latérale ; rotation identité ⇒ déplacement vers `+X` sans dérive ; `steer > 0` ⇒ couple de lacet négatif selon `+Y` |
| 21 | `step_cost_is_reported` | coût mesuré (Coulomb et visqueux), garde-fou < 100/200 µs |
| 22 | `vehicle_telemetry_default_is_empty` | `Default` : contacts vides, régime 0, rapport 0, vitesses et accélérations nulles, slip 0 |
| 23 | `from_scroll_value_reproduces_measured_suspension` | S=10 ⇒ k = 4 000 ±1 %, d = 106 ±5 %, assise 1,4662 ±2 cm ; S=1/2 retrouvent 398,6/797,5 et 10,8/21,7 ; S=0 et négatif ⇒ k = 0 ; les 4 pneus retrouvent leur hauteur mesurée |
| 24 | `viscous_rolling_drag_matches_measured_lambda` | 10 m/s, sans entrée, λ_roll = 0,88 : 4,121 m/s après 1 s contre 4,148 théoriques (**0,64 %**), pas de fuite latérale, slip 0 |
| 25 | `viscous_lateral_drag_matches_measured_lambda` | 3,77 m/s latéral, λ_lat = 7,624 : 0,38054 m/s après 0,3 s contre 0,38285 (**0,60 %**), pas de fuite longitudinale |
| 26 | `coulomb_mode_is_bit_identical_to_step` | trace 300 pas identique bit à bit entre `step` et `step_with_tyre_model(Coulomb)` + position finale gelée (−64,257058, 0,665341, 108,826863) à 1e-12 |
| 27 | `viscous_four_wheel_vehicle_stays_finite` | véhicule 4 roues construit par `from_scroll_value(10)` : 900 pas, télémétrie finie, `Fz` jamais négative, assise 1,2262 m, 13,2 m/s |

## 5. Mesures

Configuration de référence : 400 kg, 4 roues, `k = 32 000 N/m`,
`c = 2 500 N·s/m` (ζ ≈ 0,70), pneus μ = 1,0, `dt = 1/60 s`, gravité 32 m/s².

| Grandeur | Valeur mesurée | Attendu / commentaire |
| --- | --- | --- |
| Compression statique | **0,1000 m** | `m·g/(4k) = 0,1000` (0 %) |
| Force normale statique | **3 200 N** | `m·g/4 = 3 200 N` |
| Hauteur de caisse | **0,6500 m** | `radius + rest - x` |
| Accélération plein gaz (1 s, 4 roues motrices) | **30,97 m/s²** | `μ·g = 32` (−3,2 %) ; l'avant se décharge au lancement (roues avant à `Fz = 0` à t = 1 s), le reste est la résistance au roulement |
| Freinage μ 0,8 depuis 10 m/s | **1,91 m** | théorie ≈ 2,0 m |
| Freinage μ 0,8 depuis 20 m/s | **7,83 m** | théorie ≈ 8,0 m, ratio 4,10 pour un ratio v² de 4,00 |
| Freinage 20 m/s, μ 0,6 → μ 1,2 | **10,40 m → 5,28 m** | ratio 1,97 pour un ratio μ de 2,00 |
| Chute libre 0,95 m, sans amortisseur | pic **0,3247 m**, résiduel **3,92 m/s**, **66** changements de signe | oscillation entretenue |
| Chute libre, `c = 2 500` | pic **0,1329 m**, résiduel **0,00 m/s**, **1** rebond | amortissement effectif |
| Coût par pas (release, 4 roues, monde gelé) | **651 ns** | 100 000 pas, ~0,004 % d'une frame 60 Hz par véhicule |
| Coût par pas (debug) | **4,56 µs** | même mesure non optimisée |
| Déterminisme | identique au bit près | 300 pas, entrées variables, comparaison exacte |

Le coût inclut 4 raycasts, 4 calculs de pneus et une allocation
`Vec<WheelContact>` par pas (capacité réservée). Il n'inclut pas l'intégration
du backend.

## 6. Ce qui reste à comparer au Java

La **suspension et les pneus ont été mesurés** depuis (CT 154, 19 novembre
2026) : voir §10, qui remplace les points 1 et 2 ci-dessous. Les valeurs de
cette section restent des constantes de test pour tout ce qui n'a pas été
instrumenté.

1. ~~**Suspension par type de roue**~~ : mesurée (`k = 400·ScrollValue`,
   `d ≈ 0,0265·k`, course 0,9687 m, rayons et assises par pneu) → §10.
2. ~~**Pneumatiques**~~ : mesurés (traînée visqueuse `λ_roll = 0,880 s⁻¹`,
   `λ_lat = 7,624 s⁻¹`, μ `null`, indépendant de la surface) → §10.
3. **Moteur** : courbe de couple réelle, `idle_rpm`, `max_rpm`, rapports de
   boîte, pont final, sens et rapport de marche arrière.
4. **Freins** : répartition avant/arrière, couple de frein à main, ABS
   éventuel.
5. **Direction** : angle max, courbe de fading en vitesse, Ackermann réel ou
   parallèle, rayon de braquage.
6. **Comportement dynamique** : lever de roue au lancement, survirage au frein
   à main, stabilité en virage, vitesses de pointe — à comparer à des scènes
   reproductibles dans le JAR de référence.
7. **Intégration** : masses et inerties réelles des assemblages (Sable), donc
   des `Fz` et des accélérations différentes de la maquette 400 kg.

La table d'oracles `docs/java-oracles-vehicles.md` (scène `offroad_rover`)
couvre aussi une **pente**. Elle n'est pas encore reproductible ici :
`FlatWorld` ne modélise qu'un plan horizontal et des bosses rectangulaires. La
pente devra être fournie par Sable dans le scénario `rover` du testkit, avec un
vrai terrain.

Tant que le moteur, les freins et la direction ne sont pas extraits du Java, le
noyau ne peut pas être déclaré « conforme Offroad » : il est seulement cohérent
avec ses propres équations pour ces sous-systèmes.

## 7. Lacunes de l'API gelée (à remonter, non corrigées ici)

1. `PhysicsWorld` n'expose ni gravité ni `Environment` : un consommateur
   `ForceSink` ne peut pas connaître la gravité du monde. Le noyau n'en a pas
   besoin pour appliquer ses forces (le backend intégre la gravité), mais
   `static_load_per_wheel()` documente `MC_GRAVITY` ; si un monde utilise une
   autre gravité, la hauteur de caisse statique change.
2. `RayHit` ne porte ni matériau ni coefficient de frottement de surface : le
   `friction` de la roue est seul maître, le frottement des blocs est ignoré.
3. Pas de `sphere_cast`/`shape_cast` : un seul rayon par roue peut manquer une
   arête fine ou un rebord. Un balayage de sphère serait plus robuste sur
   terrain irrégulier.
4. `RayFilter` ne filtre pas par groupe de collision ; seuls `exclude`,
   `include_static`, `include_kinematic` existent. Suffisant pour les roues.
5. `BodyState` expose `mass` mais pas l'inertie ; le noyau n'en a pas besoin,
   mais un modèle de transfert de charge avancé en aurait besoin.
6. `step(input, world, dt)` reçoit `dt` alors que le monde a son propre pas
   fixe : rien ne garantit la cohérence. Le modèle étant sans état, seul
   l'appelant est concerné.

## 8. Limites du modèle

- **Pas de dynamique de rotation de roue** : pas de patinage réaliste, pas de
  frein moteur, pas d'embrayage, pas de boîte automatique, pas de blocage de
  différentiel. Le `slip_ratio` est un proxy de force.
- **Frein à main** : essieu déduit de `x < 0`, pas d'identifiant d'essieu.
- **Butée rigide** : pas de ressort progressif ni de fin de course réaliste.
- **Géométrie** : pas de carrossage, pincement, chasse, barre anti-roulis,
  longueur de relaxation de pneu, Pacejka, température ou usure.
- **Cercle de friction isotrope** : mêmes μ longitudinal et latéral. En mode
  `TyreModel::Viscous`, il n'y a ni cercle ni μ : la traînée est linéaire et ne
  sature pas, ce qui est conforme à la mesure Java mais interdit tout
  comportement de type « limite d'adhérence ».
- **Pas de frottement statique** : la demande d'adhérence est nulle à vitesse
  nulle, donc sur une pente le véhicule rampe lentement (≈ 0,09 m/s pour 10° à
  μ 0,8) au lieu de rester strictement immobile.
- **Forces tangentielles au point de contact** : un lancement très coupleux
  lève l'avant (observé : `Fz` avant = 0 après 1 s à pleine charge). C'est
  cohérent avec un modèle raycast classique, mais pas avec une géométrie
  anti-cabrage.
- **Régime moteur** déduit de la vitesse du corps, pas de la vitesse de roue.
- **Pas de traînée aérodynamique** ni de vent.
- **`FlatWorld` est un faux** : plan horizontal, bosses rectangulaires, un seul
  corps, pas de contacts, pas de gravité par bloc, pas de sauvegarde de monde
  réelle. Il sert uniquement à rendre les tests significatifs.

## 9. Validation

```sh
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/offroadv cargo test -p offroad-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/offroadv cargo fmt -p offroad-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/offroadv cargo clippy -p offroad-core --all-targets -- -D warnings
```

Résultats : `27 passed; 0 failed; 0 ignored` ; `cargo fmt -p offroad-core`
propre ; `clippy -D warnings` propre. Sur le nœud de build :

```sh
CT_JOBS=4 tools/ct_test.sh offroadv offroad-core
```

Tests 27/27 en local et sur CT 152 (run offroadv). Le rover du testkit, les
crates Aeronautics/Simulated et l'API ne sont pas modifiés.

## 10. Loi mesurée Java (CT 154) et mode visqueux

Source : `reports/workstreams/java-offroad.md` et
`tests/java-oracles/offroad_runtime.json` (Offroad 1.3.0, 19 novembre 2026).
Ce lot **ajoute** la loi mesurée à `offroad-core` sans toucher au défaut
Coulomb : `Vehicle::step` garde son arithmétique (test 26) et le rover du
testkit ne change pas.

### 10.1 Constantes ajoutées

| Constante | Valeur | Origine |
| --- | ---: | --- |
| `SUSPENSION_K_PER_SCROLL` | 400 N/m par unité de `ScrollValue` | pente masse–hauteur, résidu < 1,5 % |
| `SUSPENSION_DAMPING_PER_K` | 0,0265 s | anneaux S=1/S=2 (26,9 et 26,2 ms) |
| `SUSPENSION_TRAVEL_M` | 0,9687 m | 1,4662 détente − 0,4975 rentrée |
| `TYRE_RIDE_HEIGHT_SMALL_M` | 1,2475 m | essieu au sol, pneu small |
| `TYRE_RIDE_HEIGHT_STANDARD_M` | 1,4662 m | pneu standard, défaut |
| `TYRE_RIDE_HEIGHT_LARGE_M` | 1,7475 m | pneu large |
| `TYRE_RIDE_HEIGHT_MONSTROUS_M` | 2,4975 m | pneu monstrous |
| `STANDARD_TYRE_RADIUS_M` | 1,0 m | bbox du modèle 2,00 blocs |
| `TYRE_RADIUS_SMALL/LARGE/MONSTROUS_M` | 0,75 / 1,25 / 2,0 m | modèles, pas mesures |
| `ROLLING_DRAG_PER_S` | 0,880 s⁻¹ | glissade roulement, herbe et pierre |
| `LATERAL_DRAG_PER_S` | 7,624 s⁻¹ | glissade latérale (anisotropie 8,7×) |
| `DEFAULT_SCROLL_VALUE` | 10 | NBT par défaut du block entity |

`Tyre` expose `radius_m`, `ride_height_m` et `extension_m`. À `ScrollValue`
négatif, `Wheel::from_scroll_value` clampe à 0 (roue entièrement rentrée).

### 10.2 `Wheel::from_scroll_value`

```text
k        = 400 · ScrollValue            N/m par roue
d        = 0,0265 · k                   N·s/m par roue
radius   = rayon du pneu                m
rest     = ride_height − radius         extension à détente complète
μ        = 0                            le pneu Java n'a pas de Coulomb
```

À S=10 (défaut) : **k = 4 000 N/m**, **d = 106 N·s/m**, **assise 1,4662 m**,
rayon 1,0 m — mesuré 4 007 et extrapolé 106, donc dans les tolérances
(±1 % et ±5 %) du test 23.

**Relation d'assise.** L'assise vaut `radius + suspension_rest` à détente
complète. La course Java est de 0,9687 m, mais la roue se rentre *sous* le
rayon du pneu (essieu à 0,4975 m pour un rayon de 1,0 m, châssis posé sur les
blocs de mount) : une roue raycast qui talonne à `radius` ne peut pas la
représenter. `suspension_rest` porte donc l'**extension** mesurée
(0,4662 m standard, 0,4975 m pour les trois autres — le pneu standard est
3,1 cm plus bas que la même loi, écart de modèle).

### 10.3 `TyreModel::Viscous` (opt-in)

`Vehicle::step_with_tyre_model(..., &TyreModel::Viscous { .. })` remplace le
bloc Coulomb par une traînée linéaire sur chaque roue en contact, chacune
portant `m / n_contact` :

```text
v_long = v_corps · heading        v_lat = v_corps · wheel_right
F_long = moteur + frein + frein à main − λ_roll · part · v_long
F_lat  = − λ_lat · grip · part · v_lat
```

La vitesse est celle du **corps** (pas du point de contact) : la somme sur les
roues en contact redonne exactement `−λ·v` et `−λ_lat·v`. Il n'y a ni cercle de
friction, ni clamp de Coulomb, ni `μ` ; `Vehicle::rolling_resistance` n'est
**pas** appliqué (λ_roll le remplace, sinon double comptage) et `slip_ratio`
reste à 0 (aucune limite de glissement). La force normale de suspension, le
couple moteur, les freins et tous les gardes-fous finis sont partagés avec
`step`.

Points non mesurés, donc explicites : le laboratoire Java n'a publié aucune loi
de freinage, le mode visqueux utilise donc une **demande de 1 g par roue**
(`brake_bias` l'échelle) ; le frein à main divise la traînée latérale des roues
arrière par deux, ce qui conserve le survirage documenté. `TyreModel::measured()`
retourne les deux coefficients mesurés.

### 10.4 Erreurs mesurées

| Test | Mesure | Théorie | Erreur |
| --- | ---: | ---: | ---: |
| Roulement 10 m/s, 1 s, λ=0,88 | 4,1211 m/s | 4,1478 m/s (`10·e^-0.88`) | **0,64 %** |
| Latéral 3,77 m/s, 0,3 s, λ_lat=7,624 | 0,38054 m/s | 0,38285 m/s | **0,60 %** |
| `from_scroll_value(10)` | k 4 000, d 106,0, assise 1,4662 | 4 007 / ≈106 / 1,4662 | 0,17 % / 0 % / 0 |
| 4 roues visqueuses, 900 pas | `Fz` 960 N ×4, assise 1,2262 m | `m·g/4 = 960`, `1,4662 − 0,24` | exact |

Le pas d'intégration explique le sens de l'erreur : l'Euler semi-implicite
donne `(1 − λ·dt)^n < e^{−λt}` pour λ > 0. Pour λ_lat (7,624 s⁻¹) le test
utilise `dt = 1/960 s` sur 0,3 s, sinon l'erreur de discrétisation dépasse
2 % à elle seule.

### 10.5 Coût

| Pas (release, 4 roues, monde gelé) | Valeur |
| --- | ---: |
| `step` Coulomb (défaut) | **0,81 µs** (était 0,65 µs) |
| `step_with_tyre_model(Viscous)` | **0,92 µs** |
| debug, Coulomb / visqueux | 4,8 µs / 5,5 µs |

Le mode visqueux paie un pré-comptage des roues en contact (4 raycasts
supplémentaires) pour répartir la traînée ; c'est le seul surcoût réel. Le
défaut passe de 0,65 à 0,81 µs parce que les deux lois sont monomorphisées
depuis le même corps (`step_inner::<VISCOUS>`) : l'arithmétique est identique
(position finale gelée à 1e-12, test 26), l'écart est un effet de mise en page
et de taille de code, pas un travail par pas. À 60 Hz c'est 0,005 % d'une
frame pour un véhicule.

### 10.6 Écarts restants avec le Java

- **Pas de degré de liberté de rotation de roue** : la traînée visqueuse est
  une force au point de contact, pas une dynamique de roue ; le `slip_ratio`
  Coulomb reste un proxy.
- **Amortisseur non dépendant de la vitesse** : la loi mesurée donne
  `ζ ≈ 0,09–0,15` en petit déplacement mais `0,32–0,45` à l'impact ; le modèle
  garde un `d = 0,0265·k` linéaire.
- **Butée de détente** : le raycast talonne à `radius` ; la rentrée Java
  jusqu'à 0,4975 m (sous le rayon) n'est pas représentable, donc la course
  utile est plus courte que 0,9687 m.
- **Freinage visqueux** : 1 g par roue est un substitut explicite, non mesuré.
- **Surface ignorée** : c'est conforme à la mesure Java (0,880 sur herbe,
  0,886 sur pierre), mais le noyau ne peut donc pas distinguer herbe et route.
- **`μ` de Coulomb** : conservé pour le défaut synthétique et le rover ; un
  pneu `from_scroll_value` porte `friction = 0` et n'a de sens qu'en visqueux.

## 11. Suite

Le noyau est prêt à être consommé par la couche mod (enregistrement des blocs
et objets, sièges/passagers, sons, particules, persistance, synchronisation) et
par le scénario `rover` de `cogtopia-testkit` (Sable + Simulated + Offroad :
distance parcourue, arrêt dans un budget, snapshot/restore au milieu du tracé).
Tant que ces deux couches n'existent pas, le Lot 6 Offroad reste ouvert.
