# `mods/goingnuclear` — contrôleur de réacteur avec cinétique six-groupes et étage thermique/vapeur (P2)

Projet natif Horizon du workstream Going Nuclear. Le P1 branchait la cinétique
ponctuelle à six groupes dans le block entity
`goingnuclear:reactor_controller` du P0. Le P2 ajoute, **dans le même block
entity et le même tick**, un étage thermique/vapeur : puissance thermique,
température, refroidissement par le caloporteur et les barres, production de
vapeur, pression, soupape de décharge et efficacité calculée.

Il ne produit toujours **ni fluide réel, ni turbine, ni rayonnement, ni
multibloc, ni entité, ni rendu**. La vapeur et la pression sont des nombres
persistés dans le NBT du contrôleur, pas des fluides ou des tuyaux.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc `goingnuclear:reactor_controller` | **livré (P0)** | déclaration data `data/goingnuclear/horizon/block/reactor_controller.json` |
| Block entity `goingnuclear:reactor_controller` | **livré (P0)** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v3 validé + migrations v1/v2 | **livré (P2)** | `steam`, `pressure`, `coolant`, `heat_rate`, `efficiency` ajoutés |
| Cinétique à six groupes | **livrée (P1)** | `src/kinetics.rs`, constantes et intégration du cœur validé |
| Tick serveur 50 ms → 2–3 sous-pas de 20 ms | **livré (P1)** | `block_entity_tick`, état réécrit chaque tick |
| Combustible, barres, température, modes | **livrés (P1)** | jeu de paramètres documenté par mode |
| Étage thermique et vapeur | **livré (P2)** | `src/thermal.rs`, avancé après la neutronique à chaque sous-pas |
| Pression, soupape, efficacité | **livrés (P2)** | formule vapeur/température, décharge au-delà de 60 bar, clamp 300 bar |
| Commandes `/goingnuclear info\|set\|step\|coolant\|vent` | **livrées (P2)** | `register_commands` + `run_mod_command` |
| Publication client des données | **livrée (P0/P1)** | `block_entity_update_tag` (données seulement) |
| Fluide réel, tuyaux, réservoir, capability fluide | **hors périmètre** | phase ultérieure |
| Turbine, rotation, énergie, générateur | **hors périmètre** | phase ultérieure |
| Rayonnement, doses, dangers | **hors périmètre** | phase ultérieure |
| Cycle du combustible, rechargement, déchets | **hors périmètre** | phase ultérieure |
| Multibloc, canaux, barres physiques | **hors périmètre** | phase ultérieure |
| Rendu, interface, sons, alarmes | **hors périmètre** | phase ultérieure |

Aucun contournement n'est présenté comme du gameplay : le contrôleur simule un
réacteur ponctuel persistant avec un étage thermique de laboratoire, pas une
centrale complète.

## Build épinglé

| Élément | Valeur |
| --- | --- |
| Horizon | `0b14f8acfd97fa2c750e42795249dcc981178ca4` (`nightly-2026-11-18-0b14f8a`) |
| Jeu | Minecraft Java 26.3 |
| Format de paquet | 6, API de contenu 0.2 |
| Révision Mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| Toolchain Rust épinglée par le SDK | 1.99.1 |
| Toolchain du nœud CT 152 | 1.100.0 |
| `cargo-horizon-mod` | v0.1.0, git `413ef02f` (2026-11-18) |

Le SDK est extrait dans `.horizon/sdk/` par la première commande
`cargo horizon-mod` ; il n'est jamais versionné dans le Vault.

## Arborescence

```
mods/goingnuclear/
├── horizon-mod.toml          id = goingnuclear, side = both, capabilities = [registries]
├── Cargo.toml                dépend de .horizon/sdk/api/crates/horizon-mod-api
├── src/lib.rs                block entity, NBT v3, commandes, tests monde/API
├── src/kinetics.rs           cœur six-groupes, paramètres, tests de physique
├── src/thermal.rs            étage thermique/vapeur, constantes, tests
├── data/goingnuclear/horizon/block/reactor_controller.json
├── assets/goingnuclear/blockstates/reactor_controller.json
├── assets/goingnuclear/models/block/reactor_controller.json   (cube_all, texture iron_block)
├── assets/goingnuclear/models/item/reactor_controller.json
├── assets/goingnuclear/lang/en_us.json
├── README.md
└── .gitignore
```

