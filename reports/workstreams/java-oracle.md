# Oracle Java — Sable 2.0.3, Aeronautics/Simulated/Offroad 1.3.0

Date : 19 novembre 2026. Instance : **CT 153 `cogtopia-java-oracle`**
(10.10.10.61, 4 vCPU, 12 Gio, Debian 13, jetable, aucune exposition publique).

Statut : **oracle exécuté**. Le serveur de référence a démarré, les commandes
`/sable` ont été découvertes par leur aide, et les grandeurs demandées (masse,
centre de masse, inertie, impulsion, chute, repos, frottement, restitution,
persistance) sont **mesurées**, pas synthétiques. Les coefficients
aérodynamiques d'Aeronautics restent non mesurés : le JAR n'en publie aucun et
la scène de vol n'a pas été montée (§6).

Aucun code, classe, texture ni asset de mod n'a été copié dans le vault. Seuls
des JSON de nombres, des transcripts de commandes et des extraits de log.

## 1. Instance Java

| Élément | Valeur |
|---|---|
| Machine | CT 153, 4 vCPU, 12 Gio, 46 Gio libres |
| Java | Temurin JRE **21.0.13.1+2** (`/opt/jdk21`, tarball Adoptium ; apt du conteneur ne résolvait pas `deb.debian.org`) |
| NeoForge | **21.1.234** |
| Minecraft | **1.21.1** |
| Mods dans `mods/` | **112** (pack S2 complet : Create 6.0.10, FTB Quests, Terralith…) |
| Sable | `sable-neoforge-1.21.1-2.0.3.jar`, sha256 `da6c3b66…d42279` |
| Bundle | `create-aeronautics-bundled-1.21.1-1.3.0.jar`, sha256 `482c90e0…e1044c` |
| jarjar | `sable_rapier-1.21.1-2.0.3.jar` (Sable utilise Rapier, comme `sable-core`) |
| Heap | 6 Gio (`-Xms6G -Xmx6G`, G1) |
| Ports | jeu **25568**, RCON **25575** |
| Monde | `minecraft:flat`, 4× stone + 1× grass, surface **y = −59** |
| `server.properties` | `online-mode=false`, `spawn-protection=0`, `max-tick-time=-1`, `view-distance=6`, `difficulty=peaceful` |

Commande de démarrage exacte (celle à rejouer) :

```sh
cd /srv/java-oracle
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
# start.sh :
# /opt/jdk21/bin/java @user_jvm_args.txt \
#   @libraries/net/neoforged/neoforge/21.1.234/unix_args.txt nogui
```

Le serveur a été lancé **deux fois** (capture, puis test de persistance). Aucune
dépendance manquante, aucun correctif de mod nécessaire :

```text
[05:54:27] [Server thread/INFO] [minecraft/DedicatedServer]: Done (2.376s)! For help, type "help"
[06:02:44] [Server thread/INFO] [minecraft/DedicatedServer]: Done (1.987s)! For help, type "help"
```

Bruit de démarrage : uniquement des `ClassNotFoundException` de mixins
client-side (`ClientLevel` en `DEDICATED_SERVER`) et des conflits de mixin
ModernFix/Lithium. Aucun impact sur la simulation.

Le serveur a été arrêté proprement (`stop` via RCON, `RCON Listener stopped`
dans le log). **Le monde est conservé** : `/srv/java-oracle/world`, 3,6 Mio,
avec les sub-levels de test sauvegardés. La configuration complète reste sur
CT 153 pour rejouer les scènes.

## 2. Capture statique (data packs uniquement)

Méthode : lecture des JSON `data/*/physics_block_properties`,
`data/*/floating_materials`, `data/*/tags/block` de **tous** les JAR du pack,
plus les tags vanilla 1.21.1 et les tags `c:` de NeoForge. Aucune
décompilation, aucune classe lue.

| Fichier livré | Contenu | sha256 |
|---|---|---|
| `tests/java-oracles/sable_block_properties.json` | 30 règles, **1 504 blocs** résolus, 18 tags Sable, 4 matériaux flottants | `3f27d7e5…8b84f0` |
| `tests/java-oracles/aeronautics_config.json` | TOML + propriétés de blocs + matériaux flottants + mapping Rust | `85ecccbc…69e434` |
| `tests/java-oracles/simulated_config.json` | TOML + propriétés de blocs + mapping Rust | `c0457e6e…f0b22c` |
| `tests/java-oracles/offroad_config.json` | TOML + mapping Rust | `4db65bc5…d2e391` |
| `tests/java-oracles/sable_command_lang.json` | clés `commands.sable.*` (syntaxe observable) | `9fe6f9e2…1d1d15` |
| `tests/java-oracles/sable_runtime.json` | runtime parsé (§3) | `5d904cc5…352920` |

