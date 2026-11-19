# Plan maître — Cogtopia entièrement compatible Horizon

Ce document décrit le travail restant pour obtenir un **vrai pack Cogtopia
jouable sous Horizon**, côté client et serveur. Il remplace toute interprétation
selon laquelle la présence d'un algorithme Rust ou d'assets suffirait à déclarer
un mod porté.

## 1. Point de départ réel

- Serveur de laboratoire : CT137, port `25567`, carte Earth isolée.
- Client de laboratoire : instance `cogtopia-rust-lab` sur le PC fixe.
- Horizon épinglé pour l'ancien prototype : `nightly-2026-11-13-9f42064`.
- Seul mod de gameplay actuellement chargé : `create:0.9.0`.
- Create est lui-même partiel : trains, plusieurs machines, interfaces et
  comportements avancés restent absents.
- Power Grid possède un solveur électrique et une topologie monde en Rust, mais
  aucun contenu jouable.
- Going Nuclear possède une cinétique de réacteur en Rust, mais aucun contenu
  jouable.
- Aucun autre mod sélectionné n'est actuellement porté.
- Le serveur public ne doit pas être modifié avant la release candidate.

## 2. Définition stricte de « mod porté »

Un mod n'est marqué terminé que si toutes les conditions suivantes sont vraies :

1. Il possède son propre `horizon-mod.toml`, son identifiant et sa version.
2. Il apparaît dans l'écran des mods Horizon, sauf remplacement explicitement
   documenté par une fonction native d'Horizon.
3. Ses blocs, objets, fluides, entités, recettes et onglets nécessaires sont
   enregistrés avec leurs identifiants stables.
4. Les comportements serveur existent réellement : placement, interaction,
   ticks, inventaires, réseaux, dégâts, sauvegarde et chargement.
5. Le client possède les modèles, textures, sons, animations, interfaces et
   retours utilisateur nécessaires.
6. Client et serveur annoncent exactement les mêmes mods partagés et versions.
7. Une sauvegarde créée par la version précédente reste lisible ou dispose
   d'une migration testée.
8. Les tests unitaires, le serveur dédié, deux clients, le déchargement des
   chunks et un vrai redémarrage réussissent.
9. Le comportement important est comparé au JAR Java de référence avec une
   scène ou un oracle reproductible.
10. La licence et la provenance du code et des assets autorisent leur usage et
    leur distribution.

Un calcul interne, des assets importés ou un binaire qui compile ne satisfont
pas cette définition.

## 3. Règles d'architecture

- Développer les nouveaux ports avec le **SDK Horizon courant**, pas avec le
  format natif historique du launcher 0.2.69.
- Un mod de gameplay partagé est `side = "both"` et utilise un paquet `.hmod`.
- Garder les identifiants Java quand cela est légal et nécessaire à la
  compatibilité des mondes : `create:*`, `powergrid:*`, `goingnuclear:*`, etc.
- Ne jamais exécuter un JAR NeoForge dans Horizon. Il sert uniquement de
  référence observable et, lorsque la licence le permet, de source externe
  d'assets/data par hash.
- Ne pas republier les JAR ou assets privés. Pour Going Nuclear, seule la
  release stable publique `0.512-8` peut servir à un artefact public ; les
  travaux futurs présents dans le dépôt privé restent privés.
- Ne pas recopier ou décompiler un mod « All Rights Reserved » sans autorisation.
  Obtenir l'autorisation, choisir une alternative libre ou recréer uniquement
  un comportement générique à partir de spécifications propres.
- Les bibliothèques Java (`Architectury`, `Curios`, `DragonLib`, etc.) ne sont
  pas portées une à une : le port Rust expose les contrats strictement utiles.
- Chaque modification de registre change une version du pack. Aucune différence
  de liste ou de version n'est permise entre le client et le serveur.
- Chaque lot est d'abord installé sur le laboratoire 25567 avec un retour
  arrière conservé. Le monde public reste hors périmètre jusqu'au dernier lot.

## 4. Organisation de dépôt recommandée

```text
horizon/
  mods/
    powergrid/
    goingnuclear/
    sable/
    simulated/
    aeronautics/
    offroad/
    railways/
    ...
  crates/
    cogtopia-testkit/       # fixtures, snapshots et comparaisons Java/Horizon
    cogtopia-net/           # types réseau partagés et validation de versions
    cogtopia-physics-api/   # contrat commun Create/Sable/Aeronautics
  pack/
    pack.lock.json          # id, version, côté et SHA-256 de chaque .hmod
    horizon-mods.txt
    client/
    server/
  tests/
    java-oracles/
    worlds/
    multiplayer/
```

