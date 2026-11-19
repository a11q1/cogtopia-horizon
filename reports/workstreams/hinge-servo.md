# Hinge servo — rapport de workstream

Statut : **`HingeMotor` prouvé sur un vrai `SableWorld` et un vrai corps
articulé**. Le servo d'angle de `simulated-core` avait été mesuré sur un banc à
inertie scalaire et gravité factice ; ce workstream le remet sur deux corps
Rapier réels, une contrainte `hinge` réelle et une intégration `f32` réelle, et
mesure quatre choses que le banc ne pouvait pas montrer : le suivi de cible, le
sag statique sous gravité, la saturation de couple et la reprise après
snapshot.

Depuis le workstream `core-gaps`, le rig ancré utilise une **vraie base
statique Sable avec géométrie** (18 000 kg de descripteur), l'angle se lit via
`Assembly::hinge_angle` au lieu d'une copie locale, et le plafond de couple par
défaut est passé à 10 MN·m. Les trois gaps mesurés ici sont fermés (§13).

Périmètre de ce workstream : `crates/cogtopia-testkit/**`,
`reports/testkit/hinge.json` et ce rapport. Le correctif `core-gaps` touche en
plus `cogtopia-physics-api`, `sable-core`, `simulated-core` et les lignes
concernées de `docs/contract-known-limits.md`. Aucun `unsafe`, aucun
`#[ignore]`, aucun `unwrap` sur une entrée runtime. Les 33 tests existants du
testkit restent verts ; le crate en compte désormais 48.

## 1. Ce qui est livré

| Fichier | Contenu |
| --- | --- |
| `src/hinge.rs` | Scénario `hinge_servo` : deux montages, mesures, checks, rapport |
| `tests/hinge.rs` | 9 tests d'intégration (suivi, sag, saturation, snapshot, déterminisme, rapport, contrôle négatif, base statique réelle, paire statique) |
| `src/lib.rs` | `pub mod hinge;` et documentation du scénario |
| `tests/reports.rs` | `hinge.json` écrit et relu comme les autres rapports |
| `reports/testkit/hinge.json` | Constantes, 61 échantillons, 19 checks, verdict |

Le rapport JSON est produit par `hinge::build_report()` et écrit par
`report::write_json("hinge.json", …)`, donc dans `reports/testkit/` comme les
autres scénarios.

## 2. Le montage

Deux corps, une contrainte, un moteur :

```text
base : 3 × 1 × 3 blocs de « pierre », densité 2000 kg/m³ → 18 000 kg
       COM local (1,5 ; 0,5 ; 1,5), I moyen = 19 000 kg·m²
arm  : 1 × 1 × 4 blocs, densité 500 kg/m³ → 2 000 kg, longueur 4 m
       COM local (2,0 ; 0,5 ; 0,5), I moyen = 2 000 kg·m²
hinge: axe +Z (horizontal), ancre base (1,5 ; 1,501 ; 1,5),
       ancre bras (0 ; 0,5 ; 0,5), centre de la face racine
motor: k = 1600 s⁻², d = 40 s⁻¹, max_torque = 10 MN·m (plafond),
       cible 0,5 rad
```

Le bras démarre 1 mm au-dessus de la base : les deux colliders ne se
chevauchent jamais dans le rig flottant, donc le scénario n'a besoin d'aucun
filtre de collision (les `CollisionGroups` sont de l'état runtime et devraient
être réappliqués après chaque `restore`).

Deux supports, deux usages :

- **`HingeRig::floating`** : base dynamique de 18 t, bras dynamique, les deux en
  `gravity_scale = 0`. Le monde garde la gravité du contrat (`-32 m/s²`), mais
  la paire est libre : le couple du moteur est un pur couple, la base prend la
  réaction et le seul degré de liberté piloté est le twist relatif. C'est le
  montage du suivi de cible, du snapshot et du déterminisme.
- **`HingeRig::anchored`** : la **même base 3 × 1 × 3 mais `BodyKind::Static`**,
  bras en `gravity_scale = 1`. La base garde ses 18 000 kg de descripteur dans
  `BodyState` ; elle est immobile parce que `ForceSink::body_kind` renvoie
  `Static`, pas parce que sa masse serait nulle. Elle est posée 1 m plus bas
  (`STATIC_BASE_TRANSLATION = (0, -1, 0)`, ancre locale `(1,5 ; 2,501 ; 1,5)`)
  pour que le bras qui plonge de 0,16 rad ne touche pas ses colliders. Le poids
  du bras charge le servo : c'est le montage du sag statique, et la preuve que
  la branche « base statique avec géométrie » fonctionne.

