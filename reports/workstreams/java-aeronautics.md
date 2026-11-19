# Oracle Java — propulsion et portance Aeronautics 1.3.0

Date : 19 novembre 2026. Instance : **CT 153 `cogtopia-java-oracle`** (10.10.10.61,
4 vCPU, 12 Gio), monde neuf `/srv/java-oracle-aero`, ports **25569 jeu / 25576 RCON**.
Le monde de l'oracle Sable (`/srv/java-oracle/world`, 25568/25575) n'a **pas** été
touché.

Statut : **courbe `T(ω)` mesurée (4ᵉ passe)**. En construisant le rig **après**
`/sable assemble area` (§10), le rotor du propeller bearing tourne normalement :
`T` est **linéaire en ω** (8/16/32/64 tr/min, signe selon le sens) et suit
**`n_sail^0.67`**, pas `n^1.5`. Loi libre : `T = 3.409·ω^1.0598·n^0.6745`
(RMSE 5.4 N). Le rotor figé de §9 était un **artefact de montage avant
assemblage**, pas une limite du mod ; les joueurs ne le rencontrent pas. La
**portance du ballon chaud est nulle** avec un brûleur correctement alimenté ;
`lift_slope` et `stall_aoa` restent **`null`** faute de blocs d'aile dans le JAR.

Aucun code, classe, texture ni asset de mod n'a été copié dans le vault. Seuls des
JSON de nombres, des transcripts de commandes et des extraits de log y figurent.

## 1. Plan de travail

1. Inventorier les blocs et les états depuis le JAR (lang, blockstates, tags, recettes)
   sans décompiler.
2. Copier la configuration de l'oracle dans `/srv/java-oracle-aero`, changer les ports,
   générer un monde plat neuf.
3. Monter une scène minimale sans joueur : `setblock` + `/sable assemble area`, mesure
   par `/sable info` et `/tick sprint 1`.
4. Balayer les hélices (type de sail, nombre de blocs, RPM) puis le ballon chaud.
5. Arrêter proprement, conserver le monde, écrire les JSON et ce rapport.

## 2. Installation

```sh
# sur CT 153
mkdir -p /srv/java-oracle-aero
cd /srv/java-oracle
for d in mods libraries config defaultconfigs kubejs local; do cp -a "$d" /srv/java-oracle-aero/; done
cp -a start.sh user_jvm_args.txt unix_args.txt server.properties eula.txt ops.json /srv/java-oracle-aero/
cd /srv/java-oracle-aero
sed -i "s/^server-port=.*/server-port=25569/; s/^rcon.port=.*/rcon.port=25576/" server.properties
sed -i "s|cd /srv/java-oracle$|cd /srv/java-oracle-aero|" start.sh
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
# [10:01:23] [Server thread/INFO] [minecraft/DedicatedServer]: Done (2.998s)! For help, type "help"
```

Aucune dépendance manquante, aucun correctif. Client RCON minimal en Python
(`/root/rcon.py`, protocole Source standard) parce que `mcrcon` n'est pas installé.

Deux pièges de la plateforme, confirmés :