Le bloc copie `minecraft:iron_block` (dureté 6, résistance 12, outil requis,
`map_color` 29) et réutilise `minecraft:block/iron_block` : aucune texture
propre, donc aucun asset à licencier. Le type natif est déclaré avec
`.blocks(&["goingnuclear:reactor_controller"])` ; le block entity est créé par
le moteur lors du placement du bloc.

## Modèle physique

### Cinétique six-groupes (P1)

Les constantes sont celles du cœur Rust original
`upstream/create-horizon/mixins/create/engine/src/core/going_nuclear.rs`,
lui-même aligné sur `PlantConfig` de Going Nuclear `0.512-8` :

| Constante | Valeur |
| --- | --- |
| Groupes retardés | 6 |
| `BETA` | `[2.15e-4, 1.424e-3, 1.274e-3, 2.568e-3, 7.48e-4, 2.73e-4]` |
| `LAMBDA` (s⁻¹) | `[0.0124, 0.0305, 0.111, 0.301, 1.14, 3.01]` |
| Temps de génération | `2.0e-5 s` |
| Sous-pas fixe | `0.02 s` |
| Tick serveur | `0.05 s` → 2 ou 3 sous-pas (2,5 en moyenne) |

Le pas d'intégration est exactement celui du cœur validé :

```text
a  = beta / generation_time * (rho_dollars - 1)
q  = beta / generation_time * (somme(precursors) + source)
n1 = level + (n - level) * exp(a * h),   level = -q / a
Cg = Cg * exp(-lambda_g * h) + fraction_g * mean * (1 - exp(-lambda_g * h))
```

La réactivité est en dollars, comme le cœur d'origine :

```text
rho_dollars = base + fuel_worth * fuel
            - rod_worth * control_rod
            + temperature_coefficient * max(0, temperature - 20)
```

`control_rod = 0` signifie « barres retirées », `1` « barres insérées » :
insérer les barres retire toujours de la réactivité. La base est négative, donc
un contrôleur sans combustible est sous-critique même barres retirées. La source
de démarrage n'est appliquée que s'il reste du combustible : un réacteur
combustible peut démarrer depuis un flux nul, un réacteur vide décroît.

### Étage thermique et vapeur (P2)

L'étage tourne à chaque sous-pas fixe de 20 ms, **après** la mise à jour
neutronique, avec le nouveau flux et le combustible restant. Toutes les
constantes sont dans `src/thermal.rs` :

| Constante | Valeur |
| --- | --- |
| Puissance thermique à pleine charge | `10 W` par unité de flux |
| Masse thermique | `500 J/K` |
| Conductance de base | `2 W/K` |
| Conductance à `coolant = 1` | `90 W/K` |
| Conductance à `control_rod = 1` | `6 W/K` |
| Température d'ébullition | `100 °C` |
| Température nominale (vapeur/efficacité max) | `300 °C` |
| Chaleur latente de laboratoire | `25 000 J/kg` |
| Condensation de la vapeur | `2 %/s` |
| Pression par kg de vapeur à 100 °C | `0,6 bar` |
| Seuil de soupape | `60 bar` |
| Débit de décharge | `5 /s` de l'excédent |
| Pression d'efficacité maximale | `60 bar` |
| Efficacité maximale | `0,35` |
| Bornes NBT | vapeur `0..=10 000 kg`, pression `0..=300 bar`, chaleur `0..=1e9 W`, efficacité `0..=0,35` |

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

- La puissance thermique exige **à la fois** du flux et du combustible : pas de
  fission, pas de chaleur.
- Le refroidissement est une seule conductance de Newton vers `20 °C`. Plus de
  caloporteur ou de barres insérées abaisse la température d'équilibre ;
  `coolant = 0` et barres retirées la laissent monter jusqu'au plafond
  `5 000 °C`.
- La production de vapeur sature au-dessus de `300 °C` : un cœur plus chaud ne
  produit pas plus de vapeur par joule dans ce modèle de laboratoire, il augmente
  seulement la pression. Sous `100 °C`, rien ne bout.
- La vapeur se condense à `2 %/s`, ce qui donne une valeur d'équilibre finie au
  lieu d'une accumulation infinie.
- Au-dessus de `60 bar`, la soupape retire la vapeur responsable de l'excédent à
  `5 /s`, puis la pression est recalculée et bornée à `300 bar`. Ce n'est pas un
  bypass de turbine : la vapeur déchargée est simplement retirée de l'état.
