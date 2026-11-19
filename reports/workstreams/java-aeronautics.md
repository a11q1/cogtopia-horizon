# Oracle Java — propulsion et portance Aeronautics 1.3.0

Date : 19 novembre 2026. Instance : **CT 153 `cogtopia-java-oracle`** (10.10.10.61,
4 vCPU, 12 Gio), monde neuf `/srv/java-oracle-aero`, ports **25569 jeu / 25576 RCON**.
Le monde de l'oracle Sable (`/srv/java-oracle/world`, 25568/25575) n'a **pas** été
touché.

Statut : **mesure partielle**. La poussée d'hélice est **mesurée** (non nulle, axe,
magnitude, saturation en vitesse) ; la **loi en RPM ne l'est pas** (le creative
motor perd sa vitesse au passage sur le sub-level) ; la **portance du ballon
chaud est nulle** avec un brûleur correctement alimenté ; `lift_slope` et
`stall_aoa` restent **`null`** faute de blocs d'aile dans le JAR.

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
| `thrust_n` en fonction du RPM | **`null`** | le creative motor perd sa vitesse au passage sur le sub-level : 32/64/128/256 donnent des trajectoires bit à bit identiques. Un seul point de fonctionnement mesuré (RPM inconnu). |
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

## 8. Livrables

```text
tests/java-oracles/
  aeronautics_runtime.json        source, protocole, rows, blockers, derived
  raw/aeronautics_blocks.txt      inventaire JAR : blocs, etats, tags, formule
  raw/aeronautics_propeller.txt   detection des sails + balayages de poussee
  raw/aeronautics_balloon.txt     coques et bruleur, portance nulle
```

Le monde de test reste dans **`/srv/java-oracle-aero/world`** (7.7 Mio), avec la
scène de référence **`aero_ref_5x5`** : plaque 3×3 de pierre, `creative_motor`
(facing=east), shaft, `propeller_bearing`, plan 5×5 de
`simulated:white_symmetric_sail`, posée au sol en `(300, −58, 300)`, masse 45.5,
immobile. S'y ajoutent `n3` (plan 7×7) et `ps0` (ancien montage resté en l'air).
Le brûleur et les hélices `white_sail` ont été purgés. À noter : le moteur de la
scène conservée tourne à la vitesse **par défaut (16 tr/min)** — `data merge`
juste après `setblock` ne tient pas toujours, ce qui confirme qu'il faut une
autre source de RPM réglable.

`console.log` reste sur la CT. Arrêt propre vérifié : `Thread RCON Listener
stopped`, plus aucun process java. Pour rejouer :

```sh
cd /srv/java-oracle-aero
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
python3 /root/rcon.py -p 25576 "forceload add 176 176 288 288" "sable storage find_all_sub_levels"
```

## 9. Prochaines mesures (ordre de valeur)

1. **Contrôler le RPM sans NBT** : train d'engrenages de rapport connu
   (`create:cogwheel`/`large_cogwheel`, 0.5×/2×) entre le moteur et le bearing.
   Trois rapports donnent trois points → la pente `T ∝ ω` et le coefficient absolu.
2. **Trouver l'accès au plot** (`global_plot=10000,10002`) pour lire
   `Angle`/`RotationSpeed`/`QueueAssembly` en vol. C'est ce qui débloque
   l'instrumentation fine (et peut-être `QueueAssembly` pour re-assembler l'hélice
   après un `/sable assemble`).
3. **Mesurer la levitite** (`lift_strength 10`, `transition_speed 3`) : une scène
   dédiée donne la seule constante de portance publiée par le pack.
4. **Comprendre le ballon** : chercher la condition de détection du volume
   (forme de coque ? bloc contrôleur ? `#aeronautics:envelope` vs `airtight` ?).
5. **Rejouer avec Create 6.0.11+** si une version corrige #1177 : la laine
   redeviendrait une aile valide et les mesures seraient comparables aux tutos.

## 10. Conclusion

Trois chiffres sortent de la campagne :

- **poussée mesurée : 1 022 N** (pic) pour une hélice 5×5 de 25
  `simulated:white_symmetric_sail` sur une masse de 22.0, axe +X, avec saturation
  à **5.42 m/s** ; `T0 ≈ 2 179 N` au point fixe ;
- **poussée nulle** pour `create:white_sail` malgré un bearing qui tourne et
  consomme 18 SU — un piège de version, pas une erreur de montage ;
- **portance ballon chaud nulle** avec un brûleur à 15/15 et `ScrollValue 500`,
  sur 98 blocs d'enveloppe.

`thrust_coeff` est donné en **fourchette 0.27–1.06** avec ses hypothèses ;
`lift_slope` et `stall_aoa` restent **`null`**, et le resteront tant que le RPM
réel du sub-level ne sera pas observable. Aucune valeur n'a été inventée.