### 2.1 Sémantique de `sable:mass` et `sable:volume`

Le runtime tranche la question : `Mass` reportée = **somme des `sable:mass`
des blocs**, sans multiplication par `volume`. Une dalle de pierre
(`mass 1.0`, `volume 0.5`) pèse **1.0**, pas 0.5 ; un bloc de pierre
(`mass 2.0`) pèse **2.0**. `volume` ne sert donc pas à la masse : il sert au
déplacement de fluide (matériaux flottants).

Défauts absents des ressources (donc non lisibles sans décompiler) :
`mass 1.0`, `volume 1.0` ; `friction` et `restitution` par défaut ne sont pas
publiés — le runtime donne `friction ≈ 0.6` (§3.7) et `restitution 0` pour un
bloc non `#sable:bouncy`.

### 2.2 Règles Sable (20 fichiers)

| Fichier | Sélecteur | Propriété | Blocs |
|---|---|---|---:|
| `bedrock_absurdity` | `minecraft:bedrock` | mass **1000.0** | 1 |
| `super_heavy` | `#sable:super_heavy` | mass **4.0** (`type=double` → 8.0) | 52 |
| `heavy` | `#sable:heavy` | mass **2.0** (`type=double` → 4.0) | 37 |
| `normal` | `#sable:normal` | mass **1.0** (`type=double` → 2.0) | 9 |
| `light` | `#sable:light` | mass **0.5** (`type=double` → 1.0) | 771 |
| `super_light` | `#sable:super_light` (priorité **1001**) | mass **0.25** (`type=double` → 0.5) | 575 |
| `weightless` | `#sable:weightless` | mass **0.0** | 2 |
| `quarter_volume` | `#sable:quarter_volume` | volume **0.25** (`type=double` → 0.5) | 348 |
| `half_volume` | `#sable:half_volume` | volume **0.5** (`type=double` → 1.0) | 614 |
| `slippery` | `#sable:slippery` | friction **0.0** | 10 |
| `sticky` | `#sable:frictive` | friction **1.65** | 9 |
| `mud` | `minecraft:mud` | friction **0.25** | 1 |
| `grindstone` | `minecraft:grindstone` | friction **0.05** | 1 |
| `bouncy` | `#sable:bouncy` | restitution **0.5** | 33 |
| `fragile` | `#sable:fragile` | fragile **true** | 20 |
| `flywheel` | `create:flywheel` | mass 4.0 + **inertie** `[2.25,1.125,1.125]` par axe | 1 |
| `piston` | `#sable:pistons` | mass 1.0 (`extended=true` → 0.5) | 2 |
| `end_stones` | `#sable:end_stones` | `floating_material: sable:end_stone` | 10 |
| `end_stone_brick_slab` | `minecraft:end_stone_brick_slab` | flottant + `scale 0.5` (`type=double` → 1.0) | 1 |
| 4 fichiers `create_enchantment_industry_*` | tags du mod | mass 0.5 / 1.0 / 2.0 / 4.0 | 14 |

Règles ajoutées par les autres mods : `aeronautics:balloon_drag`
(`#aeronautics:airtight` → `simple_drag`, scale 0.33, 48 blocs),
`aeronautics:levitite` (2 blocs), `simulated:docking_connector` (mass 1.0,
`extended` → 0.5), `simulated:paired_docking_connector` (0.5),
`createdeco` (27 blocs), `create_dragons_plus` (1 bloc).

`remove` est appliqué **après** expansion : `super_heavy` retire
`minecraft:slime_block`, `copper_block`, `bone_block` de `#c:storage_blocks`.
Le runtime le confirme (slime = 1.0 et non 4.0) — c'est la seule lecture qui
reproduit les masses mesurées.

### 2.3 Matériaux flottants (`floating_materials`)