L'`Assembly` porte les deux corps, la contrainte et le moteur. Le plan Simulated
du bras est le corps primaire (son inertie moyenne est enregistrée
automatiquement) ; celle de la base est enregistrée explicitement. Le solveur
reçoit donc `I_base = 19 000` et `I_bras = 2 000`, et le moteur calcule
`I_eff = 1 / (1/19 000 + 1/2 000) = 1 809,52 kg·m²`. Dans le rig ancré, la base
statique ne reçoit rien et `I_eff` vaut `I_bras = 2 000`.

Ce choix d'inertie est celui du contrat du solveur : une inertie scalaire
**moyenne autour du centre de masse** par corps. Pour un pur couple, la
rotation de chaque corps est `α = τ / I_COM` ; prendre l'inertie autour de l'axe
du hinge (10 833 kg·m² pour le bras, 33 036 pour la base) surestimerait
l'inertie réellement entraînée par le couple : 5,4× pour le bras, 1,7× pour la
base. C'est le sens de `k` en `1/s²`
dans `HingeMotor`.

## 3. Suivi de cible (600 pas, 1/60 s)

Le moteur reçoit la cible 0,5 rad au pas 0. Échantillons tous les 10 pas
(61 échantillons : t = 0, 10, …, 600).

| Mesure | Résultat |
| --- | ---: |
| Angle final | **0,50000197 rad** |
| Erreur finale | **1,97 × 10⁻⁶ rad** |
| Erreur max sur les 120 derniers pas | **2,17 × 10⁻⁶ rad** (tolérance 0,01) |
| Premier pas où la cible tient définitivement | **55** (0,92 s) |
| Dépassement maximal | 0,6506 rad (30,1 % au pas 10) |
| Vitesse relative maximale | 8,756 rad/s |
| Écart d'ancres maximal | 0,4786 m (transitoire) |
| Distance corps max à l'origine | 2,5004 m |
| NaN / états non finis | **0** |
| Coût d'un pas (debug, local) | **262 µs** |

Le dépassement de 30,1 % est plus fort que les 16 % d'un second ordre
`ζ = 0,5` : l'inertie articulée réelle du bras autour du hinge est plus grande
que le scalaire enregistré, donc la boucle est plus lente et moins amortie que
`k/d` ne le prédit, sans devenir instable. Le point important est le régime
permanent : le twist se pose à 2,2 × 10⁻⁶ rad et y reste.

La commande non écrêtée au premier pas vaut
`I_eff · k · 0,5 = 1 447 619 N·m`. Avec le défaut actuel
`DEFAULT_MOTOR_MAX_TORQUE = 10 MN·m`, elle passe **sans écrêtage** : le moteur
n'est plus saturé, même au premier pas. L'ancien défaut de 1 MN·m coupait les
deux premiers pas ; le plafond est désormais documenté comme un garde-fou de
représentabilité, pas comme une limite physique (§9.6, §13.3).

## 4. Sag statique sous gravité

Base **statique Sable avec géométrie** (3 × 1 × 3 blocs, 18 000 kg de
descripteur), bras de 2 000 kg, cible 0, gravité `-32 m/s²`, 600 pas. Couple de
gravité au hinge : `τ_g = m · g · L = 2 000 × 32 × 2 = 128 000 N·m`. La loi du
noyau prédit `θ = τ_g / (I_eff · k)`.

| `k` (1/s²) | `I_eff` (kg·m²) | Prédiction | **Mesure** | Degrés | Ratio |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1600 | 2 000 | 0,040000 rad | **0,039968 rad** | 2,290° | — |
| 400 | 2 000 | 0,160000 rad | **0,158007 rad** | 9,054° | **3,953** |

Les deux valeurs sont **identiques à l'ancienne ancre sans masse** (0,039968 et
0,158007) : c'est la non-régression du correctif `body_kind`. Si le moteur avait
encore déduit l'immobilité de `BodyState::mass` (18 t) et de l'inertie de repli
`m·r_g² = 4 500`, `I_eff` aurait été `1/(1/4 500 + 1/2 000) = 1 384,6` et le sag
à `k = 1600` aurait mesuré **0,0577 rad** au lieu de 0,04 : le test
`hinge_static_sag_shrinks_with_stiffness` échoue alors sur l'écart à la
prédiction (vérifié en désactivant temporairement la règle). La base réelle ne
reçoit rien ; le bras reçoit toute son inertie.

