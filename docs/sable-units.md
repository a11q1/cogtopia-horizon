# Unités Sable — mesures Java et profils Rust

État au **2026-11-19**. Les chiffres viennent du labo Java CT 153
(`sable-neoforge-1.21.1-2.0.3.jar`, NeoForge 21.1.234, MC 1.21.1) et sont
consignés dans `tests/java-oracles/sable_runtime.json` et
`reports/workstreams/java-oracle.md`.

## Ce que Sable fait réellement

| Grandeur | Valeur mesurée | Méthode |
|---|---:|---|
| Gravité | **10,951 m/s²** | chute libre, 25 mesures à 1 tick, rmse 8,7e-05 |
| Amortissement linéaire | **0,08962 s⁻¹** (0,448 %/tick) | fit de la chute + décroissance d'impulsion |
| Vitesse terminale | 122,19 m/s | g/d |
| Masse pierre | **2,0 unités/bloc** | table runtime 10/10 matériaux |
| Masse planks | 0,5 unité/bloc | idem |
| Masse fer | 4,0 unités/bloc | idem |
| Masse laine | 0,25 unité/bloc | idem |
| Masse bedrock | 1000 unités/bloc | idem |
| Masse dalle | 1,0 unité/bloc | idem |
| Frottement | μ ≈ 0,64 | glissement impulsé, amortissement inclus |
| Restitution slime | 0,518 | rebond mesuré (valeur JAR 0,5) |
| Enfoncement au repos | 2,51 mm | plateforme 7×7 sur herbe, 600 ticks |
| Dérive sur 600 ticks | 0,12 mm | idem |