Chaque mod doit rester construisible et testable séparément. Les crates communes
ne doivent pas devenir des mods visibles si elles ne déclarent aucun contenu.

## 5. Ordre global des dépendances

```text
SDK/API Horizon courant
  ├─ outils de pack, manifestes, tests et migrations
  ├─ Create complet et contrats publics pour addons
  │    ├─ Power Grid ── Going Nuclear
  │    ├─ Steam 'n' Rails et addons Create
  │    ├─ stockage / cuisine / enchantement
  │    └─ Sable ── Simulated ── Aeronautics ── Offroad
  ├─ claims, équipes, quêtes et protections
  ├─ tombe, voix, affichage recettes/Jade/AppleSkin
  └─ scripts Cogtopia natifs, Earth, wrap et bot Discord
```

Les véhicules ne doivent pas commencer avant la stabilisation des contrats
Create et Sable : transformations, inventaires montés, collisions, passagers,
éclairage, sauvegarde et synchronisation.

## 6. Lots d'exécution

### Lot 0 — Verrouiller la cible et les droits

- [ ] Créer `pack/pack.lock.json` à partir de
  `reports/horizon-mod-selection.csv`.
- [ ] Pour chaque mod, enregistrer version Java, hash du JAR, dépôt/commit,
  licence, droit de redistribution des assets et contact du propriétaire.
- [ ] Remplacer dans la cible les mods ARR sans autorisation ou obtenir une
  permission écrite.
- [ ] Fixer une version SDK Horizon supportée et la même toolchain Rust partout.
- [ ] Décider les identifiants et versions Horizon indépendamment des versions
  NeoForge.
- [ ] Créer un monde Java de référence et un monde Horizon jetable par famille.

**Porte de sortie :** manifeste légal et technique signé, aucune source mouvante,
aucun mod sans décision `porter`, `remplacer`, `absorber` ou `retirer`.

### Lot 1 — Chaîne de build et SDK courant

- [ ] Générer un petit `.hmod` partagé avec `cargo horizon-mod new`.
- [ ] Construire, vérifier et installer le même paquet côté client et serveur.
- [ ] Automatiser `cargo fmt`, `clippy`, tests, `cargo horizon-mod check`, hashes
  et génération de `horizon-mods.txt`.
- [ ] Exporter un serveur depuis le même lockfile que le client.
- [ ] Refuser automatiquement un artefact absent, en trop ou d'une autre version.
- [ ] Ajouter sauvegarde, installation atomique et rollback CT137.
- [ ] Migrer le port Create historique vers cette chaîne avant d'ajouter les
  autres mods.

**Porte de sortie :** clone propre → une commande de build → client et serveur
identiques → connexion réussie → rollback testé.

### Lot 2 — Finir le socle Create

Source de détail : `upstream/create-horizon/docs/roadmap.md`.

- [ ] Terminer propagation cinétique, propriétaires de sources et stress.
- [ ] Terminer transport : belts inclinés, funnels, tunnels, filtres, bras.
- [ ] Terminer fluides, chaudières, vapeur et machines restantes.
- [ ] Stabiliser contraptions, inventaires montés et écritures cross-chunk.
- [ ] Ajouter trains, tracks, stations, schedules et cargo ou déclarer les trains
  indisponibles avant de commencer Steam 'n' Rails.
- [ ] Terminer interfaces, Ponder/guides, sons, particules et animations.
- [ ] Publier des contrats Rust stables pour Power Grid, Sable et les addons.
- [ ] Tester survie, recettes, automation, multijoueur et migrations de monde.

**Porte de sortie :** la liste de fonctions Create retenues pour Cogtopia est
jouable en survie ; les addons ne dépendent plus de structures internes instables.

### Lot 3 — Power Grid jouable

Le solveur et la topologie présents dans `create-horizon` sont un point de
départ, pas le mod.

- [ ] Créer le mod `powergrid` séparé et déplacer le cœur Rust dans une crate
  réutilisable.
- [ ] Importer légalement blocs, objets, modèles, textures, sons, tags et recettes.
- [ ] Enregistrer connecteurs, fils, résistances et composants de base.
- [ ] Implémenter placement de fils, sélection des bornes, rendu et suppression.
- [ ] Sauvegarder bornes, fils, îlots, valeurs et migrations de format.
- [ ] Exposer voltmètre/ampèremètre et réglage des valeurs.
- [ ] Implémenter générateur Create, moteur électrique et bilan énergie/couple.
- [ ] Ajouter protections contre réseau singulier, surcharge, duplication et
  chunks partiellement chargés.
