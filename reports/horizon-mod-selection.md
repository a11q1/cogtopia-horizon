# Cogtopia Horizon — sélection de mods

Cette sélection est **non destructive** : le pack source et le serveur public ne sont pas modifiés. `horizon-mod-keep.txt` est la liste d'entrée du futur build traduit.

## Résultat

- **40 JAR conservés** pour le premier build Horizon.
- **51 JAR retirés** car doublons, visuels optionnels ou remplacés par Horizon.
- **2 JAR remplacés par du natif** (KubeJS/Rhino).
- **46 JAR différés** : réintroduction seulement après la validation multijoueur du socle.

## Arbitrages entre mods similaires

| Besoin | Choix retenu | Écarté | Motif |
|---|---|---|---|
| Recettes | EMI visible + JEI en backend | Deux interfaces visibles | EMI masque JEI mais récupère les plugins qui n'existent qu'en JEI. |
| Électricité | Power Grid | Create New Age, Crafts & Additions | Une seule simulation électrique ; Power Grid a aussi une compatibilité Sable. |
| Nucléaire | Going Nuclear | Réacteur New Age, arbre TFMG | Going Nuclear reste le réacteur du pack et produit pour Power Grid. |
| Stockage fixe | Storage Drawers | Sophisticated Storage | Un seul stockage fixe ; moins de menus et de block entities complexes. |
| Stockage mobile | Sophisticated Backpacks | Autres sacs | Rôle distinct du stockage fixe, avec son intégration Create. |
| Quêtes | FTB Quests | Bountiful | Préserve la progression existante et les équipes/claims FTB. |
| Décoration industrielle | Aucune dans le premier build | Design n' Decor, Dreams & Desires, Copycats, Create Encased, Create Deco | Le MVP privilégie les systèmes jouables ; la décoration reste différée. |
| Transport rapide | Create Railways | Hypertubes | Les trains restent le réseau longue distance du pack. |
| Vol | Aeronautics | Create Jetpack, Elytra Slot | Le vol doit passer par les véhicules construits par les joueurs. |
| Cuisine automatisée | Farmer's Delight + Central Kitchen + Slice & Dice | Ratatouille | Une seule pile de cuisine/automatisation. |
| Monde | Earth Diamond Edition 1:1500 | Terralith, Tectonic, Lithostitched | Le terrain vient d'une sauvegarde complète, pas d'une seed ni d'un second générateur. |
| Performance/client | Horizon natif | Sodium, Lithium, ModernFix, Iris, etc. | Ne pas traduire des optimisations écrites pour le moteur Java. |
| Carte | Minimap Horizon | Xaero Minimap | Une seule minimap ; Xaero World Map reste différé séparément. |

## JAR conservés

### claims-quests

- `ftb-chunks-neoforge-2101.1.20.jar`
- `ftb-library-neoforge-2101.1.32.jar`
- `ftb-quests-neoforge-2101.1.27.jar`
- `ftb-teams-neoforge-2101.1.10.jar`

### client-essentials

- `appleskin-neoforge-mc1.21-3.0.9.jar`
- `emi-1.1.24+1.21.1+neoforge.jar`
- `emi_loot-0.7.9+1.21+neoforge.jar`
- `Jade-1.21.1-NeoForge-15.10.5.jar`
- `JadeAddons-1.21.1-NeoForge-6.1.0.jar`
- `jei-1.21.1-neoforge-19.27.0.343.jar`

### core-physics

- `create-1.21.1-6.0.10.jar`
- `create-aeronautics-bundled-1.21.1-1.3.0.jar`
- `goingnuclear-0.512-6.jar`
- `sable-neoforge-1.21.1-2.0.3.jar`

### create-machinery

- `create-enchantment-industry-2.4.2.jar`
- `create-shufflefilter-2.1.0-neo.jar`
- `create_pattern_schematics-2.0.10.jar`
- `CreateDragonsPlus-1.11.2b.jar`
- `createrailwaysnavigator-neoforge-1.21.1-beta-0.9.1-C6.jar`
- `powergrid-mc1.21.1-0.5.5.1.jar`
- `railways-0.2.1+neoforge-mc1.21.1.jar`
- `Stam1oCreateTweaks-1.0.8+1.21.1-Neo.jar`

