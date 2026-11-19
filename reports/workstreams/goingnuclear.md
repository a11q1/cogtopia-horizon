# Workstream Going Nuclear — contrôleur persistant (P0), cinétique six-groupes (P1), étage thermique/vapeur (P2)

Dates : 2026-11-19 (P0, P1 et P2)
Nœud de build : Proxmox CT 152 `cogtopia-horizon-agents` (`root@10.10.10.60`)
Projets : `/work/goingnuclear-p0` (P0), `/work/goingnuclear-p1` (P1), `/work/goingnuclear-p2` (P2)
Statut : **P0, P1 et P2 livrés et validés au niveau SDK/paquet. Le P2 ajoute un
étage thermique/vapeur dans le même block entity. Aucun fluide réel, aucune
turbine, aucun rayonnement, aucun multibloc, aucune entité, aucun rendu.**

## Partie I — P0 (livré, conservé)

### I.1 Résumé

`mods/goingnuclear` n'est plus un dossier de conception : c'est un projet natif
Horizon qui compile, se packe et passe `cargo horizon-mod check` sur le build
épinglé `0b14f8a`. Le P0 contient :

- le bloc data `goingnuclear:reactor_controller` et son block entity natif ;
- un NBT versionné, borné et validé, sauvegardé avec le chunk ;
- une initialisation au premier tick et une publication client des données ;
- une commande serveur `/goingnuclear info|set` avec refus explicites ;
- douze tests unitaires, dont quatre via `mod_api::testing::FakeHost`.

Le P0 ne contient **pas** de cinétique à six groupes, de rayonnement, de cycle
du combustible, de multibloc, de canaux, de barres de contrôle physiques, de
turbine, d'entité ni de rendu. Le cœur numérique six-groupes existait déjà dans
`upstream/create-horizon/mixins/create/engine/src/core/going_nuclear.rs`, mais
il n'était ni une dépendance du mod ni appelé par le P0.

### I.2 Build et SDK exacts

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| SDK | `.horizon/sdk/api/crates/horizon-mod-api` (source extraite, jamais dans le Vault) |
| Toolchain Rust du SDK | 1.99.1 |
| Toolchain du nœud | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK a été copié depuis `/work/sdk-spike/sable-spike/.horizon/sdk` vers
`/work/goingnuclear-p0/.horizon/sdk` uniquement pour le build. Le Vault ne
contient ni `.horizon`, ni `target`, ni `.hmod`.

### I.3 Arborescence P0

```
mods/goingnuclear/
├── horizon-mod.toml
├── Cargo.toml
├── src/lib.rs
├── data/goingnuclear/horizon/block/reactor_controller.json
├── assets/goingnuclear/blockstates/reactor_controller.json
├── assets/goingnuclear/models/block/reactor_controller.json
├── assets/goingnuclear/models/item/reactor_controller.json
├── assets/goingnuclear/lang/en_us.json
├── README.md
└── .gitignore
```

Le manifeste porte `id = "goingnuclear"`, `side = "both"`,
`capabilities = ["registries"]` et le bloc `[native]` épinglé. `namespaces`
n'est pas listé : avec `id = "goingnuclear"`, l'outil refuse la répétition
(`namespace goingnuclear is listed twice`). Le namespace effectif reste
`goingnuclear` via l'id.

Le bloc copie `minecraft:iron_block` et réutilise
`minecraft:block/iron_block` : aucune texture propre, donc aucun asset à
licencier. Le type natif est déclaré dans `Hooks::register` :

```rust
let kind = r
    .block_entity_type("reactor_controller")
    .blocks(&["goingnuclear:reactor_controller"])
    .build();
r.block_entity_part(&kind, ReactorPart)
```

### I.4 NBT v1 du P0

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | exactement `1` |
| `reactor_id` | `Long` | `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | fini, `0.0..=1_000_000.0` |
| `fuel` | `Double` | fini, `0.0..=1.0` |
| `control_rod` | `Double` | fini, `0.0..=1.0` (`0` retirées, `1` insérées) |
| `temperature` | `Double` | fini, `0.0..=5_000.0` (degrés Celsius) |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max, vide par défaut |

Le décodage est défensif : aucun indexage avant vérification de la longueur,
aucun `unwrap` sur une valeur du monde, aucun cast non contrôlé. `NaN`, `+inf`,
`-inf`, une valeur hors bornes, une version inconnue, un mode inconnu, un nom
trop long ou un type NBT incorrect produisent un `Err(String)` lisible. Le zéro
négatif est normalisé en zéro positif.

Cycle de vie P0 : le moteur crée le block entity avec un compound vide ; au
premier tick, `block_entity_tick` écrit un marqueur (id FNV-1a de la position,
flux `0.0`, combustible `1.0`, barres `1.0`, température `20.0`, mode `SIMPLE`,
nom vide) et répond `Changed`. Aux ticks suivants, le payload est seulement lu
et validé ; la réponse est `Unchanged`, ce qui évite de salir le chunk. Un NBT
invalide est laissé intact. `block_entity_update_tag` publie le payload
canonique aux clients à l'envoi du chunk ou au changement de bloc.

### I.5 Commande P0

| Usage | Niveau | Comportement |
| --- | --- | --- |
| `/goingnuclear info` | 0 | Affiche le NBT sous les pieds du joueur |
| `/goingnuclear info <x> <y> <z>` | 0 | Affiche le NBT aux coordonnées, dimension d'exécution |
| `/goingnuclear set <flux> <fuel> <rod> <temp> [mode]` | 2 | Écrit les valeurs sur le contrôleur sous les pieds |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)`. Sans coordonnées,
`info` exige une source joueur. `set` valide les quatre nombres et le mode
**avant** toute écriture, puis remplace le payload via
`BlockEntityRef::replace_data`. Refus explicites pour un block entity absent ou
étranger, un NBT absent/invalide, une valeur non finie ou hors bornes, un mode
inconnu, un argument manquant, des coordonnées hors bornes et une source
console/command block.

### I.6 Tests P0

`cargo test` : **12 tests, 0 échec**.

