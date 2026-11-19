# Java parity T1 — rejeu des mesures Sable 2.0.3

Date : 19 novembre 2026. Workstream : **parité Java**. Oracle :
`reports/workstreams/java-oracle.md` et `tests/java-oracles/sable_runtime.json`
(Sable 2.0.3, NeoForge 21.1.234, CT 153).

Statut : **scénario `java_parity` livré, exécuté sur le vrai `SableWorld`, avec
un profil d'intégration opt-in dans le noyau**. **14 checks sur 15 passent.**

L'échec reste la position de chute libre : **116,70 mm** contre les 5 mm de la
mission. Le profil explicite **ne corrige pas la position** — il l'aggrave de
2,93 mm — mais il **divise par deux l'erreur de vitesse** (0,2955 % → 0,1467 %)
et rend l'impulsion exacte à 1,2 × 10⁻⁷. Aucun chiffre Java n'a été modifié,
aucune tolérance n'a été élargie, et le JSON porte `passed: false`. La cause du
résidu de position est mesurée, chiffrée et reproductible.

## 1. Ce qui est livré

| Fichier | Rôle |
| --- | --- |
| `crates/sable-core/src/integration.rs` | `IntegrationProfile` (sous-pas, amortissement explicite), constantes et validation |
| `crates/sable-core/src/world.rs` | `with_integration`, `integration()`, passe d'amortissement explicite, sous-pas Rapier |
| `crates/sable-core/src/lib.rs` | ré-export du profil (aucun défaut changé) |
| `crates/sable-core/tests/integration_profile.rs` | 9 tests : défaut bit-à-bit, déterminisme, récurrence, sous-pas, sommeil, restore |
| `crates/sable-core/src/profiles.rs` | constantes du profil Java 2.0.3 + profil MC-like (inchangé) |
| `crates/cogtopia-testkit/src/java_parity.rs` | scénario, échantillons Java, sweep mesuré des profils, rapport |
| `crates/cogtopia-testkit/tests/java_parity.rs` | 8 tests, dont la vérification bit-à-bit contre le JSON oracle |
| `reports/testkit/java-parity.json` | rapport machine (échantillons Java **et** Rust, erreurs, tolérances, sweep, verdict) |
| `reports/workstreams/java-parity.md` | ce rapport |

Périmètre respecté : seuls `crates/sable-core/**`, `crates/cogtopia-testkit/**`
et les documents listés sont écrits. Aucun autre noyau, aucun
`simulated-core`/`aeronautics-core`/`offroad-core`, aucun `cogtopia-physics-api`,
aucun `StepConfig`, aucun réglage par défaut modifié.

## 2. Le profil d'intégration opt-in

```rust
pub struct IntegrationProfile {
    pub substeps: u32,          // 1..=8, défaut 1
    pub explicit_damping: bool, // défaut false
}
```

* `SableWorld::new(config)` garde **exactement** le comportement livré :
  un pas Rapier par tick, amortissement implicite de Rapier. Le profil par
  défaut est bit-à-bit identique (test
  `default_profile_is_bit_identical_to_the_shipped_world`, comparaison du
  `WorldSnapshot` sérialisé).
* `SableWorld::with_integration(profile)` installe le profil (constructeur
  chaînable, `substeps` borné à 1..=8) ; `integration()` le relit.
  `StepConfig` n'est pas touché, donc aucun littéral de structure existant ne
  casse.
* `explicit_damping = true` : Rapier reçoit un amortissement **nul**, et le
  monde applique lui-même, **avant chaque tick**,
  `v ← v·(1 − d·dt_tick)` sur la vitesse linéaire et angulaire de chaque corps
  dynamique éveillé. `d` vient du `BodyDesc` du corps, qui n'est jamais muté :
  snapshots et `restore` conservent les coefficients.
* Puis `substeps` pas Rapier internes de `dt_tick / substeps` sont exécutés.
  Les corps sont parcourus dans l'ordre `BodyId` (`BTreeMap`) ; les corps
  endormis sont ignorés et ne sont pas réveillés, comme avant.
* Les forces en attente sont ajoutées une seule fois, avant le premier pas
  interne : Rapier intègre `F·dt_tick` sur le tick, donc l'impulsion mesurée
  dans un `advance` est inchangée par le profil.

Le profil est **opt-in** : ni les scénarios hovercraft/rover, ni les noyaux
Simulated/Aeronautics/Offroad, ni les défauts du contrat ne changent.

## 3. Pourquoi `substeps = 1`, et pas 4

L'analyse du rapport précédent proposait 4 sous-pas. La mesure dit l'inverse.
Le scénario balaie maintenant les neuf candidats et publie le tableau dans
`free_fall.integration.substep_sweep` :