Les deux valeurs sont finies et le sag décroît avec la raideur, comme exigé.
L'écart à la prédiction est de 0,08 % à `k = 1600` et de 1,2 % à `k = 400` :
à 9°, le bras tourne, le levier `L·cos θ` diminue et le couple de gravité avec
lui. C'est la même loi que le banc scalaire de `simulated.md` §12.3
(0,039968 contre 0,04 prédit), mais sur un corps Sable réel de 2 t.

Le prix de la souplesse du hinge est visible : l'écart entre les deux ancres
monte à **0,249 m** à `k = 1600` et **0,228 m** à `k = 400` sous la charge de
64 kN. Le hinge Rust a cinq lignes ressort `k = 400`, `d = 40` ; ce n'est pas un
hinge rigide. Le twist mesuré n'en dépend pas (le couple de gravité est
équilibré par le moteur, pas par les lignes bloquées), mais un bras réel
« pend » de 25 cm à la racine. À comparer au hinge Java, rigide.

## 5. Saturation de couple

Même montage flottant, `max_torque = 1 N·m`, cible 0,5 rad, 600 pas.

| Mesure | Résultat |
| --- | ---: |
| Couple demandé sans plafond | **1 447 619 N·m** |
| Plafond | 1 N·m |
| Angle final | **0,007969 rad** |
| Angle max sur le run | **0,007969 rad** (< 0,05) |
| Vitesse relative finale | 0,001589 rad/s |
| Cible atteinte ? | **non** (erreur 0,492 rad > 0,4) |

Le moteur reste saturé à 1 N·m : le bras accélère à `τ / I_réel` et parcourt
8 mrad en 10 s, sans divergence. C'est le comportement attendu d'un cap bas :
la cible n'est pas atteinte et l'angle reste borné.

## 6. Snapshot / restore au pas 120

Deux rigs flottants neufs : l'un court 600 pas, l'autre court 120 pas, sérialise
son `WorldSnapshot` en JSON (3 094 octets), le relit, recrée le monde, les deux
`BodyId` et l'`Assembly` (même `ConstraintId`, même moteur), puis court les 480
pas restants.

| Mesure | Écart | Tolérance |
| --- | ---: | ---: |
| COM base, position | 1,96 × 10⁻⁶ m | 0,01 m |
| COM base, vitesse | 7,38 × 10⁻⁷ m/s | 0,05 m/s |
| Bras relatif à la base, position | 5,77 × 10⁻⁶ m | 0,01 m |
| Bras relatif à la base, vitesse | 7,44 × 10⁻⁶ m/s | 0,05 m/s |
| Angle du hinge | **7,61 × 10⁻⁸ rad** | 0,05 rad |

**Le warm start n'est pas dans le snapshot.** `ConstraintSolver` sérialise sa
configuration mais pas son cache d'impulsions (`#[serde(skip)]`), et
`WorldSnapshot` n'a aucun champ pour lui : le run interrompu arrive au pas 120
avec 120 pas d'impulsions accumulées, le run restauré repart à froid. Ici l'écart
reste minuscule parce que le rig flottant ne porte aucune charge de gravité :
les impulsions de régime permanent sont quasi nulles. Sur le montage ancré sous
gravité, un redémarrage à froid aurait un transitoire visible ; il n'est pas
snapshoté dans ce scénario. C'est noté dans `snapshot.note` du JSON.

Le snapshot contient les deux corps dans l'ordre de spawn (base puis bras), donc
les `BodyId` (1 et 2) sont stables. Le scénario les retrouve par leur nombre de
blocs (9 et 4), pas par leur position dans le vecteur.

## 7. Déterminisme

Deux rigs flottants neufs, 600 pas chacun, `WorldSnapshot` sérialisés :

| | Valeur |
| --- | ---: |
| Hash FNV-1a 64 | `8f796c61f6933e42` (les deux) |
| Taille JSON | 3 093 octets (les deux) |
| Identiques octet pour octet | **oui** |
| Dépendance au temps mural | aucune |

