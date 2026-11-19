# Modèles mesurés — sail thrust et pneus visqueux sur `SableWorld`

Date : 19 novembre 2026. Périmètre : `crates/cogtopia-testkit/**`,
`reports/testkit/sail_thrust.json`, `reports/testkit/viscous_roll.json` et ce
rapport. Les noyaux `aeronautics-core` et `offroad-core`, l'API gelée, le
workspace et les documents de tête ne sont pas modifiés.

Les scénarios `hovercraft` et `rover` gardent les constantes synthétiques du
contrat (gravité 32 m/s², blocs à 1 000 kg/m³). Les deux scénarios ajoutés ici
tournent dans le **profil Sable 2.0.3 mesuré** : gravité 10,951 m/s², pierre à
**2,0 kg/m³** dans l'échelle numérique du jeu (une unité de masse = 1,0
numériquement). Ils prouvent les deux modèles mesurés sur un vrai `SableWorld`,
pas sur un faux monde de test.

**Mise à jour — échelle cohérente.** Le profil passe de l'hypothèse
« 1 unité = 1 tonne » à la convention numérique `SABLE_MASS_UNIT_KG = 1.0`
(pierre 2,0 kg/m³, plateforme 7 × 7 × 1 = 98 kg). Le scénario visqueux n'a plus
de banc ni de gimbal : la suspension mesurée porte le corps. Les mêmes
constantes sont appliquées dans `crates/sable-core/src/profiles.rs`, le rejeu
`java_parity` et `docs/sable-units.md`.

## 1. Fichiers livrés

| Fichier | Rôle |
| --- | --- |
| `crates/cogtopia-testkit/src/measured.rs` | les deux scénarios, leurs rapports et leurs checks |
| `crates/cogtopia-testkit/tests/measured_models.rs` | 8 tests d'intégration |
| `crates/cogtopia-testkit/src/lib.rs` | déclaration du module `measured` et doc de crate |
| `reports/testkit/sail_thrust.json` | constantes, 13 échantillons, checks, verdict |
| `reports/testkit/viscous_roll.json` | constantes, 13 échantillons, checks, verdict |

## 2. Scénario `sail_thrust`

### 2.1 Montage

- `SableWorld::new(StepConfig { dt: 1/60, max_substeps: 1, gravity: (0, -10.951, 0) })`,
  sans terrain.
- Un corps de 1 m³ à 100 kg/m³, soit **100 kg**, cubique, centre de masse à
  l'origine du corps, sans amortissement linéaire.