| Profil | Position max | Vitesse relative max |
| --- | ---: | ---: |
| défaut (1 pas, Rapier implicite) | **113,77 mm** | 0,2955 % |
| explicite, 1 sous-pas | **116,70 mm** | **0,1467 %** |
| explicite, 2 | 144,04 mm | 0,1467 % |
| explicite, 3 | 154,54 mm | 0,1467 % |
| explicite, 4 | 158,20 mm | 0,1467 % |
| explicite, 5 | 161,62 mm | 0,1467 % |
| explicite, 6 | 163,82 mm | 0,1467 % |
| explicite, 7 | 164,31 mm | 0,1467 % |
| explicite, 8 | 169,92 mm | 0,1467 % |

Deux faits mesurés expliquent la colonne de position :

1. **Java n'intègre pas les positions de façon symplectique.** Un modèle
   `y += ((1−f)·v_prev + f·v_curr)·dt` à 20 Hz ajuste les 25 échantillons à
   **15 mm** près avec `f = 0,58`, et le `f` implicite dérive de 0,52 à 0,58
   sur la chute (0,26 sur le premier intervalle, faussé par le départ au
   repos). Autrement dit, la position Java est proche d'une règle trapézoïdale
   (fraction ≈ 0,5), pas d'une règle symplectique (fraction 1).
2. **Rapier intègre les positions de façon symplectique** à
   `dt / (substeps · 4)`. Quand `h` diminue, la trajectoire tend vers la
   solution continue, et Java est **171 mm sous** cette solution à t = 2,45 s.
   Chaque sous-pas supplémentaire nous en éloigne donc : 116,70 mm à 1,
   158,20 mm à 4, 169,92 mm à 8.

Le profil à deux boutons ne peut pas exprimer une fraction de position : il
améliore la vitesse et l'impulsion, pas la position. `substeps = 1` est
l'optimum mesuré de la plage 1..=8 et c'est donc la valeur livrée. Le test
`shipped_integration_profile_is_the_measured_optimum` vérifie que le minimum du
sweep est bien la constante livrée, et que chaque autre valeur est au moins
20 mm pire.

## 4. Chute libre

### 4.1 Protocole rejoué

Bloc de pierre (densité 2,0 kg/m³ dans l'échelle numérique, 2,0 kg), COM à
`y = 3000`, aucun terrain, gravité `−10,951 m/s²`, amortissement linéaire et
angulaire 0,08962, CCD désactivé. La trajectoire est indépendante de la masse :
le changement d'échelle ne déplace que la masse absolue rapportée. 25 échantillons Java aux ticks 1, 3, …, 49 (0,05 s d'écart).
Notre pas est 1/60 s : chaque tick Java vaut **3 pas**, soit 147 pas. Le profil
livré applique la récurrence explicite de Java une fois par pas de 1/60 s.

### 4.2 Résultat mesuré

| Grandeur | Défaut | Profil explicite |
| --- | ---: | ---: |
| Erreur de position max | 113,77 mm | **116,70 mm** |
| Erreur de position RMS | 51,97 mm | 53,15 mm |
| Erreur relative à la chute (30,7588 m) | 0,3699 % | **0,3794 %** |
| Erreur de vitesse max | 64,56 mm/s | **32,34 mm/s** |
| Erreur de vitesse relative max | 0,2955 % | **0,1467 %** |
| Tolérance mission position (5 mm) | échoue | **échoue** |
| Tolérance mission vitesse (1 %) | passe | **passe** |

Quelques points (les 25 sont dans `reports/testkit/java-parity.json`) :

| tick | y Java (m) | y Rust (m) | erreur (mm) | v_y Java | v_y Rust | erreur v (mm/s) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 2999,985596 | 2999,985107 | −0,49 | −0,547536 | −0,546733 | +0,80 |
| 9 | 2998,894531 | 2998,895752 | +1,22 | −4,840438 | −4,833441 | +7,00 |
| 17 | 2996,112793 | 2996,123291 | +10,50 | −8,981900 | −8,969084 | +12,82 |
| 25 | 2991,699951 | 2991,727051 | +27,10 | −12,977243 | −12,959023 | +18,22 |
| 33 | 2985,713623 | 2985,764160 | +50,54 | −16,831621 | −16,808355 | +23,27 |
| 41 | 2978,209717 | 2978,290039 | +80,32 | −20,550009 | −20,522045 | +27,96 |
| 49 | 2969,241211 | 2969,357910 | **+116,70** | −24,137205 | −24,104864 | +32,34 |