**`sable:mass` est une masse absolue par bloc, pas un multiplicateur de
volume.** `sable:volume` sert à la flottabilité/forme, pas à la masse. Le
modèle cube + Huygens reproduit l'inertie mesurée à **1,44e-6** près :
`I = (408,333 ; 800,333 ; 408,333)` pour une plateforme 7×7×1 en pierre
(408,33435 / 800,33563 / 408,33441 mesurés à l'échelle 1 unité = 1,0 kg).

L'unité absolue n'est pas prouvée par le runtime : le rapport `J/Δv` donne
98 unités pour 49 blocs de pierre et ne fixe que les ratios. Le profil adopte
une **convention numérique cohérente** : `SABLE_MASS_UNIT_KG = 1.0`, donc
pierre = **2,0 kg/m³** et plateforme 7 × 7 × 1 = **98 kg**. Ce n'est pas une
affirmation qu'une unité Sable est un kilogramme physique ; c'est ce qui met
masse, force, raideur (N/m) et impulsion (N·s) dans le même système.

L'hypothèse « 1 unité = 1 tonne » (pierre = 2000 kg/m³) rendait au contraire la
suspension mesurée incohérente : quatre ressorts à `4 000 N/m` ne portent pas
les 21,9 kN d'une plateforme de 2 000 kg. À l'échelle numérique, les mêmes
quatre ressorts portent les 98 kg avec **0,067075 m** de compression statique,
bien dans la course de 0,9687 m. L'unité absolue reste à confirmer par une
poussée connue ou une balance.

## Deux profils Rust

| Profil | Gravité | Densité pierre | Amortissement | Usage |
|---|---:|---:|---:|---|
| `mc` (actuel) | 32 m/s² | 1000 kg/m³ | 0,05 s⁻¹ | scénarios hovercraft/rover, valeurs MC-like |
| `sable` (oracle) | 10,951 m/s² | **2,0 kg/m³** (échelle numérique) | 0,08962 s⁻¹ | parité Java, futur mod Sable |

Les constantes `SABLE_GRAVITY_M_S2`, `SABLE_LINEAR_DAMPING_PER_S` et
`SABLE_STONE_MASS_PER_BLOCK` sont dans `crates/sable-core/src/profiles.rs`.
**Les défauts existants ne changent pas** : les scénarios actuels restent
valides dans leur profil, et le profil Sable est explicite.

## Profil d'intégration opt-in

Le schéma d'intégration est séparé des constantes physiques. Il vit dans
`crates/sable-core/src/integration.rs` :

```rust
pub struct IntegrationProfile {
    pub substeps: u32,          // 1..=8, défaut 1
    pub explicit_damping: bool, // défaut false
}
```

| | Défaut | Profil Java explicite |
| --- | --- | --- |
| Construction | `SableWorld::new(config)` | `SableWorld::new(config).with_integration(profile)` |
| Pas Rapier par tick | 1 | `substeps` (livré : 1) |
| Amortissement | Rapier implicite `v/(1+d·h)` | explicite `v ← v·(1 − d·dt)` avant le tick |
| `BodyDesc` | source de `d` | source de `d` (jamais muté ; Rapier reçoit 0) |
| Défaut bit-à-bit | — | oui, snapshot identique |

Le profil par défaut est **bit-à-bit** le comportement historique ; aucun
`StepConfig` ni littéral de structure n'est modifié. Le profil explicite
applique la récurrence Java `v' = v(1 − d·dt) + g·dt` une fois par tick de
1/60 s, sur la vitesse linéaire **et** angulaire, dans l'ordre `BodyId`, sans
réveiller les corps endormis. Les forces restent one-shot par tick : l'impulsion
mesurée dans un `advance` ne change pas.

`substeps = 1` est l'optimum **mesuré** de la plage 1..=8 : chaque sous-pas
supplémentaire rapproche Rapier de la solution continue, alors que les positions
Java sont 171 mm sous cette solution à t = 2,45 s (voir ci-dessous). Le sweep
complet est publié dans `reports/testkit/java-parity.json`
(`free_fall.integration.substep_sweep`).

## Parité Rust — résultats mesurés

Le scénario `java_parity` du testkit rejoue les captures Java. Verdict au
2026-11-19 : **14 checks sur 15**, l'échec étant la position de chute libre.

| Mesure | Défaut | Profil explicite | Verdict |
| --- | ---: | ---: | --- |
| Vitesse de chute (25 échantillons) | 0,2955 % max | **0,1467 % max** | passe |
| Position de chute | 113,8 mm (RMS 52,0 mm) | **116,7 mm (RMS 53,1 mm)** | **échoue** (seuil 5 mm) |
| Impulsion 98 N·s (plateforme 98 kg) | Δv = 0,99851 m/s (0,149 %) | **1,00000012 m/s (1,2e-7)** | passe |
| Inertie 7×7×1 | 408,334 / 800,335 / 408,335 kg·m² (1,44e-6 relatif) | idem | passe |
| COM asymétrique | 0,0 m | 0,0 m | passe |
| Repos sur terrain | 0,0 mm vs Java 2,51 mm | 0,0 mm vs Java 2,51 mm | passe |

Le profil explicite **améliore la vitesse et l'impulsion** mais **aggrave la
position de 2,93 mm**. Ce n'est pas un réglage : c'est la conséquence de deux
règles d'intégration différentes. Les positions Java suivent une règle proche du
trapèze (fraction `f ≈ 0,58` dans `y += ((1−f)v_prev + f v_curr)dt`, ajustement
à 15 mm), alors que Rapier est symplectique (`f = 1`). La fraction de position
n'est pas exprimable dans `IntegrationProfile` ; atteindre 5 mm demanderait de
changer la règle de position, pas d'ajouter des sous-pas.

Décomposition mesurée du résidu de position : avec le profil explicite,
42,4 mm viennent de l'intégrale du biais de vitesse (Java amortit à 20 Hz, nous
à 60 Hz) et 74,3 mm du terme de position. Aucun chiffre Java n'est ajusté et le
seuil de 5 mm reste rouge.

## Conséquences

- Un corps Sable ne tombe pas comme un joueur Minecraft : 10,95 m/s², pas 32.
  Tout coefficient calibré « à l'œil » sur 32 est faux d'un facteur ~3.
- La pierre pèse 2 unités, pas 1 : un mur de pierre est deux fois plus lourd
  qu'un mur de planches à volume égal, pas huit fois. Dans l'échelle numérique,
  cela fait 2,0 kg/m³ et 98 kg pour une plateforme 7 × 7 × 1.
- La suspension mesurée `k = 400·ScrollValue` N/m est cohérente avec cette
  masse : 4 × 4 000 N/m portent 98 kg à 0,0671 m de compression. Aucun banc
  n'est nécessaire.
- L'amortissement 0,08962 s⁻¹ est significatif : sans lui, une chute de 49
  ticks diverge de plusieurs centimètres.
- L'inertie et le COM sont déjà corrects dans `MassProperties::from_blocks` ;
  c'est la seule partie qui n'a pas besoin d'être recalibrée.

## Aeronautics — poussée et portance

Quatre passes sur CT 153 (`reports/workstreams/java-aeronautics.md`). Les
premières valeurs (T₀ 2 179 N, saturation 5,42 m/s, 16 RPM unique) sont
**retirées** : le montage et la lecture du RPM étaient faux.

Accès au plot (vérifié sur six sous-niveaux) :

