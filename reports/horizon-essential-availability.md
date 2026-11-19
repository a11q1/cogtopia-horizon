# Cogtopia — disponibilité des systèmes Horizon

Audit du 18 novembre 2026. La source de vérité est le registre officiel
`horizon-rust/horizon-mods`, complété par les dépôts publics des ports.

## Décision d'architecture

- Le serveur et les joueurs utilisent Horizon 26.3.
- Les mods qui ajoutent du contenu ou du gameplay partagé sont présents dans
  le build serveur et le pack client, avec les mêmes identifiants et versions.
- Les mods Horizon purement client restent au choix du joueur.
- Les clients Java vanilla/NeoForge et Bedrock ne sont pas une cible du serveur
  Cogtopia moddé.
- L'ancien pipeline natif et le launcher 0.2.69 servent uniquement au labo.
  La production doit utiliser le SDK Horizon courant.

## Disponibilité du MVP

| Système | Disponibilité | Décision |
|---|---|---|
| Create | Port Rust expérimental partiel, déjà compilé et testé dans le labo épinglé | Continuer, puis migrer vers le SDK courant |
| Power Grid | Aucun port Horizon public trouvé | Port Cogtopia en cours ; solveur DC, topologie monde, îlots, mesures et snapshots disponibles, adaptateurs en jeu à faire |
| Going Nuclear | Aucun port Horizon public trouvé | Port autorisé en cours ; cinétique initiale disponible |
| Sable | Aucun port Horizon public trouvé | Port natif requis |
| Simulated / Aeronautics / Offroad | Aucun port Horizon public trouvé | À porter après Sable |
| Trains / Steam 'n' Rails | Aucun port jouable trouvé ; les trains restent incomplets dans Create Horizon | Différer après le socle Create |
| Stockage | Plusieurs expériences Horizon existent, mais aucune pile retenue n'est prête sur le SDK courant | Vanilla d'abord, port ciblé ensuite |
| Claims / économie / homes | Implémentation serveur historique disponible en source, mais ancien format natif | Réutiliser les concepts et migrer les fonctions nécessaires |
| Quêtes | Aucun équivalent prêt trouvé | Bot/avancements ou petit mod serveur natif |
| Authentification | Fournie par Horizon en `online_mode = true` | Ne pas porter le mod Auth Java |
| Gravestone | Contenu disponible, cœur natif requis non disponible dans le registre courant | Petit port serveur/partagé ultérieur |
| Voice chat | Anciennes implémentations archivées pendant la migration du SDK | Différer ou migrer après le MVP |
| Farmer's Delight | Ports publics expérimentaux sur l'ancien format | Différer |

## État du registre

Les anciens mods natifs ont été déplacés sous `archive/native-v1` pendant le
passage au nouveau SDK. Leur existence prouve que plusieurs fonctions ont déjà
été explorées, mais pas qu'elles sont installables avec le launcher courant.
Le dépôt Create du labo utilise donc volontairement une version épinglée et ne
constitue pas encore une chaîne de distribution publique.

Références :

- <https://github.com/horizon-rust/horizon-mods>
- <https://github.com/horizon-rust/horizon-mods/blob/main/.github/archive-moves.txt>
- <https://github.com/horizon-rust/horizon/blob/main/docs/modding/src/how-to/content-mods.md>
- <https://github.com/horizon-rust/horizon/blob/main/docs/mods.md>
- <https://github.com/Delete228/create-horizon>
