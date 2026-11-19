# `mods/goingnuclear` — contrôleur de réacteur avec cinétique six-groupes, étage thermique/vapeur et étage turbine/électricité (P3)

Projet natif Horizon du workstream Going Nuclear. Le P0 a livré le bloc et le
block entity `goingnuclear:reactor_controller`, le P1 la cinétique ponctuelle à
six groupes, le P2 l'étage thermique/vapeur. Le P3 ajoute, **dans le même block
entity et le même tick**, un étage turbine/générateur **numérique** : vitesse de
l'arbre, puissance mécanique, puissance électrique, charge et rendement de
turbine.

Il ne produit toujours **ni fluide réel, ni bloc turbine, ni rotation Create, ni
connexion Power Grid, ni rayonnement, ni multibloc, ni entité, ni rendu**. La
vapeur, la pression, le régime et les puissances sont des nombres persistés dans
le NBT du contrôleur, pas des fluides, des arbres ou des câbles.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc `goingnuclear:reactor_controller` | **livré (P0)** | déclaration data `data/goingnuclear/horizon/block/reactor_controller.json` |
| Block entity `goingnuclear:reactor_controller` | **livré (P0)** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v4 validé + migrations v1/v2/v3 | **livré (P3)** | `turbine_rpm`, `shaft_power_kw`, `electric_power_kw`, `turbine_load`, `turbine_efficiency` ajoutés |
| Cinétique à six groupes | **livrée (P1)** | `src/kinetics.rs`, constantes et intégration du cœur validé |
| Tick serveur 50 ms → 2–3 sous-pas de 20 ms | **livré (P1)** | `block_entity_tick`, état réécrit chaque tick |
| Combustible, barres, température, modes | **livrés (P1)** | jeu de paramètres documenté par mode |
| Étage thermique et vapeur | **livré (P2)** | `src/thermal.rs`, avancé après la neutronique à chaque sous-pas |
| Pression, soupape, efficacité thermique | **livrés (P2)** | formule vapeur/température, décharge au-delà de 60 bar, clamp 300 bar |
| Régime turbine, charge, puissance arbre/électricité | **livrés (P3)** | `src/turbine.rs`, avancé après le thermique à chaque sous-pas |
| Commande `/goingnuclear turbine <0..1>` | **livrée (P3)** | réglage de la charge électrique, niveau 2 |
| Commandes `/goingnuclear info\|set\|step\|coolant\|vent` | **livrées (P2)** | conservées sans changement de contrat |
| Publication client des données | **livrée (P0/P1)** | `block_entity_update_tag` (données seulement) |
| Fluide réel, tuyaux, réservoir, capability fluide | **hors périmètre** | phase ultérieure |
| Bloc turbine, arbre Create, rotation | **hors périmètre** | phase ultérieure ; le P3 est numérique |
| Connexion Power Grid, câbles, tension | **hors périmètre** | phase ultérieure ; la puissance électrique est un nombre |
| Rayonnement, doses, dangers | **hors périmètre** | phase ultérieure |
| Cycle du combustible, rechargement, déchets | **hors périmètre** | phase ultérieure |
| Multibloc, canaux, barres physiques | **hors périmètre** | phase ultérieure |
| Rendu, interface, sons, alarmes | **hors périmètre** | phase ultérieure |

Aucun contournement n'est présenté comme du gameplay : le contrôleur simule un
réacteur ponctuel persistant avec un étage thermique et un étage turbine de
laboratoire, pas une centrale complète.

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
├── src/lib.rs                block entity, NBT v4, commandes, tests monde/API
├── src/kinetics.rs           cœur six-groupes, paramètres, tests de physique
├── src/thermal.rs            étage thermique/vapeur, constantes, tests
├── src/turbine.rs            étage turbine/électricité, constantes, tests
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
| Efficacité thermique maximale | `0,35` |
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
- L'efficacité thermique est une **valeur de disponibilité** : facteur de
  température (0 → 1 entre 100 et 300 °C, puis 1 → 0 entre 300 et 900 °C),
  facteur de pression (`pression / 60`, borné à 1) et maximum `0,35`. Le P3
  l'affiche toujours, mais la turbine calcule son propre rendement.

