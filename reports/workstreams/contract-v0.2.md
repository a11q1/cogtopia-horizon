# Contrat v0.2 — rapport de workstream

Date : 19 novembre 2026. Statut : **correctif de contrat**, pas un nouveau mod.
Trois limites documentées par le testkit T1 sont levées, chacune couverte par des
tests dédiés :

1. filtrage de collision par paire (`CollisionGroups`) ;
2. sens de rotation des hélices (`Propeller::spin`) ;
3. `VehicleTelemetry: Default`.

Aucun `unsafe`, aucun `#[ignore]`, aucun seuil de scénario modifié.
`simulated-core` n'a pas été touché.

## 1. Ajouts d'API

### 1.1 `cogtopia-physics-api`

Nouveau type possédé, sans type Rapier :

```rust
pub struct CollisionGroups {
    pub memberships: u32,
    pub filter: u32,
}

impl CollisionGroups {
    pub const ALL: Self;                  // membres de tout, filtre tout
    pub const fn layer(bit: u8) -> Self;  // membre de la couche bit, filtre tout
    pub const fn none() -> Self;          // 0 / 0 : ne collisionne avec rien
    pub const fn with_filter(self, filter: u32) -> Self;
    pub const fn excluding_layer(self, bit: u8) -> Self;
    pub const fn interacts_with(self, other: Self) -> bool;
}
```

`layer(bit)` utilise `1 << (bit & 31)` : les bits au-delà de 31 sont repliés sur
les cinq bits bas, donc le constructeur est total. `none()` vaut
`memberships = 0, filter = 0`.

Nouvelle méthode de trait, avec implémentation par défaut pour ne pas casser les
backends existants :

```rust
fn set_collision_groups(&mut self, body: BodyId, groups: CollisionGroups) -> bool {
    false
}
```

### 1.2 `aeronautics-core`

`Propeller` gagne un champ public `spin: f64`, sérialisé avec
`#[serde(default = "…")]` (valeur par défaut `+1.0`). `Propeller::new` garde sa
signature exacte et initialise `spin = 1.0` ; le builder `with_spin(mut self,
spin: f64) -> Self` stocke la valeur brute. La normalisation se fait à l'usage :
`spin < 0` vaut `-1`, toute autre valeur (`0`, `NaN`, positif) vaut `+1`.

La poussée est inchangée ; le couple de réaction devient
`-Q · axe · spin` au lieu de `-Q · axe`.

### 1.3 `offroad-core`

`VehicleTelemetry` implémente `Default` : `wheel_contacts` vide, `engine_rpm = 0`,
`gear = 0`, `speed = 0`, `longitudinal_accel = 0`, `lateral_accel = 0`,
`slip_ratio = 0`. C'est la télémétrie « avant le premier pas », distincte de la
télémétrie de corps absent (qui conserve le ralenti et le rapport demandé).

## 2. Sémantique des collisions

Deux corps `a` et `b` interagissent **seulement si les deux directions
l'acceptent** :

```text
(a.memberships & b.filter) != 0 && (b.memberships & a.filter) != 0
```

C'est exactement le prédicat de `CollisionGroups::interacts_with` et celui des
`InteractionGroups` de Rapier (`InteractionTestMode::And`). Le terrain et tous
les corps non groupés restent en `ALL` : un corps filtré continue donc de
heurter le sol.

Implémentation `SableWorld` :

- applique `InteractionGroups::new(memberships, filter, And)` à **tous les
  colliders attachés au corps au moment de l'appel** ;
- renvoie `true` si le corps existe et qu'au moins un collider a été mis à jour ;
- renvoie `false` pour un id inconnu ou un corps sans collider (corps
  masse/inertie seul) ;
- ne change ni l'id, ni la pose, ni les vitesses, ni l'état de sommeil ;
- est idempotent ;
- ne réveille pas un corps endormi : `wake_body` reste à la charge de
  l'appelant ;
- ne touche pas aux colliders créés **après** l'appel, qui repartent en `ALL`.

**Les groupes ne sont pas sérialisés.** `BodyDesc` et `WorldSnapshot` n'ont pas
de champ pour eux : un `restore` reconstruit tous les colliders en `ALL` et
l'appelant doit réappliquer ses filtres. Le testkit le fait dans
`HovercraftRun::from_snapshot`, en déduisant la présence du collider de charge
depuis `desc.blocks`.

## 3. Testkit : collider de charge restauré

La charge est redevenue un cube de 0,5 m (volume 0,125 m³, densité 100 kg/m³,
**12,5 kg**) avec son collider, tout en gardant la masse, le COM et l'inertie
scalaires du corps v0.1 via `mass_override`. Le châssis est en couche 0, la
charge en couche 1, chacune excluant l'autre :

