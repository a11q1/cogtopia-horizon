---
type: project
status: active
tags: [cogtopia, horizon, rust, minecraft, portage]
updated: 2026-11-20
---

# Cogtopia Horizon

Le suivi du portage est rangé ici, dans le Vault Hermès.

**État : premier socle Create Rust compilé et testé. Le pack complet reste à porter ; le serveur public n'a pas été remplacé.**

## Consulter le chantier

- [État et décisions](STATUS.md)
- [Documentation et procédures](README.md)
- [Versions, monde Earth et cible de déploiement](targets.json)
- [Inventaire des mods](reports/mods.csv)
- [Sélection Horizon sans doublons](reports/horizon-mod-selection.md)
- [Liste des 44 JAR à traduire](reports/horizon-mod-keep.txt)
- [Monde Earth gratuit retenu](reports/earth-world-selection.md)
- [Rapport de compatibilité Horizon](reports/horizon-coverage.md)
- [Test natif du serveur](reports/create-native-smoke.json)
- [Test natif du client](reports/create-client-native-smoke.json)
- [Liste anglaise des mods à porter](docs/PORTING_TARGETS_EN.md)
- [Contrat des socles véhicules](docs/physics-workstreams.md)
- [Scènes de comparaison Java des véhicules](docs/java-oracles-vehicles.md)
- [Unités Sable mesurées et profils Rust](docs/sable-units.md)
- [Rapport du labo Java](reports/workstreams/java-oracle.md)
- [Manques de l'API Horizon](docs/horizon-api-gaps.md)
- [Candidat Create 4206494 : archive, audit et build](reports/workstreams/create-candidate-4206494.md)
- [Create P0/P3 sur le SDK courant](reports/workstreams/create-mod-p0.md)
- [Plan du rendu client Create](reports/workstreams/create-render-plan.md)
- [Intégration des agents Create](reports/workstreams/create-agent-integration.md)
- [Vérification d'intégrité Proxmox du 20 novembre](reports/proxmox-integrity-20261120.md)
- [Crates véhicules](crates/README.md)
- [Index des mods Horizon](mods/README.md)
- [Queue des mods](mods/QUEUE.md)
- [Mod Sable P0 — ancre persistante](mods/sable/README.md)
- [Spike SDK Horizon](mods/sable-spike/README.md)
- [Index des rapports de workstreams](reports/workstreams/README.md)
- [Rapport hovercraft](reports/testkit/hovercraft.json)
- [Rapport rover](reports/testkit/rover.json)

`reports/` contient les résultats et journaux ; `tools/` les scripts Python du chantier ; `references/` les références téléchargées et une archive du code source Create épinglé. La petite correction Linux est conservée dans `reports/upstream-local.patch`.

## Emplacements des fichiers volumineux

- Pack source du Vault : `../modpack/Cogtopia-AERONAUTICS/`.
- Espace de compilation sur le PC CachyOS : `/home/a11q1/Projets/cogtopia-horizon/`.
- Les exécutables, toolchains Rust, caches, copies de ressources et mondes de test restent sur le SSD local. Le Vault est monté en SMB avec `noexec` ; il sert au suivi et à la conservation des sources, pas à exécuter les builds.
- Les scripts copiés ici correspondent au workspace local : pour les lancer sur ce PC, utiliser les commandes depuis `/home/a11q1/Projets/cogtopia-horizon/`.

## Objectif retenu

Remplacer Cogtopia sur CT137 **après validation complète**, avec le monde gratuit Earth Diamond Edition 1:1500 pour Java 26.3, sans reprendre les constructions ni les données joueurs de l'ancien serveur. Going Nuclear est inclus dans le périmètre. Les builds locaux sont plafonnés à un cœur et 4 Gio de mémoire.

Cette copie du suivi a été ajoutée au Vault après la préparation initiale dans le workspace local. Aucun serveur n'a été redéployé à cette occasion.