- **`@l` seul ne veut pas dire « le dernier »** : il résout le sub-level le plus
  proche de la source de commande (l'origine du monde pour RCON). Il faut
  `/sable name set @l <tag>` juste après l'assemblage puis
  `/sable info @l[name=<tag>]`, sinon on relit un ancien corps.
- **`/sable remove @l` ne retire que les sub-levels chargés.** Les corps hors des
  chunks force-loadés restent dans le monde sauvegardé. Il faut
  `forceload add` autour de la zone de test avant de purger.

Chunks de travail : `execute in overworld`, `forceload add` sur 64→128 puis
176→288, essais à `x≈200..280`, `z≈200..280`, `y=200..300`.

## 3. Commandes exactes de la scène

Montage type « hélice horizontale, poussée +X », entièrement en blocs posés :

```text
fill   200 199 199 204 201 201 minecraft:air
setblock 200 199 199..201 201 minecraft:stone        (plaque 3x3, 9 blocs, masse 18.0)
setblock 201 200 200 create:creative_motor[facing=east]
setblock 202 200 200 create:shaft[axis=x]
setblock 203 200 200 aeronautics:propeller_bearing[facing=east]
setblock 204 200+dy 200+dz simulated:white_symmetric_sail   (plan 3x3 ou 5x5)
data merge block 201 200 200 {Speed:128.0f,ScrollValue:128}
sable assemble area 200 199 199 204 201 201
sable name set @l <tag>
# mesure
tick sprint 1
sable info @l[name=<tag>]      -> Position, Mass, Linear Velocity, Angular Velocity
```

Le corps est en **chute libre** : la gravité n'agit que sur Y, donc `vx` est une
mesure propre de la poussée. `dt = 1/20 s`, un échantillon par `tick sprint 1`.

## 4. Ce que le JAR publie (sans décompiler)

Blocs et états utiles (détail dans `raw/aeronautics_blocks.txt`) :

| Bloc | Nom | États |
|---|---|---|
| `aeronautics:propeller_bearing` | Propeller Bearing | `facing` (6) |
| `aeronautics:gyroscopic_propeller_bearing` | Gyroscopic Propeller Bearing | `facing` (6) |
| `aeronautics:wooden_propeller` / `andesite_propeller` | Wooden / Andesite Propeller | `facing` (6) + `reversed` |
| `aeronautics:smart_propeller` | Smart Propeller | `axis` (x\|z) + `ceiling` + `reversed` |
| `aeronautics:adjustable_burner` | Hot Air Burner | `powered` + `variant` (fire\|soulful) |
| `aeronautics:steam_vent`, `levitite`, `*_envelope` | Steam Vent, Levitite, enveloppes | — |
| `simulated:*_symmetric_sail` | Symmetric Sail | `axis` (x\|y\|z) |

Il n'existe **aucun tag « sail » dans le JAR aeronautics** : les ailes valides sont
`#create:windmill_sails` (Create) et `simulated:*_symmetric_sail` (Simulated).
Le tag `aeronautics:airtight` = `#aeronautics:envelope` + `#minecraft:wool`, et sert
au matériau flottant `aeronautics:simple_drag` (`lift_strength 0.0`, `scale 0.33`).

La formule publiée par le wiki (oldid 487, 2026-09-01) sert d'hypothèse de lecture :

```text
thrust  = v * C_T * (n_sail)^1.5 * (1 - V/airflow) * bar
airflow = sqrt(n_sail) * v * C_A
bar     = exp(-0.004 * (y - 63))
C_T = physics.propellerBearingThrust = 0.2
C_A = physics.propellerBearingAirflow = 0.05
```

L'unité annoncée (« pixelnewtons ») n'est pas SI : la formule ne sert qu'à
interpréter les rapports, pas à prédire des newtons.

## 5. Ce qui a été mesuré

### 5.1 Détection des ailes — trois comportements distincts

Lecture du block entity **avant** assemblage (champ `LastException`, `Running`,
`AddedStress`) :

| Remplissage du plan devant le bearing | Compteur `not_enough_sails` | `Running` |
|---|---:|---|
| `minecraft:white_wool`, 1 bloc | **1.0** / 2 | 0b |
| `minecraft:white_wool`, 3×3 (9 blocs) | **1.0** / 2 | 0b |
| `minecraft:white_wool`, 5×5 (25 blocs) | **0.0** / 2 | 0b |
| `minecraft:white_wool`, 2 blocs séparés | 0.0 / 2 | 0b |
| `create:white_sail`, 1 / 9 / 25 blocs | OK | **1b** |
| `simulated:white_symmetric_sail`, 3×3 | OK | **1b** |
| `aeronautics:wooden_propeller` (plan 3×3) | 0.0 / 2 | 0b |
| `aeronautics:smart_propeller[axis=x]` | 0.0 / 2 | 0b |

Deux conséquences :

1. **La laine est cassée** dans ce couple Create 6.0.10 / Aeronautics 1.3.0 : le
   compteur reste bloqué à 1.0 (ou tombe à 0) et le minimum de 2 n'est jamais
   atteint, donc le bearing ne tourne jamais. C'est exactement le symptôme de
   l'issue publique #1177 (« Propeller bearing does not properly detect sails »).
2. Les blocs `aeronautics:*_propeller` ne comptent **pas** comme ailes : ce sont
   des hélices décoratives, pas des surfaces de poussée.

Stress cinétique observé (`AddedStress`, avant assemblage) : 18.0 SU pour
9 `white_sail` (2.0/bloc), 6.0 SU pour 9 `symmetric_sail`, 10.0 SU pour 25,
14.0 SU pour 49 → **non proportionnel au nombre de blocs** (probablement une
métrique de rayon). Le stress réseau vaut `AddedStress × RPM`
(18 × 128 = 2304.0 exactement).

Masses mesurées au passage : `minecraft:stone` 2.0, `simulated:*_symmetric_sail`
**1.0**, `aeronautics:white_envelope` 0.25, `aeronautics:adjustable_burner` 4.0,
`minecraft:redstone_block` 0.5 — cohérentes avec la table statique de l'oracle
Sable.

### 5.2 Poussée — `create:white_sail` : exactement zéro

Bearing `Running: 1b`, `Angle` qui avance, 18 SU consommés, mais :

```text
t=0  m=20.5 v=(0.00000, -3.25495, 0.00000)
t=1  m=20.5 v=(0.00000, -5.37662, 0.00000)
t=2  m=20.5 v=(0.00000, -6.94300, 0.00000)
t=3  m=20.5 v=(0.00000, -8.99888, 0.00000)
```

`vx` est **exactement** 0.00000 à chaque tick. Identique avec le
`gyroscopic_propeller_bearing`. Une hélice en `create:white_sail` tourne donc
sans pousser.

### 5.3 Poussée — `simulated:*_symmetric_sail` : mesurée

Plan **5×5** (25 blocs), masse **22.0**, axe +X, chute libre, `dt = 0.05 s` :

| tick | vx (m/s) | vy (m/s) |
|---:|---:|---:|
| 0 | −0.0008 | −3.141 |
| 1 | 0.316 | −4.290 |
| 2 | 0.176 | −5.582 |
| 3 | 1.489 | −5.130 |
| 4 | 3.812 | −5.052 |
| 5 | 4.594 | −5.324 |
| 8 | 5.069 | −10.522 |
| 12 | **5.418** | −16.391 |
| 14 | 5.090 | −20.076 |

Plan **3×3** (9 blocs), même masse :

| tick | vx (m/s) |
|---:|---:|
| 0 | −0.0008 |
| 1 | 0.369 |
| 2 | 0.410 |
| 3 | 0.391 |
| 5 | 0.395 |
| 8 | 0.935 |

Chiffres clés :

| Grandeur | 25 blocs (5×5) | 9 blocs (3×3) |
|---|---:|---:|
| accélération max mesurée | **46.5 m/s²** (t3→t4) | 7.4 m/s² (t0→t1) |
| force max | **1 022 N** | 163 N |
| vitesse de saturation | **5.42 m/s** | 0.40 m/s |
| fit `T(v) = T0·(1 − v/A)` | **T0 ≈ 2 179 N, A ≈ 4.99 m/s** | T0 ≈ 163 N, A ≈ 0.40 m/s |

Le fit à deux points (t3→t4 et t4→t5) donne `T0 = 2 179 N` et `A = 4.99 m/s`
pour 25 blocs ; c'est cohérent avec le plafond observé à 5.42 m/s. Pour 9 blocs
le plafond est atteint dès le 2ᵉ tick, donc `A ≈ 0.40 m/s`.

Au-delà du plafond, `vx` **décroît** : le corps prend du tangage
(`ω_z` passe de +2.37 à −1.08 rad/s) et la poussée bascule hors de l'axe.

### 5.4 Le RPM n'est pas contrôlable après assemblage

Le creative motor porte bien `Speed`/`ScrollValue` = 32/64/128/256 avant
l'assemblage (vérifié par `data get block`), et le bearing affiche
`LastGenerated` et `RotationSpeed` cohérents. **Après `/sable assemble area`,
les quatre trajectoires sont identiques au chiffre près** : la vitesse du moteur
n'est pas restaurée sur le sub-level.

Essayé aussi : bridage par `create:clutch` + `minecraft:daylight_detector`
(midi = débrayé, minuit = embrayé), assemblage à midi puis `/time set midnight`
→ `vx` reste 0.0000 sur 20 ticks. Et `ScrollValue` du bearing forcé à 0 ou 1
avant assemblage : aucune différence.

## 6. Ce qui n'a pas pu être mesuré, et pourquoi

| Grandeur | Résultat | Raison exacte |
|---|---|---|
| `thrust_n` en fonction du RPM | **`null`** | **tranché en §8** : le creative motor perd sa vitesse au passage sur le sub-level, et le train d'engrenages est ramené à 1:1 dans le plot (−8 et −32 tr/min donnent des trajectoires identiques). Un seul point post-assemblage, 16 tr/min (défaut du moteur, mesuré avant assemblage avec un speedometer). |
| `lift_slope` | **`null`** | le JAR aeronautics ne publie aucun bloc d'aile/gouvernail ; les seules surfaces testables sont des hélices. Un balayage d'incidence demanderait des `symmetric_sail` en incidence, ce qui n'est pas un profil d'aile. |
| `stall_aoa` | **`null`** | idem. |
| portance ballon chaud | **`null`** (mesurée nulle) | brûleur `IsPowered=1b`, `SignalStrength=15`, `ScrollValue=500` (max config), coque creuse 5×5×5 de 98 `white_envelope` : aucune portance, le corps tombe. Coque pleine 3×3×3 : idem. Le bloc ne publie que `IsPowered`/`ScrollValue`/`SignalStrength`, aucun champ de gaz chaud lisible. |
| poussée par type d'hélice | partiel | `white_sail` = 0 N ; `symmetric_sail` = mesuré ; `aeronautics:wooden_propeller` et `smart_propeller` ne sont pas des ailes (compteur 0). |

Le ballon, chiffré : coque creuse **98 blocs**, masse **24.5**, chute libre

```text
t=0   y=300.03  vy=-3.07
t=20  y=272.10  vy=-14.79
t=40  y=232.30  vy=-15.15
t=80  y=162.82  vy=-11.90
t=120 y=107.67  vy=-9.55
t=160 y= 62.46  vy=-7.99
```

La vitesse se stabilise vers −8 m/s (traînée `simple_drag`, `scale 0.33`), sans
jamais remonter. Avec le brûleur alimenté dans le volume (masse 29.0), la chute
est plus franche encore.

> Un run intermédiaire a montré un corps immobile à `y = 283.50`, `v = 0`, avec de
> l'air au-dessous. **Non reproduit** sur deux essais propres : je ne le retiens
> pas comme mesure de portance (détail dans `raw/aeronautics_balloon.txt` §E).

## 7. Ce que cela donne pour `aeronautics-core`

### 7.1 Coefficients équivalents

Le noyau Rust calcule `T = thrust_coeff · ρ · n² · D⁴` (n en tr/s). Aeronautics
est **linéaire en ω** avec un facteur d'avance `(1 − V/airflow)`, et l'exposant
observé sur le nombre de blocs est ≈ **2.5**, pas 1.5.

Avec les hypothèses explicites ci-dessous (les seules qui rendent la comparaison
possible) :

| Cas | D | ρ (y≈195) | ω supposé | T mesuré/modélisé | `thrust_coeff` équivalent |
|---|---:|---:|---:|---:|---:|
| 5×5, 25 sails | 5 m | 0.723 kg/m³ | 191 tr/min | 2 179 N | **0.48** |
| 5×5, 25 sails | 5 m | 0.723 | 256 tr/min | 2 179 N | 0.27 |
| 5×5, 25 sails | 5 m | 0.723 | 128 tr/min | 2 179 N | 1.06 |
| 3×3, 9 sails | 3 m | 0.723 | 191 tr/min | 163 N | 0.027 |

- `ρ = 1.225 × bar(195) = 1.225 × 0.590 = 0.723 kg/m³`.
- `ω = 191 tr/min` est **déduit** de la formule publiée `airflow = sqrt(n)·ω·C_A`
  avec `airflow = 4.99` et `C_A = 0.05` — ce n'est pas une lecture directe.
- La fourchette 0.27–1.06 vient de l'incertitude sur le RPM réel du sub-level.

**Conséquence structurelle** : un `thrust_coeff` constant ne peut pas reproduire
les deux hélices. Le rapport `D⁴` prédit 7.7 entre 3 m et 5 m, la mesure donne
**13.4**. Et `n_sail^1.5` prédit 4.6 pour 9→25 blocs, la mesure donne 13.4
(≈ `n_sail^2.5`). Autrement dit : le noyau Rust sous-estime les grandes hélices,
et surestime les petites.

### 7.2 Ce qu'il faudrait changer dans le noyau

1. Remplacer `T = Ct·ρ·n²·D⁴` par la forme d'Aeronautics
   `T = k · ω · n_sail^2.5 · (1 − V/airflow) · bar(y)`, avec `airflow` dépendant
   de `sqrt(n_sail)·ω`.
2. Exposer un `advance_speed` (vitesse axiale) dans `Propeller` : c'est lui qui
   fixe le plafond à 5.42 m/s pour 25 blocs. Le noyau actuel n'a aucun terme
   d'avance, donc il pousse indéfiniment.
3. `lift_slope` et `stall_aoa` restent **`null`** : aucune mesure ne les contraint.

## 8. Suivi RPM — 2ᵉ passe (19 nov. 2026)

> **Correction apportée par la 3ᵉ passe (§9).** Cette passe conclut à tort que le
> rapport d'engrenages est perdu après assemblage. Avec l'accès au plot, on lit
> **−8/−16/−32/+64 tr/min après assemblage**, identiques aux lectures d'avant
> assemblage : le rapport **est préservé**. Les trajectoires identiques venaient
> du **rotor figé** du bearing, pas du train d'engrenages. Les conclusions
> « rapport perdu » (§8.3) et « 16 tr/min seulement » sont **retirées**.

Objectif : fermer la question laissée ouverte en §5.4 et §6 (poussée en fonction
du RPM). Deux instruments ajoutés : un **`create:speedometer`** dans le réseau
cinétique et un **train d'engrenages de rapport connu**. Résultat : le RPM reste
non réglable après assemblage, mais la raison est maintenant établie par la
mesure, et la dépendance au nombre de sails est tranchée.

### 8.1 Le speedometer, et comment il se branche

`create:speedometer` est une jauge traversée par l'arbre (même famille que
`AbstractShaftBlock`). Sur un arbre selon X, seuls quatre états rejoignent le
réseau cinétique : `facing` ∈ {up, down, north, south} avec
`axis_along_first=true` (network Size 3 au lieu de 2 ; sinon `Speed` reste à 0.0).
État retenu, celui de toutes les mesures :