- L'efficacité est une **valeur de disponibilité thermique** : facteur de
  température (0 → 1 entre 100 et 300 °C, puis 1 → 0 entre 300 et 900 °C),
  facteur de pression (`pression / 60`, borné à 1) et maximum `0,35`. Rien ne la
  convertit en rotation, électricité ou objet.

La température est la même valeur que celle utilisée par le retour thermique de
la réactivité : le coefficient négatif de `REALISTIC` reste donc branché. Le
couplage est séquentiel dans le sous-pas (neutronique puis thermique), donc le
retour de température a un retard d'un sous-pas de 20 ms, négligeable et
déterministe.

### Jeux de paramètres

| Paramètre | `SIMPLE` | `REALISTIC` | `CHAOS` |
| --- | ---: | ---: | ---: |
| Réactivité de base ($) | -0,10 | -0,20 | -0,50 |
| Gain combustible plein ($) | +0,20 | +0,40 | +1,00 |
| Retrait barres insérées ($) | 1,00 | 2,00 | 3,00 |
| Coefficient température ($/K) | 0 | -5e-5 | 0 |
| Source de démarrage (flux) | 1e-7 | 1e-7 | 1e-6 |
| Combustion (fraction/s par unité de flux) | 1e-7 | 2e-7 | 1e-6 |
| Plafond de flux | 10 000 | 100 000 | 1 000 000 |
| Étage thermique | commun P2 | commun P2 | commun P2 |

`SIMPLE` est le jeu de laboratoire indulgent : combustible plein et barres
retirées donnent `+0,10 $`, barres insérées `-0,90 $`, sans retour thermique.
`REALISTIC` double les gains et ajoute un retour thermique négatif. `CHAOS` est
volontairement instable : `+0,50 $` au départ et combustion rapide. Aucun jeu
n'utilise de hasard : « chaos » est une amplification déterministe des
paramètres, pas une perturbation aléatoire.

Le flux est une puissance normalisée d'affichage (`0..=1 000 000`), pas une
prétention en neutrons/cm²/s. La température est en degrés Celsius, le temps en
secondes simulées, la vapeur en kilogrammes de laboratoire et la pression en bar.
Toutes les valeurs sont finies et bornées ; un intermédiaire non fini est ramené
dans la plage, jamais propagé. Un flux stocké au-dessus du plafond du mode est
ramené à ce plafond au premier sous-pas ; la borne globale du NBT reste
`0..=1 000 000`.

### Points de fonctionnement

Étage thermique seul, entrées constantes, `SIMPLE`, flux `2 500`, combustible
`1`, barres `0,1` :

| Grandeur | `coolant = 1` | `coolant = 0,8` | `coolant = 0` |
| --- | ---: | ---: | ---: |
| Température d'équilibre | **289,98 °C** | 355,12 °C | 5 000 °C (plafond) |
| Vapeur d'équilibre | **47,49 kg** | 50,00 kg | ~7,28 kg (soupape) |
| Pression | 43,01 bar | 50,51 bar | ~61,7 bar (soupape) |
| Efficacité | 0,238 | 0,268 | 0 |

Le contrôleur complet, avec combustion du combustible, mesure après 200 s
(10 000 sous-pas) à flux initial `2 500`, barres `0,1`, `coolant = 1` :
flux `2 265,96`, `fuel 0,9518`, température `254,25 °C`, vapeur `36,38 kg`,
pression `30,85 bar`, efficacité `0,139`. La baisse vient de la combustion :
la température suit quasi instantanément la puissance, qui décroît avec le
combustible. Avec `coolant = 0`, après 400 s : température `5 000 °C`, vapeur
`7,17 kg`, pression `60,78 bar`, efficacité `0`.

### Ce que le modèle ne fait pas

- pas de cinétique spatiale, de distribution axiale/radiale ni de huit canaux ;
- pas de xénon, samarium, bore, enrichissement ni burnup détaillé ;
- pas de fluide réel, de tuyau, de réservoir ni de capability fluide ;
- pas de turbine, de rotation, d'électricité ni de générateur ;
- pas de rayonnement, de contamination ni de dégâts ;
- pas de barres physiques, de scram automatique ni de protection ;
- pas de source de neutrons externe réglable ni de poisons.

Ces éléments sont des phases ultérieures ; le P2 s'arrête à la brique réellement
branchée.

## NBT persisté