```rust
chassis_groups() = CollisionGroups::layer(0).excluding_layer(1)
cargo_groups()   = CollisionGroups::layer(1).excluding_layer(0)
```

Trois variantes sont exposées par `CargoCollider` pour les régressions :
`None` (corps sans collider, v0.1), `Filtered` (scénario livré) et `Unfiltered`
(paire spéculative d'origine). `HovercraftRun::new()` utilise `Filtered` ;
`new_with_cargo(..)` permet de mesurer les autres.

### 3.1 Coût mesuré (debug, 600 pas, même machine)

Mesure dédiée `measure_cargo_collider_variants(600)` :

| Variante de charge | Coût par pas | Rapport au filtré |
| --- | ---: | ---: |
| sans collider (T1) | **190,4 µs** | 0,92× |
| collider filtré (v0.2) | **206,5 µs** | 1,00× |
| collider non filtré (avant) | **3 017,2 µs** | 14,6× |

Le rapport JSON du run final donne ~209 µs/pas pour le scénario livré. Le
collider filtré coûte donc ~16,1 µs/pas de plus que le corps sans collider (mise
à jour d'AABB dans la broad phase) et **14,6× moins** que la paire spéculative.

### 3.2 Trajectoire

Comparaison `None` vs `Filtered` sur les 600 pas, échantillonnée tous les
10 pas :

| Grandeur | Écart maximal mesuré | Budget |
| --- | ---: | ---: |
| COM châssis et charge (3D) | **0,000 m** | 1 mm |
| altitude COM | **0,000 m** | 1 mm |
| écart d'ancres de la charge | **0,000 m** | 1 mm |

La trajectoire entre la variante sans collider et la variante filtrée est
identique **au bit près** : sans paire de contact, le collider n'ajoute aucune
force. Les valeurs absolues du rapport `hovercraft.json` (altitude finale
4,9967 m, écart d'ancres max 2,342 cm) dépendent, elles, du solveur Simulated
révisé en parallèle. Le snapshot au pas 120
passe de 1 684 à 1 800 octets (le descripteur de la charge contient à nouveau
son collider) ; le déterminisme reste byte-identique, avec un nouveau hash
`beb8a7beced74681` sur 1 805 octets.

`cargo_collider_blocks` vaut désormais **1** dans le rapport. Seul autre
changement de données : l'échantillon rover à t = 0 lit
`VehicleTelemetry::default()` et affiche un régime de 0 au lieu du ralenti 800,
puis 800 dès le premier pas.

## 4. Hélices : sens de rotation

Le testkit remplace `torque_coeff = ±0,002` par `torque_coeff = 0,002` plus
`with_spin(+1/−1)` sur les quatre hélices (`+,-,-,+`). La poussée totale est
inchangée, les couples de réaction s'annulent et l'inclinaison maximale mesurée
reste **exactement 0,0°** sur les 600 pas ; le test l'impose par
`assert_eq!(max_tilt_deg, 0.0)`.

Tests Aeronautics ajoutés :

- `opposite_spin_propellers_produce_equal_thrust_and_opposite_torque` : même
  vecteur de force, même poussée, couple `tau(-1) = -tau(+1)` exactement ;
- `propeller_spin_is_sanitised_to_a_sign` : `0`, `-0,0`, `2,5`, `+∞`, `NaN` et
  `1e-9` → `+1` ; `-0,5`, `-3`, `-∞` → `-1`.

Le testkit ajoute `propeller_json_without_spin_still_deserialises` : une scène
JSON v0.1 sans champ `spin` se relit avec `spin = +1.0` et re-sérialise sans
perte.

## 5. Tests

**16 tests ajoutés**, tous les seuils existants conservés.

| Crate | Avant | Après | Ajouts |
| --- | ---: | ---: | --- |
| `cogtopia-physics-api` | 9 | **12** | 3 tests unitaires `CollisionGroups` |
| `sable-core` | 36 (35 + 1 doctest) | **42** (41 + 1 doctest) | 6 tests `tests/collision_groups.rs` |
| `aeronautics-core` | 26 | **28** | 2 tests `spin` |
| `offroad-core` | 21 | **22** | 1 test `Default` |
| `cogtopia-testkit` | 18 (14 + 4) | **22** (18 + 4) | 4 tests collider/coût/JSON |
| `simulated-core` (non touché) | 43 | 51 | +8 par le workstream concurrent |
| **Workspace** | **153** | **177** | **+16 pour ce correctif**, +8 concurrents |

Tests `sable-core/tests/collision_groups.rs` :

1. `overlapping_dynamic_bodies_collide_with_all_groups` ;
2. `separated_layers_pass_through_each_other_without_a_contact` ;
3. `filtered_body_still_collides_with_unfiltered_terrain` ;
4. `setting_groups_keeps_the_id_and_state_and_is_idempotent` ;
5. `group_changes_are_deterministic_across_two_worlds` ;
6. `mass_only_body_has_no_collider_to_filter`.

Tests `cogtopia-testkit/tests/hovercraft.rs` ajoutés :

1. `cargo_keeps_a_real_collider_on_a_filtered_layer` ;
2. `filtered_cargo_collider_keeps_the_trajectory_within_one_millimetre` ;
3. `filtered_cargo_collider_restores_the_no_collider_step_cost` ;
4. `propeller_json_without_spin_still_deserialises`.

## 6. Validation exécutée

```sh
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 \
  cargo clippy --workspace --all-targets -- -D warnings
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo test --workspace
# 177 passed; 0 failed; 0 ignored
```

`cargo test --workspace` inclut `simulated-core` et passe ; aucun code de ce
crate n'a été modifié. `cargo fmt --all` et
`clippy --workspace --all-targets -- -D warnings` sont propres. Pendant le
chantier, `simulated-core` a été temporairement cassé par le workstream
concurrent ; les runs finaux ci-dessus ont été refaits une fois qu'il compilait
et passait clippy.

Runs CT 152 (`CT_JOBS=4 tools/ct_test.sh v02 <crate>`) :

| Crate | Résultat |
| --- | --- |
| `cogtopia-testkit` | 22/22 |
| `aeronautics-core` | 28/28 |
| `sable-core` | 41 tests + 1 doctest |
| `offroad-core` | 22/22 |

## 7. Compatibilité source et données

- **Casse source unique :** `Propeller` gagne un champ public. Un code qui
  construit `Propeller { .. }` par littéral de struct doit ajouter `spin`
  explicitement (le type n'implémente pas `Default`). Aucun site du dépôt n'est
  concerné : tout passe par `Propeller::new`, dont la signature est inchangée.
- `PhysicsWorld::set_collision_groups` a une implémentation par défaut : les
  implémentations existantes compilent sans modification, mais un appelant doit
  traiter `false` comme « filtre non appliqué ».
- `VehicleTelemetry: Default` est purement additif.
- JSON : `spin` a `#[serde(default)]`, les scènes v0.1 se relisent. Les rapports
  `hovercraft.json` changent de valeur (`cargo_collider_blocks: 1`, taille du
  snapshot) et `rover.json` change l'échantillon t = 0 (régime 0). Le schéma
  reste `schema: 1`.
- Aucun seuil, aucune tolérance et aucun `#[ignore]` n'ont été modifiés.

## 8. Limites restantes

1. **Groupes non sérialisés.** `WorldSnapshot` ne transporte pas les
   `CollisionGroups` ; un restore repart en `ALL`. Le testkit les réapplique
   explicitement. Un champ dans `BodySnapshot` serait la vraie correction.
2. **Portée des colliders.** Le filtre s'applique aux colliders présents ; un
   futur `spawn_body` avec groupes optionnels n'existe pas encore. Un collider
   ajouté après l'appel repart en `ALL`.
3. **Sommeil.** Changer les groupes ne réveille pas un corps endormi ;
   `wake_body(true)` est nécessaire si la paire doit être réévaluée tout de
   suite.
4. **Pas de contact charge/plateforme réel.** Le test prouve que la paire est
   filtrée (aucune impulsion, poses bit-identiques), pas que deux solides liés
   se repoussent correctement quand on le souhaite.
5. **`spin` ne porte que le signe.** La magnitude est ignorée, aucun couple
   gyroscopique, aucun pas variable ; `layer(bit)` replie les bits ≥ 32.
6. **Coût debug uniquement.** Le profil release n'a pas été remesuré ; les
   chiffres 190,4 / 206,5 / 3 017 µs ne sont pas des chiffres de production.

## 9. Conclusion

Les trois limites sont corrigées avec des tests qui les rendent observables :
deux corps sur des couches séparées se traversent sans une seule impulsion, la
charge a retrouvé son collider sans changer la trajectoire (0,000 m d'écart,
budget 1 mm) et sans le coût de la paire spéculative (3,02 ms → 0,21 ms/pas en
debug, contre 0,19 ms sans collider), les hélices contre-rotatives produisent
une poussée égale, un couple opposé et une inclinaison nulle, et la télémétrie
vide s'obtient par `Default`. Le workspace passe **177 tests** au run final du
correctif, puis **188** après le warm start Simulated et la parité Java ;
**126** sur les cinq crates du correctif (110 avant, +16) ; les 8 autres
viennent de `simulated-core`, révisé en parallèle. Les limites
restantes sont des extensions (sérialisation des groupes, contact charge/
plateforme réel, mesure release), pas des régressions.