La température est la même valeur que celle utilisée par le retour thermique de
la réactivité : le coefficient négatif de `REALISTIC` reste donc branché. Le
couplage est séquentiel dans le sous-pas (neutronique puis thermique), donc le
retour de température a un retard d'un sous-pas de 20 ms, négligeable et
déterministe.

### Étage turbine et électricité (P3)

L'étage turbine tourne **après** l'étage thermique dans chaque sous-pas de
20 ms. Il lit la pression, la température et la vapeur stockées, calcule un débit
d'admission et une vitesse cible, puis intègre le régime avec un retard du
premier ordre. Toutes les constantes sont dans `src/turbine.rs` :

| Constante | Valeur |
| --- | --- |
| Régime maximal | `3 600 tr/min` |
| Débit d'admission par bar | `0,005 kg/s/bar` |
| Débit maximal dérivé | `10 kg/s` |
| Référence de disponibilité vapeur | `1 kg` |
| Régime sans charge par bar | `60 tr/min/bar` |
| Chute de régime à pleine charge | `10 %` |
| Constante de temps du régime | `2 s` |
| Puissance d'arbre par bar et kg/s | `2,0 kW/(bar·kg/s)` |
| Rendement du générateur | `0,95` |
| Pression de rendement plein | `40 bar` |
| Début de pénalité de surpression | `60 bar` |
| Plancher de pénalité de surpression | `0,2` à `180 bar` |
| Rendement turbine maximal | `0,45` |
| Bornes NBT | régime `0..=3 600`, puissances `0..=1e6 kW`, charge `0..=1`, rendement `0..=0,45` |

```text
steam_factor  = steam / (steam + 1)                         [0..1]
flow          = min(0.005 * pressure, 10, steam / h) * steam_factor   [kg/s]
rpm_target    = 60 * pressure * (1 - 0.10 * load) * steam_factor
rpm          += (rpm_target - rpm) * (1 - exp(-h / 2.0))     [tr/min]

temp_factor     = 0 -> 1 entre 100 et 300 °C,
                  puis 1 -> 0 entre 300 et 900 °C
pressure_factor = clamp(pressure / 40, 0, 1)
overpressure    = 1 sous 60 bar,
                  puis 1 -> 0,2 entre 60 et 180 bar
turbine_eta     = 0.45 * temp_factor * pressure_factor * overpressure

shaft_power_kw    = pressure * flow * 2.0 * turbine_eta      [kW]
electric_power_kw = shaft_power_kw * 0.95 * load             [kW]
steam_draw        = flow * load * h                          [kg]
```

- **La vapeur et la pression pilotent le régime** : plus de pression ou de
  vapeur disponible donne une cible plus haute. Le régime suit cette cible avec
  une constante de temps de `2 s`, il ne saute pas instantanément.
- **La charge est une courbe, pas un interrupteur** : à `load = 0`, le générateur
  est débrayé, la puissance électrique est nulle et **aucune vapeur n'est
  prélevée**, mais l'arbre peut tourner à vide sur la pression stockée. À
  `load = 1`, la puissance électrique vaut `0,95 × puissance d'arbre` et la
  turbine prélève sa part de vapeur. Entre les deux, la puissance électrique
  croît avec la charge ; le régime chute légèrement (`10 %` de droop) et la
  pression baisse à mesure que la vapeur est réellement consommée.
- **Pas de vapeur, pas de puissance** : `steam = 0` donne `steam_factor = 0`,
  donc `flow = 0`, une cible de régime nulle et une puissance nulle. Le régime
  déjà acquis retombe vers zéro.
- **Surpression** : au-dessus de `60 bar`, la soupape thermique du P2 continue de
  décharger la vapeur et de tenir la pression. Le rendement turbine ajoute sa
  propre pénalité : `1` à `60 bar`, `0,2` à `180 bar`. Un cœur très chaud et
  très sec voit donc son rendement turbine tomber, en plus de la baisse de
  rendement thermique.