### dependency

- `architectury-13.0.8-neoforge.jar`
- `baguettelib-1.21.1-NeoForge-2.0.3.jar`
- `curios-neoforge-9.5.1+1.21.1.jar`
- `dragonlib-neoforge-1.21.1-beta-3.0.28.jar`
- `kotlinforforge-5.11.0-all.jar`

### food

- `create-central-kitchen-2.5.0.jar`
- `FarmersDelight-1.21.1-1.3.2.jar`
- `sliceanddice-forge-4.2.4.jar`

### server-essentials

- `auth-v1.5.1.jar`
- `gravestone-neoforge-1.21.1-1.0.37.jar`
- `gravestonecurioscompat-1.21.1-NeoForge-4.0.2.jar`
- `polymorph-neoforge-1.1.0+1.21.1.jar`
- `voicechat-neoforge-1.21.1-2.6.20.jar`

### storage

- `sophisticatedbackpacks-1.21.1-3.25.64.1933.jar`
- `sophisticatedbackpackscreateintegration-1.21.1-0.1.7.119.jar`
- `sophisticatedcore-1.21.1-1.4.60.2057.jar`
- `storage-drawers-create-compat-1.0.1.jar`
- `StorageDrawers-neoforge-1.21.1-13.11.4.jar`

## Doublons retirés

- `bountiful-neoforge-8.0.0-beta.2.jar` — Use FTB Quests as the single quest system.
- `create-new-age-1.2.0+neoforge-mc1.21.1.jar` — Use Power Grid for electricity and Going Nuclear for reactors.
- `create-stuff-additions1.21.1_v2.1.4a.jar` — Overlapping personal equipment and gadgets; keep the engineering stack focused.
- `create_hypertube-0.5.0-ALPHA-NEOFORGE.jar` — Fast transport overlaps the selected Create railway progression.
- `create_jetpack-forge-5.1.2.jar` — Personal flight bypasses the selected Aeronautics vehicle progression.
- `create_jetpack_curios-1.2.0-neoforge-1.21.1.jar` — Integration for the removed Create Jetpack.
- `create_ratatouille-1.21.1-1.3.9-2.jar` — Use Farmer's Delight + Central Kitchen + Slice & Dice as the single food automation stack.
- `create_vibrant_vaults-0.3.2.jar` — Cosmetic variants of the existing Create item-vault storage.
- `createaddition-1.6.0.jar` — Use Power Grid as the single electricity network.
- `createcobblestone-1.4.11+neoforge-1.21.1-140.jar` — Duplicates vanilla/Create resource-generation contraptions.
- `createdeco-2.1.3.jar` — Factory decoration is outside the first playable Cogtopia Horizon build.
- `createdieselgenerators-1.21.1-1.3.14.jar` — Power generation overlaps the selected Power Grid/Going Nuclear progression.
- `createliquidfuel-2.1.1-1.21.1.jar` — Fuel-power extension only supported the removed parallel generator stack.
- `elytraslot-neoforge-9.0.2+1.21.1.jar` — Extra personal-flight slot is outside the Aeronautics-first progression.
- `extra_gauges-2.1.2.jar` — Create already supplies the selected speed/stress instrumentation.
- `lithostitched-1.7.12-neoforge-21.1.jar` — World-generation library no longer required after Terralith and Tectonic are removed.
- `sophisticatedstorage-1.21.1-1.5.64.1881.jar` — Use Storage Drawers for fixed bulk storage; keep Sophisticated only for backpacks.
- `sophisticatedstoragecreateintegration-1.21.1-0.1.17.132.jar` — Integration for the removed Sophisticated Storage jar.
- `tectonic-3.0.22-neoforge-21.1.jar` — The imported Earth world supplies the terrain shape; Tectonic would only affect newly generated seams.
- `Terralith_1.21.1_v2.6.2_Neoforge.jar` — The imported Earth world supplies the terrain and biomes; do not run a second Overworld generator.
- `tfmg-1.2.0.jar` — Large parallel industrial/power tree; keep Create + Power Grid as the single engineering backbone.

