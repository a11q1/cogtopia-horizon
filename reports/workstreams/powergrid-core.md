# Workstream Power Grid core — solveur DC autonome

Date : 2026-11-19
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Agent : `pgcore` (`/work/agents/pgcore`, target `/work/target/pgcore`)
Statut : **crate `powergrid-core` extraite, testée et ajoutée au workspace.
P0 (`mods/powergrid`) non modifié. Aucun adaptateur monde, aucun rendu.**

## 1. Résumé

`crates/powergrid-core` est la couche électrique indépendante du jeu, extraite de
`create-horizon`. Elle ne dépend que de `std` : ni `serde`, ni `glam`, ni
`cogtopia-physics-api`, aucun type Create/Horizon. L'API publique de la source
est conservée à l'identique, y compris la sémantique de signe et les cinq tests
d'origine. Cinq tests ont été ajoutés (parallèle, îlot sans retour, sources
idéales contradictoires, déterminisme bit-identique, plafond de nœuds).

`power_grid_world.rs` n'a **pas** été copié, comme demandé. Constat de lecture :
contrairement à l'hypothèse de la mission, il ne référence **aucun type Create ou
monde** — seulement `std::collections` et `crate::power_grid`. Il est donc
portable presque tel quel ; c'est l'étape suivante, pas un blocage.

## 2. Source et révision

| Élément | Valeur |
| --- | --- |
| Dépôt source | `upstream/create-horizon` (HEAD `b99cab50ffdccdcc827e54d547b39c81a53efe11`, 2026-11-15) |
| Fichier extrait | `mixins/create/engine/src/core/power_grid.rs` |
| État dans la source | fichier **non suivi** par git (ajout local du port), donc le hash de contenu fait foi |
| SHA-256 source | `86b98401095daa45974cb7cad3590d0b9995b7f67f9392b6bb581b9da82d6d4a` |
| Taille source | 594 lignes |
| En-tête | `Copyright (c) 2026 Cogtopia contributors` / `SPDX-License-Identifier: MIT` — conservé tel quel |
| Adaptateur non copié | `power_grid_world.rs`, 660 lignes, SHA-256 `d5f8e52d0cec3031ec6a6095a84df867c3203f25209f4be940e1157a457c9cee` |
| Révision documentaire | `docs/cogtopia-energy-port.md` (Power Grid 0.5.5.1, source `v0.5.5` `8da076be`) |

Fichiers livrés :

| Fichier | SHA-256 | Lignes |
| --- | --- | ---: |
| `crates/powergrid-core/src/lib.rs` | `ad4f09d705b4f75e7fbcf06bddb63ed4195af5bafa24d7eeb542409834a7837c` | 785 |
| `crates/powergrid-core/Cargo.toml` | `7b2e0a197bdde83e3521d63e50514d605092d6d081307a4bec46477ebfeda8a1` | 7 |

## 3. API extraite

API identique à la source, aucun élément renommé ni retiré :

| Élément | Rôle |
| --- | --- |
| `MAX_NODES: usize = 4096` | plafond dur de nœuds par circuit |
| `NodeId` | nœud opaque, `GROUND` = index 0, `index()` |
| `BranchId` | branche opaque, `index()` |
| `Branch::{Resistor, CurrentSource, VoltageSource}` | branches publiques, champs `positive`/`negative` |
| `CircuitError::{InvalidNode, TooManyNodes, InvalidResistance, NonFiniteValue, SingularMatrix}` | `Display` + `std::error::Error` |
| `Circuit` | `new`, `default`, `with_g_min`, `set_g_min`, `add_node`, `node_count`, `branches`, `add_resistor`, `add_current_source`, `add_voltage_source`, `add_generator`, `solve` |
| `Solution` | `voltage`, `potential_difference`, `voltage_source_current`, `delivered_current`, `branch_current`, `branch_power` |

Le `Cargo.toml` suit le style du workspace (`version.workspace`,
`edition.workspace`, `license.workspace`, `publish.workspace`, `description`) et
ne déclare **aucune** dépendance. `crates/Cargo.toml` liste désormais
`powergrid-core` entre `offroad-core` et `cogtopia-testkit` ; `crates/Cargo.lock`
a été mis à jour par Cargo (membre sans dépendance).

## 4. Documentation de crate ajoutée

Le `//!` de module est devenu la doc de crate, complétée avec :

- le modèle MNA : inconnues = tensions des nœuds hors masse, puis un courant par
  source de tension ; élimination de Gauss avec pivot partiel et `total_cmp` ;
- les conventions de signe Power Grid : source de courant positive **injectée**
  dans la borne positive (`branch_current` renvoie donc `-current`), courant de
  source de tension positif de + vers − à l'intérieur de la source
  (`delivered_current` change le signe), puissance absorbée négative = fournie,
  tensions relatives à `NodeId::GROUND` ;
- `MAX_NODES`, validations et `SingularMatrix` (îlot flottant, source de courant
  sans retour, source idéale court-circuitée) ;