- **Sous-pas fixes** : l'intégration du régime utilise `h = 0,02 s` ; elle est
  déterministe, sans RNG ni horloge. Toutes les valeurs sont bornées et un
  `NaN` intermédiaire est remplacé par la borne basse.
- **Ce n'est pas un fluide** : le débit `flow` est un nombre dérivé, et la
  vapeur prélevée est retirée du compteur `steam` uniquement quand la charge est
  non nulle. Aucun tuyau, réservoir, capability fluide ou bloc turbine n'existe.
- **Ce n'est pas une rotation Create ni Power Grid** : le régime est un `f64`
  persisté, pas un axe cinétique ; la puissance électrique est un `f64`, pas une
  connexion, une tension ou un courant.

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
| Étages thermique et turbine | communs P2/P3 | communs P2/P3 | communs P2/P3 |

`SIMPLE` est le jeu de laboratoire indulgent : combustible plein et barres
retirées donnent `+0,10 $`, barres insérées `-0,90 $`, sans retour thermique.
`REALISTIC` double les gains et ajoute un retour thermique négatif. `CHAOS` est
volontairement instable : `+0,50 $` au départ et combustion rapide. Aucun jeu
n'utilise de hasard : « chaos » est une amplification déterministe des
paramètres, pas une perturbation aléatoire.

Le flux est une puissance normalisée d'affichage (`0..=1 000 000`), pas une
prétention en neutrons/cm²/s. La température est en degrés Celsius, le temps en
secondes simulées, la vapeur en kilogrammes de laboratoire, la pression en bar,
le régime en tr/min et les puissances en kW. Toutes les valeurs sont finies et
bornées ; un intermédiaire non fini est ramené dans la plage, jamais propagé.

### Points de fonctionnement

Étage thermique seul, entrées constantes, `SIMPLE`, flux `2 500`, combustible
`1`, barres `0,1` :

| Grandeur | `coolant = 1` | `coolant = 0,8` | `coolant = 0` |
| --- | ---: | ---: | ---: |
| Température d'équilibre | **289,98 °C** | 355,12 °C | 5 000 °C (plafond) |
| Vapeur d'équilibre | **47,49 kg** | 50,00 kg | ~7,28 kg (soupape) |
| Pression | 43,01 bar | 50,51 bar | ~61,7 bar (soupape) |
| Efficacité thermique | 0,238 | 0,268 | 0 |

Contrôleur complet avec combustion et turbine, après 200 s (10 000 sous-pas),
flux initial `2 500`, barres `0,1`, `coolant = 1`, `load = 0,75` :

| Grandeur | Valeur mesurée |
| --- | ---: |
| Flux | 2 265,96 |
| Combustible | 0,9518 |
| Température | 254,25 °C |
| Vapeur | 31,417 kg |
| Pression | 26,64 bar |
| Régime turbine | **1 440,0 tr/min** |
| Puissance d'arbre | **1,590 kW** |
| Puissance électrique | **1,133 kW** |
| Rendement turbine | 0,2312 |

Le même contrôleur sans charge (`load = 0`) conserve sa vapeur et sa pression
P2, tourne à vide (environ `1 809 tr/min` à 200 s) et produit `0 kW`
d'électricité. Le rendement et la puissance d'arbre sont toujours calculés et
affichés, mais le générateur est débrayé.

### Ce que le modèle ne fait pas

- pas de cinétique spatiale, de distribution axiale/radiale ni de huit canaux ;
- pas de xénon, samarium, bore, enrichissement ni burnup détaillé ;
- pas de fluide réel, de tuyau, de réservoir ni de capability fluide ;
- pas de bloc turbine, d'arbre Create, de rotation, de générateur physique ni de
  connexion Power Grid ;
- pas de rayonnement, de contamination ni de dégâts ;
- pas de barres physiques, de scram automatique ni de protection ;
- pas de source de neutrons externe réglable ni de poisons.

Ces éléments sont des phases ultérieures ; le P3 s'arrête à la brique réellement
branchée.

## NBT persisté