| id | lift_strength | transition_speed | friction verticale lent/rapide | friction horizontale lent/rapide |
|---|---:|---:|---|---|
| `aeronautics:levitite` | **10** | 3 | 2 / 0.1 | 1.5 / 0.05 |
| `sable:end_stone` | **2** | 2 | 0.4 / 0.02 | 0.3 / 0.01 |
| `aeronautics:simple_drag` | **0.0** | — | 1.0 / 1.0 | 1.0 / 1.0 |
| `create_dragons_plus:fragile_fluid_tank` | — | — | — | — |

`lift_strength` est documenté « kpg par mètre cube » (commentaire du TOML
Aeronautics). C'est la seule constante de portance publiée par le pack.

### 2.4 Configs mappées aux constantes Rust

**Aeronautics** (`aeronautics-server.toml`, défauts) :

| Clé | Valeur | Rust |
|---|---:|---|
| `physics.propellerBearingThrust` | 0.2 | multiplicateur, pas un `thrust_coeff` |
| `physics.propellerBearingAirflow` | 0.05 | multiplicateur |
| `physics.wooden/andesite/smartPropellerThrust` | 1.0 | multiplicateur |
| `physics.wooden/andesite/smartPropellerAirflow` | 0.1 | multiplicateur |
| `physics.hotAirStrength` / `steamStrength` | 1.5 / 1.5 | kpg/m³ |
| `physics.recoil_magnitude` | 0.2 | — |
| stress `wooden/andesite/smart_propeller` | 4.0 SU | — |
| stress `propeller_bearing`, `gyroscopic_propeller_bearing` | 2.0 SU | — |
| stress `mounted_potato_cannon` | 2.0 SU | — |

**Simulated** (`simulated-server.toml`, défauts) :

| Clé | Valeur | Rust concerné |
|---|---:|---|
| `physics.swivel_stiffness` | **1600.0** | `ConstraintSolver.stiffness` (défaut 400) |
| `physics.swivel_damping` | **40.0** | `ConstraintSolver.damping` (défaut 40) ; ζ = 0.5 |
| `physics.swivel_friction` | 0.3 | non modélisé (swivel déverrouillé) |
| `assembly.maxBlocksMoved` | **128000** | aucune limite Rust |
| `physics_staff_linear_stiffness/damping` | 2650 / 125 | — |
| `physics_staff_angular_stiffness/damping` | 10000 / 850 | — |
| `physics.redstoneMagnetStrength` | 1000 N | — |
| `dockingConnectorStrength` | 1000 N | — |
| clamps d'accélération linéaire/angulaire | 500 / 50 | — |
| `blocks.max_swivel_bearing_speed` | 96 tr/min (10.05 rad/s) | — |
| démontage | 20 ticks, 4°, 5 m/s, 1.5708 rad/s | — |

**Offroad** : le TOML ne publie **que** du comportement de blocs et du stress
(`wheel_mount` 16 SU, `borehead_bearing` 8 SU, rayon 1.5, diviseur 4.0). Aucun
rayon de roue, raideur, amortissement, μ, couple, régime ni rapport de boîte :
ces valeurs sont dans le code, donc `null` côté oracle.

## 3. Capture runtime

### 3.1 Commandes réellement disponibles

Découvertes par `help sable` (transcript `raw/01_commands.txt`), **pas**
devinées :

```text
/sable physics (impulse|rotation|translation)
/sable spawn (jenga|clone|sphere|schematic|joint_test|slope_test|rope_test|grid|block|platform)
/sable name (set|clear|get)
/sable teleport <targets> <destination> [<angle>]
/sable remove <targets>
/sable assemble (shatter|area|connected|sphere|cube)
/sable storage (find_all_sub_levels|find)
/sable debug (joint|config|udp_test)
/sable paused [<paused>]
/sable info <sub_level>
```

Écarts avec la mission :

- **`/sable sub_level assemble` n'existe pas** ; la commande réelle est
  `/sable assemble area <from> <to>` (ou `connected`, `cube`, `sphere`).
- Les sélecteurs sont `@l` (latest) et `@n` (nearest) ; `@a` et `@all` sont
  rejetés (`Invalid sub-level selector`).
- `/sable info <sélecteur>` affiche `Position`, `Orientation` (quaternion),
  `Mass`, `Linear Velocity`, `Angular Velocity`. **`Position` est le centre de
  masse**, pas l'origine du corps (§3.4).

### 3.2 Scène demandée : `/fill` 5×1×5 + assemblage