| Test | Ce qu'il couvre |
| --- | --- |
| `nbt_round_trip_keeps_every_field` | encode/décode les huit champs, `reactor_id = u64::MAX` inclus |
| `non_finite_and_out_of_range_values_are_refused` | NaN, ±inf, bornes flux/fuel/rod/temp, mode inconnu, nom trop long, version future, compound vide |
| `negative_zero_is_normalised_and_marker_ids_are_stable` | normalisation `-0.0`, stabilité et non-nullité du marqueur de position |
| `first_tick_initialises_the_payload_and_later_ticks_do_not_dirty_it` | `Changed` au premier tick, marqueur exact, `Unchanged` et NBT identique ensuite (P1 l'a renommé et adapté) |
| `invalid_nbt_survives_a_tick_untouched` | NBT invalide non réparé, non modifié, réponse `Unchanged` |
| `update_tag_publishes_the_canonical_payload` | payload canonique publié, champ étranger retiré, `None` si invalide |
| `set_arguments_update_values_and_keep_or_replace_the_mode` | quatre valeurs, mode conservé ou remplacé (`chaos` accepté) |
| `set_refuses_non_finite_out_of_range_missing_and_unknown_values` | refus NaN, fuel `1.5`, temp hors bornes, argument manquant, mode `turbo` |
| `command_usages_are_registered_with_the_documented_levels` | quatre usages, niveaux 0 et 2 exacts |
| `explicit_coordinates_are_all_or_nothing` | `info` sans coordonnées, coordonnées partielles, complètes, hors bornes |
| `console_set_is_refused_without_touching_a_block_entity` | source console refusée via `FakeHost`, feedback attendu |
| `a_foreign_block_entity_is_refused_by_type` | block entity étranger refusé via `FakeHost`, feedback attendu |

### I.7 Validation P0

`cargo horizon-mod check` : passes hôte et `wasm32-unknown-unknown` vertes,
215 items de l'API, quatre constructions champ par champ signalées
(`BlockEntityTickEvent`, `BlockEntityUpdateTagEvent`, `RegisterCommandsEvent`,
`RunModCommandEvent`). `cargo horizon-mod build` produit
`./target/horizon-mod/goingnuclear.hmod`. Le paquet P0 faisait **23 887
octets**, SHA-256
`5f2c656b532901a5047d3230432137c9d124b4ac951eb22162fdae1eb447cf37`,
11 fichiers, 87 725 octets décompressés.

### I.8 Limites P0 (historiques)

Pas de cinétique, de rayonnement, de cycle du combustible, de multibloc, de
canaux, de barres physiques, de turbine, d'interface, de rendu, de sons ni
d'alarmes. Pas de validation en jeu sur CT 152 (ni client Horizon ni
`horizon-launcher`). `reactor_id` est un marqueur local dérivé des coordonnées
seules, pas un lien de multibloc. Aucun `.horizon`/`target`/`.hmod` dans le
Vault.

## Partie II — P1 (livré)

### II.1 Résumé

Le P1 branche la cinétique ponctuelle à six groupes dans le block entity du P0.
`mods/goingnuclear` contient maintenant :

- `src/kinetics.rs` : le cœur six-groupes (constantes `BETA`, `LAMBDA`, temps de
  génération `2.0e-5 s`, intégration exponentielle d'origine, sous-pas fixes de
  20 ms), l'état combustible/barres/température/temps/mode et les trois jeux de
  paramètres documentés ;
- un `block_entity_tick` qui décode le NBT, avance de 2 ou 3 sous-pas pour le
  tick serveur de 50 ms, réécrit le NBT v2 et répond `Changed` ;
- un NBT v2 (`precursors`, `time` ajoutés, `neutron_flux` conservé) avec
  migration v1 → v2 sans perte ;
- `/goingnuclear info|set|step`, `step` borné à `1..=200` ticks ;
- **27 tests** : les 12 tests P0 conservés et adaptés, plus 15 tests P1.

Le P1 ne contient **toujours pas** de vapeur, de rayonnement, de multibloc,
d'entité, de rendu, de turbine, de cycle du combustible détaillé ni de
protection automatique.

### II.2 Modèle physique

Le cœur reprend exactement les constantes et l'ordre d'intégration de
`upstream/create-horizon/mixins/create/engine/src/core/going_nuclear.rs` :

| Constante | Valeur |
| --- | --- |
| Groupes retardés | 6 |
| `BETA` | `[2.15e-4, 1.424e-3, 1.274e-3, 2.568e-3, 7.48e-4, 2.73e-4]` |
| `LAMBDA` (s⁻¹) | `[0.0124, 0.0305, 0.111, 0.301, 1.14, 3.01]` |
| Temps de génération | `2.0e-5 s` |
| Sous-pas | `0.02 s` |
| Tick serveur | `0.05 s` → 2 ou 3 sous-pas (2,5 en moyenne) |

L'état persisté est `neutron_flux`, `precursors[6]`, `fuel`, `control_rod`
(`0..=1`), `temperature`, `time` et `mode` (`SIMPLE`/`REALISTIC`/`CHAOS`).
Chaque sous-pas applique :

```text
a  = beta / generation_time * (rho_dollars - 1)
q  = beta / generation_time * (somme(precursors) + source)
n1 = level + (n - level) * exp(a * h),   level = -q / a
Cg = Cg * exp(-lambda_g * h) + fraction_g * mean * (1 - exp(-lambda_g * h))
```

La réactivité est en dollars :

```text
rho_dollars = base + fuel_worth * fuel
            - rod_worth * control_rod
            + temperature_coefficient * max(0, temperature - 20)
```

Insérer les barres (`control_rod` de `0` vers `1`) retire toujours de la
réactivité. La base est négative : sans combustible, le réacteur est
sous-critique même barres retirées. La source de démarrage n'est appliquée que
s'il reste du combustible, donc un réacteur vide décroît au lieu de rester à un
plancher entretenu par la source. Le combustible brûle proportionnellement au
flux ; la température suit le flux avec un chauffage linéaire et un
refroidissement de Newton vers `20 °C`. Toutes les valeurs sont `f64`, finies et
bornées ; un intermédiaire non fini est ramené dans la plage, sans panic.