## Remplacés par Horizon

- `AdvancementPlaques-1.21.1-neoforge-1.6.8.jar` — Keep Horizon's native advancement presentation for the first build.
- `BetterF3-11.0.3-NeoForge-1.21.1.jar` — Use Horizon's native debug HUD while it matures.
- `Controlling-neoforge-1.21.1-19.0.5.jar` — Use Horizon's native controls/settings search.
- `copperagebackport-neoforge-1.21.1-0.1.4.jar` — Horizon 26.3 already contains the newer vanilla content this backports.
- `cwb-neoforge-3.0.0+mc1.21.jar` — Use Horizon's native display/window settings.
- `entityculling-neoforge-1.10.5-mc1.21.1.jar` — Java entity-culling optimization replaced by Horizon's renderer.
- `fast-ip-ping-v1.0.11-mc1.21.1-neoforge.jar` — Launcher/server-list optimization is not useful in the native build.
- `ferritecore-7.0.3-neoforge.jar` — Java memory optimization is not applicable to the Rust engine.
- `ImmediatelyFast-NeoForge-1.6.10+1.21.1.jar` — Java renderer optimization replaced by Horizon's renderer.
- `inventoryessentials-neoforge-1.21.1-21.1.16.jar` — Use Horizon's native inventory helpers.
- `iris-flywheel-compat-NeoForge-2.4.0.jar` — Compatibility bridge for Iris/Flywheel, both outside the curated Horizon path.
- `iris-neoforge-1.8.14-beta.1+mc1.21.1.jar` — Iris' Java/OpenGL pipeline is not Horizon's shader pipeline.
- `justzoom_neoforge_2.1.0_MC_1.21.1.jar` — Use Horizon's native zoom mod/extra.
- `lambdynamiclights-4.8.10+1.21.1.jar` — Use Horizon's native dynamic lights.
- `lithium-neoforge-0.15.4+mc1.21.1.jar` — Java game-logic optimization is not applicable to the Rust engine.
- `modernfix-neoforge-5.27.14+mc1.21.1.jar` — Java loading and memory fixes are not applicable to the Rust engine.
- `reeses-sodium-options-neoforge-2.2.0+mc1.21.1.jar` — Sodium settings screen without Sodium.
- `sodium-extra-neoforge-0.8.7+mc1.21.1.jar` — Sodium extension without Sodium.
- `sodium-neoforge-0.8.12-beta.2+mc1.21.1.jar` — Java renderer replacement superseded by Horizon.
- `spark-1.10.124-neoforge.jar` — Use Horizon's native performance capture and server metrics.
- `ToastControl-1.21.1-9.0.1.jar` — Keep Horizon's native toast behaviour for the first build.
- `VanillaBackport-neoforge-1.21.1-1.1.7.10.jar` — Horizon targets Minecraft 26.3, so this 1.21.1 vanilla backport duplicates the engine.
- `xaerominimap-neoforge-1.21.1-26.1.0.jar` — Use Horizon's native minimap instead of translating a second minimap.

## Visuels optionnels retirés

- `chat_heads-0.15.2-neoforge-1.21.jar` — Cosmetic client feature deferred to keep the first build small.
- `CustomSkinLoader_Universal-15.0.1.jar` — Very low translator coverage; use Horizon's account/skin path.
- `entity_model_features-3.2.4-1.21-neoforge.jar` — Java entity-model compatibility layer; rendering translation remains risky.
- `entity_texture_features_1.21-neoforge-7.1.jar` — Java entity-texture compatibility layer; rendering translation remains risky.
- `notenoughanimations-neoforge-1.12.4-mc1.21.1.jar` — Optional animation layer excluded from the first build.
- `skinlayers3d-neoforge-1.11.2-mc1.21.1.jar` — Optional player rendering layer excluded from the first build.
- `watut-neoforge-1.21.0-1.2.7.jar` — Optional player activity rendering/network layer excluded from the first build.