- [ ] Porter circuits, cartes et machines secondaires retenues après le MVP.

**Porte de sortie :** une chaîne générateur → câble → charge → moteur fonctionne,
se mesure, survit au restart et reste synchronisée à deux clients.

### Lot 4 — Going Nuclear 0.512-8 jouable

- [ ] Créer le mod séparé `goingnuclear`, sans publier le dépôt privé.
- [ ] Établir l'inventaire exact du JAR stable 0.512-8 : blocs, objets, fluides,
  menus, recettes, structures, sons, effets et données sauvegardées.
- [ ] Enregistrer fuel channel, control rod, ports et reactor controller.
- [ ] Brancher ces blocs à la cinétique six-groupes déjà testée.
- [ ] Implémenter assemblage/détection multibloc et migrations de sauvegarde.
- [ ] Implémenter eau, vapeur, pompes, turbine, radiateur et évent.
- [ ] Produire une rotation Create, puis l'électricité via Power Grid.
- [ ] Implémenter combustible, chaleur, refroidissement, incidents et arrêt.
- [ ] Ajouter radiations, hazmat, dégâts, dosimétrie et persistance.
- [ ] Ajouter salle de contrôle, Argus, modes SIMPLE/REALISTIC/CHAOS, alarmes,
  instruments, interfaces, sons et effets présents dans la release autorisée.

**Porte de sortie :** démarrage à froid → criticité → vapeur → turbine → courant
Power Grid → arrêt d'urgence → sauvegarde/restart, avec deux clients.

### Lot 5 — Sable, moteur physique partagé

> État au 2026-11-19 : le noyau `crates/sable-core` est livré et testé
> (56 tests + 2 doctests, Rapier 0.36, snapshots, raycasts, COM réel,
> `IntegrationProfile` opt-in). L'oracle Java Sable 2.0.3 a mesuré la gravité
> **10,951 m/s²**, l'amortissement **0,08962 s⁻¹** et la masse
> **2,0 unités/bloc** pour la pierre ; la parité passe sur la vitesse
> (**0,1467 %**), l'impulsion, l'inertie et le COM, mais échoue de
> **116,7 mm** sur la position de chute libre (règle de position Java non
> symplectique vs Rapier). Ce n'est pas le mod : aucun bloc, entité, rendu,
> réseau ni sauvegarde de monde. Voir `reports/workstreams/sable.md` et
> `reports/workstreams/java-parity.md`.

- [ ] Vérifier précisément la licence PolyForm Shield et les droits sur les assets.
- [ ] Écrire le modèle de sous-mondes et les transformations monde/local.
- [ ] Intégrer un moteur physique Rust adapté : corps, colliders, masse, inertie,
  contraintes, CCD et pas fixe.
- [ ] Convertir les blocs assemblés en corps sans duplication/perte.
- [ ] Gérer collisions terrain/entités, raycasts, dégâts et interaction joueur.
- [ ] Gérer passagers, inventaires, fluides, éclairage et sons dans un sous-monde.
- [ ] Définir snapshots réseau, interpolation, correction et limites anti-abus.
- [ ] Sauvegarder/restaurer corps, contraintes et chunks associés.
- [ ] Ajouter outils de debug et tests de désynchronisation.

**Porte de sortie :** plateforme assemblée, mobile, collisionnée, utilisable par
deux joueurs et restaurée à l'identique après arrêt brutal.

### Lot 6 — Simulated → Aeronautics → Offroad

> État au 2026-11-19 : les trois noyaux (`simulated-core`,
> `aeronautics-core`, `offroad-core`) sont livrés et testés, avec warm start
> Simulated (sag 14,22 → 3,56 cm), moteur de hinge `k=1600/d=40`, groupes de
> collision et sens d'hélice. Le testkit les compose avec Sable (hovercraft et
> rover) et rejoue une parité Java partielle. La couche mod, les oracles
> aérodynamiques/roues et la validation en jeu restent entiers. Voir
> `reports/workstreams/`.

Ces projets peuvent être empaquetés dans le JAR Aeronautics, mais doivent garder
des modules et identifiants Horizon explicites.

#### Simulated

