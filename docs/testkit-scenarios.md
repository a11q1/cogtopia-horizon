# Testkit véhicules — scénarios et seuils

Le testkit (`crates/cogtopia-testkit`) relie les quatre cores dans des scènes
reproductibles. Il ne remplace ni un client ni un serveur : il prouve que les
contrats s'emboîtent et que les intégrateurs numériques restent bornés.

## Règles communes

- Pas fixe 1/60 s, gravité 32 m/s², repère corps **+X avant, +Y haut, +Z tribord**.
- Aucune entrée aléatoire, aucun accès réseau, aucun asset.
- Chaque scénario s'exécute deux fois dans deux mondes neufs ; les snapshots
  sérialisés doivent être **identiques au bit près**.
- Un `NaN` ou une vitesse non finie fait échouer le scénario.
- Les rapports JSON vont dans `reports/testkit/`.

## Scénario `hovercraft`

Plateforme légère (densité de bloc réduite, documentée), un corps Sable, quatre
surfaces portantes et quatre hélices verticales en paires contra-rotatives. Une
petite charge est reliée par une contrainte fixe Simulated pour vérifier que
l'assemblage tient en vol ; elle n'a pas de collider (pas de filtre de collision
par paire dans le contrat actuel, voir `reports/workstreams/testkit.md` §10.4).

Profil : décollage vertical piloté par un contrôleur PD (cible 5 m, kp = 1,
kd = 2), 600 pas (10 s). La poussée variant comme le carré du throttle, la
commande passe par une racine carrée et un feed-forward de masse.

Seuils :
- altitude > 3 m à t = 10 s ;
- vitesse verticale |v_y| < 1 m/s sur les 2 dernières secondes ;
- écart de la charge fixée < 5 cm ;
- aucun NaN, aucun corps à plus de 10 km.

Ce scénario ne prouve pas la parité Aeronautics : les coefficients sont des
constantes de test, pas des valeurs du JAR.

## Scénario `rover`

Châssis Sable, quatre roues Offroad, moteur et freins. Terrain plat statique
de 128 × 128 blocs.

Profil : 5 s de plein gaz, puis frein maximal jusqu'à l'arrêt (10 s max).

Seuils :
- distance parcourue > 20 m ;
- vitesse < 0,5 m/s à la fin du freinage ;
- aucune roue avec une force normale négative ;
- aucun NaN.

## Snapshot au milieu du tracé

Pour chaque scénario :
1. exécuter 120 pas, prendre `WorldSnapshot`, le sérialiser en JSON ;
2. restaurer dans un monde neuf, reconstruire les descripteurs avec les mêmes
   `BodyId` ;
3. continuer 120 pas avec la même trace d'entrées ;
4. comparer au run ininterrompu : écart de position < 1 cm et vitesse < 0,05 m/s
   (le warm start Rapier n'est pas dans le snapshot, une égalité exacte serait
   mensongère).

## Rapport

`reports/testkit/hovercraft.json`, `reports/testkit/rover.json`,
`reports/testkit/determinism.json`. Chaque fichier contient la trace
d'entrées, les échantillons par pas, les seuils et le verdict. Le rapport
`reports/workstreams/testkit.md` résume les mesures et les limites.