## À réécrire nativement

- `kubejs-neoforge-2101.7.2-build.368.jar` — Replace the three pack scripts with small native Horizon declarations/hooks.
- `rhino-2101.2.7-build.85.jar` — KubeJS JavaScript runtime; unnecessary after the three scripts are rewritten.

## Différés

- `amendments-neoforge-1.21-2.1.2.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `ArmorPoser-neoforge-1.21.1-6.2.3.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `ash_api-neoforge-21.1.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `balm-neoforge-1.21.1-21.0.59.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `caelus-neoforge-7.0.1+1.21.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `carryon-neoforge-1.21.1-2.2.5.8.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `cloth-config-15.0.140-neoforge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `collective-1.21.1-8.32.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `comforts-neoforge-9.0.5+1.21.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `copycats-3.0.4+mc.1.21.1-neoforge.jar` — Decorative shape variants are outside the first playable Cogtopia Horizon build.
- `coroutil-neoforge-1.21.0-1.3.8.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `cosmeticarmorreworkedforked-neoforge-1.21.1-0.0.4.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `CosmeticArmours-1.5.3.1-1.21.1-NeoForge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `CosmeticWeapons-1.1.0.1-1.21.1-NeoForge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Create Encased-1.21.1-1.8.1.jar` — Decorative Create casing variants are outside the first playable Cogtopia Horizon build.
- `create-gunsmithing-1.21.1-1.4.6.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `create_radar-0.4.9.4-1.21.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `create_wet_cardboard-1.0.0.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `createbigcannons-5.11.7+mc.1.21.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `CreateNumismatics-1.0.20+neoforge-mc1.21.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `createtickcontroller-1.21.1-1.0.7.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `deployer-0.1.2.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Design-n-Decor-1.21.1-2.2b.jar` — Factory decoration is outside the first playable Cogtopia Horizon build.
- `DnDesires-1.21.1-2.3a-BETA.jar` — Factory decoration is outside the first playable Cogtopia Horizon build.
- `easy-villagers-neoforge-1.21.1-1.1.42.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `framework-neoforge-1.21.1-0.13.11.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `ftb-essentials-neoforge-2101.1.9.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `fzzy_config-0.7.6+1.21+neoforge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `geckolib-neoforge-1.21.1-4.9.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Iceberg-1.21.1-neoforge-1.3.2.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `immersive_paintings-neoforge-1.21.1-0.7.8.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `kambrik-neoforge-8.0.0-beta.2.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `konkrete_neoforge_1.9.9_MC_1.21.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `LeavesBeGone-v21.1.1-1.21.1-NeoForge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `moonlight-neoforge-1.21.1-3.0.20.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `ntgl-1.21.1-3.1.5.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Patchouli-1.21.1-93-NEOFORGE.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Placebo-1.21.1-9.9.1.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Platform-neoforge-1.21.1-1.3.3.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `PuzzlesLib-v21.1.52-1.21.1-NeoForge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `quickrightclick-1.21.1-1.9.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `ritchiesprojectilelib-2.1.2+mc.1.21.1-neoforge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `Searchables-neoforge-1.21.1-1.0.2.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `StrawStatues-v21.1.0-1.21.1-NeoForge.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `TerraBlender-neoforge-1.21.1-4.1.0.8.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.
- `xaeroworldmap-neoforge-1.21.1-1.41.2.jar` — Distinct or uncertain feature, but not required for the first Horizon multiplayer build.

## Règles de réintroduction

Un mod différé revient seulement s'il apporte un rôle absent, si ses dépendances sont ajoutées avec lui, et après un test serveur + deux clients couvrant sauvegarde, redémarrage et déchargement de chunks. Un mod de performance Java ne revient jamais dans le build Horizon.

Le manifeste détaillé et les raisons machine-lisibles sont dans `horizon-mod-selection.csv`.
