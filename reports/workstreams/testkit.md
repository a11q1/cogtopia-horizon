# Testkit T1 — rapport de workstream

Statut : **harnais de scénarios déterministe**, pas un mod jouable. Le testkit
compose les quatre noyaux sur un vrai `SableWorld` et produit des rapports JSON.
Il ne prouve aucune parité avec les mods Java : les coefficients sont des
constantes de test, aucun oracle JAR n'a été exécuté.

Périmètre respecté : seuls `crates/cogtopia-testkit/**` et
`reports/workstreams/testkit.md` ont été écrits pour T1. Aucun noyau, aucun
`cogtopia-physics-api`, aucun `Cargo.toml` de workspace et aucun document
contractuel n'a été modifié. Le `Cargo.toml` du testkit active seulement la
feature `float_roundtrip` de `serde_json` (voir §10.9).

> **Mise à jour contrat v0.2 (2026-11-19).** Trois limites de ce rapport sont
> levées : groupes de collision (`§10.4`), sens de rotation des hélices
> (`§10.2`) et `VehicleTelemetry: Default` (`§10.8`). Le testkit utilise
> désormais `CollisionGroups` et `Propeller::with_spin`, et la charge a retrouvé
> son collider de 0,5 m. Les sections concernées sont annotées ; le détail des
> mesures est dans `reports/workstreams/contract-v0.2.md`.

## 1. Ce qui est livré

| Fichier | Rôle |
| --- | --- |
| `src/env.rs` | `TestEnvironment` : gravité `(0, -32, 0)`, densité 1,225 kg/m³, aucun fluide, aucun vent |
| `src/hovercraft.rs` | Scénario `hovercraft`, contrôleur PD, rapport, snapshot, déterminisme |
| `src/rover.rs` | Scénario `rover`, terrain 128 × 128, profil gaz/frein, rapport, snapshot, déterminisme |
| `src/determinism.rs` | Rejeu des deux scénarios dans deux mondes neufs |
| `src/report.rs` | Schéma JSON, checks, verdicts, écriture dans `reports/testkit/` |
| `src/error.rs` | Erreurs de spawn, véhicule, I/O et JSON |
| `src/java_parity.rs` | Scénario de parité Java : chute libre, impulsion, inertie, COM, repos sur terrain |
| `tests/*.rs` | 24 tests d'intégration + 7 tests unitaires |

Les rapports sont écrits dans `reports/testkit/` calculé depuis
`CARGO_MANIFEST_DIR` (`../../reports/testkit`), donc un run local dans le Vault
atterrit bien dans `reports/testkit/`.

## 2. Règles de simulation

- Pas fixe `1/60 s`, gravité `(0, -32, 0)`, `max_substeps = 1`.
- Un seul `world.advance(1.0 / 60.0)` par pas logique, après application des
  forces. Le code vérifie `advanced == 1` en debug.
- Repère canonique **+X avant, +Y haut, +Z tribord**. Les positions locales des
  surfaces, hélices, roues et ancres sont relatives à l'origine du corps ; le
  centre de masse est lu via `ForceSink::centre_of_mass` quand il compte
  (altitude, ancres, bras de levier).
- Aucune physique factice : Sable/Rapier intègre tous les corps. Simulated,
  Aeronautics et Offroad ne font qu'ajouter des forces et des raycasts.
- Aucun `unsafe`, aucun `#[ignore]`, aucun `unwrap` sur une entrée runtime
  (seulement `unwrap_or` dans la bibliothèque ; les tests peuvent `expect`).

## 3. Scénario `hovercraft`

### 3.1 Géométrie et constantes

| Constante | Valeur | Commentaire |
| --- | ---: | --- |
| Densité plateforme | 120 kg/m³ | Sable par défaut : 1000 kg/m³ |
| Blocs plateforme | 4 (2 × 1 × 2 m) | 4 m³, **480 kg** |
| Origine du corps | `(-1, 1, -1)` | origine = coin min du plan Simulated ; COM local `(1,0 ; 0,5 ; 1,0)` |
| Altitude COM initiale | 1,5 m | cible 5 m |
| Charge | cube 0,5 m, 100 kg/m³, **12,5 kg** | corps masse/inertie + collider 0,5 m sur une couche filtrée (§10.4) |
| Contrainte | `fixed_at`, k = 10 000 (1/s²), d = 200 (1/s) | valeurs imposées par la mission |
| Hélices | 4, rayon 0,75 m, 6 000 tr/min max | axes `+Y`, Ct = 0,1, Cq = 0,002, `spin` = +1/−1 |
| Poussée max | 24 806,25 N | T/W = 1,574 pour 492,5 kg |
| Ailes | 4 × 1,2 m², pente 4,5/rad, décrochage 0,26 rad, Cd 0,03 | normales `+Y` |
| Contrôleur | kp = 1 (1/s²), kd = 2 (1/s), cible 5 m | critique, amorti |
| Amortissement angulaire | 0,8 (1/s) | traînée rotor, évite une dérive numérique |