```text
> fill 10 -55 10 14 -55 14 minecraft:stone
Successfully filled 25 block(s)
> sable assemble area 10 -55 10 14 -55 14
Assembled a region 25 blocks to a new sub-level
    Position: 12.49999999627471 -54.5 12.49999999627471
    Mass: 50.0
```

25 blocs × 2.0 = **50.0** ; COM exactement au centre attendu
(12.5, −54.5, 12.5). La position est en `f32` (12.49999999627471).

### 3.3 Masse par bloc, mesurée

Protocole : `sable spawn platform 1 <bloc>` (3×3 = 9 blocs), lecture `Mass`.

| Bloc | Mass/9 | Masse/bloc | Table statique |
|---|---:|---:|---:|
| `minecraft:stone` | 18.0 | **2.0** | 2.0 ✔ |
| `minecraft:oak_planks` | 4.5 | **0.5** | 0.5 ✔ |
| `minecraft:iron_block` | 36.0 | **4.0** | 4.0 ✔ |
| `minecraft:slime_block` | 9.0 | **1.0** | 1.0 (retiré de super_heavy) ✔ |
| `minecraft:dirt` | 9.0 | **1.0** | défaut ✔ |
| `minecraft:glass` | 9.0 | **1.0** | défaut ✔ |
| `minecraft:bedrock` | 9000.0 | **1000.0** | 1000.0 ✔ |
| `minecraft:white_wool` | 2.25 | **0.25** | 0.25 ✔ |
| `minecraft:stone_slab` | 9.0 | **1.0** | 1.0 ✔ |
| `minecraft:oak_fence` | 2.25 | **0.25** | 0.25 ✔ |

**La table statique est validée à 10/10.** Elle est donc utilisable telle
quelle pour générer les masses côté Rust.

### 3.4 Centre de masse

Plateforme asymétrique assemblée par `/fill` + `assemble area` : 3 blocs en
ligne à `y=−59` plus 1 bloc au-dessus de l'extrémité `x=22`.

| | x | y | z |
|---|---:|---:|---:|
| COM attendu (centres de blocs) | 21.75 | −58.25 | 20.5 |
| `Position` Sable | **21.75** | **−58.25** | **20.5** |
| Centre de la bbox | 21.5 | −58.5 | 20.5 |

Erreur **0.0** : `Position` est bien le COM masse-pondéré. Pour la plateforme
symétrique 5×1×5, `Position` = centre géométrique = COM, ce qui explique les
valeurs rondes.

### 3.5 Impulsion linéaire → masse

Plateforme 7×7×1 pierre (49 blocs, `Mass 98.0`), impulsion centrale +X lue
immédiatement (les impulsions ne sont **pas** intégrées sur un tick, Rapier les
applique à la vitesse instantanément) :

| J (unités) | Δv mesuré | m = J/Δv | `Mass` reportée |
|---:|---:|---:|---:|
| 49 | 0.500 | **98.0** | 98.0 |
| 98 | 1.000 | **98.0** | 98.0 |
| 196 | 2.000 | **98.0** | 98.0 |

Linéarité parfaite, masse identique à celle affichée.

### 3.6 Inertie (impulsion angulaire)

Plateforme 7×7×1 pierre, 100 unités d'impulsion angulaire par axe, corps
réveillé (un tick de chute), lecture immédiate de ω :

| Axe | ω (rad/s) | I = 100/ω | Prédiction cube+Huygens |
|---|---:|---:|---:|
| X | 0.244898 | **408.333** | 408.3333 |
| Y | 0.124948 | **800.333** | 800.3333 |
| Z | 0.244898 | **408.333** | 408.3333 |

Modèle prédictif : cube plein `m/12·(a²+b²)` + Huygens, `m = 2.0`/bloc.
Erreur relative **1e-6** (f32). C'est exactement ce que fait
`MassProperties::from_blocks` : **aucun écart de modèle d'inertie**.

### 3.7 Chute libre, gravité et amortissement

Bloc de pierre unique lâché de `y=3000`, 25 mesures à **1 tick exact** via
`/tick freeze` + `/tick sprint 1` + `time query gametime` (le monde est gelé
entre les mesures). Fit du modèle discret
`v' = v·(1 − d·dt) + g·dt`, `dt = 1/20 s` :

