# Create → API Horizon : audit des injections
Manifeste : `reports/create-candidate-4206494/horizon-mixin.toml`
SHA-256 du manifeste : `efd39cc94b6266f4cdae61c752cf08487c1bc992e0ed437d94120178c41ff7a3`
Surface SDK : hash `72aaa95c202eab29e6ae1de93f8179fc`, build `0b14f8acfd97 (2026-11-18)`

## Synthèse

| Catégorie | Injections | Part |
|---|---:|---:|
| public-api-direct — API publique directe : le hook courant fait le même travail | 71 | 62,3 % |
| renamed — Hook renommé ou scindé : même concept, autre nom | 16 | 14,0 % |
| architectural — Remplacement architectural : capacité, payload, contenu ou renderer | 16 | 14,0 % |
| engine-gap — Manque moteur : aucun équivalent dans la surface courante | 11 | 9,6 % |
| unclassified — Non classé : à instruire | 0 | 0,0 % |

77 modules, 114 injections, 58 hooks nommés uniques, 40 cibles internes uniques, 2 bridges.

## Hooks nommés disparus

| Hook legacy | Catégorie | Remplacement | Note |
|---|---|---|---|
| `perform_command` | renamed | `hook:run_mod_command` | Exécution de commande de mod après permissions et arguments. |
| `block_entity_container` | architectural | `capability:horizon:items` | Les conteneurs passent par la capacité ITEMS ; plus de hook de conteneur de block entity. |
| `place_block` | renamed | `hook:entity_place`, `hook:on_block_placed_by` | entity_place avant écriture, on_block_placed_by après placement final. |
| `player_tick` | renamed | `hook:player_tick_pre`, `hook:player_tick_post` | Tick joueur scindé avant/après. |
| `interaction_key` | renamed | `hook:interaction_key_mapping_triggered` | Le mapping d'interaction déclenché remplace interaction_key. |
| `net_from_client` | architectural | `type:PayloadRegistrar`, `hook:client_packet` | Les canaux maison passent par l'API de payloads typés ; client_packet voit tous les paquets de jeu. |
| `tick` | renamed | `hook:level_tick_pre`, `hook:level_tick_post`, `hook:client_tick_pre`, `hook:client_tick_post` | Le tick générique est scindé par côté et par niveau. |
| `frame` | renamed | `hook:render_frame_pre`, `hook:render_frame_post` | Deux hooks remplacent l'ancien point unique frame. |
| `hud` | renamed | `hook:render_gui_post`, `hook:gui_layer_draw` | HUD dessiné via les couches GUI ou render_gui_post. |
| `server_data_loaded` | architectural | `hook:data_pack_files`, `hook:datapack_sync`, `hook:add_server_reload_listeners` | Les données serveur passent par les packs de données et les hooks de rechargement. |
| `net_from_server` | architectural | `type:PayloadRegistrar`, `type:PayloadDeclaration` | Les canaux maison passent par l'API de payloads typés côté serveur. |
| `destroy_block` | renamed | `hook:break_block`, `hook:remove_block` | break_block pour l'autorisation de casse, remove_block pour l'état laissé. |

## Cibles internes