La vitesse Rust reste plus faible en valeur absolue que Java, mais l'écart est
deux fois plus petit qu'avant : 0,0323 m/s au lieu de 0,0646 m/s après 2,45 s.
Le résidu restant vient de la **cadence** : Java amortit 20 fois par seconde,
le profil 60 fois. La récurrence est la même, la discrétisation ne l'est pas.

### 4.3 Notre trajectoire est entièrement expliquée

`profile_reference_model(JAVA_INTEGRATION)` réimplémente en `f64` le pas
réellement exécuté :

* amortissement explicite `v ← v·(1 − d·dt)` avant les pas internes ;
* `substeps · 4` mises à jour de position de `dt / (substeps · 4)`
  (`num_solver_iterations = 4` de Rapier 0.36), symplectiques.

Ce modèle reproduit les 25 échantillons Rust à **0,39 mm** et
**7,6 × 10⁻⁵ m/s** près (1,6 ULP f32 à `y = 3000`). Il n'y a donc aucun résidu
inexpliqué côté Rust ; c'est la **règle de position** Java qui diffère.

### 4.4 Le résidu de position, décomposé

| Terme | Défaut | Profil explicite |
| --- | ---: | ---: |
| Intégrale trapézoïdale de `v_rust − v_java` | 84,9 mm | **42,4 mm** |
| Reste après ce biais de vitesse | 28,9 mm | **74,3 mm** |
| Total | 113,8 mm | **116,7 mm** |

Le profil supprime bien la moitié du biais de vitesse, mais le terme de
position devient alors dominant. Ces deux termes ne sont pas additifs au sens
d'un correctif : changer l'amortissement change aussi la vitesse utilisée par
l'intégrateur de position.

### 4.5 Pourquoi les 5 mm ne sont pas atteignables avec ce profil

Le budget est maintenant explicite :

* une règle de position symplectique à `h` laisse un biais
  `≥ 0,5·g·t·h` ; à `h = 1/1920` (8 sous-pas) il vaut encore ~7 mm, et la
  mesure donne 169,92 mm parce que Java ne suit pas la solution continue ;
* Java est **sous** la solution continue de 171 mm à t = 2,45 s, et son
  meilleur ajustement à fraction constante (`f = 0,58`) laisse 15 mm ;
* la seule façon d'atteindre 5 mm serait de rejouer la règle de position Java
  (trapèze/midpoint ou tick exact), pas d'ajouter des sous-pas.

Le check absolu à 5 mm reste donc **rouge**, visible, et non élargi. Le test
`free_fall_velocity_matches_java_and_position_residual_is_bounded` exige
toujours `> 5 mm` et `< 150 mm` : il ne peut pas passer par accident.

## 5. Impulsion linéaire

Plateforme 7 × 7 × 1 pierre : 49 blocs × 2 unités = 98 unités = **98,0 kg**
dans l'échelle numérique. Impulsion `J = 98,0 N·s` sur `+X` au centre de masse.

| | Défaut | Profil explicite |
| --- | ---: | ---: |
| Masse mesurée par Rapier | 97,999992 kg | 97,999992 kg |
| `J / m` | 1,00000008 m/s | 1,00000008 m/s |
| Amortissement appliqué à l'impulsion | oui, `1/(1+d·dt)` | **non** (passe avant le pas) |
| **Δv mesuré** | 0,99850863 m/s | **1,00000012 m/s** |
| Δv Java | 1,000 m/s | 1,000 m/s |
| Erreur relative | 0,1491 % | **1,19 × 10⁻⁷** |

L'API contrat n'a pas d'impulsion : le scénario applique `J/dt` pendant un pas.
Avec l'amortissement explicite, la passe de damping a lieu **avant** le pas,
donc la vitesse créée par l'impulsion n'est pas amortie dans le même tick :
`Δv = J/m`, exactement ce que Java mesure. C'est une amélioration réelle du
profil, pas un ajustement de tolérance.

## 6. Inertie et centre de masse

La géométrie est inchangée ; seules les valeurs absolues passent à l'échelle
1 unité = 1,0 kg (les rapports restent identiques).

| Axe | Mesuré (kg·m²) | Modèle cube + Huygens | Erreur relative |
| --- | ---: | ---: | ---: |
| X | 408,33435 | 408,334 | 8,59 × 10⁻⁷ |
| Y | 800,33563 | 800,335 | 7,90 × 10⁻⁷ |
| Z | 408,33441 | 408,335 | 1,44 × 10⁻⁶ |

L'erreur maximale est **1,44 × 10⁻⁶** (axe Z). Java imprime sa valeur
numérique `408,333 / 800,333 / 408,333` ; les constantes du rejeu sont les
mêmes valeurs à l'échelle 1 unité = 1,0 kg.