Schéma `version = 4`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `4` ; `1`, `2` et `3` sont acceptés et migrés |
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
| `efficiency` | `Double` | efficacité thermique calculée, `0.0..=0.35` |
| `turbine_rpm` | `Double` | régime de l'arbre, `0.0..=3_600.0` tr/min |
| `shaft_power_kw` | `Double` | puissance mécanique, `0.0..=1.0e6` kW |
| `electric_power_kw` | `Double` | puissance électrique, `0.0..=1.0e6` kW |
| `turbine_load` | `Double` | charge commandée, `0.0..=1.0` |
| `turbine_efficiency` | `Double` | rendement turbine calculé, `0.0..=0.45` |
| `time` | `Double` | secondes simulées, `0.0..=1.0e12` |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max, vide par défaut |

`neutron_flux` est le champ de flux du P0 : il est conservé tel quel pour que
les migrations soient sans perte. `temperature` reste un champ de premier
niveau, il est seulement déplacé dans `Thermal` côté Rust. `efficiency` est
l'efficacité thermique du P2 ; `turbine_efficiency` est le rendement propre de
la turbine P3. Les deux sont persistés et affichés séparément.

### Migration v3 → v4

Un payload v3 (P2 : les quinze champs, sans les cinq champs turbine) est décodé
avec :

- `turbine_rpm = 0.0`, `shaft_power_kw = 0.0`, `electric_power_kw = 0.0`,
  `turbine_load = 0.0`, `turbine_efficiency = 0.0` ;
- tous les champs P2 conservés à l'identique : flux, précurseurs, combustible,
  barres, température, vapeur, pression, coolant, chaleur, efficacité
  thermique, temps, mode, nom et `reactor_id`.

Le tick suivant écrit la version 4. Comme `turbine_load` vaut zéro, la turbine
ne prélève aucune vapeur : un contrôleur P2 migré garde exactement son
comportement de vapeur et de pression jusqu'à ce qu'un joueur utilise
`/goingnuclear turbine`.

### Migration v2 → v4 et v1 → v4

La chaîne P1/P0 est conservée :

- v2 → v4 : précurseurs et temps conservés, température conservée, `steam = 0`,
  `pressure = 0`, `heat_rate = 0`, `efficiency = 0`, `coolant = 1`, turbine à
  zéro et décharge nulle ;
- v1 → v4 : la même chaîne, avec en plus les précurseurs semés à l'équilibre du
  flux stocké et `time = 0`.

Le décodage ne panique jamais : `NaN`, `+inf`, `-inf`, une valeur hors bornes,
une version inconnue, un mode inconnu, une liste de précurseurs de mauvaise
longueur ou de mauvais type, un champ thermique ou turbine manquant, un nom trop
long ou un type NBT incorrect produisent un `Err(String)` lisible. Le zéro
négatif est normalisé en zéro positif pour que deux contenus égaux aient le même
encodage.

## Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur à `event.pos` : `reactor_id` dérivé de la position, flux `0.0`,
   précurseurs `0.0`, combustible `1.0`, barres `1.0` (insérées), température
   `20.0`, vapeur `0.0`, pression `0.0`, coolant `1.0`, chaleur `0.0`,
   efficacité `0.0`, régime `0.0`, puissances `0.0`, charge `0.0`, rendement
   turbine `0.0`, temps `0.0`, mode `SIMPLE`, nom vide. Réponse `Changed`.
3. Aux ticks suivants, le payload est décodé, la neutronique avance de deux ou
   trois sous-pas de 20 ms, l'étage thermique avance après elle, l'étage turbine
   avance après le thermique dans chaque sous-pas, le payload v4 est réécrit et
   la réponse est `Changed` (le temps change à chaque tick).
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
| `/goingnuclear turbine <0..1>` | 2 (gamemaster) | Règle la charge électrique, `0` débrayé, `1` pleine charge |

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. Sans coordonnées, `info` exige un joueur ; console et command blocks
doivent fournir `<x> <y> <z>`. Les coordonnées sont bornées à `±30_000_000`
avant tout accès au monde. `set`, `step`, `coolant`, `vent` et `turbine`
exigent toujours un joueur.