### II.3 Jeux de paramètres

| Paramètre | `SIMPLE` | `REALISTIC` | `CHAOS` |
| --- | ---: | ---: | ---: |
| Réactivité de base ($) | -0,10 | -0,20 | -0,50 |
| Gain combustible plein ($) | +0,20 | +0,40 | +1,00 |
| Retrait barres insérées ($) | 1,00 | 2,00 | 3,00 |
| Coefficient température ($/K) | 0 | -5e-5 | 0 |
| Source de démarrage (flux) | 1e-7 | 1e-7 | 1e-6 |
| Chauffage (K/s par unité de flux) | 0,05 | 0,05 | 0,20 |
| Refroidissement (s⁻¹) | 0,10 | 0,08 | 0,02 |
| Combustion (fraction/s par unité de flux) | 1e-7 | 2e-7 | 1e-6 |
| Plafond de flux | 10 000 | 100 000 | 1 000 000 |

`SIMPLE` : combustible plein et barres retirées donnent `+0,10 $`, barres
insérées `-0,90 $`, sans retour thermique. `REALISTIC` double les gains et
ajoute un retour thermique négatif. `CHAOS` donne `+0,50 $` au départ,
refroidit faiblement et brûle vite. Aucun jeu n'utilise de hasard : « chaos »
est une amplification déterministe des paramètres, pas une perturbation
aléatoire.

Le flux est une puissance normalisée d'affichage (`0..=1 000 000`), pas une
prétention en neutrons/cm²/s. La température est en degrés Celsius, le temps en
secondes simulées. Un flux stocké au-dessus du plafond du mode est ramené à ce
plafond au premier sous-pas ; la borne globale du NBT reste `0..=1 000 000`.

Comportement mesuré sur le code réel (pas seulement les seuils de test) :

| Scénario | `SIMPLE` | `REALISTIC` | `CHAOS` |
| --- | ---: | ---: | ---: |
| Barres insérées, flux initial 1 000, 1 000 ticks (50 s) | flux 89,5 ; temp 77,2 | flux 41,7 ; temp 57,0 | flux 29,1 ; temp 426,6 |
| Barres retirées, flux initial 100, 100 ticks (5 s) | flux 124,3 ; temp 43,4 | flux 160,9 ; temp 50,0 | flux 604,1 ; temp 388,4 |
| Combustible nul, flux initial 1 000, 1 000 ticks (50 s) | flux 578,7 ; temp 328,0 | flux 363,8 ; temp 279,7 | flux 168,0 ; temp 1 756,9 |
| 10 000 sous-pas, barres à 0,3 | flux 5,55 ; temp 23,0 ; fuel 0,994 | flux 0,77 ; temp 20,6 ; fuel 0,994 | flux 0,67 ; temp 35,7 ; fuel 0,969 |

La décroissance sous-critique est lente à cause des groupes retardés à longue
période : elle ne met pas le flux à zéro instantanément, ce qui est le
comportement attendu du modèle six-groupes.

### II.4 NBT v2 et migration

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | `2` ; `1` accepté et migré |
| `reactor_id` | `Long` | `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | fini, `0.0..=1_000_000.0` |
| `precursors` | `List` de 6 `Double` | chaque valeur finie, `0.0..=1_000_000.0` |
| `fuel` | `Double` | fini, `0.0..=1.0` |
| `control_rod` | `Double` | fini, `0.0..=1.0` |
| `temperature` | `Double` | fini, `0.0..=5_000.0` |
| `time` | `Double` | fini, `0.0..=1.0e12` |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max |

`neutron_flux` est le champ de flux du P0, conservé tel quel pour une migration
sans perte. Le P1 ajoute `precursors` et `time`.

La migration v1 → v2 est faite au décodage : les précurseurs sont initialisés à
l'équilibre du flux stocké, `time = 0.0`, et `name`, `reactor_id`, flux,
combustible, barres, température et mode sont conservés à l'identique. Le tick
suivant écrit la version 2. Un payload v2 avec une liste de précurseurs de
mauvaise longueur, un élément non `Double`, une valeur négative ou trop grande,
un `time` absent/non fini/négatif/trop grand est refusé avec un message exact.

### II.5 Tick et publication

`block_entity_ticks` demande le tick. `block_entity_tick` :

1. si le compound est vide (placement), écrit le marqueur v2 et répond
   `Changed` ; le tick de placement n'avance pas encore la cinétique ;
2. sinon décode le payload (v1 accepté), avance de 2 ou 3 sous-pas de 20 ms,
   réencode en v2 et répond `Changed` ;
3. si le payload est invalide, le laisse intact et répond `Unchanged`.

`block_entity_update_tag` décode le payload et renvoie sa forme canonique v2 aux
clients à l'envoi du chunk ou au changement de bloc. Le client la stocke dans sa
copie de `nbt` ; rien ne la dessine. Le moteur n'appelle pas ce hook à chaque
tick : un client ne voit pas la progression tick par tick, seule la valeur au
moment de l'envoi du chunk ou du changement de bloc. C'est une limite du hook,
pas un renderer manquant.

Le chunk est sali à chaque tick parce que `time` change ; c'est le coût de la
persistance d'une simulation continue. L'API n'offre pas de drapeau « sale »
séparé pour un payload qui change à chaque tick.

### II.6 Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/goingnuclear info` | 0 | Affiche l'état sous les pieds du joueur |
| `/goingnuclear info <x> <y> <z>` | 0 | Affiche l'état aux coordonnées, dimension d'exécution |
| `/goingnuclear set <flux> <fuel> <rod> <temp> [mode]` | 2 | Écrit les valeurs sur le contrôleur sous les pieds |
| `/goingnuclear step <ticks>` | 2 | Avance de `ticks` ticks serveur, `1..=200` |

`info` imprime `mode`, `flux`, `rod`, `fuel`, `temp`, `time` et, pour le
diagnostic, les six précurseurs :

```
reactor at 10 63 5: mode=SIMPLE flux=321.500 rod=0.250 fuel=0.500000 temp=450.00 time=12.34s precursors=[...]
```