Il n'y a ni contact, ni aléa, ni entrée d'horloge : deux constructions dans le
même ordre donnent la même chaîne. Le test `hinge_is_byte_identical_across_two_worlds`
échoue si les deux chaînes diffèrent.

## 8. Rapport et tests

`reports/testkit/hinge.json` contient : environnement, constantes (géométrie,
masses, inerties, moteur, hinge, seuils), 61 échantillons, résumé mesuré, les
deux sags, la saturation, le snapshot, l'entrée de déterminisme, **19 checks**
et le verdict. Tous les checks passent.

| Check | Mesure | Limite |
| --- | ---: | ---: |
| `angle_reaches_target` | 2,17 × 10⁻⁶ rad | < 0,01 |
| `angle_settles` | pas 55 | ≤ 300 |
| `final_angle` | 1,97 × 10⁻⁶ rad | < 0,01 |
| `base_takes_the_reaction` | −0,3155 rad | < −0,05 |
| `non_finite_observations` | 0 | ≤ 0 |
| `max_body_distance` | 2,5004 m | < 10 000 |
| `sag_k1600_finite` | 0,039968 rad | < 0,0698 |
| `sag_k400_finite` | 0,158007 rad | < 0,1745 |
| `sag_shrinks_with_stiffness` | 0,039968 | < 0,158007 |
| `sag_non_finite_observations` | 0 | ≤ 0 |
| `clamp_target_not_reached` | 0,4920 rad | > 0,4 |
| `clamp_angle_bounded` | 0,007969 rad | < 0,05 |
| `clamp_non_finite_observations` | 0 | ≤ 0 |
| `snapshot_position_base` | 1,96 × 10⁻⁶ m | < 0,01 |
| `snapshot_velocity_base` | 7,38 × 10⁻⁷ m/s | < 0,05 |
| `snapshot_position_arm_relative` | 5,77 × 10⁻⁶ m | < 0,01 |
| `snapshot_velocity_arm_relative` | 7,44 × 10⁻⁶ m/s | < 0,05 |
| `snapshot_angle` | 7,61 × 10⁻⁸ rad | < 0,05 |
| `determinism_byte_identical` | 1 | ≥ 1 |

