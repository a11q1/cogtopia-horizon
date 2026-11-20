# Cogtopia Aeronautics → Horizon Rust

Objectif confirmé : conserver le gameplay du pack dans le moteur Rust, avec des ports natifs des systèmes manquants. Une instance Java dans le launcher Horizon ne remplit pas cet objectif.

**État : chantier de portage. Le pack complet et la réouverture du serveur ne sont pas réalisés.**

Le plan d'exécution complet, avec dépendances, lots, critères de validation et
matrice de tous les mods retenus, se trouve dans [`PORTING_PLAN.md`](PORTING_PLAN.md).

## Sources et espace de travail

- Pack fourni : `/home/a11q1/Vault/20-projects/cogtopia/modpack/Cogtopia-AERONAUTICS/`.
- Copie locale inchangée : `source-pack/` (519 fichiers, environ 316 Mo).
- Référence du pack : Minecraft 1.21.1, NeoForge 21.1.234, Cogtopia 1.0.3.
- Inventaire : 139 JAR principaux, 216 archives avec les JAR imbriqués, 172 identifiants de mods déclarés.
- Instance isolée créée : **Cogtopia Rust Lab**, identifiant `cogtopia-rust-lab`.
- Les sauvegardes et le serveur existants ne sont pas modifiés par ces outils.
- `targets.json` épingle les versions et révisions. Les JAR privés restent locaux.

## Résultats vérifiables

- `reports/pack-audit.json` : métadonnées, JAR imbriqués, dépendances déclarées et classement de travail.
- `reports/mods.csv` : une ligne par JAR, identifiants et empreintes SHA-256.
- `reports/source-sha256.json` : empreintes des 519 fichiers de la copie source.
- Rapport automatique Horizon : `~/.local/share/horizon/ports/cogtopia-aeronautics/coverage.md`.
- Import de données réalisé pour `mr_auth`, `createcasing`, `mr_storage_drawerscreatecompat` et `terralith`. Le résultat reste **partiel** ; aucune équivalence de gameplay n'est établie. Certaines données sont ignorées et des dépendances manquent.
- Les packs Fresh Animations/Fresh Moves ont été copiés dans le profil d'audit ; leur rendu n'est pas validé et ils ne sont pas activés.
- Tests unitaires du socle Create : **322 réussis** sur le candidat `4206494` (24 assets, 275 moteur, 23 schématiques), journal `reports/create-candidate-4206494/candidate-tests.log`. Cela ne prouve ni la parité complète, ni le fonctionnement en multijoueur.
- Serveur natif Create compilé : `build/create-server/horizon-engine`.
- Client natif Create compilé et associé à **Cogtopia Rust Lab** : `native-9f42064-6294dad86912`. Le profil de labo utilise 8 chunks, simulation 4, 60 FPS maximum et un worker ; Create y est activé avec ses ressources originales vérifiées.
- Vérification d'intégration sans rendu réussie sur les **deux binaires**, avant et après un arrêt/redémarrage réel : moteur 16 RPM, arbre entraîné et bassin 18 emplacements. Journaux : `reports/create-native-smoke.json` et `reports/create-client-native-smoke.json`.
- CT137 héberge maintenant deux laboratoires persistants et isolés : Earth vanilla + wrap sur `25566`, et Create 0.9.0 sur `25567`. Le second a validé en serveur dédié le chargement des registres Create, un moteur 16 RPM, arbre, cog, bassin et leur persistance après redémarrage. Preuve : `reports/ct137-create-native-lab.json`.

Le classement Horizon et le classement local n'ont pas le même rôle : le premier décrit les capacités de son importeur, le second organise le travail de réécriture. Les doublons de bibliothèques imbriquées et les dépendances non résolues dans l'audit ne sont pas des diagnostics de panne NeoForge : son résolveur et ses fournisseurs de langages doivent être pris en compte.

## Premier socle : Create

La branche source Create 0.9.0 de Delete228 correspond à Create Java 6.0.10 et Horizon `9f42064`. Elle implémente une partie des machines et contraptions. Trains, interfaces et addons ont encore des limites décrites dans `upstream/create-horizon/docs/roadmap.md`.

Le launcher courant 0.2.70 refuse son ancien paquet `horizon-native.json` avec `unsupported package path horizon-native.json`. Pour tester ce socle sans modifier le launcher courant, la copie officielle **0.2.69** est conservée sous `tools/`, avec son SHA-256 vérifié. Elle utilise l'ancien pipeline de mixins correspondant au projet Create. Ce choix est une solution de développement épinglée ; il reste à migrer vers le format natif actuel.

Reproduire les builds :

```sh
python3 tools/build_create.py server
python3 tools/build_create.py client
```