`set` valide les quatre nombres et le mode avant toute écriture. Un mode omis
conserve le mode stocké ; le mode est accepté en majuscules ou minuscules puis
canonisé. Changer le flux réinitialise les précurseurs à l'équilibre du nouveau
flux ; réécrire le même flux (par exemple pour changer seulement le mode)
conserve les précurseurs et le temps. `time`, `reactor_id` et `name` sont
toujours conservés.

`step` est un outil de laboratoire : `step 200` avance de 10 secondes simulées
(500 sous-pas) et réécrit une seule fois le payload. Les valeurs hors `1..=200`
sont refusées avant tout accès au block entity, pas silencieusement ramenées
dans la plage. Le compteur interne `advance_substeps` borne en plus un appel
manuel à 1 000 000 de sous-pas.

### II.7 Tests

`cargo test` : **27 tests, 0 échec** (12 tests P0 conservés et adaptés au NBT
v2, 15 tests P1).

Tests de physique (`src/kinetics.rs`) :

| Test | Ce qu'il couvre |
| --- | --- |
| `zero_fuel_decays_flux_without_nan` | combustible nul, 10 000 sous-pas : flux décroît, précurseurs/température finis, pas de NaN |
| `fully_inserted_rods_are_subcritical_and_decay` | barres insérées, 1 000 sous-pas : flux sous-critique en décroissance |
| `withdrawn_rods_and_fuel_raise_flux_and_temperature_within_bounds` | barres retirées + combustible : flux et température montent, restent sous les plafonds, le combustible baisse |
| `twenty_millisecond_substeps_are_deterministic` | deux états identiques + 73 ticks → `state_json` identique bit à bit |
| `advance_tick_uses_two_or_three_substeps_per_fifty_ms` | 100 ticks → 250 sous-pas, motif 2/3, temps 5 s |
| `ten_thousand_substeps_stay_finite` | 10 000 sous-pas dans les trois modes : tout reste fini et borné |
| `mode_switch_keeps_the_state` | `set_mode` change seulement le mode, aucun état réinitialisé |
| `equilibrium_precursors_are_non_negative_and_bounded` | précurseurs d'équilibre non négatifs, somme = flux, entrées NaN/négatives ramenées à zéro |

Tests du block entity/API (`src/lib.rs`) :

| Test | Ce qu'il couvre |
| --- | --- |
| `nbt_round_trip_keeps_every_field` | encode/décode les dix champs v2, `reactor_id = u64::MAX`, SNBT |
| `non_finite_and_out_of_range_values_are_refused` | NaN, ±inf, bornes flux/fuel/rod/temp/time, mode inconnu, nom trop long, version future, compound vide |
| `negative_zero_is_normalised_and_marker_ids_are_stable` | normalisation `-0.0` pour le flux et le temps, stabilité du marqueur |
| `first_tick_initialises_the_payload_and_later_ticks_advance_it` | marqueur v2 au premier tick, temps 0,05 s au tick suivant, NBT modifié |
| `invalid_nbt_survives_a_tick_untouched` | NBT invalide non réparé, non modifié, réponse `Unchanged` |
| `update_tag_publishes_the_canonical_payload` | payload canonique publié, champ étranger retiré, `None` si invalide |
| `set_arguments_update_values_and_keep_or_replace_the_mode` | quatre valeurs, mode conservé/remplacé, précurseurs réinitialisés au nouveau flux |
| `set_refuses_non_finite_out_of_range_missing_and_unknown_values` | refus NaN, fuel `1.5`, temp hors bornes, argument manquant, mode `turbo` |
| `command_usages_are_registered_with_the_documented_levels` | cinq usages, `info` niveau 0, `set`/`step` niveau 2 |
| `explicit_coordinates_are_all_or_nothing` | `info` sans coordonnées, partielles, complètes, hors bornes |
| `console_set_is_refused_without_touching_a_block_entity` | source console refusée via `FakeHost` |
| `a_foreign_block_entity_is_refused_by_type` | block entity étranger refusé via `FakeHost` |
| `nbt_v1_migrates_to_v2_without_losing_fields` | v1 → v2 : id, nom, flux, fuel, rod, temp, mode conservés ; précurseurs à l'équilibre ; temps 0 |
| `nbt_v2_round_trip_keeps_precursors_and_time` | précurseurs et temps conservés bit à bit |
| `invalid_v2_precursors_and_time_are_refused` | liste de 5/7, élément `Int`, précurseur négatif/trop grand, champs manquants |
| `step_command_refuses_out_of_range_and_accepts_the_limits` | `1` et `200` acceptés ; `0`, `-1`, `201`, `i32::MAX`, `i32::MIN`, manquant, mauvais type refusés |
| `console_step_is_refused_without_touching_a_block_entity` | source console refusée via `FakeHost` |
| `tick_advances_the_kinetics_and_publishes_v2` | un tick avance le flux/temps, écrit la version 2, publie le même payload |
| `set_with_same_flux_keeps_precursors_and_time` | même flux + changement de mode : précurseurs et temps conservés ; nouveau flux : précurseurs réinitialisés |

Le `FakeHost` du SDK ne fournit pas de stockage NBT de block entity
(`block_entity_data`/`replace_data`), donc le chemin succès de `set`/`step` et
la lecture de `info` ne sont pas couverts par un faux monde. Le codec, le tick,
la publication et les refus sont testés ; `replace_data` réel ne l'est qu'au
niveau API. C'est une limite du double de test, pas du mod.

### II.8 Validation

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/goingnuclear-p1`, SDK copié depuis `/work/goingnuclear-p0/.horizon/sdk`
(jamais poussé dans le Vault).

#### `cargo horizon-mod check`

```
    Checking mod-goingnuclear v0.2.0 (/work/goingnuclear-p1)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.04s
    Checking mod-goingnuclear v0.2.0 (/work/goingnuclear-p1)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.04s