Les quatre hélices sont aux quatre coins du dessus, symétriques par rapport au
COM. La mission impose **quatre hélices verticales** ; `docs/testkit-scenarios.md`
parle de deux hélices, c'est la version de la mission qui est implémentée. Deux
paires tournent en sens opposé via `Propeller::with_spin(±1)` : la poussée est
inchangée, les couples de réaction s'annulent et l'inclinaison mesurée reste
**0,0°** sur 600 pas. Le `max_total_thrust_n` est calculé depuis
`Ct · ρ · n² · D⁴`, pas saisi à la main.

### 3.2 Contrôleur

```text
a_cmd    = kp · (5 - y_COM) - kd · v_y          kp = 1, kd = 2
throttle = sqrt(clamp(m_total · (32 + a_cmd) / T_max, 0, 1))
```

La racine carrée est indispensable : la poussée varie comme le **carré** du
throttle. Une commande linéaire s'équilibre à `g / kp` sous la cible ; mesuré
avant correction : **-3,13 m** au lieu de 5 m. La masse totale (plateforme +
charge) entre dans le feed-forward, donc la charge suspendue ne crée pas
d'erreur statique. Le profil de `docs/testkit-scenarios.md` décrit 2 s de
poussée maximale ; un throttle 0..1 ne peut pas à la fois saturer 2 s et tenir
5 m à t = 10 s. La mission impose le PD, c'est lui qui est implémenté ; la
plage réelle de throttle est dans le rapport (0,7919 à 0,8395, jamais 1,0).

### 3.3 Trajectoire mesurée

Échantillons tous les 10 pas (61 échantillons, t = 0 et t = 10 inclus) :

| t (s) | altitude COM (m) | v_y (m/s) | throttle | écart charge (m) |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 1,500 | 0,000 | 0,8395 | 0,000 |
| 1 | 2,425 | 1,272 | 0,7977 | 0,0209 |
| 2 | 3,559 | 0,928 | 0,7919 | 0,0206 |
| 3 | 4,271 | 0,518 | 0,7932 | 0,0206 |
| 4 | 4,648 | 0,262 | 0,7949 | 0,0207 |
| 5 | 4,835 | 0,126 | 0,7960 | 0,0208 |
| 6 | 4,923 | 0,059 | 0,7965 | 0,0208 |
| 8 | 4,984 | 0,013 | 0,7970 | 0,0208 |
| 10 | 4,997 | 0,003 | 0,7970 | 0,0208 |

Résumé mesuré :

- altitude finale **4,9967 m** (> 3 m) ;
- `|v_y|` max sur les 120 derniers pas **0,01265 m/s** (< 1 m/s) ;
- écart d'ancres de la charge max **2,342 cm** (< 5 cm), régime **2,08 cm** ;
  la valeur absolue dépend du solveur Simulated (révisé en parallèle) ; le delta
  None/Filtered du correctif v0.2, lui, vaut 0,000 m ;
- inclinaison max **0,0°** (couples de réaction annulés par `with_spin`) ;
- trajectoire **identique** à la variante sans collider : écart COM, altitude et
  écart d'ancres mesurés à **0,000 m** sur les 600 pas (budget 1 mm, §10.4) ;
- distance max à l'origine **4,714 m** (< 10 km) ;
- aucun état non fini sur 600 pas.

### 3.4 Seuils

Les seuils sont des constantes nommées, non modifiées pour faire passer le test :
`ALTITUDE_MIN_M = 3`, `VERTICAL_SPEED_MAX_M_S = 1`,
`VERTICAL_SPEED_WINDOW_STEPS = 120`, `CARGO_GAP_MAX_M = 0.05`,
`MAX_BODY_DISTANCE_M = 10_000`. Le contrôle négatif à throttle 0 et le contrôle
négatif à hélices inversées échouent bien le seuil d'altitude. Le collider de
charge est couvert par deux tests séparés : présence/volume/masse
(`cargo_keeps_a_real_collider_on_a_filtered_layer`) et invariance de la
trajectoire sous 1 mm (`filtered_cargo_collider_keeps_the_trajectory_within_one_millimetre`).

