# État du chantier — 20 novembre 2026

**Le pack complet n'est pas fonctionnel dans Horizon Rust. Aucune réouverture ni bascule du serveur public n'a été effectuée.**

## Décisions confirmées

- Moteur Rust, avec développement des ports manquants.
- Serveur **et clients joueurs entièrement Horizon 26.3**. Un pack Cogtopia
  synchronisé imposera les mêmes mods partagés et leurs versions.
- Les clients peuvent ajouter des mods Horizon purement client. Les clients
  Java vanilla/NeoForge et Bedrock ne font pas partie de la cible dès que le
  serveur charge Create ou un autre contenu partagé.
- Le launcher 0.2.69 et l'ancien format natif restent réservés au laboratoire.
  Une réouverture publique exige la migration du socle vers le SDK Horizon
  courant et une distribution reproductible du pack client et du serveur.
- Remplacer le Cogtopia de CT137 après validation complète.
- Overworld importé depuis la sauvegarde gratuite Earth Diamond Edition 1:1500 pour Java 26.3 ; la seed de l'ancien Cogtopia n'est plus une source de terrain.
- Ni constructions, ni régions existantes, ni données joueurs à recopier dans le nouveau monde.
- Going Nuclear `0.512-8` fait partie du périmètre. Le JAR `0.512-6` du pack
  initial reste une référence historique, mais la cible est désormais le source
  privé `0.512-8` fourni avec l'autorisation du propriétaire.
- Seul le contenu présent dans le JAR stable public `0.512-8` peut entrer dans
  une release ou une documentation publique. Tout travail futur présent dans la
  copie source reste privé et hors des artefacts Cogtopia.
- Le premier build Create sur CT137 a été limité à quatre cœurs. Le cache reste
  disponible pour les builds incrémentaux ; aucun compilateur ne reste actif.

## Travail effectué