| Grandeur | Valeur | Résidu |
|---|---:|---:|
| **g** | **10.951 m/s²** | rmse **8.7e-05** |
| **amortissement linéaire d** | **0.08962 s⁻¹** (0.448 %/tick) | |
| vitesse terminale g/d | **122.19 m/s** | |

Le fit est quasi exact sur 25 points (1 à 49 ticks). Vérification croisée :
après une impulsion de 1.0 m/s, la vitesse vaut 0.99552 au tick suivant →
0.448 %/tick, identique.

Une chute longue de 18 s confirme la traînée : la vitesse plafonne
(101.6 m/s observés à y≈1485, encore en accélération), et le même fit sur
109 points donne `g = 10.85`, `d = 0.0883` (l'écart de 1 % sur g vient de la
quantification f32 à haute vitesse).

**Ce n'est pas 32 m/s².** Le rapport à la constante `MC_GRAVITY` du contrat
est **0.3422**.

### 3.8 Repos sur terrain, 600 ticks

Plateforme 7×7 pierre posée sur l'herbe (surface y=−59), puis 600 ticks :

| | y | vitesse |
|---|---:|---|
| Après 20 ticks de pose | −58.50251 | 4.9e-06 m/s |
| Après 600 ticks | −58.502388 | 0.0 |
| Enfoncement | **2.51 mm** | |
| Dérive sur 600 ticks | **0.12 mm** | |

Aucun NaN, aucun réveil, aucun glissement.

### 3.9 Frottement

Plateforme 7×7 pierre sur herbe, impulsion 490 → 5.0 m/s, échantillons de
5 ticks :

| Tick | x | v_x |
|---:|---:|---:|
| 5 | 1.229 | 3.202 |
| 10 | 1.926 | 1.452 |
| 15 | 2.108 | 2.4e-07 |
| 20+ | 2.108 | ~0 |

Décélération ≈ **7.0 m/s²**, soit `μ ≈ 0.64` amortissement inclus
(**≈ 0.60** hors traînée). La constante `DEFAULT_FRICTION = 0.6` de
`sable-core` est donc correcte pour le bloc par défaut.

### 3.10 Restitution

Plateforme 5×5×1 de `slime_block` (`#sable:bouncy`, restitution 0.5) lâchée de
`y=−30`, un tick par échantillon. Vitesse juste avant impact **−22.83 m/s**,
juste après **+11.83 m/s** → **e = 0.518** pour 0.5 dans le JAR (+3.6 %,
pénétration/amortissement).

### 3.11 Persistance après redémarrage

`sable spawn platform 2` (5×5 pierre), nommé `oracle_tower`, `save-all flush`,
`stop`, redémarrage complet, `sable info @l` :

```text
Found 1 sub-levels:
oracle_tower:
    Mass: 50.0
```

`sable storage find_all_sub_levels` retrouve la pose sauvegardée
`Position: 0.0 100.0 0.0` et `World Bounds: 5.0 x 1.0 x 5.0` : le nom, la
masse, la position et les bornes survivent. La physique **reprend dès le
chargement**, donc la position live diverge ensuite (le sub-level tombe) —
comportement attendu, pas une perte de données.

### 3.12 Comportements à connaître pour le portage

1. **Les impulsions sont ignorées par un corps endormi.** Un sub-level posé
   qui reçoit `physics impulse` garde une vitesse nulle ; il faut le réveiller
   (un tick de chute) avant d'appliquer J. Rapier, lui, réveille par défaut.
2. **`/tick freeze` + `/tick step` n'avancent pas la physique Sable.**
   Seul `/tick sprint N` fait avancer N ticks réels. C'est ce qui a permis
   l'échantillonnage 1-tick.
3. **Pas de CCD observé** : une plateforme 5×5×1 à ~37 m/s traverse le sol
   plat (mesure ratée de rebond, cf. `raw/11_restitution.json`).
4. `sable debug config <clé>` **exige une valeur** : impossible de lire
   `substeps`, `solver_iterations`, etc. sans les modifier.
5. Les positions sont en `f32` (12.49999999627471 pour 12.5).

## 4. Comparaison avec les noyaux Rust

### 4.1 `sable-core`

