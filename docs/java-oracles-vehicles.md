# Véhicules — oracles Java et scènes d'acceptation

Ce document prépare la comparaison entre les cores Rust (`crates/`) et les JAR
Java du pack. Il ne remplace pas les tests unitaires : il définit **ce qu'on
mesure** pour qu'un chiffre Rust ne soit pas auto-référent.

Statut : **Sable capturé le 2026-11-19** dans le labo Java CT 153 ; les autres
mods restent à instrumenter. Les mesures, commandes et transcriptions sont dans
`tests/java-oracles/` et `reports/workstreams/java-oracle.md`. Les valeurs
Sable et les deux profils d'unités sont résumés dans
[`sable-units.md`](sable-units.md).

Résultats Sable déjà obtenus : gravité **10,951 m/s²**, amortissement linéaire
**0,08962 s⁻¹**, pierre **2,0 unités/bloc**, inertie et COM exacts au modèle
cube + Huygens, frottement μ ≈ 0,64, restitution slime 0,518, enfoncement au
repos 2,51 mm.

Parité Rust mesurée (`reports/workstreams/java-parity.md`) : vitesse de chute
**0,1467 %**, impulsion **exacte à 1,19e-7**, inertie 3,55e-6, COM 0,0 m,
repos 0,0 mm. La **position** de chute échoue à **116,7 mm** (113,8 mm au
profil par défaut) : Java utilise une règle de position non symplectique
(fraction ≈ 0,58), Rapier est symplectique. Le profil d'intégration opt-in
(`substeps`, `explicit_damping`) divise l'erreur de vitesse par deux mais ne
corrige pas la position ; l'échec est conservé, pas masqué.

## Règles

- Une scène = une sauvegarde neuve, un timestamp de départ, une trace d'entrées
  fixe (60 Hz), une seule version de JAR épinglée.
- Les valeurs sont extraites par commande ou par lecture de composants
  sauvegardés, pas par capture d'écran quand un nombre suffit.
- Chaque capture est stockée en JSON avec : build Java, hash du JAR, dimension,
  position initiale, masse, gravité, seed si applicable, et l'horloge tick.
- Aucun asset ni code Java n'est copié dans le dépôt. Les JSON ne contiennent
  que des nombres et des identifiants.
- Un écart accepté est documenté avec sa cause (arrondi f32, pas de temps,
  modèle de traînée) ; un écart non expliqué bloque le lot.

## Sable — scène `sable_platform`

But : masse, inertie, chute, collision, raycast, persistance.

| Mesure | Protocole Java | Attendu Rust |
|---|---|---|
| Masse d'une plateforme 3×1×3 | assembler, lire la masse Sable | `MassProperties::from_blocks` à ±0,5 % |
| Centre de masse | plateforme dissymétrique 3×1×1 + 1 bloc sur un côté | même point à ±1 cm |
| Chute libre 1 s | lâcher à y=100, gravité par défaut | `0.5·g·t²` à ±1 % |
| Repos sur terrain | plateforme 5×1×5, 600 ticks | enfoncement < 1 cm, aucun NaN |
| Impulsion latérale | impulsion connue au centre | vitesse = J/m à ±1 % |
| Impulsion décentrée | impulsion à 1 m du centre | ω signe et magnitude à ±5 % |
| Raycast | rayon vers un bloc sous la plateforme | distance à ±1 mm |
| Snapshot | arrêt, rechargement, reprise | état identique à 1e-9 |

## Simulated — scène `simulated_assembly`

But : contraintes, points d'attache, démontage.

| Mesure | Protocole Java | Attendu Rust |
|---|---|---|
| Faces exposées | assembler 1, 2 puis 8 blocs | 6, 10, 24 |
| Contrainte fixe | deux corps décalés de 0,5 m | fermeture < 1 cm en N ticks |
| Hinge | rotation autour d'un axe, butée | angle dans les limites ±1 mm |
| Slider | translation jusqu'à la butée | pas de dépassement > 1 mm |
| Énergie au repos | 1 000 ticks sans entrée | \|v\| < 1e-6 |
| Démontage | retirer une contrainte | les autres tiennent |

## Aeronautics — scène `aeronautics_wing`

But : portance, traînée, décrochage, hélice, flottabilité.

| Mesure | Protocole Java | Attendu Rust |
|---|---|---|
| Portance à 0° | aile symétrique, vitesse constante | ≈ 0 |
| Pente de portance | α = 2°, 4°, 6° | linéaire avant décrochage |
| Décrochage | α au-delà du seuil | chute de Cl documentée |
| Traînée | v et 2v | rapport ≈ 4 |
| Hélice | 50 % et 100 % RPM | rapport poussée ≈ 4 |
| Flottabilité | flotteur à 50 % immergé | poussée = ρ·V·g |
| Vide | ρ = 0 | forces aérodynamiques nulles |

## Offroad — scène `offroad_rover`

But : suspension, adhérence, couple, freinage, direction.

| Mesure | Protocole Java | Attendu Rust |
|---|---|---|
| Hauteur de repos | rover 4 roues sur terrain plat | `k·x = m·g/4` à ±2 % |
| Compression | rover plus lourd | monotone |
| Accélération | plein gaz sur sol sec | ≤ μ·g à ±10 % |
| Freinage | 20 m/s, frein max | distance croissante avec v |
| Direction | braquage constant à 10 m/s | moment de lacet du bon signe |
| Roue en l'air | une roue levée | force nulle |
| Pente | terrain incliné | pas de glissement infini |

## Format de capture

```json
{
  "scene": "sable_platform",
  "java": {
    "minecraft": "1.21.1",
    "neoforge": "21.1.256",
    "jar": "sable-2.0.3.jar",
    "jar_sha256": "…"
  },
  "inputs": { "ticks": 600, "trace": "steps.json" },
  "samples": [
    { "tick": 0, "mass": 2700.0, "com": [1.5, 0.5, 1.5] }
  ],
  "notes": "gravité par défaut, météo claire, aucun autre mod"
}
```

Le harnais Rust (`cogtopia-testkit`) doit pouvoir lire ce format et comparer
les champs numériques avec les tolérances ci-dessus. Un champ absent est un
échec, pas une tolérance.

## Ce qui reste à faire

- Créer l'instance Java isolée avec Sable 2.0.3, Simulated/Aeronautics/Offroad
  1.3.0 et Create 6.0.10 ; noter les versions réellement chargées.
- Écrire les commandes de capture par scène et les stocker dans
  `tests/java-oracles/` (JSON uniquement).
- Faire tourner chaque scène deux fois pour vérifier la reproductibilité Java.
- Comparer avec `cogtopia-testkit` et consigner les écarts.