Going Nuclear uses 218 items of the API (2 Part kinds, 1 capability, 50 fields or variants, 2 functions, 8 hooks, 13 hook arguments, 2 macros, 67 methods, 16 traits, 57 types). Made for 0b14f8a.
`BlockEntityTickEvent`: built field by field (src/lib.rs:932). A new field in a later game build will break this line.
`BlockEntityUpdateTagEvent`: built field by field (src/lib.rs:985). A new field in a later game build will break this line.
`RegisterCommandsEvent`: built field by field (src/lib.rs:1097). A new field in a later game build will break this line.
`RunModCommandEvent`: built field by field (src/lib.rs:1167). A new field in a later game build will break this line.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. L'outil signale quatre
constructions champ par champ dans les tests (`BlockEntityTickEvent`,
`BlockEntityUpdateTagEvent`, `RegisterCommandsEvent`, `RunModCommandEvent`) :
une addition de champ dans un futur build cassera ces lignes, comportement
attendu et documenté. Le P0 en signalait également quatre ; les numéros de ligne
ont changé avec l'ajout de `kinetics.rs`. `cargo fmt --check` et
`cargo clippy --all-targets -- -D warnings` sont propres.

#### `cargo test`

```
running 27 tests
...
test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

#### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/goingnuclear.hmod
```

#### `cargo horizon-mod check target/horizon-mod/goingnuclear.hmod`

```
goingnuclear 0.2.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  36519 bytes, SHA-256 ae1822d9d86700eaf6dbd9f3c41b1b89c4c21af521b4f4edb073f0a9ffef41d0, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

#### Paquet

- Taille : **36 519 octets**.
- SHA-256 : **`ae1822d9d86700eaf6dbd9f3c41b1b89c4c21af521b4f4edb073f0a9ffef41d0`**.
- Contenu : `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
  `src/lib.rs`, `src/kinetics.rs`, les quatre fichiers `assets/`, le fichier
  `data/`, `uses.json` — **12 fichiers, 135 932 octets décompressés**.

`README.md` est embarqué dans le paquet : le digest ci-dessus est donc celui du
paquet construit avec le README final. Le README renvoie au présent rapport au
lieu d'inscrire son propre SHA (référence circulaire).

### II.9 Ce qui reste bloqué