Schéma `version = 3`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `3` ; `1` et `2` sont acceptés et migrés |
| `reactor_id` | `Long` | identifiant local, `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | flux, fini, `0.0..=1_000_000.0` |
| `precursors` | `List` de 6 `Double` | groupes retardés, ordre `BETA`, chacun `0.0..=1_000_000.0` |
| `fuel` | `Double` | fraction de combustible, `0.0..=1.0` |
| `control_rod` | `Double` | insertion, `0.0..=1.0` (`0` retirées, `1` insérées) |
| `temperature` | `Double` | degrés Celsius, `0.0..=5_000.0` |
| `steam` | `Double` | vapeur stockée, `0.0..=10_000.0` kg |
| `pressure` | `Double` | pression, `0.0..=300.0` bar |
| `coolant` | `Double` | fraction de caloporteur, `0.0..=1.0` |
| `heat_rate` | `Double` | puissance thermique instantanée, `0.0..=1.0e9` W |
| `efficiency` | `Double` | efficacité calculée, `0.0..=0.35` |
| `time` | `Double` | secondes simulées, `0.0..=1.0e12` |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max, vide par défaut |

`neutron_flux` est le champ de flux du P0 : il est conservé tel quel pour que
les migrations soient sans perte. `temperature` reste un champ de premier
niveau, il est seulement déplacé dans `Thermal` côté Rust.

### Migration v2 → v3

Un payload v2 (P1 : les dix champs, sans les cinq champs thermiques) est décodé
avec :

- `temperature` conservée à l'identique ;
- `steam = 0.0`, `pressure = 0.0`, `heat_rate = 0.0`, `efficiency = 0.0` ;
- `coolant = 1.0` (valeur sûre : débit maximal, pas de surchauffe à la
  restauration) ;
- flux, précurseurs, combustible, barres, temps, mode, nom et `reactor_id`
  conservés à l'identique.

Le tick suivant écrit la version 3.

### Migration v1 → v3

Un payload v1 (P0 : huit champs, sans `precursors`, `time` ni thermique) est
décodé avec :

- `precursors` initialisés à l'équilibre pour le flux stocké ;
- `time = 0.0` ;
- les mêmes valeurs thermiques par défaut que v2 → v3 ;
- `name`, `reactor_id`, flux, combustible, barres, température et mode conservés
  à l'identique.

Le décodage ne panique jamais : `NaN`, `+inf`, `-inf`, une valeur hors bornes,
une version inconnue, un mode inconnu, une liste de précurseurs de mauvaise
longueur ou de mauvais type, un champ thermique manquant, un nom trop long ou un
type NBT incorrect produisent un `Err(String)` lisible. Le zéro négatif est
normalisé en zéro positif pour que deux contenus égaux aient le même encodage.

## Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur à `event.pos` : `reactor_id` dérivé de la position, flux `0.0`,
   précurseurs `0.0`, combustible `1.0`, barres `1.0` (insérées), température
   `20.0`, vapeur `0.0`, pression `0.0`, coolant `1.0`, chaleur `0.0`,
   efficacité `0.0`, temps `0.0`, mode `SIMPLE`, nom vide. Réponse `Changed`.
3. Aux ticks suivants, le payload est décodé, la neutronique avance de deux ou
   trois sous-pas de 20 ms, l'étage thermique avance après elle dans chaque
   sous-pas, le payload v3 est réécrit et la réponse est `Changed` (le temps
   change à chaque tick).
4. Un NBT invalide est laissé intact : `/goingnuclear info` rapporte l'erreur
   exacte. Pas de réparation silencieuse, pas de panic.
5. `block_entity_update_tag` renvoie le payload canonique aux clients lors de
   l'envoi du chunk ou d'un changement de bloc. Le client le stocke dans sa
   copie de `nbt` ; aucun renderer ne le dessine. Le moteur n'appelle pas ce
   hook à chaque tick, donc un client ne voit pas la progression tick par tick
   (limite documentée).

L'identifiant `reactor_id` est un marqueur local déterministe (FNV-1a des trois
coordonnées, sans la dimension). Ce n'est **pas** un lien de multibloc : aucune
structure, aucun réacteur et aucun autre bloc n'est cherché ou revendiqué.

## Commandes

| Usage | Niveau | Effet |
| --- | --- | --- |
| `/goingnuclear info` | 0 | Affiche l'état sous les pieds du joueur |
| `/goingnuclear info <x> <y> <z>` | 0 | Affiche l'état aux coordonnées entières, dimension d'exécution (`execute in` respecté) |
| `/goingnuclear set <flux> <fuel> <rod> <temp> [mode]` | 2 (gamemaster) | Écrit les valeurs sur le contrôleur sous les pieds |
| `/goingnuclear step <ticks>` | 2 (gamemaster) | Avance de `ticks` ticks serveur, `ticks` entier dans `1..=200` |
| `/goingnuclear coolant <0..1>` | 2 (gamemaster) | Règle la fraction de caloporteur |
| `/goingnuclear vent <amount>` | 2 (gamemaster) | Décharge jusqu'à `amount` kg de vapeur, borné au stock |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. Sans coordonnées, `info` exige un joueur ; console et command blocks
doivent fournir `<x> <y> <z>`. Les coordonnées sont bornées à `±30_000_000`
avant tout accès au monde. `set`, `step`, `coolant` et `vent` exigent toujours
un joueur.

`info` imprime les huit valeurs demandées, plus le mode, le temps et les
précurseurs pour le diagnostic :

```
reactor at 10 63 5: mode=SIMPLE flux=321.500 rod=0.250 fuel=0.500000 temp=450.00 steam=12.500 pressure=3.25 coolant=0.500 efficiency=0.125 time=12.34s precursors=[...]
```

`set` valide les quatre nombres et le mode **avant** toute écriture, puis
remplace le payload via `BlockEntityRef::replace_data`. Un mode omis conserve le
mode stocké ; le mode est accepté en majuscules ou minuscules, puis canonisé.
Changer le flux réinitialise les précurseurs à l'équilibre du nouveau flux ;
réécrire le même flux (par exemple pour changer seulement le mode) conserve les
précurseurs et le temps. `time`, `reactor_id`, `name`, la vapeur, la pression,
le coolant et l'efficacité sont toujours conservés par `set`.

`coolant` refuse une valeur non finie ou hors `0..=1` avant tout accès au block
entity. `vent` refuse une valeur non finie, négative ou supérieure à
`10 000 kg` ; la quantité réellement déchargée est bornée à la vapeur stockée,
donc `vent 10000` sur un contrôleur presque vide retire seulement ce qui reste
et ne rend jamais la pression négative.

`step` refuse avant toute écriture :

- un `ticks` manquant, non entier, nul, négatif ou supérieur à `200` ;
- un block entity absent ou d'un autre type ;
- un NBT absent, vide ou invalide ;
- une source console ou command block (aucune forme avec coordonnées).

Le pas manuel est un outil de laboratoire : `step 200` avance de 10 secondes
simulées (500 sous-pas) et réécrit une seule fois le payload. Les valeurs hors
`1..=200` sont refusées, pas silencieusement ramenées dans la plage.

Refus explicites, avec feedback et sans panic :

- aucun block entity à la position → « no block entity … place a
  goingnuclear:reactor_controller there » ;
- block entity d'un autre type → « is not goingnuclear:reactor_controller » ;
- NBT absent, vide ou invalide → message exact (le vide est signalé comme non
  initialisé, il le sera au tick suivant) ;
- valeur non finie ou hors bornes, mode inconnu, argument manquant → refus ;
- fraction de coolant hors `0..=1`, quantité de vent négative ou trop grande →
  refus ;
- coordonnées hors bornes, coordonnée joueur non finie, argument partiel →
  refus ;
- console/command block sans coordonnées pour `info`, ou pour `set`/`step`/
  `coolant`/`vent` → refus.

La commande ne crée pas le bloc : il faut d'abord poser un
`goingnuclear:reactor_controller` (`/give`, `/setblock` ou placement manuel).

## Tests

`cargo test` : **39 tests, 0 échec** (27 tests P0/P1 conservés et adaptés au
NBT v3, 12 tests P2). Les tests de physique couvrent :

- combustible nul → décroissance du flux, aucun NaN ;
- barres entièrement insérées → décroissance sous-critique ;
- barres retirées + combustible → flux et température montent, restent bornés,
  le combustible baisse ;
- déterminisme des sous-pas de 20 ms : même état + mêmes ticks → JSON
  identique, vapeur incluse ;
- 2 ou 3 sous-pas par tick de 50 ms, 250 sous-pas pour 100 ticks ;
- 10 000 sous-pas restent finis dans les trois modes ;
- changement de mode sans réinitialisation de l'état ;
- précurseurs d'équilibre non négatifs et bornés.

Les tests P2 de l'étage thermique couvrent :

- flux nul → température retombe à l'ambiant, vapeur décroît, pression reste
  bornée ;
- flux élevé + `coolant = 1` → température `289,98 °C` et vapeur `47,49 kg`
  d'équilibre, puis stabilité sous 0,01 sur 2 000 sous-pas supplémentaires ;
- flux élevé + `coolant = 0` → température monte, pression tenue par la
  soupape, efficacité nulle ;
- plus de coolant → température, vapeur, pression et efficacité baissent ;
- `vent` réduit vapeur et pression sans jamais passer sous zéro, y compris avec
  une demande supérieure au stock ou négative ;
- 10 000 sous-pas sans coolant restent finis et bornés ;
- étapes thermiques déterministes bit à bit ;
- validation des bornes thermiques.

Les tests du block entity/API couvrent le round-trip NBT v3, la migration
v1 → v3 et v2 → v3, les refus de précurseurs/temps/champs thermiques, le tick
qui avance neutronique et thermique et publie, le `set` qui conserve les
précurseurs à flux constant, les refus de `step`, `coolant` et `vent`, et les
douze tests P0 adaptés.

Le `FakeHost` du SDK ne fournit pas de stockage NBT de block entity
(`block_entity_data`/`replace_data`), donc le chemin succès de `set`/`step`/
`coolant`/`vent` et la lecture de `info` ne sont pas couverts par un faux monde.
Le codec, le tick, la publication et les refus sont testés ; `replace_data`
réel ne l'est qu'au niveau API. C'est une limite du double de test, pas du mod.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/goingnuclear-p2`, SDK repris de `/work/goingnuclear-p1` et jamais poussé
dans le Vault.