Le serveur exporté va dans `build/create-server/`. Le client cible uniquement l'instance laboratoire. Une compilation réussie n'autorise pas à considérer Aeronautics ou le pack complet comme disponibles.

Les prochains builds locaux sont limités par un scope systemd : un cœur de CPU au total, priorité basse (`nice 15`), pression mémoire dès 3 Gio et plafond de 4 Gio. Cargo et Rayon utilisent un seul worker par défaut. Le script refuse de continuer si ce scope ne peut pas être créé. Un build qui dépasse le plafond peut échouer ; il doit alors être déplacé sur une machine de compilation adaptée, sans retirer silencieusement les limites du portable.

## Cores véhicules et nœud de compilation

Les quatre gros systèmes des lots 5–6 sont implémentés comme **socles moteurs
testables** dans `crates/`, reliés par le contrat figé `cogtopia-physics-api` :
`sable-core` (Rapier 0.36, pas fixe, sub-worlds, raycasts, snapshots),
`simulated-core` (assemblages, faces exposées, contraintes souples),
`aeronautics-core` (portance, traînée, décrochage, hélices, flottabilité) et
`offroad-core` (suspension, pneus, moteur, freins, direction). Le testkit
`cogtopia-testkit` les compose sur un même corps : hovercraft à 4,9967 m,
rover sur 42,881 m, snapshot/restore sans divergence et deux runs
byte-identiques.

État au 19 novembre 2026 : **279 tests verts**, `cargo fmt --all --check` et
`cargo clippy --workspace --all-targets -D warnings` propres. Ce ne sont
toujours **pas des mods jouables** : aucun bloc, item, entité, asset, rendu,
paquet réseau ou sauvegarde de monde n'est enregistré. Le Lot 5 et le Lot 6
restent ouverts. Détail :
[`reports/workstreams/README.md`](reports/workstreams/README.md), contrat dans
[`docs/physics-workstreams.md`](docs/physics-workstreams.md), scènes Java dans
[`docs/java-oracles-vehicles.md`](docs/java-oracles-vehicles.md).

Le labo Java CT 153 (Sable 2.0.3, NeoForge 21.1.234) a depuis mesuré les
constantes réelles : **gravité 10,951 m/s²** (pas 32), **amortissement
0,08962 s⁻¹**, **pierre 2,0 unités/bloc**, inertie et COM exacts au modèle
cube + Huygens. Sable embarque lui-même **Rapier** via `sable_rapier`, donc le
choix de Rapier dans `sable-core` est aligné avec la référence, pas un
substitut générique. Les deux profils (MC-like et Sable) sont décrits dans
[`docs/sable-units.md`](docs/sable-units.md) ; les scénarios actuels restent en
profil MC-like et la parité Java est mesurée : vitesse de chute **0,1467 %**,
impulsion **exacte à 1,19e-7**, inertie 3,55e-6, COM 0,0 m. La **position** de
chute échoue à **116,7 mm** (113,8 mm au profil par défaut) : Java applique une
règle de position non symplectique (fraction ≈ 0,58), Rapier est symplectique.
Le profil d'intégration opt-in (`substeps`, `explicit_damping`) divise par deux
l'erreur de vitesse mais ne corrige pas la position ; la cause est documentée
dans [`reports/workstreams/java-parity.md`](reports/workstreams/java-parity.md).
Les joints Simulated sont mesurés : `rotary` par défaut rigide, servo swivel
**k=1600 s⁻², d=40 s⁻¹**. Aeronautics : le rotor tourne **si le bearing est posé
après l'assemblage** (le « gelé » de la 3ᵉ passe était un artefact) ; `T` est
linéaire en ω, `T ∝ n_sail^0,664`, loi libre `T = 3,409·ω^1,0598·n^0,6745`
(RMSE 5,39 N). `lift_slope`/`stall_aoa` restent `null`.
Le spike SDK
`mods/sable-spike` et les manques amont qu'il a révélés sont détaillés dans
[`docs/horizon-api-gaps.md`](docs/horizon-api-gaps.md) : sans spawn
programmatique, colliders composés et transformation client, la couche mod de
Sable resterait un ensemble de contournements non validables.

La liste anglaise des mods à porter, groupe par groupe, est dans
[`docs/PORTING_TARGETS_EN.md`](docs/PORTING_TARGETS_EN.md).

Le nœud de compilation dédié est le conteneur Proxmox **CT 152**
`cogtopia-horizon-agents` (`10.10.10.60`, 8 vCPU, 24 Gio, 100 Gio, étiquettes
`cogtopia;horizon;rust;build;agents`). Il ne contient ni monde ni asset de jeu.
`tools/ct_test.sh <agent> <crate>` y synchronise `crates/` dans un espace par
agent et exécute les tests avec un répertoire cible séparé.