- `g_min` : défaut `0.0` dans le cœur, `1.0e-8` côté adaptateur monde ;
- le caractère transactionnel : validation avant insertion, `solve(&self)`
  immuable, échec sans état partiel, deux solves bit-identiques ;
- un exemple `doc-test` (diviseur 5 V / 10 Ω / 20 Ω).

`#![forbid(unsafe_code)]` a été ajouté, comme dans `offroad-core`.

## 5. Écarts avec la source (compatibilité)

Aucun écart d'API. Deux écarts internes, tous deux imposés par
`cargo clippy -D warnings` (la source n'était pas clippy-propre) :

1. **`needless_range_loop` sur le `g_min`** : la boucle indexée devient
   `matrix.iter_mut().enumerate().take(voltage_variables)`. Même indice, même
   valeur ajoutée, même ordre.
2. **`needless_range_loop` sur l'élimination** : la mise à jour
   `matrix[row][column] -= factor * matrix[pivot][column]` utilise maintenant
   `split_at_mut(row)` + `zip` sur les deux tranches. L'arithmétique, l'ordre des
   colonnes et l'ordre des lignes sont inchangés ; les cinq tests d'origine et le
   nouveau test de déterminisme bit-identique le confirment.

Point de compatibilité à retenir pour l'adaptateur :

- `Circuit`, `Solution` et `Branch` ne sont **pas** `Serialize`/`Deserialize`
  (déjà le cas dans la source). La persistance passe par le `WorldSnapshot`
  maison de l'adaptateur, pas par le cœur.
- `power_grid_world.rs` importe `crate::power_grid::{BranchId, Circuit,
  CircuitError, NodeId}` et `crate::power_grid::Solution` : ces chemins devront
  devenir `powergrid_core::…` à l'extraction.
- `MAX_NODES = 4096` s'applique **par circuit/îlot**, alors que
  `MAX_WORLD_BRANCHES = 16_384` s'applique au monde. Un îlot de plus de 4096
  bornes échouera en `TooManyNodes` ; l'adaptateur devra soit découper, soit
  documenter la limite.
- `solve()` clone le vecteur de branches à chaque appel (comportement source) :
  coût linéaire en branches, négligeable sous 4096 nœuds, à garder en tête pour
  un solve par tick.

## 6. Tests

Cinq tests d'origine conservés sans modification :

| Test | Ce qu'il prouve |
| --- | --- |
| `resistor_divider_matches_power_grid_reference` | diviseur série 5 V / 10 Ω / 20 Ω, tension milieu et courant délivré |
| `floating_source_uses_the_reference_g_min_anchor` | ancre `g_min`, source 5 V / 1 Ω sur charge 1 Ω |
| `current_source_follows_power_grid_positive_injection` | 0,5 A injecté dans 2 Ω → 1 V, convention de signe |
| `generator_adapter_reports_terminal_voltage_and_delivered_power` | générateur 120 V / 0,5 Ω, 117,5 V, 5 A, 587,5 W, signes `branch_current`/`branch_power` |
| `refuses_invalid_values_and_unanchored_networks` | résistance nulle, `NaN`, réseau flottant → `SingularMatrix` |

Cinq tests ajoutés :

| Test | Ce qu'il prouve |
| --- | --- |
| `parallel_branches_split_current_by_conductance` | 10 Ω ∥ 15 Ω sur 12 V : 1,2 A + 0,8 A, 2 A délivrés, −24 W absorbés par la source |
| `a_current_source_without_a_return_path_is_singular` | nœud orphelin relié seulement par une source de courant → `SingularMatrix`, circuit intact après échec |
| `conflicting_ideal_sources_are_singular` | deux sources idéales 5 V et 7 V sur la même borne → `SingularMatrix` (générateurs à consignes incompatibles) |
| `repeated_solves_are_bit_identical_and_read_only` | deux solves comparés par `==` **et** `to_bits`, circuit non muté (4 branches) |
| `node_cap_rejects_the_next_node` | 4096 nœuds acceptés, le suivant renvoie `TooManyNodes { requested: 4097, maximum: 4096 }` |

Total : **10 tests unitaires + 1 doc-test = 11**.

## 7. Validation

Exécutée dans `crates/` avec `CARGO_BUILD_JOBS=2` et
`CARGO_TARGET_DIR=/root/work/target/pgcore` :

```
cargo fmt -p powergrid-core                      ok
cargo fmt --all --check                          ok
cargo clippy -p powergrid-core --all-targets \
    -- -D warnings                               ok (aucun warning)
cargo test -p powergrid-core                     10 passed, 0 failed
                                                 + 1 doc-test passed
```

Puis sur le nœud, `CT_JOBS=4 tools/ct_test.sh pgcore powergrid-core` : mêmes
résultats, **10 tests unitaires + 1 doc-test verts**. Le rsync et la copie
isolée `/work/agents/pgcore` n'ont demandé aucune retouche.

## 8. Ce que `power_grid_world.rs` demande encore

Le fichier n'a pas été copié (consigne), mais son contenu a été relu pour cadrer
la suite. Il contient déjà, en Rust pur :

- `Terminal { position: [i32; 3], index: u32 }`, `WireId(u64)`,
  `ElementId(u64)`, `Wire`, `Element`, `ElementKind` ;
- `GridError` (snapshot non supporté, doublons d'id, même borne, ids suivants
  invalides, plafond 16 384 branches) et sa conversion depuis `CircuitError` ;
- `WorldGrid` en `BTreeMap` (ordre déterministe), ajout/suppression de fils et
  d'éléments, `set_element_kind` validé ;
- `WorldSnapshot` format 1 et `from_snapshot` transactionnel (tout le save est
  validé avant de rendre une grille) ;
- découverte d'îlots BFS (`remaining`/`terminals` en `BTreeSet`), un
  `Circuit::with_g_min(1.0e-8)` par îlot, puis `BranchReading { voltage, current,
  power }` par fil et par élément ;
- cinq tests (boucle de fils, découpage en deux îlots, aller-retour de snapshot,
  snapshot corrompu, mise à jour de valeur).

Ce qui reste à faire pour l'extraire :

1. réécrire les imports `crate::power_grid::…` en `powergrid_core::…` ;
2. choisir l'emplacement : `powergrid-core/src/world.rs` (feature ou module
   public) ou crate séparée `powergrid-world` — je recommande le module
   `world` dans le même crate, l'adaptateur n'ayant aucune dépendance externe ;