| Cible | Catégorie | Remplacement | Note |
|---|---|---|---|
| `horizon_client::game::mods::content_root` | architectural | `hook:add_pack_finders`, `hook:data_pack_files` | Le contenu est déclaré via l'API de contenu 0.2 et les packs natifs, plus par dépaquetage manuel. |
| `horizon_client::game::remote::Game<'_>::remote_can_place` | engine-gap | — | Aucun hook de prédiction client du placement ; client_mining_predict ne couvre que le minage. |
| `horizon_client::game::native_hooks::Game<'_>::native_world_primitives` | public-api-direct | `hook:submit_custom_geometry` | Géométrie non éclairée soumise par le mod ; convient aux contours du Super Glue. |
| `horizon_client::game::remote::Game<'_>::remote_block_reacts` | engine-gap | — | Aucun hook de réaction de bloc prédite côté client. |
| `horizon_client::game::native_hooks::Game<'_>::native_world_submit` | public-api-direct | `hook:world_drawn` | Le dessin du monde expose désormais son contexte de rendu. |
| `horizon_client::game::machines::Containers<'_>::can_place` | architectural | `capability:horizon:items`, `hook:inventory_move_item` | Les règles d'insertion passent par la capacité ITEMS ; inventory_move_item couvre les transferts de hopper. |
| `horizon_client::game::block_entity_anims::Game<'_>::tick_block_entity_anims` | public-api-direct | `hook:block_entity_client_tick` | Tick client par block entity. |
| `horizon_client_lib::animate_tick::block_animate_tick` | public-api-direct | `hook:block_entity_client_tick` | L'animation se fait dans le tick client de la block entity. |
| `horizon_client::game::native_hooks::Game<'_>::native_item_after_vertical_collision` | public-api-direct | `hook:item_after_vertical_collision` | Hook public du même nom, désormais sans préfixe native_. |
| `horizon_client::game::commands::Game<'_>::place_state` | engine-gap | — | Aucun hook avant remplacement de bloc par commande ; block_changed arrive après coup. |
| `horizon_client::game::saving::Game<'_>::save_level` | public-api-direct | `hook:level_save` | Sauvegarde de niveau exposée. |
| `horizon_client::game::machines::Game<'_>::container_changed` | public-api-direct | `hook:contents_changed` | Notification de contenu changé, côté serveur. |
| `horizon_client::game::lan::Game<'_>::tick_lan` | architectural | `hook:client_tick_post` | L'hôte LAN n'est plus un point d'extension ; le travail doit passer par le tick client. |
| `horizon_client::game::native_block_entity_draw::Game<'_>::native_draw_model` | public-api-direct | `hook:block_entity_submit` | Renderer de block entity enregistré ; plus de dessin de modèle intercepté. |
| `horizon_client::game::remote::Game<'_>::remote_block_entity_data` | public-api-direct | `hook:block_entity_data_received` | Données de block entity reçues et fusionnées côté client. |
| `horizon_client::game::native_hooks::Game<'_>::native_custom_block_fluids` | architectural | `capability:horizon:fluids` | Les fluides sont des capacités de bloc, plus un hook de fluides maison. |
| `horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_tanks` | architectural | `capability:horizon:fluids` | Réservoirs exposés par la capacité FLUIDS. |
| `horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_fill` | architectural | `capability:horizon:fluids` | Remplissage par la capacité FLUIDS. |
| `horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_drain` | architectural | `capability:horizon:fluids` | Vidage par la capacité FLUIDS. |
| `horizon_client::game::native_hooks::Game<'_>::native_stateful_block_entity` | public-api-direct | `hook:stateful_block_entity` | Création de block entity sensible à l'état. |
| `horizon_client::game::native_hooks::GameLevel<'_>::native_block_entity_from_state` | public-api-direct | `hook:block_entity` | Données initiales de la block entity créée avec son état. |
| `horizon_client::game::native_hooks::Game<'_>::native_item_interact_mob` | public-api-direct | `hook:item_interact_mob` | Interaction item vers mob exposée. |
| `horizon_client::game::remote::Game<'_>::remote_use_item_on` | engine-gap | — | Aucun hook de prédiction client d'utilisation d'item sur bloc. |
| `horizon_client::game::remote::Game<'_>::remote_use_entity` | engine-gap | — | Aucun hook de prédiction client d'utilisation d'item sur entité. |
| `horizon_client::game::remote::hand_operated` | renamed | `hook:use_item_on` | Le comportement du bloc répond lui-même à l'utilisation à main nue. |
| `horizon_client::game::native_hooks::Game<'_>::native_block_clone_item` | public-api-direct | `hook:clone_item_stack` | Copie de l'item de bloc pour le pick-block. |
| `horizon_client_lib::save::decode_mod_block_entity` | architectural | `hook:block_entity_on_load`, `hook:block_entity` | Les données sauvegardées sont déclaratives ; on_load reçoit le block entity déjà restauré. |
| `horizon_client::game::Game<'_>::process_level_events` | architectural | `hook:level_tick_post` | Pas de hook d'événements de niveau ; rafraîchir en fin de tick de niveau. |
| `horizon_client::game::block_ticks::Game<'_>::tick_blocks` | renamed | `hook:level_tick_pre` | Pré-passe avant le tick du niveau et de ses blocs. |
| `horizon_client::game::machines::Game<'_>::hopper_eject_with_state` | renamed | `hook:prepare_hopper_transfer`, `hook:hopper_inventory_search`, `hook:inventory_move_item` | Transferts de hopper exposés par trois hooks complémentaires. |
| `horizon_client::game::machines::Game<'_>::hopper_suck` | renamed | `hook:prepare_hopper_transfer`, `hook:hopper_inventory_search` | Aspiration de hopper couverte par prepare_hopper_transfer et hopper_inventory_search. |
| `horizon_client::game::lan_actions::Game<'_>::lan_guest_packet` | engine-gap | — | Aucun point d'extension pour intercepter un paquet d'invité LAN côté hôte. |
| `horizon_client::game::attachment_sync::Game<'_>::remote_attachment_sync` | architectural | `type:PayloadRegistrar`, `type:ToClient` | Les données de contraption doivent passer par un payload typé du mod. |
| `horizon_client::game::remote::Game<'_>::tick_remote_level` | renamed | `hook:level_tick_pre` | Tick du niveau distant, avant la passe de tick. |
| `horizon_client::game::remote::Game<'_>::sync_block_entity` | public-api-direct | `hook:block_entity_data_received` | Synchronisation de block entity reçue. |
| `horizon_client_render::streaming::take_resent_column` | engine-gap | — | Le streaming de colonnes n'expose aucun point de remplacement. |
| `horizon_client_render::streaming::Streaming::replace_remote` | engine-gap | — | Remplacement de colonne distante non exposé ; dépend du streaming. |
| `horizon_client::game::ghasts::Game<'_>::player_entity_collisions` | engine-gap | — | Aucun hook de collision joueur contre géométrie transformée ; entity_size ne règle qu'une AABB. |
| `horizon_client::game::ghasts::Game<'_>::item_entity_collisions` | engine-gap | — | Aucun hook de collision d'item contre géométrie transformée. |
| `horizon_client::game::item_entities::Game<'_>::tick_items` | engine-gap | — | Aucun tick d'entité item exposé pour le mouvement sur structure mobile. |

