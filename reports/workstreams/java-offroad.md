# Oracle Java — Offroad 1.3.0 : suspension et pneus

Date : 19 novembre 2026. Instance : **CT 154 `cogtopia-java-joints`**, copiée en
`/srv/java-offroad` (10.10.10.62, 4 vCPU, 12 Gio, Debian 13). Le monde de
l'oracle des joints n'a **pas** été touché : il a été déplacé dans la copie
(`/srv/java-offroad/world_from_joints`) et un monde plat neuf a été généré.

Statut : **oracle exécuté, sans joueur**. Les quatre grandeurs demandées sont
mesurées ou explicitement nulles :

| Grandeur | Résultat | Nature |
|---|---|---|
| hauteur d'assise / COM | **1,4662 m** au-dessus du sol (essieu), COM à `y = −57,5338` | mesurée |
| affaissement sur 600 ticks | **0,0338 m** | mesuré |
| raideur `k` | **k = 400 × ScrollValue N/m par roue** ; **4 007 N/m** au réglage par défaut | mesurée (statique + anneau) |
| amortissement `d` | **10,8 N·s/m** (S=1), **21,7** (S=2) → `d ≈ 0,0265·k` ; **≈106** extrapolé à S=10 | mesuré à S=1/2, extrapolé au défaut |
| frottement `μ` | **`null`** (pas de Coulomb) ; traînée visqueuse `λ = 0,880 s⁻¹` (roulement), `7,62 s⁻¹` (latéral) | mesuré, μ inexistant |

Aucun code, classe, texture ni asset de mod n'a été copié dans le vault :
uniquement des JSON de nombres, des transcripts de commandes et des extraits de
log.

## 1. Instance et démarrage

| Élément | Valeur |
|---|---|
| Machine | CT 154, 4 vCPU, 12 Gio |
| Java | Temurin JRE 21.0.13.1+2 (`/opt/jdk21`) |
| NeoForge / MC | 21.1.234 / 1.21.1, 112 mods |
| Sable | `sable-neoforge-1.21.1-2.0.3.jar` |
| Bundle | `create-aeronautics-bundled-1.21.1-1.3.0.jar` (offroad 1.3.0 en jarjar) |
| Ports | jeu **25570**, RCON **25577** |
| Monde | `minecraft:flat`, seed 154 : grass à `y = −60`, **surface marchable `y = −59,0`** |

```sh
cp -a /srv/java-joints /srv/java-offroad
cd /srv/java-offroad
mv world world_from_joints          # le monde des joints reste intact, un neuf est genere
sed -i "s/^server-port=.*/server-port=25570/; s/^rcon.port=.*/rcon.port=25577/" server.properties
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
# [11:38:26] Done (2.350s)! For help, type "help"
```

Chargement complet : **52,6 s** (`Dedicated server took 52.589 seconds to load`).
Les erreurs de recettes (`cosmeticweaponsmod`, `createdeco`) sont le bruit
habituel du pack, sans effet.

## 2. Ce que le JAR publie (sans décompiler)