```text
plot = (GX*2048+1032, 128, GZ*2048+1032) + (world − body_bbox_min)
```

`/data get block` fonctionne. `/data merge` fonctionne mais **détache les block
entities cinétiques** (`Speed → 0`) ; `/setblock replace` est refusé sur un bloc
déjà présent, mais **fonctionne dans un espace libre du plot**.

RPM après assemblage, lu au speedometer du plot :

| Train | Avant | Après | Stress réseau |
|---|---:|---:|---:|
| 1:2 | −8 | **−8** | 32 |
| 1:1 | −16 | **−16** | 64 |
| 2:1 | −32 | **−32** | 128 |
| 4:1 | +64 | **+64** | 256 |
| 1:4 | +4 | **+4** | 16 |

Les rapports **survivent** à l'assemblage ; le stress suit `4,0 SU × RPM`.

**Le rotor fonctionne s'il est posé après l'assemblage.** La 3ᵉ passe avait
conclu « rotor gelé » : c'était un artefact de montage. En posant le bearing
dans un espace libre du plot, `Angle` passe de 2,42° à 93,36° en 11 ticks et
`RotationSpeed` de 1,56 à 4,76°/tick. Un joueur construit normalement après
l'assemblage : aucun workaround nécessaire.

Balayage 12 points sur plateforme 15×15 (masse ~455–465), `T₀` mesuré :

| RPM | 9 voiles | 25 voiles | 49 voiles |
|---:|---:|---:|---:|
| −8 | 13,03 N | 25,37 N | 34,52 N |
| −16 | 26,40 N | 53,82 N | 80,89 N |
| −32 | 52,93 N | 111,11 N | 175,87 N |
| +64 | −104,25 N | −222,15 N | −367,25 N |

Le signe suit le sens de rotation (+64 → −X). Les reruns sont bit-identiques.
La poussée est **linéaire en ω** (ratios 2,03/2,00/1,97 à 9 voiles) et scale en
**n_sail^0,664** (pas 1,5) à 16 RPM. Loi libre :

```text
T = 3,409 · ω^1,0598 · n_sail^0,6745     RMSE 5,39 N, max 13,9 N
```

La forme publiée `ω·C_T·n^1,5·bar` avec `n` = blocs donne un `C_T` ajusté de
**0,199** (le 0,2 configuré est confirmé) mais la mauvaise puissance :
RMSE 37,6 N. Avec `n` = `AddedStress` du bearing (`2√n` = 6/10/14), elle colle à
**RMSE 4,93 N**, max 10,9 N, avec `C_T_eff = 1,200` (**6× le 0,2 configuré**).
Le terme d'avance `(1 − V/airflow)` reste non contraint : tous les points sont à
`V = 0`. `lift_slope` et `stall_aoa` restent **`null`** (aucun bloc d'aile dans
le JAR).

Le modèle Rust `SailPropeller` implémente cette loi (signe `-sign(ω)`, densité
par ratio, 7 tests). Erreur max **3,8 %** (13,84 N) sur les 12 points, RMSE
5,38 N ; le pire point relatif (−8 RPM × 49 voiles) est à 13 % parce que
l'exposant des voiles varie avec le RPM. `C_T_eff` à 6× le 0,2 configuré reste
inexpliqué, et le terme d'avance n'est pas mesuré.

## Simulated — joints (CT 154)

Mesures du 2026-11-19 (`reports/workstreams/java-joints.md`) :

- `/sable debug joint add <sub1> <sub2> rotary <pos1> <pos2> <axis1> <axis2>` ;
  `pos` en coordonnées de plot, pas en monde. Seul type accepté : `rotary`.
- Le joint `rotary` par défaut est un **hinge rigide** : pas de paramètre
  k/d, écart d'ancres max **88 µm** sous une impulsion de 180 unités, **2 µm**
  sous 900 unités, angle relatif ≤ 2e-6 rad sur 2,6 s. Seul l'amortissement
  global 0,0896 s⁻¹ subsiste.
- Le servo du **swivel bearing** Simulated utilise `k = 1600 s⁻²`,
  `d = 40 s⁻¹`. Le fit statique donne `k = 1652,6` (**+3,3 %**) ; le fit
  dynamique à k=400 donne `k = 394,5` (**−1,4 %**). Le modèle Rust à
  `dt = 1/60` reproduit les échantillons à **0,005 rad RMS**.
- **Piège de sémantique** : le servo Java agit sur l'axe **libre** du hinge,
  alors que `ConstraintSolver` applique k/d aux lignes **bloquées**. L'analogue
  Rust correct est un `Fixed` à k=1600/d=40, ou un futur moteur de hinge — pas
  un `Hinge` avec k=1600.
