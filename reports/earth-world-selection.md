# Cogtopia Horizon — monde Earth retenu

## Choix

- **Carte :** Earth Diamond Edition.
- **Prix :** 0 USD.
- **Échelle :** 1:1500, environ 24 000 blocs de large.
- **Édition :** Java 26.3.
- **Variante visée :** avec structures.
- **Taille annoncée :** environ 3 Go compressés ; prévoir au moins le double après extraction et davantage après jeu.
- **Source :** <https://cannonman.gumroad.com/l/wivlsl>
- **Catalogue :** <https://earth.motfe.net/map-downloads/>

Le terrain vient du dossier de monde téléchargé. La seed enregistrée dans son `level.dat` est une métadonnée Minecraft, pas une consigne permettant de reconstruire la carte.

## État de génération

Le relief, les océans, les biomes peints, les arbres et les caves de la carte sont déjà exportés dans le monde. En revanche, l'édition Java est annoncée **unpopulated** : avant l'ouverture publique, Horizon doit parcourir, éclairer et sauvegarder tous les chunks avec le build et les mods définitifs. Cette passe sera faite sur le PC fixe, pas sur CT137.

Une fois l'archive reçue, les bornes réelles seront calculées depuis les fichiers `region/`. Il ne faut pas lancer aveuglément une génération carrée de 24 000 × 24 000 blocs si la carte Earth est rectangulaire. Horizon fournit `/pregen start <rayon> square <x> <z>` ; la carte pourra être divisée en rectangles carrés successifs couvrant uniquement ses régions existantes.

## Conséquence sur les mods

Terralith, Tectonic et Lithostitched sortent du premier build Horizon : faire générer de nouveaux chunks par ces mods créerait des raccords différents autour de la carte. Going Nuclear et Power Grid restent dans le build. Avant ouverture, un test doit confirmer que les minerais de Going Nuclear sont accessibles dans les régions importées ; sinon ils seront ajoutés par une passe de retrogen déterministe ou par la progression/les recettes, sans remplacer le relief Earth.

## Acquisition et validation

Le téléchargement gratuit passe par un checkout Gumroad à prix zéro. L'archive n'est pas stockée dans le Vault. Après récupération :

1. conserver l'archive originale et calculer son SHA-256 ;
2. extraire dans un espace ayant au moins 10 Go libres ;
3. vérifier `level.dat`, les fichiers `region/`, la version et les éventuels datapacks ;
4. retirer les données joueur éventuelles avant le test serveur ;
5. ouvrir une copie avec Horizon 26.3 et les mods définitifs, jamais directement l'originale ;
6. exécuter la population/prégénération Horizon sur les bornes exactes de la carte ;
7. tester France, océans, bordures, Nether/End, structures, minerais, sauvegarde et redémarrage ;
8. vérifier les conditions d'utilisation avant une ouverture publique.

Horizon utilise le format de monde vanilla 26.3 et sait conserver un dossier de monde existant, mais ce fichier précis reste à valider avec les mods traduits.

## Acquisition réelle et prégénération

- Archive : `Earth24kDappledForests.zip`, 4 041 531 708 octets.
- SHA-256 : `493cf16ef372c04a70aa195dbe91a4bbdf4b32caee3962dac3857c335fc30f41`.
- Contenu extrait : 7 816 491 653 octets, 1 560 fichiers région Overworld.
- Régions : X `-26…25`, Z `-15…14`, soit des bornes de blocs `-13312…13311` et `-7680…7679`.
- Copie serveur : `/home/aq0/.local/share/horizon-launcher/servers/cogtopia-earth-pregen` sur `cachyos-aq0`.
- Horizon : Nightly `2026-11-13-9f42064`, Minecraft 26.3, 15 workers détectés.

La prégénération a parcouru deux zones carrées : rayon 7 680 autour de `(-5632, 0)`, puis autour de `(5632, 0)`. L'unité utilisateur `cogtopia-earth-pregen-chain.service` a terminé les deux zones puis arrêté proprement le serveur. Horizon a matérialisé une marge de régions complète : 1 728 fichiers région, rectangle X `-27…26` et Z `-16…15`. Le script reproductible est `tools/run_earth_pregen_chain.sh`.

L'archive post-prégen fait 7 874 260 780 octets et porte le SHA-256 `d281b0354f7b563ed06a3d52de22ea30bbfcf886a43c504211e6198f9c3faaea`. Elle a été contrôlée sur le PC fixe, sur l'hôte Proxmox, puis dans CT137. Le monde extrait (~11 Gio) se trouve dans `/srv/cogtopia-horizon-staging/earth24kdappledforests` ; `TRANSFER-COMPLETE.txt` conserve la preuve de transfert. Le monde Crafty public actuel n'a pas été modifié.

La sauvegarde cloud reste à faire. Avant toute bascule, les bornes X devront se rejoindre par téléportation circulaire ; les limites nord/sud resteront fermées pour éviter le vide hors carte. Il faut aussi valider la carte en jeu, les minerais, les mods retenus, les sauvegardes et le redémarrage.

Le transfert vérifié est automatisé par `tools/transfer_earth_to_ct137.sh`.
