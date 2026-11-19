# `mods/goingnuclear` — contrôleur de réacteur avec cinétique six-groupes (P1)

Projet natif Horizon du workstream Going Nuclear. Le P1 branche la cinétique
ponctuelle à six groupes dans le block entity `goingnuclear:reactor_controller`
du P0 : le contrôleur lit son NBT, avance la physique d'un tick serveur, écrit
l'état et publie le payload canonique. Il ne produit toujours **ni vapeur, ni
rayonnement, ni multibloc, ni entité, ni rendu**.

## État honnête

| Brique | État | Raison |
| --- | --- | --- |
| Bloc `goingnuclear:reactor_controller` | **livré (P0)** | déclaration data `data/goingnuclear/horizon/block/reactor_controller.json` |
| Block entity `goingnuclear:reactor_controller` | **livré (P0)** | `BlockEntityPart`, NBT sauvegardé avec le chunk |
| NBT v2 validé + migration v1 | **livré (P1)** | `precursors` et `time` ajoutés ; v1 migré sans perte |
| Cinétique à six groupes | **livrée (P1)** | `src/kinetics.rs`, constantes et intégration du cœur validé |
| Tick serveur 50 ms → 2–3 sous-pas de 20 ms | **livré (P1)** | `block_entity_tick`, état réécrit chaque tick |
| Combustible, barres, température, modes | **livrés (P1)** | jeu de paramètres documenté par mode |
| Commandes `/goingnuclear info\|set\|step` | **livrées (P1)** | `register_commands` + `run_mod_command` |
| Publication client des données | **livrée (P0/P1)** | `block_entity_update_tag` (données seulement) |
| Vapeur, turbine, énergie | **hors périmètre** | phase ultérieure |
| Rayonnement, doses, dangers | **hors périmètre** | phase ultérieure |
| Cycle du combustible, rechargement, déchets | **hors périmètre** | phase ultérieure |
| Multibloc, canaux, barres physiques | **hors périmètre** | phase ultérieure |
| Rendu, interface, sons, alarmes | **hors périmètre** | phase ultérieure |

Aucun contournement n'est présenté comme du gameplay : le contrôleur simule un
réacteur ponctuel persistant, pas une centrale complète.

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
├── src/lib.rs                block entity, NBT v2, commandes, tests monde/API
├── src/kinetics.rs           cœur six-groupes, paramètres, tests de physique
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

### Constantes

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

### Jeux de paramètres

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

`SIMPLE` est le jeu de laboratoire indulgent : combustible plein et barres
retirées donnent `+0,10 $`, barres insérées `-0,90 $`, sans retour thermique.
`REALISTIC` double les gains et ajoute un retour thermique négatif.
`CHAOS` est volontairement instable : `+0,50 $` au départ, refroidissement
faible et combustion rapide. Aucun jeu n'utilise de hasard : « chaos » est une
amplification déterministe des paramètres, pas une perturbation aléatoire.

Le flux est une puissance normalisée d'affichage (`0..=1 000 000`), pas une
prétention en neutrons/cm²/s. La température est en degrés Celsius, le temps en
secondes simulées. Toutes les valeurs sont finies et bornées ; un intermédiaire
non fini est ramené dans la plage, jamais propagé. Un flux stocké au-dessus du
plafond du mode est ramené à ce plafond au premier sous-pas ; la borne globale
du NBT reste `0..=1 000 000`.

### Ce que le modèle ne fait pas

- pas de cinétique spatiale, de distribution axiale/radiale ni de huit canaux ;
- pas de xénon, samarium, bore, enrichissement ni burnup détaillé ;
- pas de vapeur, de pression, de débit ni de turbine ;
- pas de rayonnement, de contamination ni de dégâts ;
- pas de barres physiques, de scram automatique ni de protection ;
- pas de source de neutrons externe réglable ni de poisons.

Ces éléments sont des phases ultérieures ; le P1 s'arrête à la brique réellement
branchée.

## NBT persisté

Schéma `version = 2`, sauvegardé par le moteur avec le chunk :

| Champ | Type NBT | Contenu |
| --- | --- | --- |
| `version` | `Int` | `2` ; `1` est accepté et migré |
| `reactor_id` | `Long` | identifiant local, `u64` stocké en bits ; `0` accepté |
| `neutron_flux` | `Double` | flux, fini, `0.0..=1_000_000.0` |
| `precursors` | `List` de 6 `Double` | groupes retardés, ordre `BETA`, chacun `0.0..=1_000_000.0` |
| `fuel` | `Double` | fraction de combustible, `0.0..=1.0` |
| `control_rod` | `Double` | insertion, `0.0..=1.0` (`0` retirées, `1` insérées) |
| `temperature` | `Double` | degrés Celsius, `0.0..=5_000.0` |
| `time` | `Double` | secondes simulées, `0.0..=1.0e12` |
| `mode` | `String` | exactement `SIMPLE`, `REALISTIC` ou `CHAOS` |
| `name` | `String` | UTF-16 valide, 64 caractères max, vide par défaut |

`neutron_flux` est le champ de flux du P0 : il est conservé tel quel pour que la
migration v1 soit sans perte. Le P1 ajoute `precursors` et `time`.

### Migration v1 → v2