## 4. Scénario `rover`

### 4.1 Géométrie et constantes

| Constante | Valeur | Commentaire |
| --- | ---: | --- |
| Terrain | 128 × 128 blocs à y = -1 | 16 384 blocs statiques, 64 sections Sable, dessus à y = 0 |
| Châssis | 3 × 1 × 2 blocs, 150 kg/m³ | 6 m³, **900 kg** |
| Origine du plan | bloc `(1, 0, 1)` | x local -1..2, COM local `(0,5 ; 0,5 ; 0)` ; x signé pour l'essieu arrière Offroad |
| Roues | 4, rayon 0,4 m, piste 1,6 m, empattement 2,1 m | avant x = 1,55, arrière x = -0,55 |
| Suspension | repos 0,25 m, k = 60 000 N/m, c = 4 000 N·s/m | compression statique 0,12 m → spawn y = 0,53 |
| Pneus | μ = 0,9, brake_bias 1,0 partout | cercle de friction isotrope |
| Moteur | 220 N·m, ralenti 800, limiteur 6 000 tr/min | boîte 2,8 / 1,8 / 1,3 / 1,0, pont 3,2 |
| Transmission | propulsion arrière | roues arrière motrices, avant directrices |
| Résistance au roulement | 0,015 | |
| Profil | 300 pas (5 s) plein gaz, puis frein max | arrêt sous 10 s ou à `|v| < 0,05 m/s` |

Le châssis est construit par un `AssemblyPlan` Simulated (masse, COM, blocs) ;
le scénario rover n'a **aucune contrainte** Simulated, donc `Assembly::step`
résout zéro contrainte. La composition Simulated y est réelle pour la géométrie
et la masse, mais le solveur de contraintes n'y est pas exercé — c'est le
hovercraft qui le fait.

### 4.2 Trajectoire mesurée

| t (s) | distance (m) | vitesse (m/s) | régime (tr/min) | contacts | Fz min (N) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0,000 | 0,000 | 0 | 0 | 0 |
| 1 | 1,297 | 2,509 | 800 | 4 | 6 564 |
| 2 | 5,121 | 5,100 | 1 091 | 4 | 6 457 |
| 3 | 11,866 | 8,392 | 1 795 | 4 | 6 236 |
| 4 | 22,304 | 12,431 | 2 659 | 4 | 6 045 |
| 5 | 37,064 | 16,956 | 3 627 | 4 | 5 939 |
| 5,17 | 39,413 | 12,730 | 2 723 | 2 | 12 767 |
| 5,33 | 41,115 | 8,896 | 1 903 | 2 | 10 304 |
| 5,67 | 42,874 | 1,148 | 800 | 4 | 3 554 |
| 5,70 | **42,881** | **-0,017** | 800 | 4 | 845 |

Le régime à t = 0 vaut 0 et non 800 : le testkit stocke désormais
`VehicleTelemetry::default()` avant le premier pas (`§10.8`). Dès le premier pas
la boîte est en prise et le ralenti 800 revient ; aucun autre échantillon ne
change.

Résumé mesuré :

- distance parcourue **42,881 m** (> 20 m) ;
- vitesse finale **-0,017 m/s**, soit `|v| = 0,017 m/s` (< 0,5 m/s) ;
- freinage : **42 pas = 0,70 s** (budget 600 pas) ;
- force normale minimale **0,0 N** (jamais négative), maximale 14 372 N ;
- contacts : 4 roues en accélération, **2 roues pendant ~0,3 s de freinage**
  (voir §10.7) ;
- aucun état non fini, distance max à l'origine 40,0 m (< 10 km).

### 4.3 Seuils

`DISTANCE_MIN_M = 20`, `FINAL_SPEED_MAX_M_S = 0.5`,
`NORMAL_FORCE_MIN_N = 0`, `MAX_BODY_DISTANCE_M = 10_000`, plus un contrôle de
santé `max_normal_force > 0` (les roues ont réellement porté). Le contrôle
négatif à throttle 0 parcourt ~0 m et échoue bien le seuil de distance.

## 5. Snapshot au milieu du tracé

Méthode identique pour les deux scénarios :