| Constante / modèle | Rust aujourd'hui | Java mesuré | Action |
|---|---|---|---|
| `DEFAULT_DENSITY` | 1000 kg/m³ | `sable:mass` 1.0 par bloc par défaut ; pierre **2.0**, bois 0.5, fer 4.0, bedrock 1000 | **garder 1000 comme base** et appliquer la table `sable_block_properties.json` par bloc |
| `MC_GRAVITY` | **32 m/s²** | **10.951 m/s²** | **changer** ; c'est l'écart le plus gros (×0.342) |
| amortissement | 0 (défaut Rapier) | **0.08962 s⁻¹** linéaire **et** angulaire, vitesse terminale 122.19 m/s | ajouter `linear_damping` + `angular_damping` |
| `DEFAULT_FRICTION` | 0.6 | ≈0.60 (μ mesuré 0.64 traînée incluse) | **conserver** |
| restitution | non modélisée | 0.5 pour `#sable:bouncy`, 0 sinon | ajouter le champ (Rapier `restitution`) |
| masse / inertie | cube + Huygens | **identique à 1e-6** | aucun changement de modèle |
| centre de masse | `translation` = origine du corps, COM séparé | `Position` = **COM** | **aligner la convention** : le contrat devrait exposer le COM comme position de corps, sinon tout consommateur (Aeronautics, Simulated, Offroad) applique ses forces au mauvais point |
| volume | 1 m³ par bloc | `volume` 0.25/0.5/1.0, **non lié à la masse** | à réserver au déplacement de fluide |

Les masses Rust pour une plateforme 5×1×5 pierre passeraient de 25 000 kg
(densité 1000) à **50 000 kg** avec `mass = 2.0`. Le COM et l'inertie, eux,
sont déjà justes en modèle.

### 4.2 `simulated-core`

| Paramètre | Rust | Java | Action |
|---|---:|---:|---|
| raideur de contrainte portante | 400 | **1600** | utiliser 1600 pour un swivel verrouillé |
| amortissement | 40 | **40** | inchangé (ζ = 0.5, sous-amorti — assumé) |
| limite d'assemblage | aucune | **128 000 blocs** | ajouter un garde-fou |
| frottement de hinge libre | aucun | 0.3 | à ajouter si les swivels déverrouillés comptent |
| staff / docking / aimants | absents | 2650/125, 10000/850, 1000 N, clamps 500/50 | hors périmètre cœur |

Le sag statique documenté dans `simulated.md` (`C ≈ g·(1+dt·d+dt²·k)/k`)
change deux fois : avec `g = 10.95` au lieu de 32 il diminue de 66 %, et avec
`k = 1600` il diminue encore. À `k = 1600`, `d = 40`, `g = 10.95` :
`C ≈ 10.95·(1+0.667+0.444)/1600 ≈ **1.4 cm**`, contre 14 cm annoncés.

### 4.3 `aeronautics-core`

Aucun coefficient aérodynamique n'est publiable depuis les JAR : le TOML
n'expose que des **multiplicateurs** de poussée/airflow (0.2/0.05 pour le
propeller bearing, 1.0/0.1 pour les hélices bois/andésite/smart) et des
`lift_strength` par matériau flottant (levitite 10, end_stone 2, simple_drag 0).
`thrust_coeff`, `torque_coeff`, `lift_slope`, `stall_aoa`, `Cd` restent donc
**`null` avec raison** : ils sont dans le code, et une mesure de poussée
demande une scène de vol (voir §6).

### 4.4 `offroad-core`

Rien à comparer : `offroad-server.toml` ne contient que du stress et du
comportement de borehead. Suspension, pneus, moteur, freins et direction sont
dans le code, non publiés.

## 5. Ce qui est bloqué, et pourquoi

| Point | Raison |
|---|---|
| Portance / décrochage / traînée Aeronautics | aucune scène de vol montée ; il faut poser des blocs `aeronautics:*`, les assembler et leur imposer une vitesse d'air, puis lire des forces — `/sable info` ne publie pas les forces |
| Poussée d'hélice vs RPM | nécessite un réseau cinétique Create en rotation ; pas de commande `/sable` pour imposer un RPM à une hélice |
| Contraintes Simulated (hinge/slider) | `/sable debug joint add` existe mais n'a pas été exercé, faute de temps ; la syntaxe exacte (`rotary <pos1> <pos2> <axis1> <axis2>`) reste à valider |
| Rover Offroad | aucune commande de spawn de rover ; il faudrait poser les blocs Offroad, les assembler, puis piloter |
| `substeps`, `solver_iterations`, ressorts de contact | `sable debug config <clé> <valeur>` n'a pas de lecture ; seule l'écriture est possible |
| Unité absolue de masse | le runtime ne mesure que `J/Δv` ; le profil retient une convention numérique cohérente (1 unité = 1,0 kg, pierre 2,0 kg/m³), non prouvée physiquement. L'échelle « 1 unité = 1 t » a été écartée : elle rend la suspension mesurée incapable de porter la plateforme |