`info` imprime le régime, les puissances, la charge et le rendement turbine,
plus le mode, le temps et les précurseurs pour le diagnostic :

```
reactor at 10 63 5: mode=SIMPLE flux=321.500 rod=0.250 fuel=0.500000 temp=450.00 steam=12.500 pressure=3.25 coolant=0.500 efficiency=0.125 turbine_rpm=2400.0 shaft_kw=12.500 electric_kw=9.500 turbine_load=0.750 turbine_efficiency=0.300 time=12.34s precursors=[...]
```

`set` valide les quatre nombres et le mode **avant** toute écriture, puis
remplace le payload via `BlockEntityRef::replace_data`. Un mode omis conserve le
mode stocké ; le mode est accepté en majuscules ou minuscules, puis canonisé.
Changer le flux réinitialise les précurseurs à l'équilibre du nouveau flux ;
réécrire le même flux (par exemple pour changer seulement le mode) conserve les
précurseurs et le temps. `time`, `reactor_id`, `name`, la vapeur, la pression,
le coolant, l'efficacité thermique et **tous les champs turbine** sont toujours
conservés par `set`.

`coolant` refuse une valeur non finie ou hors `0..=1` avant tout accès au block
entity. `vent` refuse une valeur non finie, négative ou supérieure à
`10 000 kg` ; la quantité réellement déchargée est bornée à la vapeur stockée,
donc `vent 10000` sur un contrôleur presque vide retire seulement ce qui reste
et ne rend jamais la pression négative. `turbine` refuse une valeur non finie
ou hors `0..=1` avant tout accès ; la charge stockée est bornée par le codec et
par `set_load` pour un usage direct.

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
- fraction de coolant ou charge turbine hors `0..=1`, quantité de vent négative
  ou trop grande → refus ;
- coordonnées hors bornes, coordonnée joueur non finie, argument partiel →
  refus ;
- console/command block sans coordonnées pour `info`, ou pour `set`/`step`/
  `coolant`/`vent`/`turbine` → refus.

La commande ne crée pas le bloc : il faut d'abord poser un
`goingnuclear:reactor_controller` (`/give`, `/setblock` ou placement manuel).

## Tests

`cargo test` : **50 tests, 0 échec** (39 tests P0/P1/P2 conservés et adaptés au
NBT v4, 11 tests P3). Les tests de physique P1/P2 restent ceux du rapport :

- combustible nul → décroissance du flux, aucun NaN ;
- barres entièrement insérées → décroissance sous-critique ;
- barres retirées + combustible → flux et température montent, restent bornés ;
- déterminisme des sous-pas de 20 ms, vapeur incluse ;
- 2 ou 3 sous-pas par tick de 50 ms, 250 sous-pas pour 100 ticks ;
- 10 000 sous-pas restent finis dans les trois modes ;
- changement de mode sans réinitialisation de l'état ;
- flux nul → température retombe à l'ambiant, vapeur décroît, pression bornée ;
- flux élevé + `coolant = 1` → équilibre `289,98 °C` / `47,49 kg` stable ;
- flux élevé + `coolant = 0` → pression tenue par la soupape, efficacité nulle ;
- plus de coolant → température, vapeur, pression et efficacité baissent ;
- `vent` réduit vapeur et pression sans passer sous zéro ;
- validation des bornes thermiques.

Les onze tests P3 couvrent :

