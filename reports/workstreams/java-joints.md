# Oracle Java — joints Simulated 1.3.0 / Sable 2.0.3

Date : 19 novembre 2026. Instance : **CT 154 `cogtopia-java-joints`**
(10.10.10.62, 4 vCPU, 12 Gio, Debian 13, jetable, aucune exposition publique).

Statut : **oracle exécuté**. Le joint `rotary` de Sable est créé et mesuré entre
deux sub-levels réels, et le servo du swivel bearing de Simulated est reproduit
par le même appel d'API public (`setMotor`) avec les valeurs de
`simulated-server.toml`. Les valeurs ci-dessous sont **mesurées**, pas
synthétiques. Aucun code, classe, texture ni asset de mod n'a été copié dans le
vault : uniquement des JSON de nombres et des transcripts de commandes.

## 1. Instance et démarrage

| Élément | Valeur |
|---|---|
| Machine | CT 154, 4 vCPU, 12 Gio, 46 Gio libres |
| Java | Temurin JRE **21.0.13.1+2** (`/opt/jdk21`, copié depuis CT 153 ; l'apt du conteneur ne résout pas `deb.debian.org`) |
| NeoForge | **21.1.234** |
| Minecraft | **1.21.1** |
| Mods | **112** (staging `cogtopia-s2-build`, copié par `tar` car `rsync` absent de CT 154) |
| Sable | `sable-neoforge-1.21.1-2.0.3.jar`, sha256 `da6c3b66…d42279` |
| Bundle | `create-aeronautics-bundled-1.21.1-1.3.0.jar`, sha256 `482c90e0…e1044c` |
| Heap | **6 Gio** (`-Xms6G -Xmx6G`) |
| Ports | jeu **25568**, RCON **25575** |
| Monde | `minecraft:flat`, 4× stone + 1× grass, surface **y = −59** |
| `server.properties` | `online-mode=false`, `spawn-protection=0`, `max-tick-time=-1`, `view-distance=6`, `difficulty=peaceful`, `enable-command-block=true` |

Commande de démarrage exacte :

```sh
cd /srv/java-joints
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
# start.sh :
# /opt/jdk21/bin/java @user_jvm_args.txt \
#   @libraries/net/neoforged/neoforge/21.1.234/unix_args.txt nogui
```

Le chargement complet a pris **54,4 s**
(`Dedicated server took 54.414 seconds to load`, puis `Done (2.305s)!`), et le
serveur a été arrêté proprement par RCON `stop`. **Le monde est conservé** :
`/srv/java-joints/world`, 3,6 Mio, avec les sub-levels de test dans
`world/sublevels/`. La configuration complète reste sur CT 154 pour rejouer.

## 2. Syntaxe réelle de la commande joint

### 2.1 Aide observable

```text
help sable debug
  /sable debug joint add <subLevel1> <subLevel2> rotary <pos1> <pos2> <axis1> <axis2>
  /sable debug config (min_island_size|contact_spring_natural_frequency|...)
  /sable debug udp_test

help sable debug joint
  /sable debug joint add <subLevel1> <subLevel2> rotary <pos1> <pos2> <axis1> <axis2>
```

Le seul type accepté est **`rotary`**. `fixed`, `hinge`, `slider`, `swivel` et
`weld` répondent `Incorrect argument for command`.

Grammaire exacte, obtenue en sondant les erreurs Brigadier :

```text
rotary <pos1 x y z> <pos2 x y z> <axis1 x y z> <axis2 x y z>
```

soit **12 doubles** après le littéral `rotary`.

### 2.2 Coordonnées : ce ne sont pas des coordonnées monde

C'est le point qui a bloqué la session précédente. `pos1` et `pos2` sont des
**coordonnées de plot en blocs**, pas des coordonnées monde :

- `pos1` doit tomber dans le carré x/z du plot du premier sub-level ;
- `pos2` dans le carré x/z du plot du second ;
- la coordonnée y n'est pas testée.

Une position monde produit toujours le message générique :

```text
An unexpected error occurred trying to execute that command
```

L'exception sous-jacente (lue localement, pas copiée dans le vault) est
`IllegalArgumentException: pos1 does not fall within the plot of the first
sub-level in block-coordinates! Double check your coordinate spaces.`

Les plots sont des carrés de **2 048 blocs** dans une grille dont l'origine de
chunk est **10 000**. Pour les deux plateformes 3×1×3 de la scène :

| | plot | bbox plot (min → max) | point d'ancrage plot |
|---|---|---|---|
| joint_a | chunk `[10000, 10000]` | `20481032,128,20481032 → 20481034,128,20481034` | `20481036.5, 128.5, 20481033.5` |
| joint_b | chunk `[10000, 10001]` | `20481032,128,20483080 → 20481034,128,20483082` | `20481030.5, 128.5, 20483081.5` |

Le milieu monde `(14.5, 200.5, 11.5)` correspond à ces deux points plot. La
commande qui réussit est donc :

```text
sable debug joint add @n @l rotary \
  20481036.5 128.5 20481033.5 \
  20481030.5 128.5 20483081.5 \
  0 1 0  0 1 0
-> Successfully created joint
```

Les coordonnées de plot ne sont imprimées par aucune commande. Elles ont été
récupérées par un probe KubeJS en lecture seule sur l'API publique
(`getPlot().getBoundingBox()`, `logicalPose()`), puis recoupées avec les lignes
`rotationPoint` du log de chargement de Sable.

### 2.3 Sélecteurs

`@l` (latest) et `@n` (nearest) fonctionnent pour les deux arguments du joint.
En revanche `@n[name=joint_a]` fonctionne pour `/sable info` mais **résout une
collection vide** pour `/sable debug joint add`, qui répond alors :

```text
Failed to find sub-level for joint
```

Ne pas utiliser de modificateur `name` avec cette commande.

## 3. Scène et protocole

Deux plateformes **3×1×3** de `minecraft:stone`, masse **18,0** chacune
(9 blocs × 2,0), à 6,0 m entre centres de masse, construites à `y = 200` :

```text
fill 10 200 10 12 200 12 minecraft:stone
fill 16 200 10 18 200 12 minecraft:stone
sable assemble area 10 200 10 12 200 12
sable assemble area 16 200 10 18 200 12
sable name set @n joint_a
sable name set @l joint_b
```

Le joint est un hinge vertical au milieu des deux plateformes. La gravité est
un mode commun : elle s'annule dans la coordonnée relative, ce qui permet de
mesurer le joint sans support.

Échantillonnage :

- `/tick freeze` entre chaque mesure ;
- **un `/tick sprint 1` avance de 0,1 s** (2 ticks de jeu, vérifié sur la chute
  libre : `Δv = (g − d·v)·0,1`) ;
- `/tick step` **n'avance pas** la physique Sable ;
- lecture par un probe KubeJS de `logicalPose()` : position et quaternion en
  f64 (là où `/sable info` n'imprime que 2 décimales).

Les impulsions sont ignorées par un corps endormi ; les corps sont réveillés par
0,45 s de chute avant l'impulsion.

## 4. Joint `rotary` par défaut : réponse mesurée

La commande n'expose **aucun paramètre de raideur ni d'amortissement**. Le joint
créé est donc le joint par défaut, qu'on mesure tel quel.

### 4.1 Impulsion perpendiculaire (0, 0, 180)

Impulsion de 180 unités sur `joint_a` (Δv = 10 m/s sur A, 5 m/s sur le couple),
perpendiculaire au bras : le couple tourne autour du pivot.

| t (s) | ω_y (rad/s) | écart COM (m) | angle relatif (rad) |
|---:|---:|---:|---:|
| 0,2 | 1,422005 | 6,000088 | 0,000000 |
| 1,0 | 1,320990 | 6,000074 | 0,000001 |
| 2,6 | 1,140707 | 6,000057 | 0,000002 |

- écart maximal à 6,0 m : **88 µm** ;
- angle relatif maximal : **2 × 10⁻⁶ rad** ;
- décroissance de ω : `e^(−0,0896 × 2,6) = 0,792`, soit 1,126 rad/s prédit
  contre 1,141 mesuré → **aucun amortissement interne**, seulement
  l'amortissement global de 0,0896 s⁻¹.

### 4.2 Impulsion radiale (180, 0, 0)

Le couple translate le long du lien : COM de 14,5 à 25,72 m en 2,65 s (5 m/s
initial), écart COM **1 µm**, angle relatif **0**. Le joint transmet l'impulsion
comme une bielle rigide.

### 4.3 Charge 50 m/s (900, 0, 0)

Impulsion de 900 unités (Δv = 50 m/s sur A, 25 m/s sur le COM) :

| t (s) | écart COM (m) | COM x (m) |
|---:|---:|---:|
| 0,2 | 6,000000 | 13,994 |
| 0,6 | 6,000000 | 23,751 |
| 1,1 | 6,000000 | 35,464 |

Écart maximal : **2 µm**. Aucune compliance mesurable à 50 m/s.

### 4.4 Conclusion sur le joint par défaut

C'est une **contrainte rigide** (revolute Rapier), pas un ressort :

- `k` équivalent : **infini** (contrainte dure) ;
- `d` interne : **0** ; la seule décroissance est l'amortissement global
  `d = 0,0896 s⁻¹` déjà mesuré sur les corps libres ;
- aucun paramètre k/d n'est réglable par la commande.

## 5. Servo du swivel bearing Simulated : réponse mesurée

### 5.1 Ce que fait réellement Simulated

`SwivelBearingBlockEntity.updateServoCoefficients()` appelle l'API publique de
Sable :

```text
handle.setMotor(RotaryConstraintHandle.DEFAULT_AXIS,   // ANGULAR_X
                targetAngleRad,
                swivelBearingStiffness * I,
                swivelBearingDamping   * I,
                false, 0.0)
```

avec `I` l'inertie effective autour de l'axe (clampée à ≥ 10). Le servo agit
donc sur **l'axe libre** du hinge ; les cinq autres degrés de liberté restent
des contraintes dures. C'est l'inverse de la formulation du `ConstraintSolver`
Rust, qui applique k/d sur les **lignes bloquées** d'un hinge.

Le même appel a été reproduit sur le hinge à deux plateformes (script KubeJS de
laboratoire, API publique uniquement), avec `k = 100/400/1600`, `d = 1/10/40`
et une cible de **0,3 rad**. `I = 27` pour l'axe vertical d'une plateforme 3×3×1
de masse 18.

### 5.2 Réponses indicielles

| cas | 0,1 s | 0,2 s | 0,3 s | 0,5 s | 1,0 s | 2,5 s | settling 2 % |
|---|---:|---:|---:|---:|---:|---:|---:|
| k=100, d=40 | 0,0658 | 0,1177 | 0,1580 | 0,2139 | 0,2754 | 0,2994 | 1,6 s |
| k=400, d=40 | 0,1888 | 0,2592 | 0,2850 | 0,2980 | 0,3000 | 0,3000 | 0,4 s |
| k=1600, d=40 | 0,2946 | 0,2999 | 0,3000 | 0,3000 | 0,3000 | 0,3000 | 0,1 s |
| k=400, d=10 | 0,2963 | 0,3000 | 0,3000 | 0,3000 | 0,3000 | 0,3000 | 0,1 s |
| k=400, d=1 | 0,3259 | 0,2979 | 0,3002 | 0,3000 | 0,3000 | 0,3000 | 0,2 s |

- `k=100, d=40` : sur-amorti (ζ = 2), aucune oscillation ;
- `k=400, d=40` : critique (ζ = 1), aucune oscillation ;
- `k=1600, d=40` : 98,2 % de la cible en **un seul échantillon** de 0,1 s ;
  aucune sur-oscillation visible, alors que le modèle continu ζ = 0,5 prédirait
  +15 % à 0,09 s. Le servo Java est plus amorti que le modèle continu à cette
  raideur — c'est l'intégration discrète qui domine ;
- `d=10` et `d=1` : également plus amortis que le modèle ; `d=1` ne produit
  qu'une sur-oscillation de **8,6 %**, puis se stabilise. Il y a un **plancher
  d'amortissement** numérique d'environ 20–30 s⁻¹.

`substeps` 1 vs 4 ne change la courbe k=1600 que de moins de 0,0005 rad : ce
n'est pas la clé qui pilote l'intégration du servo.

### 5.3 Raideur statique (mesure directe de k)

Une seule plateforme est ancrée au **monde statique** en `COM + (3,0,0)`, avec
un hinge horizontal d'axe Z et une cible 0. Le couple de gravité vaut
`τ = m·g·r = 18 × 10,951 × 3 = 591,354 N·m`. L'inertie autour du pivot est
`I_pin = I_com + m·r² = 15 + 18×9 = 177 kg·m²`.

| k configuré | θ équilibre (rad) | θ (°) | k dérivé = τ/(θ·I_pin) |
|---:|---:|---:|---:|
| 100 | 0,031341 | 1,7957 | **106,6** |
| 400 | 0,007890 | 0,4521 | **423,4** |
| 1600 | 0,002022 | 0,1158 | **1652,6** |

L'angle varie bien en **1/k** (100/1600 = 16,0 prédit, 15,5 mesuré). Les k
dérivés sont 3–7 % au-dessus des valeurs configurées : c'est l'incertitude de
la géométrie f32 et du bras de levier, pas un changement de modèle.

### 5.4 Conclusion sur le servo

- `k = 1600 s⁻²`, `d = 40 s⁻¹` sont les bonnes valeurs, dans les **mêmes
  unités** que le `ConstraintSolver` Rust ;
- le couple est normalisé par l'inertie : `τ = k·I·θ`, donc l'accélération
  angulaire vaut `k·θ` et le temps de réponse est indépendant de la masse ;
- la mesure statique retrouve `k = 1600` à **3,3 %** et la mesure dynamique
  retrouve `k = 400` à **1,4 %** (avec `d = 40` fixé) ;
- à `k = 1600`, l'échantillonnage de 0,1 s ne permet pas de distinguer
  précisément k et d : on ne peut qu'affirmer que 98 % du step est fait en
  0,1 s.

## 6. Comparaison avec le `ConstraintSolver` Rust

### 6.1 Unités et modèle

Le modèle Rust (documenté dans `simulated.md`) est :

```text
v' = (v − dt·k·C) / (1 + dt·d + dt²·k)
C' = C + dt·v'
```

avec `k` en **1/s²** et `d` en **1/s**. C'est exactement la même normalisation
que le servo Java (`α = k·θ`), mais appliquée à des lignes différentes :

| | Java (swivel verrouillé) | Rust `Hinge` + k/d |
|---|---|---|
| Axe libre (twist) | servo `setMotor`, raideur k/d | **aucune ligne** : rotation libre |
| 2 translations + 2 rotations | contraintes dures | ressorts k/d |
| Axe radial | contrainte dure | ressort k/d |

Autrement dit, un `Hinge` Rust avec `k = 1600` **ne résiste pas** à la rotation
du swivel : il fait l'inverse du comportement verrouillé. Le bon analogue Rust
d'un swivel verrouillé est un **`Fixed`** avec `k = 1600`, `d = 40` (les six
degrés de liberté sont alors des ressorts), ou l'ajout d'un moteur d'angle au
contrat hinge.

### 6.2 Parité numérique

RMSE entre la réponse Java mesurée et le modèle discret Rust avec les mêmes
`k/d` :

| cas | RMSE Rust dt = 1/60 | RMSE Rust dt = 1/20 |
|---|---:|---:|
| k=100, d=40 | 0,00347 rad | 0,00493 rad |
| k=400, d=40 | 0,00470 rad | 0,00840 rad |
| k=1600, d=40 | 0,00367 rad | 0,00514 rad |

À `dt = 1/60`, le modèle Rust reproduit les trois courbes à **moins de 0,005
rad** (1,7 % de la cible). C'est une très bonne parité de formulation pour
`d = 40`. Pour `d = 1` et `d = 10`, le servo Java est nettement plus amorti que
le modèle Rust (RMSE 0,016–0,032 rad) : il faut ajouter un plancher
d'amortissement d'environ 20–30 s⁻¹ si l'on veut reproduire ces cas.

### 6.3 Conséquence pour le portage

1. Garder `k = 1600`, `d = 40` dans `simulated-core` pour le swivel verrouillé.
2. Ne pas les mettre sur un `Hinge` : utiliser un `Fixed` (ou ajouter un moteur
   d'angle) pour que l'axe du swivel soit réellement retenu.
3. Le `ConstraintSolver` n'a **pas** de moteur/consigne de vitesse
   (`docs/contract-known-limits.md` §9.4) : c'est le manque d'API qui empêche
   de représenter le servo du swivel, pas un manque de constantes.
4. Le sag statique du modèle Rust (`C ≈ g·(1+dt·d+dt²·k)/k`) n'est pas
   transposable directement au servo Java : le servo n'a pas de sag sous
   gravité dans le plan du hinge (la gravité est un mode commun), et son sag
   statique mesuré est celui d'un pendule, `θ = τ/(k·I_pin)`.

## 7. Blockers

| Point | Raison exacte |
|---|---|
| Balayage k/d par la commande | `/sable debug joint add` n'a **aucun argument** de raideur/amortissement ; le joint par défaut est rigide |
| Coordonnées des ancres | `pos1`/`pos2` sont en **coordonnées de plot**, pas monde ; aucune commande ne les imprime. Récupérées par probe KubeJS (`getPlot().getBoundingBox()`) et recoupées avec `rotationPoint` du log |
| Sélecteur nommé | `@n[name=…]` résout vide pour cette commande (argument multiselect), alors qu'il marche pour `/sable info` |
| Types de joint | seul `rotary` est accepté ; `fixed`/`hinge`/`slider`/`swivel` sont rejetés |
| Échantillonnage | un `/tick sprint 1` = 0,1 s (2 ticks) ; `/tick step` n'avance pas Sable ; k=1600 est sous-échantillonné |
| Swivel bearing « bloc » | la scène complète (bearing + réseau cinétique + plaque) n'a pas été montée : elle demande un joueur et un réseau Create. Le servo a été reproduit au niveau API avec le **même** appel `setMotor` et les **mêmes** coefficients |
| Amortissement faible | le servo Java a un plancher d'amortissement numérique (~20–30 s⁻¹) que le modèle Rust n'a pas ; les cas `d=1`/`d=10` ne sont pas reproduits à moins de 0,01 rad |
| Staff / docking / aimant | `physics_staff` (2650/125, 10000/850), le docking (1000 N) et l'aimant redstone (1000 N) sont d'autres mécanismes, non exposés par `/sable debug joint` ; aucune scène ne leur applique de force. Ils restent non mesurés, volontairement. |

## 8. Livrables

```text
tests/java-oracles/
  simulated_runtime.json                 source, protocole, joint, rows,
                                         derived, blockers (sha256 a3db9ab7…be395)
  raw/
    simulated_joint_commands.txt         aide, grammaire, erreurs, commande qui marche
    simulated_joint_rigid.txt            scène + 3 impulsions + tableaux
    simulated_joint_servo.txt            steps k/d + sag statique
    simulated_joint_logs.txt             extraits de log (plot, setMotor, JSTATE)
```

## 9. Conclusion

Le joint `rotary` de Sable est **réel et reproductible** : deux sub-levels, une
commande, une impulsion, et une réponse mesurée au tick. Mais ce joint est une
**contrainte rigide** : il n'a pas de k/d, et la commande ne permet pas de les
régler. Le seul élément mou du couple Sable/Simulated est le **servo du swivel
bearing**, qui applique `k = 1600 s⁻²`, `d = 40 s⁻¹` sur l'axe libre du hinge.

Les mesures retrouvent ces valeurs : `k = 400` à 1,4 % en dynamique, `k = 1600`
à 3,3 % en statique, et le modèle Rust à `dt = 1/60` reproduit les trois courbes
à moins de 0,005 rad. La différence de formulation est nommée : le servo Java
agit sur l'axe **libre**, le `Hinge` Rust sur les axes **bloqués**. Pour un
swivel verrouillé, le portage doit utiliser un `Fixed` (ou ajouter un moteur
d'angle), pas un `Hinge` avec k/d.

Le serveur est arrêté proprement, le monde est conservé, et la commande de
démarrage exacte est celle du §1.