| Besoin | État dans ce P1 | Conséquence |
| --- | --- | --- |
| Cinétique ponctuelle six-groupes | **livrée** | flux, précurseurs, température, barres et combustible évoluent |
| Vapeur, pression, débit, turbine | absent | aucune énergie produite ou déplacée |
| Rayonnement, doses, dangers | absent | aucun effet sur les entités ou le terrain |
| Cycle du combustible, épuisement, rechargement | partiel | `fuel` brûle, mais pas de burnup, xénon, bore ni rechargement |
| Multibloc, canaux, barres physiques | absent | un seul contrôleur ponctuel, pas de structure |
| Interface, rendu, sons, alarmes | absent | le client reçoit le NBT, rien ne le dessine |
| Synchronisation client tick par tick | absente | `block_entity_update_tag` n'est appelé qu'à l'envoi du chunk ou au changement de bloc |
| Validation en jeu | impossible sur CT 152 | pas de client Horizon ni de `horizon-launcher` |
| Résolution des ids de contenu à la construction | non prouvée | `minecraft:iron_block` est valide, mais `check` ne le résout pas (gap #5) |
| Onglet créatif | absent | l'item s'obtient par `/give`, le bloc par `/setblock` |

Le P1 ne compense pas ces manques par des paquets maison, des commandes
détournées ou un rendu parallèle. Il s'arrête à la brique réellement supportée :
un contrôleur de données persistant qui exécute une cinétique ponctuelle.

### II.10 Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/goingnuclear`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès avec `FakeHost`** : le double ne stocke pas de
  NBT de block entity. Le codec, le tick, la publication et les refus sont
  testés ; `replace_data` ne l'est qu'au niveau API.
- **Pas de synchronisation client tick par tick** : voir II.5.
- **Chunk sali chaque tick** : voir II.5.
- **Décroissance lente** : les groupes retardés à longue période gardent un flux
  non nul longtemps après un arrêt ; c'est le modèle six-groupes, pas un bug.
- **`reactor_id` local** : dérivé des coordonnées seules, pas de la dimension ;
  ce n'est pas un identifiant global ni un lien de multibloc.
- **Modèle ponctuel** : un seul point de cinétique, pas de cinétique spatiale,
  de xénon, de bore, de vapeur ni de rayonnement.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

### II.11 Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p1
# copier source + assets + data + README dans /work/goingnuclear-p1
cd /work/goingnuclear-p1
# réutiliser .horizon/sdk du spike 0b14f8a, ou laisser check le télécharger
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Le premier `cargo horizon-mod check` sans SDK local demande un accès réseau au
canal Nightly. Le build est refait contre le commit épinglé dans
`horizon-mod.toml`, pas contre le Nightly courant.

## Partie III — P2 (livré)

### III.1 Résumé

Le P2 étend le contrôleur P1 avec un étage thermique/vapeur **dans le même
block entity**, sans nouveau bloc, sans capability fluide, sans rayonnement et
sans rendu. `mods/goingnuclear` contient maintenant :

- `src/thermal.rs` : température, vapeur, pression, coolant, puissance
  thermique et efficacité, avec les constantes, les équations et les tests ;
- un `Kinetics::substep` qui exécute la neutronique puis `Thermal::step` avec le
  nouveau flux et le combustible restant, toujours en sous-pas fixes de 20 ms ;
- un NBT v3 (`steam`, `pressure`, `coolant`, `heat_rate`, `efficiency` ajoutés)
  avec migration v2 → v3 et v1 → v3 sans perte ;
- `/goingnuclear coolant <0..1>` et `/goingnuclear vent <amount>` en plus de
  `info`, `set` et `step` ;
- **39 tests** : les 27 tests P0/P1 conservés et adaptés, plus 12 tests P2.

Le P2 ne contient **toujours pas** de fluide réel, de tuyau, de réservoir, de
turbine, de rotation, d'énergie, de rayonnement, de multibloc, d'entité, de
rendu ni de cycle du combustible détaillé.

### III.2 Modèle thermique et vapeur

L'étage tourne après la neutronique dans chaque sous-pas de 20 ms. La puissance
utilise le flux **et** le combustible : un cœur vide ou sans flux ne chauffe
pas. Toutes les constantes sont dans `src/thermal.rs`.

| Constante | Valeur |
| --- | ---: |
| Puissance thermique | `10 W` par unité de flux à combustible plein |
| Masse thermique | `500 J/K` |
| Conductance de base | `2 W/K` |
| Conductance à `coolant = 1` | `90 W/K` |
| Conductance à `control_rod = 1` | `6 W/K` |
| Ébullition | `100 °C` |
| Température nominale | `300 °C` |
| Zéro d'efficacité thermique | `900 °C` |
| Chaleur latente | `25 000 J/kg` |
| Condensation vapeur | `2 %/s` |
| Pression par kg à 100 °C | `0,6 bar` |
| Seuil de soupape | `60 bar` |
| Décharge | `5 /s` de l'excédent |
| Pression d'efficacité max | `60 bar` |
| Efficacité maximale | `0,35` |
| Bornes | vapeur `0..=10 000 kg`, pression `0..=300 bar`, chaleur `0..=1e9 W`, efficacité `0..=0,35` |

```text
heat_rate   = 10 * flux * fuel                              [W]
conductance = 2 + 90 * coolant + 6 * control_rod            [W/K]
dT/dt       = (heat_rate - conductance * (T - 20)) / 500    [K/s]

boiling     = clamp((T - 100) / (300 - 100), 0, 1)
production  = heat_rate / 25 000 * boiling                  [kg/s]
condensation= 0.02 * steam                                  [kg/s]
steam      += (production - condensation) * h

pressure_raw = 0.6 * steam * (T + 273.15) / 373.15          [bar]
```

Au-dessus de `60 bar`, la soupape retire la vapeur qui crée l'excédent à
`5 /s`, puis la pression est recalculée et bornée à `300 bar`. La vapeur
déchargée est retirée de l'état : ce n'est ni une turbine ni un bypass.

L'efficacité est une valeur de disponibilité thermique, pas une sortie
d'énergie :

```text
temp_factor     = 0 -> 1 entre 100 et 300 °C, puis 1 -> 0 entre 300 et 900 °C
pressure_factor = clamp(pressure / 60, 0, 1)
efficiency      = 0.35 * temp_factor * pressure_factor
```

La température est la même valeur que celle lue par la réactivité : le retour
thermique négatif de `REALISTIC` reste branché. Le couplage est séquentiel dans
le sous-pas (neutronique puis thermique), donc le retour a un retard d'un
sous-pas de 20 ms, négligeable et déterministe.

#### Points de fonctionnement

Étage thermique seul, entrées constantes, `SIMPLE`, flux `2 500`, combustible
`1`, barres `0,1` :

| Grandeur | `coolant = 1` | `coolant = 0,8` | `coolant = 0` |
| --- | ---: | ---: | ---: |
| Température d'équilibre | **289,98 °C** | 355,12 °C | 5 000 °C (plafond) |
| Vapeur d'équilibre | **47,49 kg** | 50,00 kg | ~7,28 kg (soupape) |
| Pression | 43,01 bar | 50,51 bar | ~61,7 bar (soupape) |
| Efficacité | 0,238 | 0,268 | 0 |

Contrôleur complet avec combustion, après 200 s (10 000 sous-pas), flux initial
`2 500`, barres `0,1`, `coolant = 1` : flux `2 265,96`, `fuel 0,9518`,
température `254,25 °C`, vapeur `36,38 kg`, pression `30,85 bar`, efficacité
`0,139`. Avec `coolant = 0` après 400 s : température `5 000 °C`, vapeur
`7,17 kg`, pression `60,78 bar`, efficacité `0`.

### III.3 NBT v3 et migrations

| Champ | Type NBT | Contrainte |
| --- | --- | --- |
| `version` | `Int` | `3` ; `1` et `2` acceptés et migrés |
| `reactor_id` | `Long` | `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | fini, `0.0..=1_000_000.0` |
| `precursors` | `List` de 6 `Double` | chaque valeur finie, `0.0..=1_000_000.0` |
| `fuel` | `Double` | fini, `0.0..=1.0` |
| `control_rod` | `Double` | fini, `0.0..=1.0` |
| `temperature` | `Double` | fini, `0.0..=5_000.0` |
| `steam` | `Double` | fini, `0.0..=10_000.0` kg |
| `pressure` | `Double` | fini, `0.0..=300.0` bar |
| `coolant` | `Double` | fini, `0.0..=1.0` |
| `heat_rate` | `Double` | fini, `0.0..=1.0e9` W |
| `efficiency` | `Double` | fini, `0.0..=0.35` |
| `time` | `Double` | fini, `0.0..=1.0e12` |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max |

Migration **v2 → v3** : `temperature` est conservée, `steam`, `pressure`,
`heat_rate` et `efficiency` valent `0`, `coolant` vaut `1` (valeur sûre), et
flux, précurseurs, combustible, barres, temps, mode, nom et `reactor_id` sont
conservés à l'identique. Migration **v1 → v3** : la même chaîne, avec en plus
les précurseurs semés à l'équilibre du flux stocké et `time = 0`. Le tick suivant
écrit la version 3.

Le décodage reste défensif : version inconnue, type NBT incorrect, champ
thermique manquant, valeur non finie ou hors bornes, mode inconnu, liste de
précurseurs de mauvaise longueur ou nom trop long produisent un `Err(String)`.
Aucun indexage avant vérification, aucun `unwrap`, aucun panic. Le zéro négatif
est normalisé.

### III.4 Tick et publication

`block_entity_tick` ne change pas de forme :

1. compound vide (placement) → marqueur v3 à `event.pos`, réponse `Changed` ;
2. payload valide → décodage (v1/v2 acceptés), `advance_tick` (2 ou 3 sous-pas
   de 20 ms), réencodage v3, réponse `Changed` ;
3. payload invalide → laissé intact, réponse `Unchanged`.

La différence P2 est à l'intérieur du sous-pas : la neutronique met à jour flux,
précurseurs et combustible, puis `Thermal::step` calcule la chaleur, la
température, la vapeur, la pression, la décharge et l'efficacité. Toutes les
écritures sont `f64` bornées ; un `NaN` intermédiaire est remplacé par la borne
basse, jamais propagé.

`block_entity_update_tag` publie toujours le payload canonique aux clients à
l'envoi du chunk ou au changement de bloc. Rien ne le dessine et il n'est pas
appelé à chaque tick (limite inchangée).

### III.5 Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/goingnuclear info` | 0 | Affiche l'état sous les pieds |
| `/goingnuclear info <x> <y> <z>` | 0 | Affiche l'état aux coordonnées |
| `/goingnuclear set <flux> <fuel> <rod> <temp> [mode]` | 2 | Écrit les valeurs |
| `/goingnuclear step <ticks>` | 2 | Avance de `1..=200` ticks |
| `/goingnuclear coolant <fraction>` | 2 | Règle le coolant, `0..=1` |
| `/goingnuclear vent <amount>` | 2 | Décharge jusqu'à `amount` kg, borné au stock |

`info` imprime désormais les huit valeurs demandées :

```
reactor at 10 63 5: mode=SIMPLE flux=321.500 rod=0.250 fuel=0.500000 temp=450.00 steam=12.500 pressure=3.25 coolant=0.500 efficiency=0.125 time=12.34s precursors=[...]
```

`set` conserve le coolant, la vapeur, la pression et l'efficacité ; il ne touche
que flux, combustible, barres, température et mode. Changer le flux resème les
précurseurs, réécrire le même flux les conserve.

`coolant` valide la fraction avant tout accès au block entity et refuse
`NaN`/`±inf` et tout valeur hors `0..=1`. `vent` valide la quantité (`0..=10 000`,
finie) puis borne la décharge réelle à la vapeur stockée : `vent 10000` sur un
contrôleur presque vide retire seulement ce qui reste, et la pression ne passe
jamais sous zéro. Les deux commandes exigent un joueur, comme `set` et `step`.

### III.6 Tests

`cargo test` : **39 tests, 0 échec** (27 tests P0/P1 conservés et adaptés,
12 tests P2).

Nouveaux tests P2 de `src/thermal.rs` :

| Test | Ce qu'il couvre |
| --- | --- |
| `zero_flux_cools_and_steam_decays_within_bounds` | flux nul : température revient à l'ambiant, vapeur décroît sous 0,1 kg, pression baisse et reste bornée |
| `high_flux_full_coolant_reaches_steady_temperature_and_steam` | flux 2 500, coolant 1 : `289,98 °C`, `47,49 kg`, `43,01 bar`, efficacité `0,238`, stable sur 2 000 sous-pas |
| `high_flux_without_coolant_rises_caps_pressure_and_drops_efficiency` | coolant 0 : température > 1 000 °C, pression tenue par la soupape, efficacité < 0,01 |
| `more_coolant_lowers_temperature_steam_and_efficiency` | coolant 0,8 → 1 : température, vapeur, pression et efficacité baissent |
| `vent_reduces_steam_and_pressure_without_going_negative` | décharge partielle puis totale, stock et pression à zéro, demande négative sans effet |
| `ten_thousand_substeps_without_coolant_stay_finite` | 10 000 sous-pas à flux max sans coolant : tout reste fini et borné |
| `thermal_steps_are_deterministic` | deux états identiques → mêmes bits pour température, vapeur, pression, efficacité |
| `validation_refuses_non_finite_and_out_of_range_values` | bornes vapeur/pression/coolant/chaleur/efficacité |

Nouveaux tests P2 de `src/lib.rs` :

| Test | Ce qu'il couvre |
| --- | --- |
| `nbt_v2_migrates_to_v3_with_safe_thermal_defaults` | v2 → v3 : flux, précurseurs, fuel, barres, temps, mode conservés ; thermique à zéro et coolant 1 |
| `coolant_and_vent_arguments_are_bounded` | `coolant` 0/1 acceptés, NaN/inf/-0,1/1,1 refusés ; `vent` 0/10 000 acceptés, NaN/-inf/-1/>10 000 refusés |
| `console_coolant_and_vent_are_refused` | source console refusée pour les deux commandes via `FakeHost` |
| `ten_thousand_substeps_on_the_controller_stay_finite` | contrôleur complet à flux max et coolant 0 : état fini, borné, réencodable |

Les tests P1 restent, adaptés au NBT v3 (`nbt_v1_migrates_to_v3_through_the_chain`,
`nbt_v3_round_trip_keeps_precursors_time_and_thermal_fields`,
`invalid_precursors_time_and_thermal_fields_are_refused`,
`tick_advances_kinetics_and_thermal_and_publishes_v3`). Le test de déterminisme
P1 utilise désormais un point qui produit de la vapeur et compare aussi les
champs thermiques via `state_json`.

Le `FakeHost` ne stocke toujours pas de NBT de block entity : le chemin succès
de `set`/`step`/`coolant`/`vent` et la lecture de `info` ne sont pas couverts
par un faux monde. Le codec, le tick, la publication et les refus le sont.

### III.7 Validation

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/goingnuclear-p2`, SDK repris de `/work/goingnuclear-p1` (jamais poussé
dans le Vault).

#### `cargo horizon-mod check`

```
    Checking mod-goingnuclear v0.3.0 (/work/goingnuclear-p2)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.11s
    Checking mod-goingnuclear v0.3.0 (/work/goingnuclear-p2)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.11s
Going Nuclear uses 218 items of the API (2 Part kinds, 1 capability, 50 fields or variants, 2 functions, 8 hooks, 13 hook arguments, 2 macros, 67 methods, 16 traits, 57 types). Made for 0b14f8a.
`BlockEntityTickEvent`: built field by field (src/lib.rs:1182). A new field in a later game build will break this line.
`BlockEntityUpdateTagEvent`: built field by field (src/lib.rs:1235). A new field in a later game build will break this line.
`RegisterCommandsEvent`: built field by field (src/lib.rs:1348). A new field in a later game build will break this line.
`RunModCommandEvent`: built field by field (src/lib.rs:1424). A new field in a later game build will break this line.
```

Les passes hôte et `wasm32-unknown-unknown` sont vertes. Les quatre
constructions champ par champ sont dans les tests ; une addition de champ dans
un futur build cassera ces lignes, comportement attendu et documenté.
`cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` sont propres.

#### `cargo test`

```
running 39 tests
...
test result: ok. 39 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

#### `cargo horizon-mod build`

```
SDK 0b14f8a (build 0b14f8acfd97fa2c750e42795249dcc981178ca4) in ./.horizon/sdk
Built ./target/horizon-mod/goingnuclear.hmod
```

#### `cargo horizon-mod check target/horizon-mod/goingnuclear.hmod`

```
goingnuclear 0.3.0 (native-mod, format
native-1/0b14f8acfd97fa2c750e42795249dcc981178ca4/e59da9094f0c2fdda6c627fe9eff22dec6a906f0,
for 26.3)
  47513 bytes, SHA-256 3684b516cc39041271c7d645edac5799c63f1a425d27899d125e4be70fadaf93, unsigned
  native source: unsandboxed; not executed by the registry check. Compile and test
  against the exact pinned Horizon and Mixins revisions before review.
```

#### Paquet

- Taille : **47 513 octets**.
- SHA-256 : **`3684b516cc39041271c7d645edac5799c63f1a425d27899d125e4be70fadaf93`**.
- Contenu : `horizon-mod.toml`, `Cargo.toml`, `Cargo.lock`, `README.md`,
  `src/lib.rs`, `src/kinetics.rs`, `src/thermal.rs`, les quatre fichiers
  `assets/`, le fichier `data/`, `uses.json` — **13 fichiers, 183 448 octets
  décompressés**.

`README.md` est embarqué dans le paquet : le digest ci-dessus est celui du
paquet construit avec le README final. Le README renvoie au présent rapport au
lieu d'inscrire son propre SHA (référence circulaire).

### III.8 Ce qui reste bloqué

| Besoin | État dans ce P2 | Conséquence |
| --- | --- | --- |
| Cinétique ponctuelle six-groupes | **livrée** | flux, précurseurs, température, barres et combustible évoluent |
| Étage thermique, vapeur, pression | **livré** | puissance, température, vapeur, pression, soupape et efficacité persistent |
| Fluide réel, tuyaux, réservoir, capability fluide | absent | la vapeur est un nombre, pas un fluide déplaçable |
| Turbine, rotation, énergie, générateur | absent | aucune énergie produite ou déplacée ; l'efficacité n'est pas exploitée |
| Rayonnement, doses, dangers | absent | aucun effet sur les entités ou le terrain |
| Cycle du combustible, épuisement, rechargement | partiel | `fuel` brûle, mais pas de burnup, xénon, bore ni rechargement |
| Multibloc, canaux, barres physiques | absent | un seul contrôleur ponctuel, pas de structure |
| Interface, rendu, sons, alarmes | absent | le client reçoit le NBT, rien ne le dessine |
| Synchronisation client tick par tick | absente | `block_entity_update_tag` n'est appelé qu'à l'envoi du chunk ou au changement de bloc |
| Validation en jeu | impossible sur CT 152 | pas de client Horizon ni de `horizon-launcher` |
| Résolution des ids de contenu à la construction | non prouvée | `minecraft:iron_block` est valide, mais `check` ne le résout pas (gap #5) |
| Onglet créatif | absent | l'item s'obtient par `/give`, le bloc par `/setblock` |

Le P2 ne compense pas ces manques par des paquets maison, des commandes
détournées ou un rendu parallèle. Il s'arrête à la brique réellement supportée :
un contrôleur de données persistant qui exécute une cinétique ponctuelle et un
étage thermique de laboratoire.

### III.9 Limites honnêtes

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/goingnuclear`, le rendu du bloc et la
  persistance après redémarrage n'ont pas été exercés dans un monde.
- **Pas de test du chemin succès avec `FakeHost`** : voir III.6.
- **Pas de synchronisation client tick par tick** : voir III.4.
- **Chunk sali chaque tick** : le temps change à chaque tick ; l'API n'offre pas
  de drapeau « sale » séparé.
- **Décroissance lente** : les groupes retardés gardent un flux non nul longtemps
  après un arrêt ; c'est le modèle six-groupes, pas un bug.
- **Vapeur et pression de laboratoire** : kilogrammes et bar simulés dans le
  NBT, sans capability fluide, tuyau, réservoir ni client de fluide.
- **Efficacité non exploitée** : valeur calculée et affichée, pas une sortie
  d'énergie.
- **`reactor_id` local** : dérivé des coordonnées seules, pas de la dimension ;
  ce n'est pas un identifiant global ni un lien de multibloc.
- **Modèle ponctuel** : un seul point de cinétique, pas de cinétique spatiale,
  de xénon, de bore, de fluide réel, de turbine ni de rayonnement.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

### III.10 Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p2
# copier source + assets + data + README dans /work/goingnuclear-p2
cd /work/goingnuclear-p2
# réutiliser .horizon/sdk du P1 0b14f8a, ou laisser check le télécharger
cargo horizon-mod check
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

## Différences P0 → P1

| Point | P0 | P1 | P2 |
| --- | --- | --- | --- |
| Cinétique | aucune | six groupes, sous-pas 20 ms, 2–3 par tick | inchangée |
| Étage thermique | aucun | aucun | température, vapeur, pression, coolant, chaleur, efficacité |
| NBT | version 1, 8 champs | version 2, 10 champs, migration v1 | version 3, 15 champs, migrations v1/v2 |
| Tick | lecture seule après initialisation | avance et réécrit chaque tick | avance neutronique **et** thermique |
| Commandes | `info`, `set` | `info`, `set`, `step` | `info`, `set`, `step`, `coolant`, `vent` |
| Tests | 12 | 27 | 39 |
| Paquet | 23 887 o, 11 fichiers | 36 519 o, 12 fichiers | 47 513 o, 13 fichiers |
| Version | 0.1.0 | 0.2.0 | 0.3.0 |