```text
create:speedometer[facing=up,axis_along_first=true]
```

Lecture avant assemblage (`/data get block`) : `{Speed: 16.0f, Value: 0.24f,
Source:[I; 342,-56,340]}` — le creative motor par défaut sort bien **16 tr/min**.

Deux pièges confirmés :

- `Speed` dans le NBT d'un bloc cinétique est la **vitesse courante du réseau**,
  réécrite à chaque tick ; ce n'est pas un champ réglable.
- `data merge block` sur un bloc cinétique **casse le réseau quand il est déjà
  établi** : le moteur passe à `{Speed: 0.0f}` et s'arrête ; le bearing passe à
  `Speed: 0.0` et se détache (`RotationSpeed` décroît de 1.4 à 0.2). Un merge
  fait juste après le `setblock`, avant le premier tick du réseau, peut tenir
  (c'est ce que la 1ʳᵉ passe avait observé). Le point qui compte ici : le plot
  **ignore la valeur à l'assemblage** et repart du défaut 16 tr/min — la poussée
  non nulle mesurée ci-dessous avec un moteur retombé à `Speed: 0` le prouve.

### 8.2 Train d'engrenages : cinq rapports mesurés au speedometer

Montage : plaque en x=416, moteur en x=417, engrenages en x=418/419, jauge puis
bearing. Arbres selon X ; positions notées `(dy,dz)` depuis la ligne du moteur.

| Rapport | Train | Speedometer (avant assemblage) |
|---|---|---:|
| 1:1 | small(0,0) → small(0,1) | **−16.0 tr/min** |
| 2:1 | large(0,0) → small(1,1) | **−32.0 tr/min** |
| 1:2 | small(0,0) → large(1,1) | **−8.0 tr/min** |
| 4:1 | large→small ; large→small | **+64.0 tr/min** |
| 1:4 | small→large ; small→large | **+4.0 tr/min** |

Le signe est le sens de rotation (un maillage le retourne). Ces cinq points sont
des lectures réelles, toutes issues du moteur par défaut à 16 tr/min.

### 8.3 Après assemblage : speedometer illisible, et rapport perdu

La lecture directe échoue, avec l'erreur exacte :

```text
/data get block <x y z>  ->  The target block is not a block entity
```

La jauge était **dans** la zone assemblée (sur l'arbre du bearing). La variante
« jauge à l'extérieur » est impossible : les blocs assemblés sont retirés du
monde (mesuré : `The target block is not a block entity` à leur position
d'origine), donc un arbre extérieur ne peut pas traverser la frontière.

Les blocs assemblés sont retirés du monde et stockés dans un **plot interne**
(`global_plot=10000,NNNN`). Il n'existe pas de dimension de plot
(`execute in sable:plot` → `Unknown dimension 'sable:plot'`), `/data get
sub_level` ne rend que les *auxiliary sub-level data* (`{}`), et `help sable`
n'expose aucun accès aux block entities. Le fichier `world/sublevels/*.slvls`
est un format binaire propre à Sable (ni zlib, ni NBT en clair) : non exploité.

**Le rapport d'engrenages ne survit pas non plus** *(affirmation retirée en §9 : il survit)*. Même plaque, même bearing,
25 sails, seul le train change :

| Train (RPM mesuré avant assemblage) | Force axiale au front de poussée | Force axiale moyenne t=5→25 | vx max |
|---|---:|---:|---:|
| 1:2 (**−8 tr/min**) | 1 185.2 N | 145.5 N | 1.912 m/s |
| 2:1 (**−32 tr/min**) | 1 184.9 N | 145.5 N | 1.912 m/s |
| 1:1 (−16 tr/min) | 1 037.4 N | 158.8 N | 1.967 m/s |
| sans engrenage | 1 032.7 N | — | — |

Les trajectoires **−8 tr/min** et **−32 tr/min** sont identiques au bruit f32
près : `max|Δvx| = 1.4e-4 m/s` sur 26 ticks. Un rapport 4× donnerait une poussée
4× ; le rapport mesuré est **1.00**. Le plot reconstruit donc le réseau en
**1:1** (ou jette le modificateur de vitesse). Insérer une paire 1:1 ne change
rien (1 037 vs 1 033 N), ce qui va dans le même sens.

### 8.4 Poussée mesurée au seul point atteignable (16 tr/min)

Protocole **gelé** pour la reproductibilité : `/tick freeze`, construction,
`/tick sprint 14`, assemblage, puis `/tick sprint 1` entre chaque relevé
`/sable info`. Le réseau du plot met **~5 ticks** après l'assemblage avant de
produire sa force (pic brutal au tick 5). Deux passes du même montage 9 sails
sont **bit à bit identiques** (`max|Δvx| = 0.0` sur 24 ticks).

Montage : plaque 7×7 de pierre (49 blocs) centrée sur l'axe de l'hélice,
`creative_motor[facing=east]` (16 tr/min) → shaft → speedometer →
`aeronautics:propeller_bearing[facing=east]` → plan carré de
`simulated:white_symmetric_sail` (axis=y par défaut) en x+1. Axe +X,
`g = 10.951 m/s²`, `dt = 1/20 s`.

| Sails | Masse | Force axiale au front (1 tick) | Force latérale au front | Force axiale moyenne t=5→fin | vx max |
|---:|---:|---:|---:|---:|---:|
| 9 (3×3) | 103.0 | **1 051.0 N** | 1 129.9 N | **63.4 N** | 1.064 m/s |
| 25 (5×5) | 106.5 | **1 032.7 N** | 1 255.6 N | **147.0 N** | 1.725 m/s |
| 49 (7×7) | 112.0 | **1 049.0 N** | 1 584.4 N | **221.3 N** | 2.439 m/s |

Deux lectures :

1. **Le pic de front est constant** (~1.04 kN) quel que soit le nombre de sails :
   c'est un transitoire de démarrage du réseau dans le plot, pas la poussée
   stationnaire. Il coïncide avec le pic de la campagne précédente
   (46.5 m/s² × 22 = 1 023 N), ce qui confirme que **la campagne précédente
   tournait déjà à 16 tr/min** et que son `T0 = 2 179 N` était un artefact de
   tangage.
2. **La force n'est pas axiale** : au tick de poussée, `Fy ≈ 1.1–1.6 kN`, soit
   un vecteur à **45–55° de l'axe +X**. Le corps prend du tangage
   (`ωz → 1.3 rad/s`), la poussée bascule et `vx` décroît après le pic. La
   vitesse de saturation n'est donc **pas atteinte** avant le basculement :
   `saturation_speed = null` (mesuré comme non observable, pas inventé).

Contrôles négatifs (même protocole) :

- 25 sails **sans bearing** (collées à la plaque) : `vx` reste ~0 puis dérive
  **négative** (−0.279 m/s à t=13) — une surface statique ne pousse pas.
- motor + bearing **sans sails** : `Running:0b`, `vx = 0.0000` sur 8 ticks.
- état `axis` des sails : `axis=x` → `vx` **exactement 0.0000** (bearing non
  entraîné) ; `axis=y` (défaut) → poussée ; `axis=z` → ~−0.011 m/s, négligeable.

### 8.5 Fit : ni `n^1.5`, ni `n^2.5`

Point de fonctionnement : `ω = 16 tr/min = 1.6755 rad/s`, `bar(y=100) = 0.862`,
`C_T = 0.2`.

| Modèle | n=9 | n=25 | n=49 | Rapport 25/9 |
|---|---:|---:|---:|---:|
| **Mesuré** (moyenne axiale) | 63.4 N | 147.0 N | 221.3 N | **2.32** |
| Publié `ω·C_T·n^1.5·bar` | 7.8 N | 36.1 N | 99.1 N | 4.63 |
| Résidu | +55.6 N | +110.9 N | +122.2 N | — |
| Empirique `T0 ∝ n^2.5` (ancré à 9) | 63.4 N | 815.3 N | 4 385.0 N | 12.86 |
| Résidu | 0 | −668.3 N | −4 163.7 N | — |

Aucun des deux ne tient : le modèle publié se trompe de **×2.2 à ×8.1** sur le
niveau absolu et prédit un rapport 4.63 au lieu de 2.32 ; la loi `n^2.5` prédit
un rapport 12.86 et surestime 25 et 49 sails d'un facteur 5.5 à 20. Un ajustement
libre sur les trois points donne `T ≈ 12.6 · n_sail^0.745` — mais cet exposant
reste **effectif** : il mélange la poussée axiale et la charge latérale rotative
qui fait basculer le corps.

### 8.6 Ce que cela change pour §7.1

La fourchette `thrust_coeff` **0.27–1.06** de §7.1 reposait sur `ω = 191 tr/min`
*déduit* de la formule d'airflow, elle-même non validée. Cette déduction tombe :
le RPM réel n'est pas observable et le rapport d'engrenages ne survit pas. Les
coefficients équivalents de §7.1 doivent donc être lus comme **non soutenus**
(`null` en pratique) tant que le RPM post-assemblage n'est pas mesurable.

### 8.7 Ce qui reste `null`, et ce qui débloquerait

| Grandeur | État | Raison exacte |
|---|---|---|
| `thrust_n(RPM)` | **`null`** (confirmé §9) | un seul point atteignable dans cette passe ; la 3ᵉ passe montre que le RPM est réglable mais que le rotor du bearing ne tourne pas |
| `saturation_speed` | **`null`** | le corps bascule (ωz → 1.3 rad/s) avant d'atteindre l'équilibre |
| `thrust_coeff` absolu | **`null`** | dépend du RPM réel et de la composante axiale, tous deux non mesurés |
| loi en `n_sail` | **mesurée, non conforme** | `n^0.745` effectif ; ni 1.5 ni 2.5 |

Pour débloquer, par ordre de valeur : (1) une commande Sable qui expose les
block entities du plot (ou `/data get block` sur les coordonnées de plot) ;
(2) une version Sable/Create qui sérialise l'état du réseau cinétique
(modificateur de vitesse) dans le plot ; (3) un montage **contre-rotatif**
(deux hélices inversées) pour annuler la charge latérale à 1/rev et moyenner
sur un tour ; (4) un bloc d'aile dont la force est réellement axiale.

## 9. Suivi RPM — 3ᵉ passe : accès au plot (19 nov. 2026)

> **Correction apportée par la 4ᵉ passe (§10).** L'affirmation « le rotor ne
> tourne pas dans le plot » n'est vraie que pour un montage **assemblé avec** le
> rotor. En plaçant le bearing **après** `/sable assemble area`, `Angle` et
> `RotationSpeed` avancent normalement et la courbe `T(ω)` est mesurable. Le
> §9.3 reste exact pour le montage « tout construit avant assemblage ».

L'atelier Offroad a montré que les block entities assemblés sont lisibles par
`/data get block` à leurs **coordonnées de plot**. C'est vérifié ici, et cela
change deux conclusions de la 2ᵉ passe.

### 9.1 Correspondance monde → plot

Mesurée sur six sub-levels, elle est simple :

```text
plot_x = GX*2048 + 1032 + (world_x - bbox_min_x)
plot_y = 128            + (world_y - bbox_min_y)
plot_z = GZ*2048 + 1032 + (world_z - bbox_min_z)

GX,GZ = global_plot rendu par /data get sub_level @l[name=<tag>]
bbox_min = coin minimum du corps assemblé
```

| global_plot | base du plot | speedometer (plot) | BE lu |
|---|---|---|---|
| 10000,10003 | 20481032,128,20487176 | 20481035,131,20487179 | `create:speedometer` |
| 10000,10004 | 20481032,128,20489224 | 20481035,131,20489228 | `create:speedometer` |
| 10000,10005 | 20481032,128,20491272 | 20481035,132,20491276 | `create:speedometer` |
| 10000,10006 | 20481032,128,20493320 | 20481035,132,20493324 | `create:speedometer` |
| 10000,10007 | 20481032,128,20495368 | 20481036,133,20495373 | `create:speedometer` |
| 10000,10008 | 20481032,128,20497416 | 20481036,133,20497421 | `create:speedometer` |

Le blocage « pas d'accès au plot » de §8.3 est **levé**. `/data merge block`
fonctionne aussi, mais **détache les blocs cinétiques** de leur réseau
(`Speed → 0.0f`), et `/setblock ... replace` sur un bloc du sub-level est refusé
(`Could not set the block`). Un **nouveau** bloc peut en revanche être posé dans
le plot (un speedometer neuf a été créé et lu), mais il ne rejoint pas le réseau
existant.

### 9.2 Le RPM est réglable et lisible après assemblage

Même arbre, même speedometer, lu avant **et** après `/sable assemble area` :

| Train | Avant assemblage | Après assemblage | Stress réseau |
|---|---:|---:|---:|
| 1:1 small-small | −16.0 tr/min | **−16.0 tr/min** | 64.0 |
| 2:1 large-small | −32.0 tr/min | **−32.0 tr/min** | 128.0 |
| 1:2 small-large | −8.0 tr/min | **−8.0 tr/min** | 32.0 |
| 4:1 deux étages | +64.0 tr/min | **+64.0 tr/min** | 256.0 |
| 1:4 deux étages | +4.0 tr/min | **+4.0 tr/min** | 16.0 |

Le stress vaut `AddedStress (4.0 SU) × RPM` : c'est bien la **vitesse du réseau**
qui est conservée, pas une valeur recopiée. Deux corrections nettes :

- **« le rapport d'engrenages est perdu » (§8.3) : retiré.** Il est préservé.
- **« 16 tr/min seulement » : retiré.** Quatre points (8/16/32/64) sont
  atteignables et mesurés.

### 9.3 Mais le rotor ne tourne pas dans le plot

NBT du `aeronautics:propeller_bearing` après assemblage, dans **toutes** les
configurations :

```text
{Angle: 0.0f, RotationSpeed: 0.0f, Speed: <RPM réseau>, LastGenerated: <RPM réseau>,
 Running: 1b, AddedStress: 4.0f, Source: [I; <pos du speedometer>]}
```

`Speed` et `LastGenerated` suivent bien le réseau (−8/−16/−32/+64), mais
**`Angle` et `RotationSpeed` restent à 0.0** : 30 ticks observés, avec et sans
`/tick freeze`. Au tick 0, ils portent encore l'état d'avant assemblage
(ex. `Angle −93.125336`, `RotationSpeed −8.991972`), puis sont remis à zéro au
premier tick du plot et n'avancent plus jamais.

Conséquence directe, même géométrie, seul le train change :

| Comparaison | Écart max sur vx |
|---|---:|
| **−8 vs −32 tr/min** (1:2 vs 2:1), 9 sails | **0.000000 m/s** (24 ticks) |
| idem, 25 sails | 0.000055 m/s (bruit f32) |
| idem, 49 sails | 0.000000 m/s |
| **+4 vs +64 tr/min** (1:4 vs 4:1), 25 sails | **0.000000 m/s** (20 ticks) |

Un facteur 4 et un facteur 16 de RPM ne changent **rien**. La force mesurée
n'est donc pas la poussée de l'hélice : c'est (a) un transitoire d'assemblage au
démarrage du réseau (tick 3→4 selon l'indexation, ~1.0–1.3 kN, indépendant du
RPM) plus (b) de l'aérodynamique de voilure statique.

### 9.4 Balayage 12 points (RPM réel lu dans le plot)

Même montage que §8.4 (plaque 7×7, axe +X, `g = 10.951 m/s²`), 24 ticks par run.
Le RPM post-assemblage est celui lu au speedometer du plot ; il est identique au
RPM d'avant assemblage dans les 12 runs.

| RPM | Sails | Masse | Fx front | Fy front | Angle | Fx moyen t=5→fin | vx max |
|---:|---:|---:|---:|---:|---:|---:|---:|
| −32 | 9 | 103.5 | 1 194.3 N | 1 395.1 N | 49.4° | 53.07 N | 1.108 |
| −16 | 9 | 103.5 | 1 082.0 N | 1 172.2 N | 47.3° | 67.46 N | 1.179 |
| −8 | 9 | 103.5 | 1 194.3 N | 1 395.1 N | 49.4° | 53.07 N | 1.108 |
| +64 | 9 | 104.5 | 976.7 N | 941.4 N | 43.9° | 33.25 N | 0.812 |
| −32 | 25 | 107.0 | 1 185.1 N | 1 540.8 N | 52.4° | 136.89 N | 1.790 |
| −16 | 25 | 107.0 | 1 079.4 N | 1 320.3 N | 50.7° | 156.25 N | 1.904 |
| −8 | 25 | 107.0 | 1 185.2 N | 1 541.4 N | 52.4° | 136.90 N | 1.790 |
| +64 | 25 | 108.0 | 996.4 N | 1 108.2 N | 48.0° | 100.26 N | 1.373 |
| −32 | 49 | 112.5 | 1 273.6 N | 1 909.4 N | 56.3° | 200.75 N | 2.281 |
| −16 | 49 | 112.5 | 1 140.8 N | 1 684.2 N | 55.9° | 223.31 N | 2.401 |
| −8 | 49 | 112.5 | 1 273.6 N | 1 909.4 N | 56.3° | 200.75 N | 2.281 |
| +64 | 49 | 113.5 | 1 067.5 N | 1 492.8 N | 54.4° | 156.26 N | 1.812 |

Les lignes −8 et −32 sont identiques au chiffre près ; les écarts avec −16 et
+64 viennent de la **géométrie** (le bearing est un cran plus haut/bas et le
couple de tangage change), pas du RPM.

### 9.5 Fits

Géométrie propre (1:2 et 2:1, même disposition de blocs), force axiale moyenne :

| Modèle | n=9 | n=25 | n=49 | Rapport 25/9 |
|---|---:|---:|---:|---:|
| **Mesuré** | 53.07 N | 136.90 N | 200.75 N | 2.58 |
| Publié `ω·C_T·n^1.5·bar` (ω mesuré) | 3.90 N (−8) / 15.61 N (−32) | 18.06 / 72.25 | 49.56 / 198.26 | 4.63 |
| Résidu publié | +49.2 / +37.5 | +118.8 / +64.6 | +151.2 / +2.5 | — |
| `T0 ∝ n^k` (k=0.797, A=9.57) | 53.07 N | 136.90 N | 200.75 N | 2.58 |
| Résidu | −2.1 N | +12.5 N | −11.9 N | — |

- **Modèle publié : ne tient pas.** RMSE **86.6 N** ; il prédit un facteur 4
  entre −8 et −32 tr/min alors que la mesure est **identique au bruit f32 près**
  (facteur 1.00). Pour coller aux 25 sails il lui faudrait ω = 60.6 tr/min, alors
  que la jauge lit 8.0 tr/min.
- **`T0 ∝ n^k` : k = 0.797**, résidus ±12 N — mais c'est la loi de la voilure
  **statique**, pas d'une hélice en rotation.
- **Loi libre `T = A·ω^a·n^b` : a = −0.0000, b = 0.7967, A = 9.57.** L'exposant
  ω est **nul** sur 8–32 tr/min ; le modèle publié exige a = +1 → rejeté.
- **Force hors axe** : 43.9° à 56.3° de +X au tick de poussée
  (`Fy` 0.94–1.91 kN contre `Fx` 0.98–1.27 kN), tangage `|ωz|` 1.07–1.35 rad/s.

### 9.6 Ce que cela change dans le rapport

- §8.3 et §8.7 : les phrases « rapport d'engrenages perdu » et « 16 tr/min
  seulement » sont **retirées** (voir l'encadré en tête de §8).
- Le blocage réel n'est plus « le RPM est introuvable » mais **« le rotor du
  propeller bearing ne tourne pas dans le plot »** : le RPM est parfaitement
  mesurable, il n'a simplement aucun effet sur la force.
- Pour débloquer `T(ω)` il faut soit une version Sable/Aeronautics qui tick le
  rotor dans le sub-level, soit un bloc de propulsion qui applique sa force à
  partir de `Speed` sans passer par la rotation. Le montage contre-rotatif
  proposé en §10.3 ne servirait à rien tant que le rotor est figé.

## 10. Suivi RPM — 4ᵉ passe : montage après assemblage (19 nov. 2026)

Hypothèse testée : le rotor figé de §9 était un artefact de construction **avant**
assemblage. Réponse : **confirmée**.

### 10.1 L'hypothèse est confirmée

Méthode qui marche, dans l'ordre :

1. poser une plateforme nue (15×15 de pierre), puis `/sable assemble area` ;
2. placer **ensuite** tout le rig aux **coordonnées de plot** avec `/setblock`
   (moteur, cogwheels, speedometer, bearing, sails), moteur en dernier.

Preuve que les blocs posés après coup rejoignent bien le corps : la masse passe
de **98.0** (plateforme seule) à **100.0** après un `minecraft:stone` posé dans
un espace libre du plot (+2.0 exactement). Le « Could not set the block » de §9
était une erreur de coordonnée (position à l'intérieur de la plaque), pas un
refus. **KubeJS n'a pas été nécessaire** : `/setblock` aux coordonnées de plot
suffit, y compris pour le block entity du bearing.

Le rotor tourne alors normalement. NBT du bearing, 16 tr/min :

| tick | Angle (°) | RotationSpeed | Speed |
|---:|---:|---:|---:|
| 0 | 2.42 | 1.5637 | 16.0 |
| 1 | 7.18 | 2.6180 | 16.0 |
| 2 | 13.52 | 3.3288 | 16.0 |
| 5 | 37.64 | 4.3491 | 16.0 |
| 8 | 65.00 | 4.6618 | 16.0 |
| 11 | 93.36 | 4.7576 | 16.0 |

`Angle` avance, `RotationSpeed` converge vers la vitesse du réseau (4.8°/tick à
16 tr/min), `LastGenerated` et `Speed` sont corrects. **Le rotor figé de §9
n'existe que si le bearing est compris dans la zone assemblée.** Un joueur pose
ses blocs sur le vaisseau déjà assemblé : il ne rencontre pas ce blocage. Le
« blocage rotor » de §9.6 est donc un **artefact de laboratoire**.

### 10.2 Protocole de mesure

La plaque 7×7 de §9.4 basculait sous le couple : les mesures étaient dominées par
le tangage. Ici la plateforme est un **15×15 de pierre (masse 450)**, qui absorbe
le couple (`|ωz| < 0.1` sur la fenêtre). Séquences :

```text
assemble plateforme nue -> setblock du rig dans le plot (moteur en dernier)
/sable paused true  ->  /tick sprint 25   (rotor à pleine vitesse, corps immobile)
/sable paused false ->  22 ticks, 1 tick par relevé /sable info
T0 = masse × moyenne de a_x dans le repère du corps (t=1..10), via Orientation
```

Les blocs du rig sont posés dans le plot, moteur en dernier, pour que le réseau
démarre au tick suivant. Deux passes du même point (16 tr/min, 9 et 25 sails)
sont **bit à bit identiques**.

### 10.3 Balayage 12 points (RPM réel lu au speedometer, après assemblage)

Plateforme 15×15 (masse ~455–465 selon les sails), axe +X, `bar(y=100) = 0.862`,
`T0` à V≈0.

| RPM | Sails | Masse | a_x corps (m/s²) | Fx |
|---:|---:|---:|---:|---:|
| −8 | 9 | 455.5 | 0.0286 | 13.03 N |
| −16 | 9 | 455.5 | 0.0579 | 26.40 N |
| −32 | 9 | 455.5 | 0.1162 | 52.93 N |
| +64 | 9 | 456.5 | −0.2284 | −104.25 N |
| −8 | 25 | 459.0 | 0.0553 | 25.37 N |
| −16 | 25 | 459.0 | 0.1172 | 53.82 N |
| −32 | 25 | 459.0 | 0.2421 | 111.11 N |
| +64 | 25 | 460.0 | −0.4829 | −222.15 N |
| −8 | 49 | 464.5 | 0.0743 | 34.52 N |
| −16 | 49 | 464.5 | 0.1741 | 80.89 N |
| −32 | 49 | 464.5 | 0.3786 | 175.87 N |
| +64 | 49 | 465.5 | −0.7889 | −367.25 N |

Le signe suit la rotation : à +64 tr/min la poussée est selon **−X**. Les pas
8→16→32→64 donnent des rapports de **2.03/2.00/1.97** (9 sails),
**2.12/2.06/2.00** (25) et **2.34/2.17/2.09** (49) : la poussée est **linéaire
en ω**.

### 10.4 Fits

- **ω** : exposant ajusté 1.000 / 1.044 / 1.135 par nombre de sails → **linéaire**.
  Le terme ω du modèle publié est **confirmé**.
- **n_sail** : à 16 tr/min, 26.40 / 53.82 / 80.89 N pour 9/25/49 → exposant
  **k = 0.664** (0.581–0.743 selon le RPM). **`n^1.5` est faux.**
- **Loi libre** (12 points, log-log) :
  `T = 3.409 · ω^1.0598 · n_sail^0.6745`, **RMSE 5.39 N**, résidu max 13.9 N.
- **Modèle publié, n = nombre de blocs, C_T = 0.2** : le coefficient ajusté vaut
  **0.199** (donc 0.2 est bien la bonne constante) mais la forme `n^1.5` se
  trompe : **RMSE 37.6 N**.
- **Modèle publié, n = `AddedStress` du bearing (= 2√n : 6/10/14)** :
  `T = ω · C_T_eff · (2√n)^1.5 · bar` avec **C_T_eff = 1.200** (6× la config),
  **RMSE 4.93 N**, résidu max 10.9 N. La forme colle, le coefficient non.
- Le terme `(1 − V/airflow)` n'est **pas contraint** : tous les points sont à V≈0.

### 10.5 Verdict de la 4ᵉ passe

- **Le rotor tourne** dès que le bearing est posé après l'assemblage : le
  blocage de §9 était un artefact de construction, pas une limite du mod.
- **`T ∝ ω` est confirmé** (exposant 1.00–1.06, signe selon le sens de rotation).
- **`T ∝ n^0.67`**, pas `n^1.5` : c'est le vrai désaccord avec le wiki. Si le
  `n_sail` de la formule est le `AddedStress` du bearing (2√n), la forme
  `n^1.5` redonne bien `n^0.75` et le modèle colle à 10 % — avec un
  `C_T_eff = 1.2` au lieu de 0.2.
- **Aucun contournement nécessaire pour les joueurs** : construire sur le
  vaisseau assemblé est le cas normal.

## 11. Livrables

```text
tests/java-oracles/
  aeronautics_runtime.json          source, protocole, rows, derived, rpm_curve, rpm_sweep, rpm_postbuild, blockers
  raw/aeronautics_blocks.txt        inventaire JAR : blocs, etats, tags, formule
  raw/aeronautics_propeller.txt     detection des sails + balayages de poussee
  raw/aeronautics_balloon.txt       coques et bruleur, portance nulle
  raw/aeronautics_rpm_speedometer.txt  2e passe : speedometer, engrenages, erreur post-assemblage
  raw/aeronautics_rpm_thrust.txt       2e passe : protocole gele, 9/25/49 sails, 1:1 1:2 2:1
  raw/aeronautics_rpm_plot_speedometer.txt  3e passe : mapping plot, RPM pre/post, rotor figé
  raw/aeronautics_rpm_plot_thrust.txt       3e passe : 12 runs (4 RPM x 9/25/49), fits
  raw/aeronautics_rpm_postbuild.txt         4e passe : montage apres assemblage, rotor, 12 runs, fits
```

Le monde de test reste dans **`/srv/java-oracle-aero/world`**, avec la
scène de référence **`aero_ref_5x5`** : plaque 3×3 de pierre, `creative_motor`
(facing=east), shaft, `propeller_bearing`, plan 5×5 de
`simulated:white_symmetric_sail`, posée au sol en `(300, −58, 300)`, masse 45.5,
immobile. S'y ajoutent `n3` (plan 7×7) et `ps0` (ancien montage resté en l'air).
Le brûleur et les hélices `white_sail` ont été purgés, ainsi que **tous les
corps des 2ᵉ, 3ᵉ et 4ᵉ passes** (purge vérifiée : `sable storage find_all_sub_levels`
ne rend que ces trois-là). Le moteur de la scène conservée tourne à la vitesse
**par défaut (16 tr/min)**.

`console.log` reste sur la CT. Arrêt propre vérifié : `Thread RCON Listener
stopped`, plus aucun process java. Pour rejouer :

```sh
cd /srv/java-oracle-aero
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
python3 /root/rcon.py -p 25576 "forceload add 176 176 288 288" "sable storage find_all_sub_levels"
```

## 12. Prochaines mesures (ordre de valeur)

1. ~~**Contrôler le RPM sans NBT**~~ — **fait (§8 et §9)** : le train
   d'engrenages donne 5 rapports au speedometer (−16/−32/−8/+64/+4 tr/min) et
   ils sont **préservés après assemblage**. Le RPM est réglable et lisible.
2. ~~**Trouver l'accès au plot**~~ — **fait (§9.1)** : `/data get block` aux
   coordonnées de plot (`plot = (GX*2048+1032, 128, GZ*2048+1032) +
   (world − bbox_min)`), six sub-levels vérifiés.
3. ~~**Débloquer le rotor**~~ — **fait (§10)** : il suffit de poser le bearing
   **après** l'assemblage. Le rotor tourne, `T ∝ ω` est mesuré. Reste à
   contraindre le terme `(1 − V/airflow)` (saturation) et le facteur 6 sur
   `C_T` ; le montage contre-rotatif redevient utile pour moyenner la charge
   latérale sur un tour.
4. **Mesurer la levitite** (`lift_strength 10`, `transition_speed 3`) : une scène
   dédiée donne la seule constante de portance publiée par le pack.
5. **Comprendre le ballon** : chercher la condition de détection du volume
   (forme de coque ? bloc contrôleur ? `#aeronautics:envelope` vs `airtight` ?).
6. **Rejouer avec Create 6.0.11+** si une version corrige #1177 : la laine
   redeviendrait une aile valide et les mesures seraient comparables aux tutos.

## 13. Conclusion

La 4ᵉ passe résout la courbe `T(ω)` et corrige la 3ᵉ : le rotor figé était un
artefact de construction, pas une limite du mod.

- **Construire après l'assemblage débloque le rotor.** Un bearing posé dans le
  plot (après `/sable assemble area`) fait avancer `Angle` et `RotationSpeed`
  jusqu'à la vitesse du réseau ; les blocs posés rejoignent le corps (masse
  98.0 → 100.0 pour un bloc de pierre). Un joueur construit sur le vaisseau
  assemblé : il ne rencontre jamais le blocage de §9.
- **`T` est linéaire en ω.** À 8/16/32/64 tr/min (speedometer lu après
  assemblage), les rapports sont 2.03/2.00/1.97 (9 sails), 2.12/2.06/2.00 (25),
  2.34/2.17/2.09 (49). Le signe suit le sens de rotation (+64 tr/min → −X).
  Le terme ω du modèle publié est **confirmé**.
- **`T ∝ n_sail^0.67`, pas `n^1.5`.** À 16 tr/min : 26.40 / 53.82 / 80.89 N
  pour 9/25/49. Loi libre sur 12 points :
  `T = 3.409·ω^1.0598·n^0.6745`, **RMSE 5.39 N**, résidu max 13.9 N.
- **Le coefficient publié est bon, l'exposant non.** Avec `n` = nombre de blocs
  et `C_T = 0.2`, le coefficient ajusté vaut **0.199** mais la forme `n^1.5`
  donne une **RMSE de 37.6 N**. Si `n` est le `AddedStress` du bearing (2√n :
  6/10/14), la forme `n^1.5` redonne `n^0.75` et le modèle colle à **RMSE
  4.93 N** — avec `C_T_eff = 1.200`, soit **6× la config**.

Conséquences pour `aeronautics-core` : `thrust_coeff` n'est plus une fourchette
aveugle — la dépendance en ω est établie et la dépendance en sails est
`n^0.67`. `lift_slope` et `stall_aoa` restent **`null`** (aucun bloc d'aile).
Reste à contraindre le terme `(1 − V/airflow)` (saturation) et le facteur 6 du
coefficient. Ce qui est acquis : la correspondance monde → plot, le protocole
« plateforme lourde + pause + release », la table 4 RPM × 9/25/49 reproductible
au bit, et la preuve que le terme ω du modèle est juste tandis que son exposant
`n^1.5` ne décrit pas les blocs. Aucune valeur n'a été inventée : chaque case
non mesurable est `null` avec sa raison.