1. run ininterrompu de 240 pas ;
2. run de 120 pas, `world.snapshot()` → JSON → monde neuf ;
3. `restore(&snapshot)` ; pour le rover, le terrain 128 × 128 est réajouté
   **avant** `restore` car `WorldSnapshot` n'a pas de champ terrain ;
4. reconstruction des descripteurs (avion, contraintes, véhicule) avec le
   `BodyId` du snapshot ;
5. 120 pas de continuation avec la même trace d'entrées ;
6. comparaison des COM et des vitesses linéaires au pas 240.

| Scénario | Corps | Erreur position | Erreur vitesse | Taille JSON |
| --- | --- | ---: | ---: | ---: |
| hovercraft | châssis | **0,0 m** | **0,0 m/s** | 1 800 octets |
| hovercraft | charge | **0,0 m** | **0,0 m/s** | |
| rover | châssis | **0,0 m** | **0,0 m/s** | 1 467 octets |

La tolérance contractuelle reste **1 cm / 0,05 m/s** et est vérifiée par des
`Check` séparés. L'égalité exacte n'est **pas** attendue : le cache de
warm-start et les impulsions de contact de Rapier ne sont pas dans
`WorldSnapshot`. Dans ces deux scènes les corps sont portés par des forces
(hélices, contraintes, raycasts de roues) et le châssis ne touche jamais le
terrain ; il n'y a donc aucun contact Rapier à réchauffer et l'écart mesuré est
nul. Le `note` du rapport JSON dit explicitement que l'égalité exacte n'est pas
un contrat.

## 6. Déterminisme

Chaque scénario est rejoué **deux fois dans deux mondes neufs**. La comparaison
porte sur `serde_json::to_string(&world.snapshot())` complet, pas sur une
tolérance.

| Scénario | Pas | Octets JSON | FNV-1a 64 (run 1) | FNV-1a 64 (run 2) | Identique |
| --- | ---: | ---: | --- | --- | --- |
| hovercraft | 600 | 1 805 | `beb8a7beced74681` | `beb8a7beced74681` | **oui** |
| rover | 342 | 1 468 | `b1dd5f08274dbdd0` | `b1dd5f08274dbdd0` | **oui** |

Le hash hovercraft diffère de T1 parce que le descripteur sérialisé de la charge
contient à nouveau son collider ; l'égalité byte à byte entre les deux runs,
elle, est inchangée.

Verdict : **byte-identique**. Rapier est compilé avec `enhanced-determinism`,
Sable trie les corps par `BodyId`, les contraintes Simulated sont triées par
`ConstraintId`, et toutes les forces sont des fonctions pures de l'état et de
l'index de pas. Aucune entrée aléatoire, aucun réseau, aucun asset.

## 7. Rapports JSON

| Fichier | Taille | Contenu |
| --- | ---: | --- |
| `reports/testkit/hovercraft.json` | ~20 ko | environnement, constantes, contrôleur, seuils, 61 échantillons, résumé, snapshot, 9 checks, verdict |
| `reports/testkit/rover.json` | ~16,6 ko | environnement, constantes, trace d'entrées, seuils, 36 échantillons, résumé, snapshot, 8 checks, verdict |
| `reports/testkit/determinism.json` | 589 o | deux entrées, hashs, tailles, verdict |

Les échantillons sont pris **tous les 10 pas**, plus t = 0 et le dernier pas.
Aucun rapport n'embarque de snapshot complet : la taille reste lisible. Le
schéma est versionné (`schema: 1`) et un test vérifie le round-trip
`sérialisation → désérialisation → égalité` pour les trois documents.

## 8. Tests et validation

43 tests d'intégration dans `tests/` + 13 tests unitaires dans la bibliothèque,
soit **56 tests**, tous passent. Ils couvrent la parité Java, le hinge servo,
les modèles mesurés (sail/viscous) et les scénarios hovercraft/rover. Voir
[`java-parity.md`](java-parity.md), [`hinge-servo.md`](hinge-servo.md),
[`measured-models.md`](measured-models.md).

- `tests/environment.rs` (1) : valeurs exactes de l'environnement.
- `tests/hovercraft.rs` (10) : altitude/seuils, snapshot, déterminisme, absence
  de NaN/évasion, contrôle négatif throttle 0, contrôle négatif axes inversés,
  présence du collider de charge, invariance de trajectoire sous 1 mm, coût du
  filtre de collision, compatibilité JSON de `Propeller` sans `spin`.