| Id | Nom | États / données |
|---|---|---|
| `offroad:wheel_mount` | Wheel Mount | `facing = north\|south\|east\|west` (4 valeurs, pas d'axe vertical) |
| `offroad:tire` | Tire | pneu standard, modèle **2,00 blocs** de diamètre |
| `offroad:small_tire` | Small Tire | 1,50 bloc |
| `offroad:large_tire` | Large Tire | 2,50 blocs |
| `offroad:monstrous_tire` | Monstrous Tire | 4,00 blocs |

Le block entity par défaut, lu par `/data get block`, expose trois champs :

```text
{z:400, x:400, CurrentStack:{}, id:"offroad:wheel_mount", Speed:0.0f, y:-58, ScrollValue:10}
```

- `CurrentStack` : l'`ItemStack` du pneu (vide au départ) ;
- `ScrollValue` : l'option **Suspension Strength** (libellé du mod), défaut **10** ;
- `Speed` : vitesse du réseau cinétique (16 SU d'impact de stress).

`offroad:wheel_mount` est dans `#sable:heavy` (**masse 2,0** unités, comme la
pierre) et dans `#create:safe_nbt` (son NBT survit à l'assemblage). Le pneu, lui,
n'ajoute **aucune masse** au sub-level : 13 blocs (9 pierres + 4 mounts) pèsent
26,0 unités, avec ou sans pneu.

Le fichier `config/offroad-server.toml` ne publie **aucune constante de
suspension** : seulement le rayon de recherche du borehead (1,5), ses ticks de
récupération (10) et les valeurs de stress (`wheel_mount = 16 SU`). La raideur
n'est donc pas dans la config : elle est portée par le `ScrollValue` du block
entity.

## 3. Comment le pneu est installé (sans joueur)

C'est le point qui pouvait bloquer. Trois voies ont été testées :

| Méthode | Résultat exact |
|---|---|
| `/item replace block <x> <y> <z> container.0 with offroad:tire` | `Target position 400, -58, 400 is not a container` — **aucun slot d'inventaire** |
| `/data merge block ... {CurrentStack:{id:"offroad:tire",count:1}}` | **fonctionne** : le NBT relu contient le stack |
| installation **après** assemblage, aux coordonnées de plot | **fonctionne** : le corps passe de 0,0 à 1,47 m d'assise |

Le clic droit du joueur n'est donc pas nécessaire : **le pneu est un champ NBT
du block entity**, pas un inventaire. La commande utilisée partout :

```text
data merge block 399 -58 400 {CurrentStack:{id:"offroad:tire",count:1}}
```

**Preuve que c'est bien le stack du BE qui pilote la physique** (et pas un effet
de bord du clic droit) : un châssis assemblé **sans** pneu se pose à
`y = −58,5025` (le bloc de mount sur le sol) ; un `/data merge` sur les
coordonnées de plot des quatre mounts, **après** l'assemblage, le fait monter à
`y = −57,5338` — exactement la hauteur de la scène avec pneus posés avant
l'assemblage.

## 4. Accès au plot : le déblocage

Les blocs assemblés sont retirés du monde, mais leurs **block entities vivent
dans le plot et sont accessibles par `/data get|merge block` à leurs coordonnées
de plot**. Aucune dimension `sable:plot` n'existe, mais les coordonnées, elles,
sont réelles :

```text
/sable info  -> Position = COM ; subprobe -> plot bbox min=(20481032,128,20481032)
/data get block 20481032 128 20481032
-> {z:20481032, x:20481032, CurrentStack:{count:1,id:"offroad:tire"},
    id:"offroad:wheel_mount", Speed:0.0f, y:128, ScrollValue:10}
```

La bbox du plot (5×1×3) donne la correspondance : `plot_x = world_x + 20480633`,
`plot_z = world_z + 20482680`, `plot_y = 128` pour cette scène. Le probe KubeJS
`plotline` (API publique `getPlot().getBoundingBox()` + `level.getBlockEntity`)
liste les quatre block entities en une commande.

C'est la réponse au blocage noté dans le rapport Aeronautics (§8.3) : les block
entities du plot sont lisibles et modifiables par commande.

## 5. Scène et protocole

Châssis **3×1×3** de `minecraft:stone` en `x=400..402, z=400..402, y=−58`,
quatre `offroad:wheel_mount` en `x=399/403, z=400/402` (deux `facing=west`,
deux `facing=east`), pneus standard dans les quatre. 13 blocs, **masse 26,0**.

```text
fill 400 -58 400 402 -58 402 minecraft:stone
setblock 399 -58 400 offroad:wheel_mount[facing=west]
setblock 403 -58 400 offroad:wheel_mount[facing=east]
setblock 399 -58 402 offroad:wheel_mount[facing=west]
setblock 403 -58 402 offroad:wheel_mount[facing=east]
data merge block <4 mounts> {CurrentStack:{id:"offroad:tire",count:1}}
sable assemble area 399 -58 400 403 -58 402
sable name set @l off_std
```

Le corps est posé **0,5 m au-dessus** de la position de contact, puis tombe et
se stabilise. Échantillonnage : `/tick sprint N` + probe KubeJS `wheelwatch`
(position, quaternion, vitesses f64 à chaque tick) ; `dt = 1/20 s`.
`/sable info` donne le centre de masse (pas l'origine du corps).

Deux pièges confirmés, utiles pour la suite :

- **les impulsions sont ignorées sur un corps endormi** — `/sable teleport @n
  <x> <y−0,06> <z>` le réveille *et* remet la vitesse à zéro, ce qui donne une
  condition initiale propre (c'est la méthode des anneaux de décroissance) ;
- `/sable physics rotation add <sub> <x> <y> <z>` répond `Invalid sub-level
  selector` (l'argument n'est pas un vecteur) ; `/sable physics impulse @n
  linear <x> <y> <z>` fonctionne et applique bien `J = m·Δv`.

## 6. Hauteur d'assise et affaissement (600 ticks)

| Grandeur | Valeur |
|---|---|
| COM au moment de l'assemblage | `y = −57,5000` |
| COM à l'équilibre | **`y = −57,5338`** |
| hauteur d'essieu au-dessus du sol | **1,4662 m** |
| affaissement (assemblage → équilibre) | **0,0338 m** |
| jitter résiduel (400 derniers ticks) | 8,8 mm pic-à-pic, 2 mm typique |
| dérive entre 200 et 600 ticks | **< 1 mm** (médiane identique à 6 décimales) |

Le dessous du châssis est à **1,0 m** au-dessus du sol : le corps repose
entièrement sur les quatre roues.

## 7. Raideur `k`

### 7.1 Balayage de masse à ScrollValue fixe

On ajoute des couches de 9 blocs de pierre (18,0 unités par couche) au-dessus du
châssis et on relit la hauteur d'équilibre. `k_local = Δm·g / (4·Δoffset)`.

| ScrollValue | masses (unités) | offsets (m) | `k` mesuré (N/m/roue) |
|---:|---|---|---:|
| 1 | 26 / 44 / 62 | 1,3352 → 1,2114 → 1,0879 | **398,6 / 399,1** |
| 2 | 26 / 44 / 62 | 1,4244 → 1,3626 → 1,3007 | **797,5 / 796,2** |
| 5 | 98 / 134 | 1,3791 → 1,3296 | **1 993** |
| 10 | 80 / 98 / 116 / 134 | 1,4587 → 1,4464 → 1,4340 → 1,4216 | **4 071 / 3 986 / 3 987** |

**Loi mesurée : `k = 400 × ScrollValue` N/m par roue** (398,6 / 797,5 / 1 993 /
4 007 aux quatre points, résidu < 1,5 %).

### 7.2 Anneau de décroissance (confirmation dynamique)

Déplacement de −6 cm par téléport, puis décroissance libre sur 200 ticks :

| ScrollValue | période | `ω` | `k = m·ω²/4` |
|---:|---:|---:|---:|
| 1 | 0,800 s | 7,854 rad/s | **401,0** |
| 2 | 0,557 s | 11,278 rad/s | **826,7** |

Les deux méthodes concordent à 3 % (le `k` dynamique est 3 % au-dessus du `k`
statique à S=2).

### 7.3 Ce que le `ScrollValue` fait vraiment

À `ScrollValue = 0`, la roue est **entièrement rentrée** : le châssis repose sur
les blocs de mount (`offset = 0,4975`, un demi-bloc). La hauteur augmente avec
la valeur, puis **sature à `offset = 1,4662` dès `ScrollValue ≥ 4`** :

```text
ScrollValue   0      1      2      3      4      5     10     20     50
offset (m)  0,4975 1,3352 1,4244 1,4541 1,4662 1,4662 1,4662 1,4662 1,4662
```

Autrement dit, au réglage **par défaut (10)**, le corps est posé sur la **butée
de détente complète** : la hauteur ne dépend plus de la charge jusqu'à
`m = 62` (2,4× la masse de base), puis la pente redevient celle du ressort
(4,0 kN/m). La course totale est `1,4662 − 0,4975 = 0,9687 m`.

## 8. Amortissement `d`

Anneau de décroissance, décrément logarithmique sur quatre extrema successifs
(un ajustement moindres carrés sur tout l'enregistrement sous-estime `λ` de 25 %
à cause du plancher de jitter de 1–2 mm, il n'a pas été retenu) :

| ScrollValue | `λ` | `ζ` | `d = 2ζ√(k·m_roue)` | `d/k` |
|---:|---:|---:|---:|---:|
| 1 | 0,830 s⁻¹ | 0,106 | **10,8 N·s/m** | 26,9 ms |
| 2 | 1,670 s⁻¹ | 0,148 | **21,7 N·s/m** | 26,2 ms |

Les deux points donnent **`d ≈ 0,0265 · k`**. Extrapolé au défaut (k = 4 017) :
**`d ≈ 106 N·s/m` par roue, `ζ ≈ 0,33`** — *extrapolé, pas mesuré* : à
`ScrollValue ≥ 4` le corps est en butée et ne peut pas être mis en anneau.

### Chutes (impact)

| Cas | chute | vitesse d'impact | compression max | prédiction non amortie | `ζ_eff` |
|---|---:|---:|---:|---:|---:|
| S=10 | 2,034 m | 6,67 m/s | 0,1752 m | 0,269 m | **0,32** |
| S=2 | 1,034 m | 4,76 m/s | 0,2859 m | 0,429 m | **0,45** |

Aucun rebond au-dessus de l'équilibre dans les deux cas. L'amortisseur vertical
est **dépendant de la vitesse** : `ζ ≈ 0,09–0,15` en petit déplacement,
`0,32–0,45` en compression rapide.

## 9. Frottement `μ` : la réponse est `null`, et voici pourquoi

Impulsion horizontale connue (`/sable physics impulse @n linear 0 0 J`, `J = m·Δv`)
après téléport, puis un échantillon par tick :

| run | surface | axe | `v₀` | `λ` total | `λ` roue | distance |
|---|---|---|---:|---:|---:|---:|
| slid10 | herbe | z (roulement) | 9,67 m/s | 0,969 s⁻¹ | **0,880** | 10,23 m |
| slid20b | herbe | z (roulement) | 19,32 m/s | 0,968 s⁻¹ | **0,878** | 20,46 m |
| st5 | pierre | z (roulement) | 4,83 m/s | 0,976 s⁻¹ | **0,886** | 3,67 m |
| st5lat | pierre | x (latéral) | 3,77 m/s | 7,713 s⁻¹ | **7,624** | 0,59 m |

`λ_roue = λ_total − 0,0896` (amortissement global Sable, déjà mesuré).

Le rapport `v(t+1)/v(t)` est **constant à 4 décimales de 19,3 m/s à 1,7 m/s** :
la traînée est **purement visqueuse**, il n'y a **aucun plateau de Coulomb**
jusqu'à 20 m/s. Un `μ` constant n'existe donc pas — d'où `mu_coulomb = null`.
L'équivalent `μ_eq(v) = λ_roue·v/g` vaut :

```text
v =  1 m/s -> 0,080      v = 10 m/s -> 0,804
v =  5 m/s -> 0,402      v = 20 m/s -> 1,607
```

Deux lectures importantes :

1. **la surface ne change rien** (0,880 sur herbe, 0,886 sur pierre) : c'est une
   traînée interne de roue (roulement), pas un frottement de contact ;
2. **l'anisotropie est de 8,7×** entre le roulement (0,88 s⁻¹) et le latéral
   (7,62 s⁻¹) : la roue **roule** réellement. C'est la preuve indirecte du degré
   de liberté de rotation, que le NBT n'expose pas.

Contrôle négatif : le même châssis **sans pneus** (4 blocs de pierre à la place
des mounts) repose sur le sol (`y = −58,5025`), glisse 0,74 m sur une impulsion
de 2 m/s et s'arrête net (comportement coulombien, `λ ≈ 0,11 s⁻¹`). La traînée
mesurée ci-dessus est donc bien celle des pneus.

## 10. Rayon de roue et offset de contact

`/sable info` et le NBT du block entity **n'exposent pas** le rayon. Deux
sources :

- **modèle** : la bbox de `assets/offroad/models/item/<tire>/block.obj` donne un
  diamètre de 2,00 / 1,50 / 2,50 / 4,00 blocs (rayon 1,00 / 0,75 / 1,25 / 2,00) ;
- **mesure** : la distance essieu→sol à l'équilibre, par type de pneu.

| pneu | rayon modèle | offset mesuré | offset − rayon |
|---|---:|---:|---:|
| small_tire | 0,75 | 1,2475 | 0,4975 |
| **tire** | **1,00** | **1,4662** | **0,4662** |
| large_tire | 1,25 | 1,7475 | 0,4975 |
| monstrous_tire | 2,00 | 2,4975 | 0,4975 |

Les écarts entre types reproduisent les rayons du modèle à 3 cm près
(−0,219 / +0,281 / +1,031 mesurés contre −0,25 / +0,25 / +1,00). Le rayon
physique du pneu standard est donc **1,0 m**, et la roue est **déployée de
0,466 m** au-delà (ressort en butée de détente). Le pneu standard est 1/32 de
bloc plus bas que la même loi appliquée aux trois autres — écart de modèle, pas
de mesure.

## 11. Comparaison avec `offroad-core`

Le noyau Rust de référence (rapport `offroad.md` §5) : 400 kg, 4 roues,
`k = 32 000 N/m`, `c = 2 500 N·s/m` (ζ ≈ 0,70), μ = 1,0.

| | Java Offroad 1.3.0 (défaut) | `offroad-core` référence | Écart |
|---|---|---|---|
| `k` par roue | 4 007 (unités Sable) | 32 000 N/m | — |
| `k/m` par roue | 154 s⁻² | 80 s⁻² | **1,9× plus raide** |
| pulsation `ω = √(4k/m)` | 24,8 rad/s (3,95 Hz) | 17,9 rad/s (2,85 Hz) | +39 % |
| compression statique | 0 (butée) à 17,8 mm | 100 mm | **5,6× moins de débattement utile** |
| `ζ` vertical | 0,33 (extrapolé), 0,32–0,45 à l'impact | 0,70 | **2× moins amorti** |
| pneu | traînée visqueuse 0,88 s⁻¹ (roulement), 7,62 (latéral) | Coulomb μ = 1,0 | **modèle différent** |
| `μ` équivalent à 5 m/s | 0,40 | 1,0 | — |
| rayon / débattement | 1,0 m / 0,969 m de course | 0,65 m de garde au sol | — |

Trois conséquences pour le portage :

1. **`k` n'est pas une constante** : c'est `400 × ScrollValue`, et le défaut (10)
   pose le véhicule sur une butée de détente complète. Un `k` unique dans
   `offroad-core` ne peut pas reproduire à la fois le défaut (quasi rigide) et
   les réglages mous (S=1, 400 N/m).
2. **Le pneu n'est pas coulombien.** `offroad-core` applique
   `|F| ≤ μ·Fz` ; Offroad applique `F = −λ·m·v` avec `λ_roulement = 0,88 s⁻¹`
   et `λ_latéral = 7,62 s⁻¹`. À 5 m/s l'équivalent est μ ≈ 0,40, à 20 m/s
   μ ≈ 1,6 : un `μ` constant ne peut pas décrire les deux.
3. **La roue tourne.** L'anisotropie 8,7× et l'absence de plateau de Coulomb
   montrent un degré de liberté de rotation que `offroad-core` n'a pas
   (`Wheel` n'a pas d'inertie de rotation, le `slip_ratio` est un proxy).

Ce qui est réutilisable tel quel : la loi `k = 400·S`, le rapport `d/k = 26 ms`,
la butée de détente à 1,466 m, le rayon 1,0 m, et les deux coefficients de
traînée.

## 12. Blockers

| Point | Raison exacte |
|---|---|
| pose du pneu par clic droit | aucun joueur ; contourné par `/data merge block` sur `CurrentStack` (pas d'inventaire : `is not a container`) |
| rayon physique | non exposé par `/sable info` ni par le NBT ; seul le rayon du modèle (1,0 m) et l'offset de contact (1,4662 m) sont connus |
| `k`/`d` au défaut | à `ScrollValue ≥ 4` le corps est en butée de détente ; `k` se mesure par la pente masse–hauteur (4 007), `d` seulement par extrapolation (`d ≈ 0,0265·k`) |
| `μ` de Coulomb | inexistant : la traînée est visqueuse et ne sature pas jusqu'à 20 m/s |
| rotation propre de la roue | non observable (pas de corps de roue séparé, pas de champ NBT) ; déduite de l'anisotropie |
| `/sable physics rotation` | `Invalid sub-level selector` ; seules `impulse` et `teleport` ont servi |
| `wheelinfo` KubeJS | la commande `wheelinfo` du probe imprime parfois une ligne vide (l'`WINFO` part dans `logs/kubejs/server.log`) ; `sable info` a été utilisé à la place |

## 13. Livrables

```text
tests/java-oracles/
  offroad_runtime.json              source, protocole, block_ids, rows, derived, blockers
  raw/
    offroad_commands.txt            transcript canonique (découverte, install, scène, plot)
    offroad_static.txt              hauteurs, balayages de masse et de ScrollValue
    offroad_dynamics.txt            anneaux, chutes, traînée, contrôle sans pneu
    offroad_logs.txt                extraits de log (KubeJS, plot, impulsions)
```

Le monde reste dans **`/srv/java-offroad/world`**, avec la scène canonique
`canon_std` (châssis 3×1×3 + 4 mounts + pneus standard, `y = −57,5338`) et
`canon_notire` (le même corps, pneus installés **dans le plot**, `y = −57,5337`).
Le probe KubeJS de laboratoire
est dans `/srv/java-offroad/kubejs/server_scripts/offroadlab.js`
(commandes `wheelwatch`, `wheelstop`, `wheelinfo`, `subprobe`, `plotline`) ;
le pilote et les scripts d'analyse sont dans `/root/work/offroad_lab/`.

**Serveur arrêté proprement** (`save-all flush` puis `stop` par RCON) :
`Thread RCON Listener stopped`, plus aucun process java, monde conservé
(7,3 Mio, `world/sublevels/*.slvls` présents).

Pour rejouer :

```sh
cd /srv/java-offroad
setsid nohup ./start.sh > console.log 2>&1 < /dev/null &
python3 /root/work/offroad_lab/rcon.py "forceload add 384 384 448 448" \
  "sable info @l[name=canon_std]"
```

## 14. Conclusion

La suspension Offroad est **réelle et mesurable** : `k = 400 × ScrollValue`
N/m par roue, une butée de détente à 1,466 m de l'essieu, et un amortisseur
`d ≈ 0,0265·k` (ζ = 0,09 en petit déplacement, 0,32–0,45 à l'impact). Au réglage
par défaut, le véhicule roule **sur la butée**, donc paraît rigide tant qu'il
pèse moins de 62 unités.

Le pneu n'est **pas** un modèle de Coulomb : c'est un amortisseur visqueux
anisotrope (0,88 s⁻¹ en roulement, 7,62 s⁻¹ en latéral), indépendant de la
surface. Le `μ` demandé est donc **`null`**, avec la loi mesurée à la place.

Enfin, le blocage « pas d'accès au plot » tombe : les block entities assemblés
sont lisibles et modifiables par `/data get|merge block` à leurs coordonnées de
plot, ce qui a permis d'installer les pneus sans joueur et de vérifier que la
physique lit bien `CurrentStack` au runtime.