- [ ] Assemblage, contraintes, points d'attache et contrôles.
- [ ] Adaptateur entre contraptions Create et corps Sable.
- [ ] Interaction blocs/objets, démontage et persistance.

#### Aeronautics

- [ ] Hélices, ailes, gouvernes, flottabilité et forces aérodynamiques.
- [ ] Contrôles, sièges, passagers, caméra, HUD et réseau.
- [ ] Inventaires/machines Create en mouvement.
- [ ] Collision, dégâts, crash, démontage et récupération.

#### Offroad

- [ ] Roues, suspension, friction, couple moteur et freinage.
- [ ] Contrôles conducteur, sons, particules et terrain irrégulier.
- [ ] Véhicules avec passagers/inventaires à travers le wrap Earth.

**Porte de sortie :** bateau volant et véhicule terrestre construits en survie,
pilotables à deux clients, persistants et compatibles avec le wrap du monde.

### Lot 7 — Trains et addons Create

À traiter seulement après les API Create stables.

- [ ] `railways` : variantes de tracks, bogeys, signaux et contenu retenu.
- [ ] `createrailwaysnavigator` : destinations, horaires, navigation et interface.
- [ ] `create_enchantment_industry` : expérience liquide, machines et recettes.
- [ ] `createshufflefilter` : filtre, menu et logique de sélection.
- [ ] `create_pattern_schematics` : motifs, sauvegarde et placement.
- [ ] `create_dragons_plus` : auditer chaque fonction avant port profond.
- [ ] `stam1ocreatetweaks` : reprendre uniquement les règles serveur nécessaires.

`create_pattern_schematics` est ARR : ne pas copier son code ou ses assets sans
autorisation. Chaque addon reçoit son propre `.hmod` et ses tests de dépendance.

**Porte de sortie :** chaque addon apparaît séparément, refuse une version Create
incompatible et passe ses scénarios dédiés sans casser le socle.

### Lot 8 — Stockage

- [ ] `storagedrawers` : drawers, capacité, upgrades, contrôleur, rendu des items,
  interactions et comparateurs.
- [ ] Compatibilité Create/Storage Drawers : extraction, insertion et contraptions.
- [ ] `sophisticatedbackpacks` : sac, inventaire, upgrades retenues, rendu porté,
  ouverture en main/slot et persistance.
- [ ] Intégration Create des backpacks.
- [ ] Remplacer `sophisticatedcore` et `Curios` par de petits contrats Rust ; ne
  pas porter ces bibliothèques Java entières.

Les mods Sophisticated sont ARR : permission ou remplacement obligatoire avant
toute reprise de code/assets.

**Porte de sortie :** aucune perte/duplication sous insertion simultanée, mort,
contraption, chunk unload et restart.

### Lot 9 — Cuisine

- [ ] `farmersdelight` : cultures/sols nécessaires, couteaux, cooking pot,
  cutting board, stove, repas, effets, recettes et loot.
- [ ] `create_central_kitchen` : automatisation Create des recettes retenues.
- [ ] `sliceanddice` : slicer/sprinkler et intégration Create/FD.
- [ ] Tester génération Earth : pas de dépendance à de nouveaux biomes absents.

**Porte de sortie :** progression alimentaire complète en survie, automation
Create et recettes visibles dans l'interface Horizon.

### Lot 10 — Équipes, claims, quêtes et règles serveur

- [ ] Remplacer `FTB Library` par des types Cogtopia dédiés.
- [ ] Porter équipes, invitations, permissions et stockage des membres.
- [ ] Porter claims/chunks, protections, exceptions machines et administration.
- [ ] Convertir les quêtes FTB dans un format Cogtopia versionné.
- [ ] Synchroniser progression et récompenses avec le bot Discord si retenu.
- [ ] Réécrire les scripts KubeJS réellement utilisés : 16 fichiers JS et environ
  1 036 lignes actuellement, pas seulement « trois scripts ».
- [ ] Couvrir recettes ajoutées/supprimées, tags, wrench, magnet, lights,
  endermen, tooltips, trial pops et identifiants historiques.
- [ ] Remplacer `Polymorph` par un choix de recette natif si des conflits restent.

FTB est ARR : migrer les données et comportements nécessaires sans copier leur
code/interface, ou obtenir une autorisation.

**Porte de sortie :** équipe → claim → quête → récompense fonctionne avec deux
joueurs, permissions testées et migration des données validée.

### Lot 11 — Services joueur

- [ ] Auth : conserver `online_mode = true`; ne porter `mr_auth` que si un besoin
  distinct est documenté. Aucun support Bedrock/offline par défaut.