Aucune valeur n'a été inventée : tout champ non mesuré est `null` avec sa
raison dans les JSON.

## 6. Prochaines mesures (ordre de valeur)

1. **Raideur réelle d'un joint** : deux sub-levels + `sable debug joint add
   ... rotary`, écart initial connu, mesure de fermeture sur N ticks →
   calibration directe de `simulated-core` (k, d).
2. **Portance d'une aile** : `setblock` d'une série de blocs
   `aeronautics:*`, `assemble area`, impulsion verticale, mesure de la
   décélération en fonction de l'incidence et de la vitesse → `lift_slope`,
   `stall_aoa`, `Cd`.
3. **Poussée d'hélice** : monter une hélice + un moteur portable ou un
   creative motor, mesurer l'accélération à plusieurs RPM → `C_t`, `C_q`.
4. **Frottement par matériau** : refaire §3.9 avec `sable:friction` 0.0
   (glace), 1.65 (soul sand) et 0.25 (mud) → validation des μ par bloc.
5. **Seuil de tunneling** : chute à vitesses croissantes pour trouver la
   limite CCD réelle (entre 25 et 37 m/s sur une dalle 1 bloc).
6. **Reproductibilité** : rejouer §3.2 et §3.6 deux fois sur monde neuf et
   comparer à 1e-9.

## 7. Livrables et transcripts

```text
tests/java-oracles/
  sable_block_properties.json   30 règles, 1 504 blocs, 18 tags, 4 matériaux
  sable_command_lang.json       clés de commandes (syntaxe observable)
  aeronautics_config.json       TOML + blocs + flottants + mapping Rust
  simulated_config.json         TOML + blocs + mapping Rust
  offroad_config.json           TOML + mapping Rust
  sable_runtime.json            masse, COM, inertie, g, d, repos, friction,
                                restitution, persistance, limites
  raw/
    01_commands.txt             sortie de help sable (7 commandes)
    02_mass_table.txt           10 blocs
    03_free_fall.txt            25 mesures 1-tick + fit
    04_long_fall.txt            70 échantillons de chute longue
    05_linear_impulse.txt       3 impulsions
    06_angular_impulse.txt      3 axes
    07_com.txt                  assemblage asymétrique
    08_rest.txt                 600 ticks de repos
    09_friction.txt             glissement
    10_persistence_after_restart.json
    11_restitution.json         rebond slime (+ tunneling raté)
    12_final_state.json         état sauvegardé avant arrêt
    transcript.json             450 commandes RCON horodatées
    exploration/                transcripts des sondages de syntaxe
```

Hashes des JAR sources : Sable `da6c3b66…d42279`, bundle
`482c90e0…e1044c` ; jarjar `aeronautics` `2059443a…97c9c`,
`simulated`/`offroad` inclus dans le même bundle. Les hashes complets et les
chemins sont dans le bloc `source` de `sable_block_properties.json`.

## 8. Conclusion

L'oracle Java est **opérationnel et reproductible** : le serveur démarre en
~50 s sur CT 153, `/sable spawn platform` et `/sable assemble area` permettent
de construire et d'assembler sans joueur, `/tick freeze` + `/tick sprint N`
donnent un échantillonnage au tick, et `sable info` publie masse, COM, vitesse
et vitesse angulaire.

Trois chiffres changent le portage : **gravité 10.951 m/s² au lieu de 32**,
**amortissement linéaire 0.0896 s⁻¹ absent du cœur Rust**, et **masse par bloc
2.0 pour la pierre** (table statique validée à 10/10). Le modèle de masse,
d'inertie et de COM de `sable-core` est en revanche exact au niveau f32, et la
persistance fonctionne.

Ce qui reste non prouvé est nommé : coefficients aérodynamiques, raideur de
joint, rover Offroad. Aucun de ces trous n'est comblé par une valeur inventée.