| Test | Ce qu'il couvre |
| --- | --- |
| `steam_pressure_drives_rpm_toward_a_bounded_target` | pression/vapeur → régime qui monte vers une cible bornée et s'y stabilise |
| `load_scales_electric_power_and_no_load_freewheels` | `load = 0` → `0 kW` mais régime non nul ; `0,5` et `1,0` → puissance électrique croissante et bornée |
| `zero_steam_stops_rpm_shaft_and_electric_power` | vapeur et pression nulles → régime, arbre et électricité retombent à zéro |
| `overpressure_relief_holds_pressure_and_drops_efficiency` | surpression → soupape qui tient la pression et rendement turbine qui chute |
| `efficiency_is_bounded_for_extreme_inputs` | rendement toujours dans `0..=0,45`, y compris NaN, infinis, 0 bar et 5 000 °C |
| `ten_thousand_substeps_stay_finite` | 10 000 sous-pas complets thermique + turbine : tout reste fini et borné |
| `turbine_steps_are_deterministic` | deux états identiques → mêmes bits pour régime, puissances, rendement, vapeur et pression |
| `validation_refuses_non_finite_and_out_of_range_values` | bornes régime/puissances/charge/rendement, `set_load` borné |
| `nbt_v3_migrates_to_v4_with_safe_turbine_defaults` | v3 → v4 : champs P2 conservés, turbine à zéro |
| `turbine_command_arguments_are_bounded` | `0`, `0,5`, `1` acceptés ; NaN, ±inf, `-0,1`, `1,1`, manquant, mauvais type refusés |
| `describe_reports_the_turbine_values` | `info` contient régime, puissances, charge et rendement turbine |

Les tests P0/P1/P2 adaptés couvrent aussi le round-trip NBT v4, les migrations
v1 → v4 et v2 → v4, les refus de précurseurs/temps/champs thermiques/champs
turbine, le tick qui avance neutronique, thermique et turbine puis publie la
version 4, le `set` qui conserve les précurseurs à flux constant, les refus de
`step`, `coolant` et `vent`, et les douze tests P0.

Le `FakeHost` du SDK ne fournit pas de stockage NBT de block entity
(`block_entity_data`/`replace_data`), donc le chemin succès de `set`/`step`/
`coolant`/`vent`/`turbine` et la lecture de `info` ne sont pas couverts par un
faux monde. Le codec, le tick, la publication et les refus sont testés ;
`replace_data` réel ne l'est qu'au niveau API. C'est une limite du double de
test, pas du mod.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/goingnuclear-p3`, SDK repris de `/work/goingnuclear-p2` et jamais poussé
dans le Vault.

```sh
cargo horizon-mod check
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/goingnuclear.hmod
```

Résultats mesurés :

- `cargo horizon-mod check` : passes hôte et `wasm32-unknown-unknown` vertes,
  218 items de l'API, quatre constructions champ par champ signalées dans les
  tests (`BlockEntityTickEvent`, `BlockEntityUpdateTagEvent`,
  `RegisterCommandsEvent`, `RunModCommandEvent`) ;
- `cargo test` : **50 tests, 0 échec** ;
- `cargo fmt --check` et `cargo clippy --all-targets -- -D warnings` : propres ;
- `cargo horizon-mod build` : `./target/horizon-mod/goingnuclear.hmod` ;
- `cargo horizon-mod check target/horizon-mod/goingnuclear.hmod` : paquet
  `0.4.0` valide, non signé, source native non exécutée par le registry check.

La taille et le SHA-256 exacts du paquet final sont dans
`reports/workstreams/goingnuclear.md`. Le README est lui-même embarqué dans le
paquet : y inscrire son propre digest créerait une référence circulaire (le
fichier changerait le paquet, donc le digest).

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
  de xénon, de bore, de fluide réel, de bloc turbine ni de rayonnement.
- **Vapeur et pression de laboratoire** : kilogrammes et bar simulés dans le
  NBT, sans capability fluide, tuyau, réservoir ni client de fluide. Le débit
  turbine est un nombre dérivé ; la vapeur prélevée est retirée du compteur.
- **Turbine numérique seulement** : aucun bloc turbine, aucun arbre Create,
  aucune rotation, aucun générateur physique, aucune connexion Power Grid,
  aucune tension ni courant. La puissance électrique est une valeur persistée.
- **Rendement turbine non exploité par un autre système** : il sert à calculer
  la puissance d'arbre et à l'affichage ; rien ne le transmet à un réseau.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p3
# copier cette arborescence dans /work/goingnuclear-p3 (sans .horizon, target ni .hmod)
cd /work/goingnuclear-p3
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