- Constantes ajoutées : `SIMULATED_SWIVEL_STIFFNESS`, `SIMULATED_SWIVEL_DAMPING`.
- **Moteur de hinge Rust** (`HingeMotor`) : PD sur l'axe libre, couple réduit
  par l'inertie (`I_eff = 1/(1/I_a + 1/I_b)`), clamp `max_torque`. Cible 0,3 rad
  atteinte exactement, sag sous charge **0,039968 rad** à k=1600 contre
  **0,158007 rad** à k=400 (ratio 3,95). 100 moteurs coûtent 1,008 ms/pas en
  debug. La différence restante avec Java : le hinge Java est un revolute dur,
  notre hinge garde ses cinq autres lignes en soft k=400/d=40.

## Offroad — suspension, pneus et traînée (CT 154)

Mesures du 2026-11-19 (`reports/workstreams/java-offroad.md`) :

| Grandeur | Valeur mesurée |
|---|---:|
| Hauteur d'essieu au contact (pneu standard) | **1,4662 m** |
| Pneus small / standard / large / monstrous | 1,2475 / **1,4662** / 1,7475 / 2,4975 m |
| Course de suspension | **0,9687 m** (détente 1,4662, rentrée 0,4975) |
| Raideur | **k = 400 × ScrollValue N/m par roue** |
| k aux ScrollValue 1 / 2 / 5 / 10 | 398,6 / 797,5 / 1 993 / **4 007** N/m |
| Amortissement | **d ≈ 0,0265 × k** ; 10,8 (S=1), 21,7 (S=2), ≈106 extrapolé (S=10, ζ 0,33) |
| Frottement Coulomb | **`null`** : la traînée est visqueuse |
| Traînée longitudinale | **λ_roll = 0,880 s⁻¹** |
| Traînée latérale | **λ_lat = 7,624 s⁻¹** (anisotropie 8,7×) |
| μ équivalent à 1 / 5 / 10 / 20 m/s | 0,080 / 0,402 / 0,804 / 1,607 |

Le pneu standard a un rayon de modèle de **1,0 m** ; l'offset de contact
1,4662 m inclut la suspension. Le pneu s'installe sans joueur par
`/data merge block <mount> {CurrentStack:{id:"offroad:tire",count:1}}`.

À l'échelle numérique, la plateforme `viscous_roll` de 98 kg est portée par
quatre roues à `k = 4 000 N/m` avec **0,067075 m** de compression statique
(mesure : 0,066596 m en moyenne sur le run) et **1,04°** de tangage sous la
traînée : le banc vertical et le gimbal du testkit ont été supprimés.

**Intégration dans `offroad-core`** : la loi mesurée est portée par
`Wheel::from_scroll_value(local_mount, scroll_value, Tyre)`
(`k = 400·ScrollValue`, `d = 0,0265·k`, rayon du pneu, extension
`ride_height − radius`) et la traînée anisotrope par le mode opt-in
`TyreModel::Viscous { rolling_lambda, lateral_lambda }` (testé à 0,64 % en
roulement et 0,60 % en latéral). Le défaut `Vehicle::step` reste le modèle
Coulomb synthétique, inchangé bit à bit, et le rover du testkit ne l'utilise
pas. Restent hors modèle : le degré de liberté de rotation de roue,
l'amortisseur dépendant de la vitesse (ζ 0,09–0,15 en petit déplacement,
0,32–0,45 à l'impact) et la rentrée sous le rayon du pneu.

## Ce qui reste à mesurer

- Courbe poussée/RPM Aeronautics : le RPM est lisible (4/8/16/32/64), mais le
  **rotor du propeller bearing est gelé** ; la poussée ne dépend pas du RPM.
  Il faut un build Sable/Aeronautics qui ticke le rotor dans le plot.
  `thrust_coeff`, `lift_slope` et `stall_aoa` restent `null`.
- Joints Simulated : mesurés (servo k=1600/d=40, joint rotary rigide) ; reste
  à calibrer les autres types et charges.
- Offroad : suspension et traînée mesurées (k=400·ScrollValue, d≈0,0265·k,
  λ_roll/λ_lat) ; le mode visqueux opt-in est en cours d'intégration.
- Confirmation de l'unité absolue de masse par une poussée connue ou une
  balance. La convention numérique `1 unité = 1,0 kg` est cohérente
  (masse/force/ressort/impulsion) mais reste une convention, pas une mesure.