Un payload v1 (les huit champs du P0, sans `precursors` ni `time`) est décodé
avec :

- `precursors` initialisés à l'équilibre pour le flux stocké ;
- `time = 0.0` ;
- `name`, `reactor_id`, flux, combustible, barres, température et mode conservés
  à l'identique.

Le tick suivant écrit la version 2. Le décodage ne panique jamais : `NaN`,
`+inf`, `-inf`, une valeur hors bornes, une version inconnue, un mode inconnu,
une liste de précurseurs de mauvaise longueur ou de mauvais type, un nom trop
long ou un type NBT incorrect produisent un `Err(String)` lisible. Le zéro
négatif est normalisé en zéro positif pour que deux contenus égaux aient le même
encodage.

## Cycle de vie

1. Le moteur crée le block entity avec un compound vide au placement.
2. Au **premier tick**, `block_entity_tick` voit le compound vide et écrit un
   marqueur à `event.pos` : `reactor_id` dérivé de la position, flux `0.0`,
   précurseurs `0.0`, combustible `1.0`, barres `1.0` (insérées), température
   `20.0`, temps `0.0`, mode `SIMPLE`, nom vide. Réponse `Changed`.
3. Aux ticks suivants, le payload est décodé, la cinétique avance de deux ou
   trois sous-pas de 20 ms, le payload v2 est réécrit et la réponse est
   `Changed` (le temps change à chaque tick).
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

« Sous les pieds » est `floor(x)`, `floor(y) - 1`, `floor(z)` dans le niveau du
joueur. Sans coordonnées, `info` exige un joueur ; console et command blocks
doivent fournir `<x> <y> <z>`. Les coordonnées sont bornées à `±30_000_000`
avant tout accès au monde. `set` et `step` exigent toujours un joueur.

`info` imprime les six valeurs demandées, plus les précurseurs pour le
diagnostic :

```
reactor at 10 63 5: mode=SIMPLE flux=321.500 rod=0.250 fuel=0.500000 temp=450.00 time=12.34s precursors=[...]
```

`set` valide les quatre nombres et le mode **avant** toute écriture, puis
remplace le payload via `BlockEntityRef::replace_data`. Un mode omis conserve le
mode stocké ; le mode est accepté en majuscules ou minuscules, puis canonisé.
Changer le flux réinitialise les précurseurs à l'équilibre du nouveau flux ;
réécrire le même flux (par exemple pour changer seulement le mode) conserve les
précurseurs et le temps. `time`, `reactor_id` et `name` sont toujours conservés.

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
- coordonnées hors bornes, coordonnée joueur non finie, argument partiel →
  refus ;
- console/command block sans coordonnées pour `info`, ou pour `set`/`step` →
  refus.

La commande ne crée pas le bloc : il faut d'abord poser un
`goingnuclear:reactor_controller` (`/give`, `/setblock` ou placement manuel).

## Tests

`cargo test` : **27 tests, 0 échec** (12 tests P0 conservés et adaptés au NBT
v2, 15 tests P1). Les tests de physique couvrent :

- combustible nul → décroissance du flux, aucun NaN ;
- barres entièrement insérées → décroissance sous-critique ;
- barres retirées + combustible → flux et température montent, restent bornés,
  le combustible baisse ;
- déterminisme des sous-pas de 20 ms : même état + mêmes ticks → JSON
  identique ;
- 2 ou 3 sous-pas par tick de 50 ms, 250 sous-pas pour 100 ticks ;
- 10 000 sous-pas restent finis dans les trois modes ;
- changement de mode sans réinitialisation de l'état ;
- précurseurs d'équilibre non négatifs et bornés.

Les tests du block entity/API couvrent le round-trip NBT v2, la migration
v1 → v2, les refus de précurseurs/temps, le tick qui avance et publie, le
`set` qui conserve les précurseurs à flux constant, les refus de `step`, et les
douze tests P0 adaptés.

Le `FakeHost` du SDK ne fournit pas de stockage NBT de block entity
(`block_entity_data`/`replace_data`), donc le chemin succès de `set`/`step` et
la lecture de `info` ne sont pas couverts par un faux monde. Le codec, le tick,
la publication et les refus sont testés ; `replace_data` réel ne l'est qu'au
niveau API. C'est une limite du double de test, pas du mod.

## Validation sur CT 152

Nœud : `cogtopia-horizon-agents` (`root@10.10.10.60`), projet
`/work/goingnuclear-p1`, SDK copié depuis le spike et jamais poussé dans le
Vault.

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
  de xénon, de bore, de vapeur ni de rayonnement.
- **Pas de `.horizon`/`target`/`.hmod` dans le Vault** : seuls les sources, le
  manifeste, les data et les assets y sont.
- **Toute montée de Nightly** exige `cargo horizon-mod update` puis une
  revalidation ; le paquet est épinglé à `0b14f8a`.

## Reproductibilité

```sh
cargo install --locked --git https://github.com/horizon-rust/horizon cargo-horizon-mod
mkdir -p /work/goingnuclear-p1
# copier cette arborescence dans /work/goingnuclear-p1 (sans .horizon, target ni .hmod)
cd /work/goingnuclear-p1
cargo horizon-mod check       # récupère .horizon/sdk au premier appel
cargo test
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