## Les 114 injections

| # | Injection | Type | Hook ou cible | Catégorie |
|---:|---|---|---|---|
| 1 | `basin-custom-block-fluids` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_custom_block_fluids` | architectural |
| 2 | `basin-custom-fluid-drain` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_drain` | architectural |
| 3 | `basin-custom-fluid-fill` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_fill` | architectural |
| 4 | `basin-custom-fluid-tanks` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_tanks` | architectural |
| 5 | `basin-mixer-survival` | HEAD | hook `can_survive` | public-api-direct |
| 6 | `belt-component-types` | HEAD | hook `component_types` | public-api-direct |
| 7 | `belt-processing-flush` | HEAD | `horizon_client::game::lan::Game<'_>::tick_lan` | architectural |
| 8 | `block-changed` | HEAD | hook `block_changed` | public-api-direct |
| 9 | `bundled-content` | HEAD | `horizon_client::game::mods::content_root` | architectural |
| 10 | `burner-client-be-particles` | HEAD | `horizon_client::game::block_entity_anims::Game<'_>::tick_block_entity_anims` | public-api-direct |
| 11 | `burner-client-block` | HEAD | `horizon_client::game::remote::Game<'_>::remote_use_item_on` | engine-gap |
| 12 | `burner-client-entity` | HEAD | `horizon_client::game::remote::Game<'_>::remote_use_entity` | engine-gap |
| 13 | `burner-clone-item` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_block_clone_item` | public-api-direct |
| 14 | `burner-data-map-types` | HEAD | hook `data_map_types` | public-api-direct |
| 15 | `burner-entity-from-state` | HEAD | `horizon_client::game::native_hooks::GameLevel<'_>::native_block_entity_from_state` | public-api-direct |
| 16 | `burner-hand-operated` | HEAD | `horizon_client::game::remote::hand_operated` | renamed |
| 17 | `burner-pack-files` | HEAD | hook `data_pack_files` | public-api-direct |
| 18 | `burner-random-animate-tick` | HEAD | `horizon_client_lib::animate_tick::block_animate_tick` | public-api-direct |
| 19 | `burner-server-entity` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_item_interact_mob` | public-api-direct |
| 20 | `burner-stateful-entity` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_stateful_block_entity` | public-api-direct |
| 21 | `burner-sync-login` | HEAD | hook `player_logged_in` | public-api-direct |
| 22 | `burner-sync-logout` | HEAD | hook `player_logged_out` | public-api-direct |
| 23 | `burner-sync-world` | HEAD | hook `world_lifecycle` | public-api-direct |
| 24 | `burner-visual-resources-reloaded` | HEAD | hook `client_resources_reloaded` | public-api-direct |
| 25 | `chain-update-shape` | HEAD | hook `update_shape` | public-api-direct |
| 26 | `chute-item-landing` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_item_after_vertical_collision` | public-api-direct |
| 27 | `client-visual-tick` | HEAD | hook `tick` | renamed |
| 28 | `container` | HEAD | hook `block_entity_container` | architectural |
| 29 | `contraption-client-column-replacement` | HEAD | `horizon_client_render::streaming::take_resent_column` | engine-gap |
| 30 | `contraption-client-sync` | HEAD | `horizon_client::game::attachment_sync::Game<'_>::remote_attachment_sync` | architectural |
| 31 | `contraption-collision` | RETURN | `horizon_client::game::ghasts::Game<'_>::player_entity_collisions` | engine-gap |
| 32 | `contraption-contact-tick` | HEAD | `horizon_client::game::remote::Game<'_>::tick_remote_level` | renamed |
| 33 | `contraption-draw` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_world_submit` | public-api-direct |
| 34 | `contraption-item-collision` | RETURN | `horizon_client::game::ghasts::Game<'_>::item_entity_collisions` | engine-gap |
| 35 | `contraption-item-motion-post` | HEAD | hook `level_tick_post` | public-api-direct |
| 36 | `contraption-item-motion-tick` | WRAP_OPERATION | `horizon_client::game::item_entities::Game<'_>::tick_items` | engine-gap |
| 37 | `contraption-menu-click` | HEAD | `horizon_client::game::lan_actions::Game<'_>::lan_guest_packet` | engine-gap |
| 38 | `contraption-menu-close` | HEAD | hook `menu_closed` | public-api-direct |
| 39 | `contraption-unlit-column-replacement` | WRAP_OPERATION | `horizon_client_render::streaming::Streaming::replace_remote` | engine-gap |
| 40 | `crafter-linked-hopper` | HEAD | `horizon_client::game::machines::Game<'_>::hopper_eject_with_state` | renamed |
| 41 | `crank-client-data` | HEAD | `horizon_client::game::remote::Game<'_>::remote_block_entity_data` | public-api-direct |
| 42 | `crank-shape` | HEAD | hook `update_shape` | public-api-direct |
| 43 | `crank-survival` | HEAD | hook `can_survive` | public-api-direct |
| 44 | `create-load-config` | HEAD | hook `config_loading` | public-api-direct |
| 45 | `create-register-configs` | HEAD | hook `register_configs` | public-api-direct |
| 46 | `create-reload-config` | HEAD | hook `config_reloading` | public-api-direct |
| 47 | `create-unload-config` | HEAD | hook `config_unloading` | public-api-direct |
| 48 | `crusher-client-be-particles` | HEAD | `horizon_client::game::block_entity_anims::Game<'_>::tick_block_entity_anims` | public-api-direct |
| 49 | `crusher-random-animate-tick` | HEAD | `horizon_client_lib::animate_tick::block_animate_tick` | public-api-direct |
| 50 | `depot-automation-insert` | HEAD | `horizon_client::game::machines::Containers<'_>::can_place` | architectural |
| 51 | `depot-prediction` | HEAD | `horizon_client::game::remote::Game<'_>::remote_block_reacts` | engine-gap |
| 52 | `depot-transported-identity` | HEAD | `horizon_client::game::machines::Game<'_>::container_changed` | public-api-direct |
| 53 | `destroy-structure` | HEAD | hook `destroy_block` | renamed |
| 54 | `draw` | HEAD | hook `block_entity_submit` | public-api-direct |
| 55 | `entity` | HEAD | hook `block_entity` | public-api-direct |
| 56 | `fluid-pipe-shape` | HEAD | hook `update_shape` | public-api-direct |
| 57 | `fluid-tank-before-save` | HEAD | `horizon_client::game::saving::Game<'_>::save_level` | public-api-direct |
| 58 | `fluid-tank-command-replacement` | HEAD | `horizon_client::game::commands::Game<'_>::place_state` | engine-gap |
| 59 | `fluid-tank-layer-click` | HEAD | hook `right_click_block` | public-api-direct |
| 60 | `fluid-tank-place-layer` | HEAD | hook `place_block` | renamed |
| 61 | `gauge-analog` | HEAD | hook `analog_output` | public-api-direct |
| 62 | `gauge-has-analog` | HEAD | hook `has_analog_output` | public-api-direct |
| 63 | `inventory-decode` | HEAD | `horizon_client_lib::save::decode_mod_block_entity` | architectural |
| 64 | `item-after-vertical-collision` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_item_after_vertical_collision` | public-api-direct |
| 65 | `local-assets` | RETURN | `horizon_client::game::mods::content_root` | architectural |
| 66 | `models` | HEAD | hook `standalone_models` | public-api-direct |
| 67 | `motor-board-scroll` | HEAD | hook `screen_mouse_scrolled_pre` | public-api-direct |
| 68 | `motor-click` | HEAD | hook `screen_mouse_button_pressed_pre` | public-api-direct |
| 69 | `motor-drag` | HEAD | hook `screen_mouse_dragged_pre` | public-api-direct |
| 70 | `motor-draw` | HEAD | hook `screen_render_post` | public-api-direct |
| 71 | `motor-frame` | HEAD | hook `frame` | renamed |
| 72 | `motor-hud` | HEAD | hook `hud` | renamed |
| 73 | `motor-key-release` | HEAD | hook `screen_key_released_pre` | public-api-direct |
| 74 | `motor-level` | HEAD | hook `level_tick_pre` | public-api-direct |
| 75 | `motor-open` | HEAD | hook `interaction_key` | renamed |
| 76 | `motor-packet` | HEAD | hook `net_from_client` | architectural |
| 77 | `motor-release` | HEAD | hook `screen_mouse_button_released_pre` | public-api-direct |
| 78 | `motor-value-client-tick` | HEAD | hook `tick` | renamed |
| 79 | `motor-world-display` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_world_submit` | public-api-direct |
| 80 | `motor-world-reset` | HEAD | hook `client_level_unload` | public-api-direct |
| 81 | `particle-events-flush` | HEAD | hook `level_tick_post` | public-api-direct |
| 82 | `particle-events-received` | HEAD | hook `net_from_server` | architectural |
| 83 | `placed` | HEAD | hook `place_block` | renamed |
| 84 | `placement-state` | HEAD | hook `state_for_placement` | public-api-direct |
| 85 | `portable-storage-hopper` | HEAD | `horizon_client::game::machines::Game<'_>::hopper_suck` | renamed |
| 86 | `render-pose-trace` | HEAD | `horizon_client::game::native_block_entity_draw::Game<'_>::native_draw_model` | public-api-direct |
| 87 | `right-click` | HEAD | hook `right_click_block` | public-api-direct |
| 88 | `sandpaper-animation` | HEAD | hook `use_animation` | public-api-direct |
| 89 | `sandpaper-component` | HEAD | hook `component_types` | public-api-direct |
| 90 | `sandpaper-duration` | HEAD | hook `use_duration` | public-api-direct |
| 91 | `sandpaper-effects` | HEAD | hook `on_use_tick` | public-api-direct |
| 92 | `sandpaper-finish` | HEAD | hook `living_entity_use_item_finish` | public-api-direct |
| 93 | `sandpaper-release` | HEAD | hook `release_using` | public-api-direct |
| 94 | `sandpaper-start` | RETURN | hook `living_entity_use_item_start` | public-api-direct |
| 95 | `sandpaper-sync` | HEAD | hook `datapack_sync` | public-api-direct |
| 96 | `saw-processing-landing` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_item_after_vertical_collision` | public-api-direct |
| 97 | `schematic-command` | HEAD | hook `perform_command` | renamed |
| 98 | `schematic-register` | HEAD | hook `register_commands` | public-api-direct |
| 99 | `server-data` | HEAD | hook `server_data_loaded` | architectural |
| 100 | `sticker-client-state` | HEAD | `horizon_client::game::remote::Game<'_>::sync_block_entity` | public-api-direct |
| 101 | `super-glue-attack` | HEAD | hook `left_click_block` | public-api-direct |
| 102 | `super-glue-attack-input` | HEAD | hook `interaction_key` | renamed |
| 103 | `super-glue-attack-packet` | HEAD | hook `net_from_client` | architectural |
| 104 | `super-glue-outlines` | HEAD | `horizon_client::game::native_hooks::Game<'_>::native_world_primitives` | public-api-direct |
| 105 | `super-glue-placement-prediction` | RETURN | `horizon_client::game::remote::Game<'_>::remote_can_place` | engine-gap |
| 106 | `super-glue-player-tick` | HEAD | hook `player_tick` | renamed |
| 107 | `tick` | HEAD | hook `block_entity_tick` | public-api-direct |
| 108 | `ticks` | HEAD | hook `block_entity_ticks` | public-api-direct |
| 109 | `transmission-events` | HEAD | `horizon_client::game::Game<'_>::process_level_events` | architectural |
| 110 | `transmission-neighbor` | HEAD | hook `neighbor_changed` | public-api-direct |
| 111 | `transmission-next-tick` | HEAD | `horizon_client::game::block_ticks::Game<'_>::tick_blocks` | renamed |
| 112 | `update-tag` | HEAD | hook `block_entity_update_tag` | public-api-direct |
| 113 | `use-on` | HEAD | hook `use_item_on` | public-api-direct |
| 114 | `wheel-render-bounds` | HEAD | hook `block_entity_render_bounding_box` | public-api-direct |

## Limites

- Une correspondance dit qu'un point d'extension existe, pas que le port est fait : chaque remplacement architectural demande une réécriture et une validation en jeu.
- Les manques moteur listés supposent la surface du build ci-dessus ; ils doivent être revérifiés à chaque Nightly.