Reproduire l'inventaire hors ligne :

```sh
python3 tools/audit_pack.py source-pack --reports reports
```

## Travail restant avant une réouverture native complète

1. Continuer la validation Create dans le monde jetable CT137 : rendu et interactions joueur, davantage de machines, puis deux clients. Refaire les mêmes constructions dans la version Java de référence.
2. Porter Sable 2.0.3 : sous-mondes, transformations, collisions, masse/inertie, corps physiques, passagers, persistance et synchronisation réseau. Le moteur Rapier en Rust ne remplace pas à lui seul toute l'intégration Minecraft.
3. Porter Simulated 1.3.0 : assemblage, contraintes, contrôles et interaction avec Create/Sable.
4. Porter Aeronautics 1.3.0 puis Offroad 1.3.0 : propulsion, flottabilité, roues, contrôles, effets et interfaces.
5. Porter les addons Create requis et leurs dépendances ; vérifier leurs règles d'inventaire, fluides et énergie.
6. Refaire stockage/sacs, protections FTB, quêtes, économie, authentification et interface selon les comportements réellement utilisés.
7. Traduire les 16 scripts KubeJS présents (environ 1 036 lignes). Le script `simplemagnet.js` fourni n'enregistre que l'objet et son texte : il ne contient aucune logique d'activation ou d'attraction. Aucune texture correspondante n'est fournie dans `kubejs/assets/`.
8. Valider les ressources, minerais, structures et shaders sur la version cible. Terralith, Tectonic et Lithostitched sont retirés : l'Overworld vient de la carte Earth.
9. La carte Earth Diamond Edition 1:1500 est importée, prégénérée et copiée sur CT137. Il reste à valider en jeu la carte, le wrap des bordures, les véhicules, puis Going Nuclear, Power Grid, minerais, structures et sauvegardes avant toute ouverture publique.

## Références

- [Limites du portage Horizon](https://playhorizon.dev/docs/modpacks).
- [Create Rust : code et limites](https://github.com/Delete228/create-horizon).
- [Sable de référence](https://github.com/ryanhcode/sable/tree/17d29f5b99d50e3cc13b536b23f9181ade99f14f).
- [Simulated / Aeronautics / Offroad](https://github.com/Creators-of-Aeronautics/Simulated-Project).

Les fichiers de référence téléchargés sont dans `references/`. Une source à la tête d'une branche n'est pas automatiquement la référence exacte d'un JAR du pack.

## Déploiement retenu

Remplacer le Cogtopia existant de CT137, instance Crafty `7ec69a82-7c9a-4554-b57f-bfea4f36e058`, uniquement après validation complète. La découverte en lecture seule a trouvé un serveur Java actif avec 80 JAR et un monde existant ; sa sauvegarde reste intacte. Le nouveau terrain sera la sauvegarde gratuite Earth Diamond Edition 1:1500 pour Java 26.3. L'ancienne graine reste seulement une donnée d'archive dans `reports/original-world-generation.json`.

## Going Nuclear ajouté au périmètre

`goingnuclear-0.512-6.jar` est inclus dans la copie de travail et l’inventaire (139 JAR principaux au total). Son manifeste déclare Minecraft 1.21.1, Create >= 6.0.0 et **NeoForge >= 21.1.256**, alors que l’index fourni fixe 21.1.234. La référence Java devra donc être mise à niveau dans une instance de comparaison isolée. Ce changement ne modifie pas le serveur existant. Le port natif de ses réacteurs, réseaux de vapeur, radiations, interfaces et intégrations reste à développer.

## Validation native locale

Le moteur serveur Create a été compilé et son interface de lancement répond. Un monde natif privé, sans rendu graphique, a démarré avec les ressources originales vérifiées de Create 6.0.10. Le moteur créatif entraîne un arbre à 16 RPM, le bassin expose 18 emplacements, et un vrai arrêt/redémarrage conserve ces états. Résultat : `reports/create-native-smoke.json`. Cette vérification ne couvre ni le rendu, ni le multijoueur, ni les autres machines, ni la comparaison avec Java.

Le harnais amont a reçu une correction de chemin temporaire pour Linux (`/tmp` au lieu de `/private/tmp`) dans `upstream/create-horizon/tools/native_check_session.py`. La logique du jeu n’a pas été modifiée.

## Laboratoires CT137 actifs

- Earth 26.3 sans mods : `proxmox.tailc83032.ts.net:25566`
- Create for Horizon 0.9.0 : `proxmox.tailc83032.ts.net:25567`

Les deux adresses sont accessibles uniquement dans le tailnet. Les services
Crafty/Java publics sur `25565` et le staging Earth n'ont pas été modifiés.