```sh
cargo horizon-mod check
cargo test
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Les sorties exactes, la taille et le SHA-256 du paquet sont dans
`reports/workstreams/goingnuclear.md`. Le README est lui-même embarqué dans le
paquet, donc y inscrire son propre digest créerait une référence circulaire.

## Limites

- **Pas de validation en jeu** : CT 152 n'a ni client Horizon ni
  `horizon-launcher`. La sortie de `/goingnuclear`, le rendu du bloc et la
  persistance après redémarrage du serveur n'ont pas été exercés dans un monde.
  `check` valide le paquet et les ids, pas le chargement.
- **Pas de test du chemin succès avec `FakeHost`** : voir ci-dessus.
- **Pas de synchronisation client tick par tick** : le hook
  `block_entity_update_tag` n'est appelé qu'à l'envoi du chunk ou au changement
  de bloc ; rien ne dessine l'état.
- **Chunk sali chaque tick** : le temps simulé change à chaque tick, donc la
  réponse est `Changed`. C'est le coût de la persistance d'une simulation
  continue ; l'API n'offre pas de drapeau « sale » séparé.
- **`reactor_id` local** : dérivé des coordonnées seules, pas de la dimension ;
  ce n'est pas un identifiant global ni un lien de multibloc.
- **Modèle ponctuel** : un seul point de cinétique, pas de cinétique spatiale,
  de xénon, de bore, de fluide réel, de turbine ni de rayonnement.
- **Vapeur et pression de laboratoire** : kilogrammes et bar simulés dans le
  NBT, sans capability fluide, tuyau, réservoir ni client de fluide. L'étage
  thermique n'est pas un circuit de refroidissement réel.
- **Efficacité non exploitée** : c'est une valeur calculée et affichée, pas une
  sortie d'énergie. Aucune rotation, aucun générateur, aucun objet.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p2
# copier cette arborescence dans /work/goingnuclear-p2 (sans .horizon, target ni .hmod)
cd /work/goingnuclear-p2
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Le premier `cargo horizon-mod check` demande un accès réseau au canal Nightly.
Le build est refait contre le commit épinglé dans `horizon-mod.toml`, pas contre
le Nightly courant.

## Namespace

Le manifeste utilise `id = "goingnuclear"` et **ne répète pas**
`namespaces = ["goingnuclear"]` : `cargo-horizon-mod` refuse la répétition
(`namespace goingnuclear is listed twice`), car l'id possède déjà son
namespace. Le namespace effectif reste `goingnuclear`, et tous les ids
(`goingnuclear:reactor_controller`, type et bloc) sont dans ce namespace.