**48 tests dans le crate** (13 unitaires + 35 d'intégration), contre 33 avant le
workstream hinge : +6 unitaires (`plans_*`, `anchors_coincide_at_spawn`,
`settled_step_rejects_nan_and_late_excursions`,
`hinge_angle_is_the_assembly_read_back`,
`floating_rig_registers_the_harmonic_inertia`,
`anchored_rig_uses_a_static_body_with_geometry`) et +9 d'intégration dans
`tests/hinge.rs` (7 pour le servo, 2 pour `core-gaps`). Dont un contrôle
négatif : un moteur à `k = 0`, `d = 0` doit échouer `angle_reaches_target`, pour
prouver que le check n'est pas complaisant.

## 9. Écarts de noyau rencontrés

### 9.1 Un corps statique avec des blocs était vu comme dynamique — **corrigé**

`BodyState` ne porte pas de `BodyKind`, et `SableWorld::state_of` renvoie pour un
corps non dynamique la masse de son `BodyDesc` :

```rust
let mass = if rigid_body.is_dynamic() {
    f64::from(rigid_body.mass())
} else {
    record.desc.mass_properties().map(|props| props.mass).unwrap_or(0.0)
};
```

Une base `BodyKind::Static` de 3 × 1 × 3 blocs à 2000 kg/m³ rapporte donc
**18 000 kg**. Avant le correctif, le solveur et le moteur n'avaient que `mass`
pour décider si un corps était statique (`inv_mass = 0` si `mass <= 0`) : ils
traitaient cette base comme un corps dynamique, lui attribuaient la moitié des
impulsions et un couple de réaction, que Rapier ignore ensuite (il ne pousse pas
un corps fixe). La contrainte et le moteur étaient faux tous les deux,
silencieusement.

Le contournement d'origine était une base statique **sans blocs** (`mass = 0`),
seule représentation acceptée comme immobile. Correctif livré (§13.1) :
`ForceSink::body_kind` (méthode à défaut `Dynamic`), surchargée par `SableWorld`
depuis `BodyDesc::kind`, et lue par le solveur et le moteur. Le rig ancré utilise
maintenant la vraie base 3 × 1 × 3 et retrouve exactement le sag de l'ancienne
ancre sans masse.

### 9.2 Aucun accès public à l'angle du hinge — **corrigé**

`simulated_core::motor::signed_twist` était `pub(crate)`. Le testkit dupliquait
six lignes pour lire l'angle que le moteur pilote, avec le risque de diverger de
la convention. Correctif livré (§13.2) : `Assembly::hinge_angle(constraint,
&dyn ForceSink) -> Option<f64>`, même projection, même signe, même enroulement
`[-π, π]`, et `signed_twist` public. Le testkit n'a plus de copie locale.

### 9.3 L'inertie scalaire ne représente pas le tenseur d'un bras long

Le bras 4 × 1 × 1 a `I_xx = 333 kg·m²` (roulis autour de son grand axe) mais une
inertie moyenne de 2 000 : un facteur **6**. Le solveur utilise ce scalaire pour
les lignes de swing et les lignes linéaires, et Rapier, lui, utilise le vrai
tenseur. Conséquence mesurée en diagnostic (non livré dans `hinge.json`) : avec
un hinge à `k = 10 000`, `d = 200`, la ligne de swing autour du grand axe
sur-corrige 6× et oscille à **±41 rad/s** par pas, tandis que le twist reste
à 0,4992 rad. À `k = 400` (le défaut Simulated) le mode est stable, mais il
laisse une **rotation commune résiduelle** de 0,0427 rad/s : la base prend
d'abord la réaction (−0,3155 rad au pas 10), puis l'ensemble tourne rigidement
et finit à +0,2309 rad après 10 s. Le servo, lui, reste à 2,2 × 10⁻⁶ rad.

Ce n'est pas un bug du moteur : c'est la limite « inertie scalaire, sans
tenseur » de `simulated.md` §12.5, désormais quantifiée sur un corps réel. Un
tenseur par corps (ou une inertie par axe de ligne) la ferait disparaître.

### 9.4 Le hinge est un ressort, pas un hinge rigide

Sous les 64 kN du bras, les cinq lignes bloquées à `k = 400` laissent les ancres
s'écarter de **0,249 m**. Pendant le slew de 0,5 rad, l'écart transitoire monte à
**0,479 m**. Le solveur applique ses forces aux deux ancres *courantes* : quand
elles sont séparées, la paire égale et opposée n'est plus colinéaire et injecte
un couple net dans le système. C'est une seconde source de la rotation commune
du §9.3. Un hinge rigide (ou l'application de la paire au point milieu) la
supprimerait.

### 9.5 Le warm start n'est pas dans le snapshot

Déjà documenté dans `simulated.md` §3, mais mesuré ici : le run restauré recrée
une `Assembly` à cache froid. Sur le rig flottant sans charge, l'écart d'angle
après 480 pas est de 7,6 × 10⁻⁸ rad ; sur le rig ancré sous gravité, il faudrait
sérialiser les impulsions pour espérer la même précision. À noter pour tout
snapshot d'un assemblage chargé.

### 9.6 Le plafond de couple par défaut n'était pas « large » pour ce bras — **corrigé**

`DEFAULT_MOTOR_MAX_TORQUE` valait 1 MN·m et était présenté comme large pour une
assemblée Minecraft. Ici la commande initiale vaut **1,448 MN·m** et saturait
2 pas. Le défaut est passé à **10 MN·m** (§13.3) et documenté comme un garde-fou
de représentabilité, pas comme une limite physique. Le test
`default_cap_does_not_clamp_a_two_tonne_arm` verrouille le cas.

## 10. Validation

```sh
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/gaps cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/gaps cargo clippy --workspace --all-targets -- -D warnings
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/gaps cargo test --workspace
cd /root/vault/20-projects/cogtopia/horizon && CT_JOBS=4 tools/ct_test.sh gaps cogtopia-testkit
```

`fmt` et `clippy -D warnings` propres sur tout l'espace. `cargo test
--workspace` : **242 tests, 0 échec, 0 ignoré** en local (debug). `cargo test -p
cogtopia-testkit` : **48 tests, 0 échec, 0 ignoré** :

```text
lib            13 passed
environment     1 passed
hinge           9 passed
hovercraft     10 passed
java_parity     8 passed
reports         2 passed
rover           5 passed
```

Le binaire `hinge` tourne en environ 5 s en debug, rapport complet (suivi +
2 sags + saturation + snapshot + 2 déterminismes) compris.

## 11. Ce qui n'est pas fait

- **Pas de test de limites** (`ConstraintKind::Hinge { limits }`). Le moteur ne
  les remplace pas et le noyau documente que la ligne de limite peut ramener le
  twist sous la cible ; un scénario `limits` serait le complément naturel.
- **Pas de moteur de slider** : le degré libre est une longueur, pas un angle.
- **Pas de parité Java du servo** : les coefficients `k = 1600`, `d = 40`
  viennent du banc Java (`java-joints.md` §5), mais la dynamique n'est pas
  rejouée contre le transcript ; le sag statique suit la même loi, la réponse
  transitoire non.
- **Pas de chaîne multi-moteurs** sur Sable : le banc scalaire a testé 100
  moteurs, pas ce scénario.
- **Le rig ancré n'est pas snapshoté** : le warm start chargé n'est pas mesuré.
- **Inertie scalaire** : pas de tenseur par corps, donc la rotation commune
  résiduelle du §9.3 reste.
- **Warm start hors snapshot** : un restore repart froid (§9.5).

## 12. Conclusion

Sur un vrai `SableWorld`, avec deux corps réels, une masse réelle et un hinge
réel, `HingeMotor` atteint 0,5 rad à **1,97 × 10⁻⁶ rad**, tient la cible sur les
120 derniers pas à **2,17 × 10⁻⁶ rad**, produit un sag statique de
**0,039968 rad** à `k = 1600` et **0,158007 rad** à `k = 400` (ratio 3,953,
prédiction 4) — valeurs identiques avec une vraie base statique de 18 t —,
sature proprement à 1 N·m et reprend après snapshot à **7,6 × 10⁻⁸ rad**. Le
déterminisme est octet pour octet (`8f796c61f6933e42`).

Les écarts restants ne sont pas dans le moteur : ils sont dans le hinge souple
(ancres qui s'écartent, couple net injecté) et dans l'inertie scalaire (tenseur
non représenté). Le scénario les mesure au lieu de les masquer.

## 13. Correctifs `core-gaps` sur ce banc

Trois écarts mesurés ici ont été corrigés de façon additive :

1. **Corps non dynamiques immobiles** (§9.1). `ForceSink::body_kind` expose le
   type du corps (défaut `Dynamic`, donc source-compatible). `SableWorld` la
   surcharge depuis `BodyDesc::kind` ; `ConstraintSolver` et `Assembly` donnent
   une masse et une inertie infinies à `Static`/`Kinematic`. Une paire non
   dynamique ne produit aucune force, le côté dynamique d'une paire mixte reçoit
   tout. Le rig ancré utilise désormais la vraie base 3 × 1 × 3 (18 000 kg) et
   retrouve le sag exact de l'ancienne ancre sans masse : **0,039968 rad** et
   **0,158007 rad**. Tests : `static_and_kinematic_bodies_receive_no_constraint_force`,
   `two_non_dynamic_bodies_produce_no_force`,
   `motor_gives_nothing_to_a_static_body_with_a_real_mass`,
   `static_sable_base_never_moves_and_the_arm_responds`,
   `two_static_sable_bodies_produce_no_motion`.
2. **Angle public** (§9.2). `Assembly::hinge_angle(constraint, &dyn ForceSink)`
   renvoie le twist signé, normalisé `[-π, π]`, avec la convention du moteur ;
   `signed_twist` est public. Le testkit l'utilise pour le suivi et pour l'angle
   absolu de la base. Test : `hinge_angle_reads_the_signed_twist_with_wrapping`
   (`+0,35`, `-0,6`, `3,5 → -2,783`, swing X → 0, contrainte non-hinge → `None`).
3. **Plafond de couple** (§9.6). `DEFAULT_MOTOR_MAX_TORQUE = 1.0e7` N·m,
   garde-fou et non limite physique. Le premier pas à 1,448 MN·m passe sans
   écrêtage ; un cap explicite de 1 MN·m écrête toujours. Test :
   `default_cap_does_not_clamp_a_two_tonne_arm`.

Total : **48 tests testkit** (13 unitaires + 35 d'intégration) et **242 tests**
dans l'espace, 0 échec, 0 ignoré. La base statique réelle est bit-identique
(position, rotation, vitesses) sur 120 pas ; seul le bras bouge.