3. décider de la sérialisation : le snapshot actuel est un type Rust, pas du
   NBT ; l'encodage NBT reste la responsabilité de `mods/powergrid` ;
4. ajouter le test de non-régression « le monde ne dépend pas du cœur pour ses
   ids » si le module devient public.

## 9. Prochaine étape vers `mods/powergrid`

Le P0 actuel stocke `network_id`, `node_id`, `voltage`, `resistance`,
`connections` et `name` dans le NBT du connecteur, sans topologie ni solveur. Le
raccordement se fait en quatre incréments, sans toucher au P0 dans ce
workstream :

1. **Extraire la couche monde** (`WorldGrid`) comme ci-dessus, avec
   `Terminal::new([x, y, z], 0)` pour un connecteur à une borne.
2. **Registre serveur** dans `mods/powergrid` : sur tick de block entity,
   construire la grille à partir des connecteurs chargés (les `connections` du
   NBT fournissent les paires de bornes), résoudre, puis publier les
   `BranchReading` par `block_entity_update_tag` — le champ `voltage` du NBT
   devient une lecture, pas une saisie.
3. **Premier jalon observable** : deux connecteurs + une résistance →
   `/powergrid info` affiche la tension de chaque borne et le courant de chaque
   fil ; une erreur du solveur est renvoyée verbatim, jamais remplacée par 0 V.
4. **Ensuite seulement** : voltmètre/ampèremètre, puis adaptateur générateur
   (`add_generator`, déjà testé) et moteur électrique.

Tant que 1 et 2 ne sont pas faits, le P0 reste ce qu'il est : un connecteur de
données persistant, sans électricité.

## 10. Limites honnêtes

- Aucun test en jeu : la crate ne connaît ni bloc, ni chunk, ni client. Le
  nombre de tests ne prouve pas un comportement de monde.
- `power_grid_world.rs` **est maintenant extrait** dans `src/world.rs` (5 tests
  supplémentaires, 15 + 1 doctest au total). L'adaptateur ne dépend que de
  `std` ; les identités de bornes, fils durables, découverte d'îlots et
  snapshots sont dans la crate.
- Les deux retouches clippy changent la forme du code d'élimination, pas son
  résultat ; la preuve est le test bit-identique, pas une revue ligne à ligne de
  la source.
- `crates/README.md` (table « vehicle engine cores ») et le total de
  `reports/workstreams/README.md` n'ont pas été mis à jour : hors périmètre de
  cette mission, à faire lors de la passe documentaire (+16 tests → 279).

## 11. Adaptateur monde (mise à jour)

`upstream/create-horizon/mixins/create/engine/src/core/power_grid_world.rs`
a été copié dans `crates/powergrid-core/src/world.rs` avec les imports
`crate::BranchId` / `Circuit` / `CircuitError` / `NodeId`. Le module expose
`Terminal`, `WireId`, `ElementId`, `Wire`, `ElementKind`, `WorldSnapshot`,
`WorldGrid`, `WorldSolution`, `MAX_WORLD_BRANCHES` et `REFERENCE_G_MIN`.
Les cinq tests d'origine passent, plus les dix du solveur et le doctest.

Prochaine étape : le registre serveur dans `mods/powergrid` (connecteur P0 →
`WorldGrid` → commande `/powergrid solve`). Aucun test en jeu à ce stade.