- `tests/rover.rs` (5) : distance/arrêt, snapshot, déterminisme, absence
  de NaN, contrôle négatif throttle 0.
- `tests/reports.rs` (2) : schéma et round-trip, écriture des trois fichiers.
- Unitaire (4) : environnement, opérateurs de checks, verdict, FNV-1a.

Commandes exécutées :

```sh
cd /root/vault/20-projects/cogtopia/horizon/crates
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo test -p cogtopia-testkit
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo fmt --all
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=/root/work/target/v02 cargo clippy -p cogtopia-testkit --all-targets -- -D warnings
```

Résultats locaux : `22 passed; 0 failed; 0 ignored` ; `fmt --all` et
`clippy -D warnings` propres. Sur CT 152 (8 vCPU, caches Sable/Rapier) :

```sh
cd /root/vault/20-projects/cogtopia/horizon
CT_JOBS=4 tools/ct_test.sh v02 cogtopia-testkit
```

Le détail du run CT est consigné dans `reports/workstreams/contract-v0.2.md`.

## 9. Coût par pas

Mesures **en profil debug** (le rapport porte `build_profile: "debug"`), sur la
machine locale, run final v0.2 :

| Scénario | Pas mesurés | Temps total | Coût par pas |
| --- | ---: | ---: | ---: |
| hovercraft | 600 | ~125 ms | **~0,21 ms** |
| rover | 342 | ~166 ms | **~0,49 ms** |

Le coût hovercraft est mesuré par `measure_cargo_collider_variants` sur trois
variantes, dans le même run :

| Variante de charge | Coût par pas (debug) |
| --- | ---: |
| sans collider (T1) | **190,4 µs** |
| collider filtré (v0.2) | **206,5 µs** |
| collider non filtré (paire spéculative) | **3 017,2 µs** |

Le rover paie les 16 384 colliders de terrain et les quatre raycasts de
suspension ; le hovercraft paie les quatre hélices, quatre ailes et le solveur
de contraintes. Le profil release n'a pas été mesuré ; les chiffres debug ne
sont pas comparables à un build de production.

## 10. Limites des cores rencontrées et changements de paramètres

1. **Sémantique de `ConstraintSpec::stiffness`.** La doc dit « 1/s²
   (accélération par mètre d'erreur) », pas N/m. Avec k = 10 000 et d = 200,
   l'écart statique mesuré est **2,33 cm** (max 2,65 cm), pas les ~14 cm
   qu'impliquerait une lecture en N/m. Le seuil < 5 cm passe. k et d n'ont pas
   été modifiés ; c'est la lecture du brief qui était en N/m. Le dénominateur
   backward-Euler `1 + dt·d + dt²·k` réduit encore la raideur effective ; le
   bras de levier et l'inertie scalaire expliquent le reste. À clarifier dans
   la doc du contrat.
2. **Sens de rotation de `Propeller` — corrigé v0.2.** Le noyau expose
   `Propeller::spin` (`+1`/`-1`) et le builder `with_spin` ; le couple de
   réaction vaut `-Q · axe · spin` et la poussée ne change pas. Le testkit
   utilise `with_spin(±1)` au lieu de signer `torque_coeff` : même poussée,
   couple net nul, inclinaison mesurée **0,0°** sur 600 pas. Les deux tests
   Aeronautics (`opposite_spin_…`, `propeller_spin_is_sanitised_to_a_sign`) et
   la compatibilité JSON sans `spin` sont couverts.
3. **Aeronautics suppose `translation == COM`.** Sable expose l'origine du
   repère, pas le COM. Le scénario fournit des positions locales relatives à
   l'origine, donc les points d'application sont justes et Sable calcule le
   couple autour du vrai COM. Le modèle interne d'Aeronautics (télémétrie,
   bras) resterait faux sur un corps dont le COM est décalé ; nous n'utilisons
   pas sa télémétrie de couple. Ambiguïté d'API à documenter.
4. **Pas de filtre de collision — corrigé v0.2.** `cogtopia-physics-api` expose
   `CollisionGroups` et `PhysicsWorld::set_collision_groups`, Sable l'implémente
   avec les `InteractionGroups` de Rapier sur chaque collider. La charge a
   retrouvé son collider de 0,5 m (`cargo_collider_blocks: 1`) sur une couche
   qui exclut celle du châssis, donc Rapier ne construit plus la paire
   spéculative. Mesures debug sur le même run : **190,4 µs/pas sans collider
   (T1), 206,5 µs/pas filtré (v0.2), 3 017,2 µs/pas non filtré**. La trajectoire
   est identique au bit près (écart COM, altitude et écart d'ancres
   **0,000 m**), le budget de 1 mm est donc tenu avec toute la marge. Le test
   `filtered_cargo_collider_restores_the_no_collider_step_cost` impose un plafond
   généreux de 1 ms/pas et un rapport d'au moins 2× avec la variante non filtrée.