| Élément | Résultat |
|---|---|
| Copie du pack et inventaire | 139 JAR, 216 archives avec les JAR imbriqués, 172 identifiants déclarés |
| Serveur existant | Monde et instance Crafty repérés en lecture seule ; 80 JAR, serveur Java actif |
| Ancienne génération | Graine extraite et archivée dans `reports/original-world-generation.json`, mais abandonnée comme cible |
| Nouveau monde cible | Earth Diamond Edition gratuit 26.3 ; prégen Horizon terminée sur les deux zones, arrêt propre, 1 728 régions finales |
| Transfert CT137 | Archive de 7 874 260 780 octets vérifiée par SHA-256, extraite dans `/srv/cogtopia-horizon-staging` ; monde ~11 Gio, monde public intact |
| Labo Horizon CT137 | Instance native 26.3 isolée sur le port 25566, service persistant, 20 TPS au repos, Earth chargée en moins de 2 s |
| Bordures Earth | Datapack 26.3 chargé : wrap X est↔ouest et limites Z nord/sud ; validation joueur/véhicules encore requise |
| Rapport automatique Horizon | 46 fichiers « non nécessaires », 90 « pas encore », 7 « partiels », 0 « portés » ; les 143 lignes incluent aussi les packs de ressources et de shaders |
| Tri initial sans doublons | Sélection fonctionnelle régénérée sans la décoration du MVP ; le pack source et le serveur public restent intacts |
| Données récupérées | 4 ensembles ; aucun ne prouve une équivalence de gameplay |
| Create Rust 0.9.0 | Source épinglée, moteur serveur et client compilés avec un outil 0.2.69 séparé |
| Tests unitaires natifs | 336 réussis dans le workspace (289 moteur, 24 assets, 23 schématiques) |
| Socle Power Grid natif | Solveur DC Rust borné plus réseau monde : résistances, sources courant/tension, résistance interne, ancrage G_MIN, adaptateur générateur, identités durables de bornes/fils, reconstruction déterministe des îlots, mesures courant/tension/puissance et snapshots transactionnels ; **extrait dans `crates/powergrid-core`** (10 tests + 1 doctest) avec l’**adaptateur monde** `world.rs` (+5 tests) |
| Socle Going Nuclear natif | Cinétique ponctuelle Rust à six groupes, initialement tirée de `0.512-6` puis comparée au source autorisé `0.512-8` : constantes et intégration inchangées, sous-pas 20 ms, seuil prompt et sauvegarde ; 5 tests ciblés réussis |
| Déploiement des nouveaux cœurs | Client performance installé sur le PC fixe (`native-9f42064-6294dad86912`) et serveur recompilé dans CT137 puis activé sur le labo 25567. Empreinte native partagée `bba3606a…`, 20 TPS et 0,8 ms MSPT après redémarrage ; aucun client graphique lancé et serveur public intact |
| Source Going Nuclear autorisé | Archive RAR5 testée intégralement ; dépôt source `0.512-8`, historique, docs, assets, outils et JAR stable extraits dans `upstream/going-nuclear-source` (~61 Mio). Caches, builds, mondes de test, logs, réglages privés et jeu d'entraînement de 276 Mio exclus. JAR `0.512-8` vérifié, SHA-256 `8393c8fd75bf4ce67921818336792d2f8e34ad94b0feb88e63a946a8a5bd75e3` |
| Tests d'intégration natifs | Moteur → arbre et bassin, puis vrai arrêt/redémarrage ; réussis sur les binaires serveur et client en mode sans rendu |
| Labo Earth + Create CT137 | Build natif serveur refait depuis la source épinglée, copie isolée de la carte Earth sur 25567, 20 TPS ; contenu Create chargé, connexion joueur et chargement Earth validés. L'ancien petit monde Create reste conservé |
| Labo utilisateur | Instance Cogtopia Rust Lab, ressources originales Create vérifiées, réglages limités |
| Poste fixe CachyOS | MCP Horizon relié à Codex par SSH ; instances `Cogtopia Create 0.9.0 — Rust Lab` et `Cogtopia Horizon Next` séparées. Build client Create 0.9.0 `native-9f42064-6294dad86912` compilé en profil performance (118 s) avec les nouveaux cœurs Power Grid/Going Nuclear, contenu natif activé, JAR 6.0.10 utilisé localement pour les ressources et connexion au labo 25567 déjà validée. Earth clonée par reflink dans les deux instances, datapack de wrap activé et serveurs Tailnet ajoutés |
| Nœud de compilation CT152 | Conteneur Proxmox `cogtopia-horizon-agents` (`10.10.10.60`, 8 vCPU, 24 Gio, 100 Gio) créé avec les étiquettes `cogtopia;horizon;rust;build;agents`, Rust 1.100, fmt/clippy, sans monde ni asset de jeu. `tools/ct_test.sh` isole le répertoire cible de chaque agent |
| Socles véhicules | Contrat `cogtopia-physics-api` figé (repère +X/+Y/+Z, origine ≠ COM, `centre_of_mass`, groupes de collision, `body_kind`) et quatre noyaux testés : Sable 59, Simulated 73, Aeronautics 35, Offroad 27. Ce sont des moteurs testables, sans bloc, item, entité ni réseau |
| Mods P0/P1/P2/P3 | `mods/sable` : ancre (8, 22 314 o). `mods/powergrid` : connecteur + solveur + wires (46, 53 639 o). `mods/goingnuclear` : cinétique + vapeur + turbine (50, 57 300 o). `mods/farmersdelight` : cooking pot (15, 27 952 o). `mods/storagedrawers` : drawer (19, 31 315 o). `mods/appleskin` : HUD (15, 11 474 o). `mods/jade` : overlay (13, 16 081 o). `mods/polymorph` : recettes (12, 23 596 o). `mods/gravestone` : tombe (28, 39 907 o). `mods/cogtopiateams` : `/team` (16, 29 667 o). `mods/cogtopiaclaims` : `/claim` (17, 29 661 o). `mods/cogtopiaquests` : `/quest` (16, 24 143 o). `mods/cogtopiascripts` : 3/16 scripts (16, 21 724 o). Les treize passent `check` + `build` |
| Testkit véhicules | `cogtopia-testkit` compose les quatre noyaux sur un vrai `SableWorld` : hovercraft à 4,9967 m (écart charge 2,342 cm), rover 42,881 m arrêté en 0,70 s, snapshot/restore sans divergence, deux runs byte-identiques. 56 tests. Total workspace : **279 tests verts**, fmt et clippy propres |
| Hinge servo testkit | Bras articulé réel 2 t sur Sable : cible 0,5 rad atteinte à **2,8e-6 rad** près, sag 0,039968 rad à k=1600 vs 0,158007 à k=400, snapshot/restore et déterminisme. Rapport `reports/workstreams/hinge-servo.md` |
| Correctifs core-gaps | `ForceSink::body_kind` + Sable l'expose : les corps statiques/kinématiques sont à masse infinie, aucune impulsion ni couple ne leur est envoyé. `Assembly::hinge_angle` public (twist signé, ±π). `DEFAULT_MOTOR_MAX_TORQUE` porté à **1e7 N·m**. Base statique réelle : position/rotation bit-identiques sur 120 pas, sag inchangé 0,039968 rad |
| Warm start Simulated | Cache d'impulsions par `(ConstraintId, RowSlot)` : écart statique **14,22 → 3,56 cm** à k=400, d=40, 32 m/s², indépendant de la masse. 64 contraintes en 0,747 ms debug |
| Parité Java | Chute libre : vitesse **0,1467 %**, **position 116,7 mm (échec assumé)**, impulsion **1,19e-7**, inertie 3,55e-6, COM 0,0 m, repos 0,0 mm vs Java 2,51 mm. Cause : règle de position Java non symplectique (fraction ≈ 0,58) vs Rapier symplectique |
| Profil d'intégration | `IntegrationProfile` opt-in (`substeps` 1..=8, `explicit_damping`) : amortissement Java appliqué par tick, sous-pas Rapier. Divise l'erreur de vitesse par deux, ne corrige pas la position ; défaut bit-identique |
| Oracle joints Simulated | CT154 : joint `rotary` par défaut rigide (écart 88 µm sous impulsion 180), servo swivel **k=1600 s⁻², d=40 s⁻¹** (fit statique 1652,6, +3,3 %). Constantes `SIMULATED_SWIVEL_*` ajoutées ; l'analogue Rust est un `Fixed`, le servo agit sur l'axe libre |
| Moteur de hinge | `HingeMotor` dans `simulated-core` : PD `k=1600/d=40` sur l'axe libre, couple réduit par l'inertie, clamp `max_torque`. Cible 0,3 rad atteinte exactement, sag sous charge 0,039968 rad à k=1600 (0,158007 à k=400), 100 moteurs en 1,008 ms/pas debug |
| Oracle Aeronautics | CT153, 4ᵉ passe : le rotor tourne **si le bearing est posé après l'assemblage** (le « gelé » de la 3ᵉ passe était un artefact). `T` linéaire en ω, `T ∝ n_sail^0,664`, loi libre `T = 3,409·ω^1,0598·n^0,6745` (RMSE 5,39 N) ; forme publiée avec `n=2√n_sails`, `C_T_eff=1,2` (RMSE 4,93 N). `lift_slope`/`stall_aoa` restent `null` |
| SailPropeller mesuré | `SailPropeller` ajouté à `aeronautics-core` (7 tests) : loi libre, signe `-sign(ω)`, densité par ratio, 125–158 ns/appel. Erreur max 13,84 N (3,8 %) sur les 12 points, RMSE 5,38 N ; le pire point relatif (−8 RPM × 49 voiles) est à 13 % car l'exposant varie avec le RPM |
| Oracle Offroad | CT154 : hauteur d'essieu **1,4662 m** (standard), **k = 400·ScrollValue N/m/roue** (4 007 à S=10), **d ≈ 0,0265·k**, course **0,9687 m** ; traînée **visqueuse** `λ_roll=0,880 s⁻¹`, `λ_lat=7,624 s⁻¹`, μ **null**. Pneu installé sans joueur par `/data merge block ... CurrentStack` |
| Modèle Offroad visqueux | `TyreModel::Viscous` opt-in + `Wheel::from_scroll_value` : décroissance longitudinale 10 → **4,1211 m/s** en 1 s (théorie 4,1478, 0,64 %), latérale 0,60 % ; k/d/hauteur conformes ; Coulomb bit-identique |
| Unités Sable | Convention numérique cohérente `SABLE_MASS_UNIT_KG = 1.0` : pierre **2,0 kg/m³**, plateforme 7×7 = **98 kg**, impulsion 98 N·s → Δv 1,0, inertie 408,334. Le banc du rover visqueux est supprimé ; compression statique mesurée 0,066596 m (théorie 0,067075, −0,71 %) |
| Contrat v0.2 | `CollisionGroups` + `PhysicsWorld::set_collision_groups` (coût debug 3,02 → 0,21 ms/pas avec le collider de charge), `Propeller::spin` (+1/−1) et `VehicleTelemetry: Default`. Trajectoire du hovercraft inchangée à 0,000 m |
| Labo Java CT153 | Conteneur `cogtopia-java-oracle` (`10.10.10.61`, 4 vCPU, 12 Gio) : NeoForge 21.1.234, 112 mods, Sable 2.0.3, bundle Aeronautics 1.3.0, port 25568. Serveur démarré et arrêté proprement, monde conservé. Les commandes `/sable assemble area`, `/sable spawn platform` et `/sable info` fonctionnent sans joueur |
| Oracle Java Sable | Mesures réelles : gravité **10,951 m/s²** (pas 32), amortissement **0,08962 s⁻¹**, pierre **2,0 unités/bloc**, inertie et COM exacts au modèle cube + Huygens, μ ≈ 0,64, repos 2,51 mm, dérive 0,12 mm sur 600 ticks. 1 504 blocs résolus pour les propriétés physiques |
| Spike SDK Horizon | Projet natif `mods/sable-spike` sur le build `0b14f8a` : commande serveur + bloc `sable:subworld_anchor`, `cargo horizon-mod check` et `build` verts (82 items d'API, paquet 7 873 octets). Trois manques amont bloquants documentés : spawn programmatique d'entité générale, colliders composés/joints/CCD, transformation client et interpolation. Détail : `docs/horizon-api-gaps.md` |
| Create candidat 4206494 | Base publique `afbe607` + rustfmt `4206494` archivés dans `reports/create-candidate-4206494/` (patch SHA-256 `d78142c7…`, arbre `79a7c926…`). Audit des **114 injections** contre la surface SDK `0b14f8a` : **71** API publique directe, **16** hooks renommés, **16** remplacements architecturaux, **11** manques moteur, 0 non classé. Build natif legacy `9f42064` réussi en **15 min 8 s** (`horizon-engine` 131 485 080 o, SHA-256 `d86e8b8e…`). **322 tests**, fmt, clippy, distribution verts. Pin déployé `b99cab5` inchangé. Détail : `reports/workstreams/create-candidate-4206494.md` |
| Create P0/P1 SDK courant | `mods/create` : `creative_motor`, `shaft`, `cogwheel`, `large_cogwheel`, `gearbox`, `clutch`, `gearshift`, `mechanical_press`, `belt`, `mechanical_mixer`, `basin`, `mechanical_saw`, `encased_fan`, réseau RPM/stress tické, rapports 2:1, virage 90°, clutch/gearshift redstone, RPM signés, presse, tapis alimentés par le réseau, mixer/bassin, scie, ventilateur wash/smoke/blast, rendu client prototype, NBT v2, `/create info\|setrpm\|press\|belt\|basin\|saw\|fan`. **46 tests**, fmt, clippy, `check` 410 items, paquet 81 345 o SHA-256 `0fc84a43…`. Validé **en jeu** sur CT152 (Horizon `5ef7734`) : transmission, presse, tapis → coffre, chaîne tapis → presse → hopper, mixer/bassin, scie 2 logs → 8 planks, ventilateur 4 sand → clay, reprise après redémarrage. Détail : `reports/workstreams/create-mod-p0.md` |

## Non réalisé

- Parité complète de Create : autres machines, trains, interfaces, rendu, physique et multijoueur.
- Sable, Simulated, Aeronautics et Offroad natifs.
- Adaptateurs en jeu de Power Grid et Going Nuclear : blocs/entités et rendu des câbles, réacteurs, radiations, réseaux de vapeur, interfaces et intégrations. Le réseau monde et le solveur Power Grid ainsi que la cinétique Going Nuclear existent, mais ne sont pas encore exposés au joueur.
- Port des ajouts publics `0.512-8` : salle de contrôle, Argus, modes SIMPLE/REALISTIC/CHAOS, instruments, alarmes, sons et correctifs Aeronautics. La référence de parité reste exclusivement le JAR stable `0.512-8`.
- Addons, stockage, protections, quêtes, économie, authentification, scripts et fonctionnalités client du pack complet.
- Migration de Create et des nouveaux ports depuis le format natif de labo vers
  le SDK Horizon courant, puis production d'un pack client Cogtopia versionné.
- Réécriture des 16 remplacements architecturaux de Create et contournement des
  11 manques moteur ; le candidat `4206494` compile en legacy mais n'est pas
  migré vers le SDK courant.
- Étendre le slice `mods/create` (P0/P2) aux tapis, autres machines, rendu
  animé et validation à deux clients.
- Parité avec une instance Java de référence et validation réseau de l'ensemble.
- Validation complète en jeu de la copie Earth + Create, puis déploiement comme monde d'exploitation.
- Validation réelle du wrap avec joueur, bateau, minecart puis véhicules Create/Aeronautics.

## Suite demandée après la prégénération Earth

- Configurer les limites exactes du monde Earth et une traversée circulaire : franchir l'est téléporte à l'ouest, et inversement, sans perdre altitude, direction ni véhicule si Horizon le permet.
- Tester les raccords de téléportation en joueur, avec Create/Aeronautics, puis protéger le vide au nord et au sud.
- Remettre en service le bot Discord Cogtopia et vérifier ses annonces, commandes, économie et quêtes contre le nouveau serveur.
- Conserver l'archive source et une sauvegarde finale dans un stockage cloud ; la copie CT137 actuelle reste isolée du monde public jusqu'à validation.
- Ne pas remplacer le Cogtopia public avant validation des mods, minerais, sauvegardes, redémarrage et deux clients.

## Écart Java de référence

Le manifeste embarqué de Going Nuclear `0.512-8` requiert **NeoForge >= 21.1.256**, alors que `modrinth.index.json` fixe **21.1.234**. Il a été construit contre Create **6.0.11-313**, tandis que le port Create Horizon est épinglé sur la référence Java **6.0.10**. La référence Java isolée et le port devront prendre en compte ces deux écarts. Le pack source et le serveur en service n'ont pas été mis à niveau.

Les preuves, commandes reproductibles et références se trouvent dans `README.md`, `targets.json`, `reports/` et `tools/`.
