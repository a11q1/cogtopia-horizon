# Vérification d'intégrité Proxmox — 20 novembre 2026

Contrôle **en lecture seule** après le nettoyage d'espace disque sur Proxmox.
Aucune commande d'écriture, aucun redémarrage, aucun redéploiement n'a été
exécuté.

## Résumé

**Aucun artefact du projet n'a disparu.** Les empreintes enregistrées le
19 novembre se retrouvent à l'identique, les quatre conteneurs tournent et les
services de CT137 n'ont pas redémarré depuis leur mise en service.

Limite de méthode : ce contrôle prouve l'état **actuel** et la conformité aux
empreintes connues. Il ne peut pas prouver qu'un fichier non référencé n'a pas
été supprimé avant le contrôle.

## Hôte Proxmox

| Élément | Valeur |
|---|---|
| Hôte | `proxmox` (`100.110.103.44`) |
| Racine | 677 G, **188 G libres** (72 %) |
| Stockage `backup` | 274 G, 108 G utilisés (42 %) |
| Conteneurs | 137, 152, 153, 154 tous `running` |

## CT137 — `cogtopia-smp`

| Contrôle | Résultat attendu | Résultat |
|---|---|---|
| `cogtopia-horizon-test.service` | actif | **active**, aucun redémarrage depuis le 18/11 14:14 UTC |
| `cogtopia-horizon-create-test.service` | actif | **active**, aucun redémarrage depuis le 18/11 21:57 UTC |
| Port 25566 | écoute | `horizon-engine` (pid 1007971) |
| Port 25567 | écoute | `horizon-engine` (pid 1078031) |
| `horizon-engine` | `e19f6ead…f00e88` | **identique** |
| `horizon-server` | `5f779d8d…bf98f871` | **identique** |
| Archive Earth | `d281b035…c3faaea` | **identique** (7 874 260 780 o, hash en 41 s) |
| Régions overworld | 1 728 | **1 728** dans staging, test et labo Create |
| Entités / POI | 682 / 369 | **682 / 369** dans les trois copies |
| `level.dat` | présent | présent dans les trois mondes |
| Erreurs `latest.log` | aucune | aucune ligne error/exception/corrupt |
| Fichiers `/srv` modifiés aujourd'hui | aucun | aucun |

Le digest natif déployé `bba3606a…` est toujours présent dans
`/opt/cogtopia-horizon/build/create-server/native-mods.json`, et
`horizon-mods.txt` contient `mod.create:true`.

## CT152 — `cogtopia-horizon-agents`

- 27 répertoires de travail, **67 G** conservés.
- Rust 1.100.0 et Cargo 1.100.0 disponibles (`/root/.cargo/bin`).
- 23 G libres sur 98 G.
- Répertoires clés présents : `agents`, `sable-p0`, `appleskin-p0`,
  `cogtopiaclaims-final`, `cogtopiaquests-final2`.

## CT153 / CT154 — oracles Java

| Contrôle | CT153 | CT154 |
|---|---|---|
| Répertoires | `java-oracle`, `java-oracle-aero` | `java-joints`, `java-offroad` |
| Mods | 112 | 112 |
| Monde | `world/level.dat` présent | `world/level.dat` présent |
| Taille | 464 Mio | 470 Mio |
| Disque | 45 G libres | 45 G libres |

## Sauvegardes et snapshots

- Aucun snapshot pour CT137, CT152, CT153 ou CT154 (`pct listsnapshot`).
- Aucun `vzdump` pour ces quatre conteneurs : seul CT142 a une sauvegarde
  quotidienne dans `/mnt/backup/dump`.
- Aucune tâche de sauvegarde ne mentionne 137/152/153/154 dans
  `/etc/pve/jobs.cfg` ni dans les crons `vzdump`.

Ce point n'est pas une conséquence du nettoyage : aucune configuration de
sauvegarde ne couvre ces conteneurs. **Risque préexistant** : la seule
protection est la donnée vive et les empreintes de ce dépôt. Une tâche
`vzdump` pour 137 et 152 (et 153/154 si les oracles doivent survivre) est
recommandée.

## Dépôt local

- `main` à `a2f1cac`, synchronisé avec `origin/main`, arbre propre.
- `git fsck` sans erreur.
- Patch candidat : SHA-256 `d78142c7…` conforme.
- Worktree candidat intact à `4206494`.
- `upstream/create-horizon` non reseté (modifications locales préservées).

## Conclusion

Le nettoyage Proxmox n'a touché ni les mondes, ni les moteurs, ni l'archive
Earth, ni les nœuds de build et oracles. L'intégrité vérifiable du projet est
intacte. Le seul manque est l'absence de sauvegarde Proxmox pour ces
conteneurs, indépendante de l'opération du jour.