- [ ] Gravestone : tombe serveur, inventaire exact, XP, permissions, expiration,
  récupération et commandes admin.
- [ ] Compatibilité slots/backpacks dans la tombe.
- [ ] Voice chat : choisir un protocole Horizon, permissions, mute, groupes,
  chiffrement et transport UDP ; ne pas copier Simple Voice Chat ARR.
- [ ] Sécurité : limites de paquets, rate limits, validation des positions et
  aucune confiance accordée au client.

**Porte de sortie :** décès/reconnexion/récupération sans perte et voix stable à
plusieurs joueurs, avec fonctions d'administration.

### Lot 12 — Interfaces client essentielles

- [ ] AppleSkin : faim/saturation prévues dans le HUD Horizon.
- [ ] Recettes : utiliser l'interface native Horizon ; implémenter les catégories
  des machines au lieu de porter EMI + JEI en double.
- [ ] Loot/uses : remplacer seulement les fonctions utiles d'EMI Loot.
- [ ] Jade : cible bloc/entité, énergie, inventaires et informations machines.
- [ ] Jade Addons : petites intégrations seulement après les mods concernés.
- [ ] Vérifier recherche, clavier/manette, résolution, HDR et accessibilité.

Ces éléments peuvent être des extensions client natives. Ils ne doivent pas
bloquer un join s'ils ne modifient aucun registre ou protocole partagé.

**Porte de sortie :** toutes les machines du pack sont compréhensibles sans wiki
externe : recette, état, énergie, fluides, erreurs et contrôles visibles.

### Lot 13 — Earth, wrap, bot et release

- [ ] Tester le wrap est/ouest avec joueur, bateau, minecart, train, véhicule
  Sable/Aeronautics et passagers.
- [ ] Bloquer proprement les limites nord/sud et empêcher les boucles de TP.
- [ ] Valider minerais, structures, fluides et recettes dans la carte pré-générée.
- [ ] Remettre le bot Discord en service contre l'API du nouveau serveur : statut,
  annonces, économie, quêtes et commandes.
- [ ] Faire un soak test de 24–72 h avec plusieurs joueurs et rapports MSPT/RAM.
- [ ] Tester sauvegarde, restauration, crash pendant écriture et rollback complet.
- [ ] Produire un pack Horizon versionné et bundlé ; aucune dépendance téléchargée
  implicitement depuis un CDN non verrouillé.
- [ ] Écrire guide joueur, guide admin, changelog et procédure de récupération.
- [ ] Conserver l'ancien serveur et une sauvegarde hors machine jusqu'à validation.

**Porte de sortie :** deux tests joueurs complets, zéro perte de données, liste de
mods identique, performances acceptées et restauration répétée avec succès.

## 7. Matrice exhaustive de la sélection initiale

| Famille | Mods/JAR sélectionnés | Action Horizon |
|---|---|---|
| Physique | Create | Continuer le port puis migrer vers le SDK courant |
| Physique | Power Grid | Vrai mod séparé ; cœur existant à intégrer |
| Physique | Going Nuclear | Vrai mod séparé ; cible stable autorisée 0.512-8 |
| Physique | Sable | Port profond du moteur physique |
| Physique | Aeronautics bundled | Séparer Simulated, Aeronautics et Offroad |
| Trains | Steam 'n' Rails | Porter après les trains Create |
| Trains | Create Railways Navigator | Porter après stations/schedules |
| Addons Create | Enchantment Industry | Porter machines et expérience |
| Addons Create | Shuffle Filter | Petit port machine/UI |
| Addons Create | Pattern Schematics | Permission ARR requise |
| Addons Create | Dragons Plus | Auditer puis port ciblé |
| Addons Create | Stam1o Create Tweaks | Reprendre uniquement les règles utiles |
| Stockage | Storage Drawers | Port natif |
| Stockage | Storage Drawers/Create compat | Intégration après les deux systèmes |
| Stockage | Sophisticated Backpacks | Permission ou remplacement |
| Stockage | Backpacks/Create integration | Intégration après Backpacks/Create |
| Stockage | Sophisticated Core | Absorber les contrats utiles, pas de mod séparé |
| Cuisine | Farmer's Delight | Port natif |
| Cuisine | Central Kitchen | Intégration après FD/Create |
| Cuisine | Slice & Dice | Intégration après FD/Create |
| Claims/quêtes | FTB Teams | Réimplémentation Cogtopia |
| Claims/quêtes | FTB Chunks | Réimplémentation Cogtopia |
| Claims/quêtes | FTB Quests | Convertisseur de données + système Cogtopia |
| Claims/quêtes | FTB Library | Ne pas porter ; remplacer par contrats internes |
| Client | AppleSkin | Extension HUD native |
| Client | EMI + EMI Loot + JEI | Une seule interface recettes/uses Horizon |
| Client | Jade + Jade Addons | Extension d'inspection Horizon |
| Serveur | Auth | Retirer si `online_mode=true` suffit |
| Serveur | Gravestone + compat | Petit mod Cogtopia, permission/assets à vérifier |
| Serveur | Polymorph | Choix de recette natif si nécessaire |
| Serveur | Voice Chat | Nouveau protocole ou permission ; port profond |
| Scripts | KubeJS + Rhino | Réécrire les comportements, ne pas porter les runtimes |
| Dépendances | Architectury, BaguetteLib, Curios, DragonLib, KotlinForForge | Ne pas porter comme mods ; remplacer par API Rust minimale |