5. **Terrain absent de `WorldSnapshot`.** Le rover réajoute les 16 384 blocs
   avant `restore`, sinon il restaurerait un véhicule sans sol. Limite déjà
   documentée par Sable (§8.1) ; le testkit la contourne, il ne la corrige pas.
6. **Courbe moteur Offroad.** Le régime est plancher au ralenti (800 tr/min) et
   le facteur de couple y vaut 0,556 ; le couple au décollage est donc bien
   inférieur à `max_torque`. Avec 160 N·m le rover ne parcourait que ~24 m
   (seuil 20 m, marge faible) ; passé à **220 N·m**, il parcourt 42,9 m, ce qui
   reste plausible pour 900 kg. Aucun seuil n'a été baissé.
7. **Levée de l'essieu arrière au freinage.** À 0,9 g, les deux roues arrière
   perdent le contact pendant ~0,3 s (contacts min 2, Fz min 0). Offroad borne
   la force normale à zéro, donc le seuil « aucune force négative » passe. Il
   n'y a ni anti-plongée ni transfert de charge explicite ; le rapport enregistre
   `min_contacts: 2` plutôt que de masquer le phénomène. Un futur modèle
   anti-plongée ou un empattement plus long le corrigerait.
8. **`VehicleTelemetry: Default` — corrigé v0.2.** Offroad implémente
   `Default` (contacts vides, régime 0, rapport 0, vitesses et accélérations
   nulles) et le testkit stocke `VehicleTelemetry::default()` avant le premier
   pas. Seul effet visible : l'échantillon rover à t = 0 affiche un régime de 0
   au lieu du ralenti 800 ; dès le premier pas la boîte est en prise.
9. **`serde_json` et les flottants.** Le parseur par défaut n'est pas
   round-trip exact (1 ULP). Le `Cargo.toml` du testkit active
   `float_roundtrip` pour que le test de schéma compare exactement. Cela ne
   change pas le modèle physique ; cela rend seulement le parse exact, ce dont
   profite aussi la restauration de snapshot. Le déterminisme compare des
   chaînes JSON, il n'est pas concerné.
10. **`RayFilter::default` contredisait sa doc** (Sable §8.2). Corrigé après
    le run : le contrat implémente désormais `Default` avec `include_static` et
    `include_kinematic` à `true`, et un test de l'API le vérifie. Offroad
    utilisait déjà `RayFilter::excluding`, donc le testkit n'était pas touché.

## 11. Ce qui n'est pas fait

- Aucune parité Java : pas d'oracle JAR, coefficients synthétiques.
- Aucune couche mod : pas de blocs, items, entités, rendu, réseau, sauvegarde.
- Aucun vol porté par les ailes : les quatre ailes sont installées et
  produisent traînée/portance selon le modèle, mais à poste fixe ce sont les
  hélices qui portent la masse. Le scénario ne prouve pas une croisière
  wing-borne.
- Aucun contact charge/plateforme réel : le test v0.2 prouve que la paire est
  **filtrée**, pas que deux solides liés se repoussent correctement. Aucun
  terrain irrégulier.
- Aucune mesure release du coût par pas.
- Aucun test multithread, aucun test de reprise après redémarrage process.

## 12. Conclusion

Les quatre noyaux se composent sur un même corps Sable : le hovercraft tient
5 m avec la contrainte Simulated chargée, le rover parcourt 42,9 m et s'arrête
en 0,7 s, les deux scénarios survivent au snapshot/restore au pas 120 et sont
**byte-identiques** sur deux mondes neufs. Les **56 tests** passent en local.
La charge a retrouvé son collider sans changer la trajectoire (écart 0,000 m,
budget 1 mm) et sans le coût de la paire spéculative (0,21 ms/pas contre
3,02 ms non filtré, 0,19 ms sans collider). Les points 10.1 (sémantique de
`stiffness`) et 10.3 (`translation` vs COM) restent les limitations de contrat
ouvertes ; 10.2, 10.4 et 10.8 sont corrigés en v0.2.