- Quatre `SailPropeller` aux positions locales symétriques
  `(±0,5 ; 0 ; ±0,5)`, axe local `-Y`, 49 voiles chacun, ratio de densité d'air
  `1.0` (l'air du laboratoire, 0,723 kg/m³, est déjà dans le coefficient).
- Vitesse angulaire : 64 tr/min = `64·2π/60 = 6,702064 rad/s`.
- 60 pas de 1/60 s, échantillon tous les 5 pas.

La loi mesurée donne, pour chaque hélice :

```text
T = 3.409 · |ω|^1.0598 · 49^0.6745 · 1.0
  = 353,411 N
```

Soit **1 413,644 N** pour les quatre. Avec ω positif et un axe `-Y`, la poussée
part bien vers `+Y` : `thrust()` vaut `-T` le long de l'axe, donc `+T` en monde.
Les quatre points d'application sont symétriques, le couple net est nul.

### 2.2 Résultat mesuré

```text
a_théorie = 4·T/m − g − amortissement
          = 14,136442 − 10,951 − 0
          = 3,185442 m/s²

a_mesure  = (v_y(1 s) − v_y(0)) / 1 s
          = 3,185448 m/s²
```

| Grandeur | Valeur |
| --- | ---: |
| Poussée totale | 1 413,644 N |
| Accélération de poussée `4T/m` | 14,136442 m/s² |
| Accélération nette attendue | 3,185442 m/s² |
| Accélération nette mesurée | 3,185448 m/s² |
| **Erreur relative** | **2,03 × 10⁻⁶ (0,0002 %)** |
| Vitesse verticale finale | 3,185448 m/s |
| Altitude finale | 11,599367 m (départ 10 m) |
| `max(|x|)`, `max(|z|)` | 0 m, 0 m |
| Inclinaison maximale | 0,0° |
| Pas non finis | 0 |
| Déterminisme (deux mondes) | identique octet pour octet, FNV-1a `dbae4d860e52a746` |

L'erreur est du niveau de l'arrondi f32 de Rapier, pas du modèle : le calcul
attendu et la mesure diffèrent de 6,5 × 10⁻⁶ m/s² sur 3,18 m/s².

### 2.3 Contrôle négatif

Même montage à **0 tr/min** : les quatre hélices existent mais `thrust()` vaut
exactement 0. Le corps tombe à `-10,951013 m/s²` (erreur relative
1,15 × 10⁻⁶), soit la gravité mesurée. Le rapport porte les deux runs.

## 3. Scénario `viscous_roll`

### 3.1 Montage

- Sol plat : 32 × 32 blocs statiques à `y = -1`, face supérieure à `y = 0`
  (1 024 blocs).
- Corps : plateforme de pierre **7 × 7 × 1** blocs, densité 2,0 dans l'échelle
  numérique, soit **98 kg**. Le centre de masse est à l'origine du corps.
- Quatre roues `Wheel::from_scroll_value(mount, 10, Tyre::Standard)` aux
  positions locales `(±2,5 ; 0 ; ±2,5)` : `k = 4 000 N/m`, `d = 106 N·s/m`,
  rayon 1,0 m, extension 0,4662 m, hauteur d'essieu mesurée 1,4662 m,
  `friction = 0` (le pneu Java n'a pas de μ de Coulomb).
- Départ à `y = 1,4652 m` : hauteur d'essieu mesurée moins **1 mm de garde de
  contact** pour garantir un hit de rayon en f32 (ce n'est ni un banc ni une
  précharge de ressort). Les pneus touchent `y = 0`.
- Vitesse initiale `(10, 0, 0)` m/s, entrée conducteur nulle (pas de throttle,
  pas de frein, rapport neutre).
- 60 pas de 1/60 s avec
  `TyreModel::Viscous { rolling_lambda: 0.880, lateral_lambda: 7.624 }`.
- Contrôle : même monde, même entrée, `Vehicle::step` (Coulomb, défaut
  inchangé).

### 3.2 Plus de banc : la suspension porte le corps

Le changement d'échelle rend le banc inutile. La plateforme pèse **98 kg** et
les quatre ressorts à `ScrollValue = 10` donnent `k = 4 000 N/m` chacun, soit
une compression statique

```text
x_stat = m·g / (4k) = 98 · 10,951 / 16 000 = 0,067075 m
```

bien à l'intérieur de la course mesurée de 0,9687 m. Il n'y a donc **ni force
verticale de banc ni gimbal de tangage** : seules les forces de suspension et
la traînée mesurée, toutes deux appliquées au point de contact du rayon,
agissent sur le corps. La traînée au sol produit un couple de tangage réel ; les
ressorts et amortisseurs l'équilibrent, et la plateforme s'incline de 1,04° au
maximum. C'est le comportement que les butées Java masquaient et que l'échelle
« 1 unité = 1 tonne » rendait impossible (21,9 kN de poids contre 15,5 kN de
suspension à détente).

La somme des traînées reste exactement `−λ·m·v` : le tangage ne change que la
composante verticale, pas l'équation horizontale.

### 3.3 Résultat mesuré

La solution continue est `v(t) = 10·e^(−0,88·t)`, soit
**4,147829 m/s** à 1 s. Le pas explicite à 60 Hz donne
`10·(1 − 0,88/60)^60 = 4,120885 m/s`, et le monde mesure
**4,120695 m/s** : le résidu contre la prédiction discrète est de
1,9 × 10⁻⁴ m/s, soit 4,6 × 10⁻⁵ en relatif.

| Grandeur | Viscous | Coulomb (défaut) |
| --- | ---: | ---: |
| Vitesse initiale | 10,0 m/s | 10,0 m/s |
| Vitesse finale mesurée | **4,120695 m/s** | **9,836418 m/s** |
| Prédiction continue `10·e^-0,88` | 4,147829 m/s | — |
| Erreur contre la continue | **0,6542 %** (limite 2 %) | — |
| Écart Coulomb − viscous | — | 5,715723 m/s |
| Vitesse latérale max | 1,9 × 10⁻⁷ m/s | 1,7 × 10⁻¹⁰ m/s |
| Roues en contact | 4 / 4 | 4 / 4 |
| Compression moyenne sur le run | **0,066596 m** (statique 0,067075) | 0,065430 m |
| Compression max | 0,154776 m (< 0,4662 m de course utile) | — |
| Dérive de hauteur max | 0,113667 m | 0,109553 m |
| Inclinaison max | **1,0447°** | 0,0214° |
| Pas non finis | 0 | 0 |

Les 13 échantillons sont dans `viscous_roll.json`. La décroissance est
géométrique : 10,0 ; 9,2878 ; 8,6258 ; … ; 4,1207 m/s aux pas 0, 5, 10, …, 60.
La compression moyenne du run (0,066596 m) est à 0,71 % de la compression
statique `m·g/(4k) = 0,067075 m` : la suspension porte bien les 98 kg, sans
banc. L'oscillation verticale n'est pas complètement amortie à 1 s (ζ ≈ 0,17),
d'où la compression instantanée finale de 0,0536 m ; c'est la moyenne sur le
run qui vérifie la charge.

Le contrôle Coulomb ne reproduit évidemment pas la loi mesurée : avec
`friction = 0` (valeur du pneu Java), `Vehicle::step` n'a que la résistance au
roulement `0,015·Fz`. La charge étant désormais réelle, la décélération vaut
`0,015·g ≈ 0,164 m/s²` et la vitesse tombe à 9,836418 m/s — encore très loin
des 4,1207 m/s du modèle visqueux. Le défaut n'est pas modifié :
`Vehicle::step` reste le modèle Coulomb historique.

## 4. Tests

`tests/measured_models.rs` ajoute **8 tests**. Le testkit passe de 48 à
**56 tests**, tous verts.

| # | Test | Ce qui est prouvé |
| ---: | --- | --- |
| 1 | `sail_propellers_reach_the_measured_thrust` | 1 413,64 N, erreur d'accélération < 5 %, 13 échantillons |
| 2 | `sail_zero_rpm_is_the_gravity_negative_control` | 0 tr/min tombe à −10,951 m/s² |
| 3 | `sail_rig_stays_centred_level_and_finite` | x = z = 0, inclinaison 0°, aucun NaN |
| 4 | `sail_scenario_is_byte_identical_across_two_worlds` | snapshots identiques octet pour octet |
| 5 | `viscous_tyres_match_the_measured_rolling_decay` | 4,120695 m/s contre 4,147829, erreur 0,65 % < 2 % ; compression moyenne 0,066596 m à 0,71 % de 0,067075 |
| 6 | `viscous_tyres_stay_lateral_free_loaded_and_inside_travel` | 4 roues au sol, `v_lat < 1e-3`, compression < 0,4662 m, dérive 0,114 m < 0,13 m |
| 7 | `coulomb_control_does_not_reproduce_the_measured_decay` | 9,836418 m/s contre 4,120695, écart 5,72 m/s |
| 8 | `measured_reports_are_written_and_round_trip` | les deux JSON s'écrivent et se relisent à l'identique |

Validation exécutée après le changement d'échelle :

```sh
cd crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/units cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/units cargo clippy --workspace --all-targets -- -D warnings
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/units cargo test --workspace
cd .. && CT_JOBS=4 tools/ct_test.sh units cogtopia-testkit
```

`cargo fmt --check` est propre, clippy passe sans avertissement, et
`cargo test --workspace` donne **261 tests** (263 avec les 2 doctests de
`sable-core`), 0 échec, 0 ignoré. Le testkit seul compte 56 tests, dont les
8 de `measured_models.rs`. Le run CT 152 (`CT_JOBS=4`) est vert.

## 5. Coût par pas

Mesure unique sur les 60 pas du scénario, build **debug**, profil enregistré
dans `build_profile`. Les chiffres ne sont pas comparables à un build release.

| Scénario | Temps total | Coût par pas |
| --- | ---: | ---: |
| `sail_thrust` (4 hélices, 4 forces) | 9–17 ms | **150–290 µs** |
| `viscous_roll` (4 rayons + 4 forces) | ≈ 39,7 ms | **≈ 662 µs** |
| contrôle Coulomb | ≈ 37,0 ms | ≈ 616 µs |

La mesure est courte (60 pas) et bruitée par la charge de la machine : le JSON
garde la dernière valeur, la fourchette ci-dessus est celle observée sur les
runs successifs.

Le surcoût visqueux vient du second passage de rayons
(`contacting_wheels`) : le modèle a besoin du nombre de roues en contact avant
d'appliquer la traînée partagée. Le coût reste du même ordre que le scénario
`rover`.

## 6. Différences restantes, assumées et mesurées

1. **Terme d'avance des voiles.** Le noyau n'implémente pas
   `(1 − V/airflow)` : toutes les mesures Java sont à `V = 0`, aucun point ne
   contraint ce terme. Le scénario valide donc la poussée statique, pas une
   hélice en translation.
2. **Densité d'air des voiles.** `air_density_ratio = 1.0` signifie l'air du
   laboratoire (0,723 kg/m³), pas les 1,225 kg/m³ de l'environnement Sable. Le
   coefficient 3,409 embarque déjà cette densité. À 1,225 kg/m³ il faudrait
   passer `1,225/0,723 = 1,694`, ce que le scénario ne teste pas.
3. **Amortissement Sable désactivé pour les voiles.** Le profil mesure
   0,08962 s⁻¹. Le scénario met `linear_damping = 0` pour isoler la loi. Avec
   l'amortissement, la vitesse après 1 s serait 3,0447 m/s, soit −4,42 % contre
   `4T/m − g` : encore dans les 5 %, mais l'erreur serait celle de
   l'amortissement, pas celle de la poussée. Les deux constantes sont dans le
   JSON.
4. **Intégration discrète des pneus.** La traînée est évaluée une fois par pas
   avec la vitesse courante, d'où `(1 − λ·dt)^60` et non `e^(−λ·t)` :
   −0,6542 % sur la vitesse finale. Le champ `discrete_final_speed_m_s` le
   documente ; la mesure colle à cette prédiction à 1,9 × 10⁻⁴ m/s près
   (4,6 × 10⁻⁵ en relatif). Un `IntegrationProfile` à 4 sous-pas réduirait
   l'écart, mais changerait le scénario demandé (60 pas de 1/60 s).
5. **Suspension sans banc.** La plateforme de 98 kg est portée par les quatre
   ressorts mesurés (`4 × 4 000 N/m`), avec 0,067075 m de compression statique
   et 1,04° de tangage sous la traînée. Le banc vertical et le gimbal ont été
   supprimés : ils compensaient l'échelle « 1 unité = 1 tonne », où le même
   corps pesait 2 000 kg et aucun ressort mesuré ne pouvait le porter. La
   traînée visqueuse ne dépend pas de `Fz`, donc l'équation horizontale reste
   exacte ; le contrôle Coulomb, lui, ne freine que par résistance au
   roulement avec μ = 0.
6. **Contrôle Coulomb avec μ = 0.** `Wheel::from_scroll_value` met
   `friction = 0`, fidèle au pneu Java qui n'expose aucun μ. Le contrôle
   Coulomb ne décélère donc que par résistance au roulement
   (`0,015·Fz ≈ 0,164 m/s²` à pleine charge). Ce n'est pas un défaut du
   scénario : c'est la raison pour laquelle le modèle mesuré est visqueux et
   additif.
7. **Précision f32 de Rapier.** Les corps vivent en f32 à la frontière Sable.
   Sur 6,72 m de roulage et 60 pas, l'écart de vitesse contre la prédiction
   discrète est de 1,9 × 10⁻⁴ m/s, soit très en dessous des tolérances.
8. **Coût par pas en debug.** Les 150–290/662/616 µs ci-dessus ne préjugent pas
   du release ; le champ `build_profile` évite de les comparer à tort.

## 7. Provenance

- Loi des voiles : `tests/java-oracles/aeronautics_runtime.json`, points
  `simulated:white_symmetric_sail` à 9/25/49 voiles et −8/−16/−32/+64 tr/min,
  RMSE 5,39 N. Coefficients `3.409`, `1.0598`, `0.6745`.
- Suspension et pneus : `tests/java-oracles/offroad_runtime.json`, sections
  `ride_height_by_tire`, `mass_sweep`, `horizontal_drag` :
  `λ_roll = 0,880 s⁻¹`, `λ_lat = 7,624 s⁻¹`, `k = 400·ScrollValue N/m`,
  hauteur d'essieu standard 1,4662 m.
- Gravité et masse : `sable_runtime.json` via
  `sable_core::profiles` (10,951 m/s², pierre 2,0 kg/m³ dans l'échelle
  numérique ; 98 kg pour la plateforme 7 × 7 × 1).