## 8. Tests obligatoires pour chaque incrément

1. Tests unitaires déterministes du cœur Rust.
2. Fixture Java de référence ou capture observable documentée.
3. Test d'enregistrement de tous les IDs et ressources.
4. Monde neuf puis monde de la version précédente.
5. Placement, casse, interaction, automation et inventaire plein.
6. Chunk unload/reload et frontière de chunk.
7. Arrêt propre, arrêt forcé et restauration de sauvegarde.
8. Serveur dédié avec un client, puis deux clients.
9. Latence simulée, déconnexion/reconnexion et paquets invalides.
10. Rapport TPS/MSPT/RAM/CPU et recherche de duplication/perte.
11. Test sur la carte Earth sans modifier le staging de référence.
12. Comparaison du lockfile et des hashes client/serveur.

## 9. Procédure de livraison d'un lot

1. Geler les références et écrire les scénarios d'acceptation avant le code.
2. Implémenter le plus petit parcours jouable vertical, pas uniquement le cœur.
3. Construire et vérifier chaque `.hmod`.
4. Générer le lockfile, le pack client et l'export serveur depuis la même entrée.
5. Sauvegarder l'ancien binaire, les manifests et le monde du laboratoire.
6. Déployer atomiquement sur CT137/25567.
7. Installer exactement le même pack sur le PC fixe sans lancer automatiquement.
8. Exécuter les tests headless, puis graphiques, puis multijoueur.
9. Conserver les preuves : hashes, logs, captures, métriques et rapport de restart.
10. Marquer le lot terminé seulement après la porte de sortie.

## 10. Jalons réalistes

| Jalon | Contenu jouable attendu |
|---|---|
| M0 — Toolchain | SDK courant, pack verrouillé, client/serveur reproductibles |
| M1 — Create | Socle Create Cogtopia réellement utilisable en survie |
| M2 — Energy | Power Grid + Going Nuclear complets et intégrés |
| M3 — Vehicles | Sable + Simulated + Aeronautics + Offroad |
| M4 — Engineering | Trains et addons Create sélectionnés |
| M5 — Survival | Stockage, cuisine, tombe et interfaces essentielles |
| M6 — Community | Équipes, claims, quêtes, bot et voix |
| M7 — RC publique | Earth/wrap, migration, soak test, backup et documentation |

Ce programme représente plusieurs gros ports moteurs et de nombreux ports de
gameplay. Pour une seule personne, il faut le traiter comme un projet long, par
jalons jouables. Aucun jalon ne doit être présenté comme le pack complet tant
que M7 n'est pas validé.

## 11. Sources locales de départ

- `STATUS.md` — état réel et limites actuelles.
- `targets.json` — versions, hôtes, hashes et instances.
- `reports/horizon-mod-selection.md` et `.csv` — tri initial.
- `reports/horizon-essential-availability.md` — disponibilité Horizon.
- `reports/horizon-coverage.md` — besoins techniques par mod.
- `upstream/create-horizon/docs/roadmap.md` — dette Create détaillée.
- `upstream/create-horizon/docs/cogtopia-energy-port.md` — Power Grid/GN.
- `upstream/powergrid-java` — référence Apache-2.0 épinglée.
- `upstream/going-nuclear-source` — référence privée autorisée.
- `references/sable-tree.json` — inventaire de la référence Sable.
- `/root/agency_tools/cogtopia-pack/kubejs` — scripts à réécrire.