COM local : `(3,5000005 ; 0,49999997 ; 3,5000005)` pour `(3,5 ; 0,5 ; 3,5)`,
erreur **6,75 × 10⁻⁷ m**. Géométrie asymétrique du JSON : COM monde
`(21,75 ; −58,25 ; 20,5)`, **erreur 0,0**.

## 7. Repos sur terrain

Sol statique de face supérieure `y = −59`, plateforme posée à plat, 1 800 pas.
Le profil ne change pas le résultat : Rapier tient la plateforme exactement à la
surface (0 mm), Java s'enfonce de 2,51 mm.

| | Rust | Java | Écart |
| --- | ---: | ---: | ---: |
| y au tick 20 | −58,500000 | −58,502510 | **2,510 mm** |
| y au tick 600 | −58,500000 | −58,502388 | 2,388 mm |
| Enfoncement | 0,000 mm | 2,51 mm | 2,51 mm |
| Dérive 3-D sur 600 ticks | 0,000 mm | 0,12 mm | — |
| Endormi au tick 600 | oui | — | — |
| NaN / état non fini | 0 | 0 | — |

Tous les checks de repos passent avec la tolérance de 5 mm (dérive : 1 mm).

## 8. Ce que ce scénario ne couvre pas

* **Frottement** (μ ≈ 0,64 mesuré, 0,6 par défaut Rust) et **restitution**
  (0,518 mesuré pour 0,5) : mesurés par l'oracle, non rejoués ici.
* **Vitesse terminale longue** (17,35 s, 101,57 m/s) : `g/d = 122,19` est
  vérifié par la constante, pas rejoué sur 18 s.
* **Persistance après redémarrage** : hors périmètre physique.
* **Unité absolue de masse** : convention numérique 1 unité = 1,0 kg (pierre
  2,0 kg/m³), cohérente avec les forces et les ressorts mais non prouvée
  physiquement. L'échelle « 1 unité = 1 tonne » a été retirée : elle rendait la
  suspension mesurée incapable de porter la plateforme.

## 9. Validation

```sh
cd crates
cargo fmt -p sable-core -p cogtopia-testkit
cargo clippy -p sable-core -p cogtopia-testkit --all-targets -- -D warnings
cargo test -p sable-core -p cogtopia-testkit
```

Résultats : `fmt` propre, `clippy -D warnings` propre, **tous les tests verts** :

| Crate | Tests |
| --- | ---: |
| `sable-core` (unitaires + 6 fichiers d'intégration) | 7 + 11 + 6 + 11 + 9 + 6 + 7 = **57** |
| `sable-core` doctests | 2 |
| `cogtopia-testkit` (à la date du workstream) | 7 + 1 + 10 + 8 + 2 + 5 = **33** |

Le testkit courant compte 56 tests avec le workstream `measured-models`
(8 tests d'intégration supplémentaires) ; le workspace complet en compte 261
(263 avec les doctests).

Les 15 checks du rapport : 14 passent, `free_fall_position_max` échoue
(116,70 mm). Le test
`report_round_trips_and_only_the_documented_check_may_fail` garantit qu'aucun
autre check ne peut échouer et que la tolérance de 5 mm n'a pas bougé.

Le scénario est aussi exécuté sur le nœud CT 152 via
`CT_JOBS=4 tools/ct_test.sh integ cogtopia-testkit`.

## 10. Bilan

| Mesure Java | Rejeu Rust | Verdict |
| --- | --- | --- |
| Chute libre, v_y à 1 % | 0,1467 % max | **passe** |
| Chute libre, y à 5 mm | 116,70 mm (0,379 % de la chute) | **échoue, expliqué** |
| Impulsion 98 N·s → 1,0 m/s | 1,00000012 m/s (1,2 × 10⁻⁷) | **passe** |
| Inertie 408,333/800,333/408,333 (Java) | 408,334/800,335/408,335, 1,44 × 10⁻⁶ relatif | **passe** |
| COM masse-pondéré | 0,0 m sur la géométrie du JSON | **passe** |
| Repos, y et enfoncement | 2,51 mm d'écart, 0 dérive | **passe** |

Ce qui reste inexpliqué : **la règle exacte d'intégration des positions du
runtime Java** (fraction ≈ 0,58, non observable via `/sable info`) et **l'écart
d'enfoncement au repos** (0 mm Rust contre 2,51 mm Java, différence de raideur
de contact). Le profil d'intégration rapproche la vitesse et l'impulsion de
Java ; il ne peut pas rapprocher la position, et le rapport le dit au lieu de
l'habiller.
