# CT137 Horizon — plan de validation joueur et mods

## Instance disponible

- Adresse tailnet : `proxmox.tailc83032.ts.net:25566`
- Alternative : `100.110.103.44:25566`
- Minecraft : 26.3
- Horizon : `nightly-2026-11-13-9f42064`
- Monde : copie de test de Earth24k prégen, distincte du staging et du serveur public
- Mode actuel : créatif, compte Microsoft vérifié, sans whitelist pendant le labo
- Service : `cogtopia-horizon-test.service` dans CT137

## Ordre des tests

| Étape | Test | État initial | Validation attendue |
|---|---|---|---|
| 0 | Connexion Horizon 26.3 | Prêt | Connexion, spawn et chargement sans erreur |
| 1 | Carte Earth | Prêt | Relief, biomes, structures, océans et éclairage cohérents |
| 2 | Wrap est → ouest | Datapack chargé | Franchir X `13312` replace à X `-13312`, Y/Z et orientation conservés |
| 3 | Wrap ouest → est | Datapack chargé | Franchir X `-13312` replace de l'autre côté sans boucle |
| 4 | Limites nord/sud | Datapack chargé | Impossible de sortir de Z `-7680…7679` |
| 5 | Véhicules/passagers | À vérifier | Bateau, minecart puis véhicule moddé ne perdent ni passager ni inventaire |
| 6 | Sauvegarde/redémarrage | Prêt | Position, inventaire et chunks modifiés persistent après redémarrage |
| 7 | Deux clients | À faire | Visibilité, mouvements, inventaires et téléportations synchronisés |
| 8 | Rapport performance | À faire | 20 TPS, MSPT, RAM et CPU relevés avec un puis deux joueurs |

## Mods : ordre d'intégration

Les JAR NeoForge ne sont pas exécutables par Horizon Rust. Un mod entre dans ce
labo seulement sous forme de port Horizon contrôlé, puis avec le même build côté
serveur et côté client.

| Lot | Contenu | État | Porte de sortie |
|---|---|---|---|
| A | Horizon vanilla + Earth + wrap | Déployé | Étapes 0 à 8 réussies |
| B | Create Horizon 0.9.0 | Copie Earth + Create déployée sur `proxmox.tailc83032.ts.net:25567` | Validation graphique, interactions joueur et deux clients |
| C | Power Grid | Pas de port natif validé | Réseau unique, charge, persistance, intégration Create |
| D | Going Nuclear | Pas de port natif validé | Réacteurs, vapeur, radiations, production Power Grid |
| E | Sable → Simulated → Aeronautics → Offroad | Ports profonds à réaliser | Physique, passagers, collisions, sauvegarde, wrap véhicule |
| F | Stockage, quêtes, claims, cuisine, voix et auth | Différé | Un rôle à la fois, dépendances complètes, deux clients |

Create a déjà passé un smoke test natif headless (moteur 16 RPM, arbre, bassin,
arrêt/redémarrage). Le même socle tourne maintenant dans un serveur jetable CT137 :
le contenu natif charge 2 145 états de blocs et 123 items de plus que le socle,
et le moteur, l'arbre, le cog et le bassin persistent après un vrai redémarrage.
Il manque encore la validation graphique, joueur et multijoueur. Power
Grid et Going Nuclear restent tous les deux dans la cible finale ; ils ne seront
pas remplacés par les stacks électriques retirées lors du tri.

## Instance Earth + Create disponible

- Adresse tailnet : `proxmox.tailc83032.ts.net:25567`
- Alternative : `100.110.103.44:25567`
- Monde : copie Earth jetable `earth24k-create-lab`, distincte de la baseline et du staging
- Service : `cogtopia-horizon-create-test.service`
- Build : Create for Horizon `0.9.0`, source `b99cab50`, Horizon `9f42064`
- Point de spawn : plateforme de test avec moteur 16 RPM, arbre, cog et bassin
- L'ancien petit monde `create-lab` reste conservé comme retour arrière ; il n'est
  plus le monde actif sur ce port.
- Le client doit utiliser le même build natif Create ; un client Horizon vanilla
  ne possède pas les registres `create:*` nécessaires.
- Sur `cachyos-a11q1`, l'instance **Cogtopia Rust Lab** est déjà prête avec
  `native-9f42064-47a3e6fedded`, Create activé et le JAR de ressources original
  vérifié. Le port 25567 est joignable depuis ce poste.

## Commandes opérateur

```sh
systemctl status cogtopia-horizon-test
/opt/cogtopia-horizon/releases/nightly-2026-11-13/horizon-server --dir /srv/cogtopia-horizon-test status
/opt/cogtopia-horizon/releases/nightly-2026-11-13/horizon-server --dir /srv/cogtopia-horizon-test logs -n 100
/opt/cogtopia-horizon/releases/nightly-2026-11-13/horizon-server --dir /srv/cogtopia-horizon-test report 60
/opt/cogtopia-horizon/build/create-server/horizon-server --dir /srv/cogtopia-horizon-create-test status
/opt/cogtopia-horizon/build/create-server/horizon-server --dir /srv/cogtopia-horizon-create-test logs -n 100
```
