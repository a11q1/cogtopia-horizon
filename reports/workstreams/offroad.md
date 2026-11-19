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
| `src/lib.rs` | 795 | types publics, modèle physique, `Vehicle::step`, helpers |
| `src/flat_world.rs` | 319 | faux `PhysicsWorld` **de test uniquement** (`#[cfg(test)]`) |
| `src/tests.rs` | 767 | 22 tests unitaires |

API publique :

- `EngineSpec { max_torque, idle_rpm, max_rpm, final_drive, gear_ratios, wheel_radius }`
  avec `torque_factor`, `torque_at`, `gear_ratio`, `is_reverse`.
- `Wheel { local_mount, radius, suspension_rest, stiffness, damping, friction, steerable, driven, brake_bias }`.
- `Vehicle { body, wheels, mass, engine, rolling_resistance }` avec `validate`,
  `wheelbase`, `static_load_per_wheel`, `steer_angle`, `is_rear_wheel`, `step`.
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

## 4. Tests : 21, tous verts

Exécutés localement et sur CT 152 (`tools/ct_test.sh offroad offroad-core`,
`CT_JOBS=2`) : **22 passés, 0 échec, 0 ignoré** (run v0.2).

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
| 21 | `step_cost_is_reported` | coût mesuré, garde-fou < 100 µs |
| 22 | `vehicle_telemetry_default_is_empty` | `Default` : contacts vides, régime 0, rapport 0, vitesses et accélérations nulles, slip 0 |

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

Offroad 1.3.0 n'a pas encore été instrumenté : les valeurs ci-dessous sont des
constantes de test, pas des valeurs du mod.

1. **Suspension par type de roue** : `suspension_rest`, raideur, amortissement,
   rayon, débattement réel, butée.
2. **Pneumatiques** : coefficient de frottement par type de roue et par bloc de
   sol, éventuelle courbe non linéaire, comportement route/herbe/sable.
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

Tant que ces valeurs ne sont pas extraites du Java, le noyau ne peut pas être
déclaré « conforme Offroad » : il est seulement cohérent avec ses propres
équations.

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
- **Cercle de friction isotrope** : mêmes μ longitudinal et latéral.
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
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo test -p offroad-core
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo clippy -p offroad-core --all-targets -- -D warnings
```

Résultats : `22 passed; 0 failed; 0 ignored` ; `cargo fmt --all` propre ;
`clippy -D warnings` propre. Sur le nœud de build :

```sh
CT_JOBS=4 tools/ct_test.sh v02 offroad-core
```

Tests 22/22 en local et sur CT 152 (run v0.2). `cargo test --workspace` passe également sur les cinq crates du workstream.

## 10. Suite

Le noyau est prêt à être consommé par la couche mod (enregistrement des blocs
et objets, sièges/passagers, sons, particules, persistance, synchronisation) et
par le scénario `rover` de `cogtopia-testkit` (Sable + Simulated + Offroad :
distance parcourue, arrêt dans un budget, snapshot/restore au milieu du tracé).
Tant que ces deux couches n'existent pas, le Lot 6 Offroad reste ouvert.
