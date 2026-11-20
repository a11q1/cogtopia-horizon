#!/usr/bin/env python3
# Copyright (c) 2026 Cogtopia contributors
# SPDX-License-Identifier: MIT
"""Classify every Create for Horizon mixin injection against a Horizon mod SDK surface.

Inputs: a create-horizon checkout's mixins/create/horizon-mixin.toml and the
surface.json shipped with a horizon-mod SDK build. Outputs a JSON inventory and
a Markdown report. Every claimed replacement is checked against the surface and
fails the run when absent; --strict also fails on an unclassified injection.
"""
import argparse
import hashlib
import json
from collections import Counter, defaultdict
from pathlib import Path
import sys
import tomllib

CATEGORIES = {
    "public-api-direct": "API publique directe : le hook courant fait le même travail",
    "renamed": "Hook renommé ou scindé : même concept, autre nom",
    "architectural": "Remplacement architectural : capacité, payload, contenu ou renderer",
    "engine-gap": "Manque moteur : aucun équivalent dans la surface courante",
    "unclassified": "Non classé : à instruire",
}

# Legacy named hooks absent from the current surface.
NAMED_REPLACEMENTS = {
    "block_entity_container": ("architectural",
        ["capability:horizon:items"],
        "Les conteneurs passent par la capacité ITEMS ; plus de hook de conteneur de block entity."),
    "destroy_block": ("renamed",
        ["hook:break_block", "hook:remove_block"],
        "break_block pour l'autorisation de casse, remove_block pour l'état laissé."),
    "frame": ("renamed",
        ["hook:render_frame_pre", "hook:render_frame_post"],
        "Deux hooks remplacent l'ancien point unique frame."),
    "hud": ("renamed",
        ["hook:render_gui_post", "hook:gui_layer_draw"],
        "HUD dessiné via les couches GUI ou render_gui_post."),
    "interaction_key": ("renamed",
        ["hook:interaction_key_mapping_triggered"],
        "Le mapping d'interaction déclenché remplace interaction_key."),
    "net_from_client": ("architectural",
        ["type:PayloadRegistrar", "hook:client_packet"],
        "Les canaux maison passent par l'API de payloads typés ; client_packet voit tous les paquets de jeu."),
    "net_from_server": ("architectural",
        ["type:PayloadRegistrar", "type:PayloadDeclaration"],
        "Les canaux maison passent par l'API de payloads typés côté serveur."),
    "perform_command": ("renamed",
        ["hook:run_mod_command"],
        "Exécution de commande de mod après permissions et arguments."),
    "place_block": ("renamed",
        ["hook:entity_place", "hook:on_block_placed_by"],
        "entity_place avant écriture, on_block_placed_by après placement final."),
    "player_tick": ("renamed",
        ["hook:player_tick_pre", "hook:player_tick_post"],
        "Tick joueur scindé avant/après."),
    "server_data_loaded": ("architectural",
        ["hook:data_pack_files", "hook:datapack_sync", "hook:add_server_reload_listeners"],
        "Les données serveur passent par les packs de données et les hooks de rechargement."),
    "tick": ("renamed",
        ["hook:level_tick_pre", "hook:level_tick_post", "hook:client_tick_pre", "hook:client_tick_post"],
        "Le tick générique est scindé par côté et par niveau."),
}

# Direct internal targets. Keys are exact target strings from the manifest.
TARGET_REPLACEMENTS = {
    "horizon_client::game::mods::content_root": ("architectural",
        ["hook:add_pack_finders", "hook:data_pack_files"],
        "Le contenu est déclaré via l'API de contenu 0.2 et les packs natifs, plus par dépaquetage manuel."),
    "horizon_client::game::remote::Game<'_>::remote_can_place": ("engine-gap",
        [],
        "Aucun hook de prédiction client du placement ; client_mining_predict ne couvre que le minage."),
    "horizon_client::game::native_hooks::Game<'_>::native_world_primitives": ("public-api-direct",
        ["hook:submit_custom_geometry"],
        "Géométrie non éclairée soumise par le mod ; convient aux contours du Super Glue."),
    "horizon_client::game::remote::Game<'_>::remote_block_reacts": ("engine-gap",
        [],
        "Aucun hook de réaction de bloc prédite côté client."),
    "horizon_client::game::native_hooks::Game<'_>::native_world_submit": ("public-api-direct",
        ["hook:world_drawn"],
        "Le dessin du monde expose désormais son contexte de rendu."),
    "horizon_client::game::machines::Containers<'_>::can_place": ("architectural",
        ["capability:horizon:items", "hook:inventory_move_item"],
        "Les règles d'insertion passent par la capacité ITEMS ; inventory_move_item couvre les transferts de hopper."),
    "horizon_client::game::block_entity_anims::Game<'_>::tick_block_entity_anims": ("public-api-direct",
        ["hook:block_entity_client_tick"],
        "Tick client par block entity."),
    "horizon_client_lib::animate_tick::block_animate_tick": ("public-api-direct",
        ["hook:block_entity_client_tick"],
        "L'animation se fait dans le tick client de la block entity."),
    "horizon_client::game::native_hooks::Game<'_>::native_item_after_vertical_collision": ("public-api-direct",
        ["hook:item_after_vertical_collision"],
        "Hook public du même nom, désormais sans préfixe native_."),
    "horizon_client::game::commands::Game<'_>::place_state": ("engine-gap",
        [],
        "Aucun hook avant remplacement de bloc par commande ; block_changed arrive après coup."),
    "horizon_client::game::saving::Game<'_>::save_level": ("public-api-direct",
        ["hook:level_save"],
        "Sauvegarde de niveau exposée."),
    "horizon_client::game::machines::Game<'_>::container_changed": ("public-api-direct",
        ["hook:contents_changed"],
        "Notification de contenu changé, côté serveur."),
    "horizon_client::game::lan::Game<'_>::tick_lan": ("architectural",
        ["hook:client_tick_post"],
        "L'hôte LAN n'est plus un point d'extension ; le travail doit passer par le tick client."),
    "horizon_client::game::native_block_entity_draw::Game<'_>::native_draw_model": ("public-api-direct",
        ["hook:block_entity_submit"],
        "Renderer de block entity enregistré ; plus de dessin de modèle intercepté."),
    "horizon_client::game::remote::Game<'_>::remote_block_entity_data": ("public-api-direct",
        ["hook:block_entity_data_received"],
        "Données de block entity reçues et fusionnées côté client."),
    "horizon_client::game::native_hooks::Game<'_>::native_custom_block_fluids": ("architectural",
        ["capability:horizon:fluids"],
        "Les fluides sont des capacités de bloc, plus un hook de fluides maison."),
    "horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_tanks": ("architectural",
        ["capability:horizon:fluids"],
        "Réservoirs exposés par la capacité FLUIDS."),
    "horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_fill": ("architectural",
        ["capability:horizon:fluids"],
        "Remplissage par la capacité FLUIDS."),
    "horizon_client::game::native_hooks::Game<'_>::native_custom_fluid_drain": ("architectural",
        ["capability:horizon:fluids"],
        "Vidage par la capacité FLUIDS."),
    "horizon_client::game::native_hooks::Game<'_>::native_stateful_block_entity": ("public-api-direct",
        ["hook:stateful_block_entity"],
        "Création de block entity sensible à l'état."),
    "horizon_client::game::native_hooks::GameLevel<'_>::native_block_entity_from_state": ("public-api-direct",
        ["hook:block_entity"],
        "Données initiales de la block entity créée avec son état."),
    "horizon_client::game::native_hooks::Game<'_>::native_item_interact_mob": ("public-api-direct",
        ["hook:item_interact_mob"],
        "Interaction item vers mob exposée."),
    "horizon_client::game::remote::Game<'_>::remote_use_item_on": ("engine-gap",
        [],
        "Aucun hook de prédiction client d'utilisation d'item sur bloc."),
    "horizon_client::game::remote::Game<'_>::remote_use_entity": ("engine-gap",
        [],
        "Aucun hook de prédiction client d'utilisation d'item sur entité."),
    "horizon_client::game::remote::hand_operated": ("renamed",
        ["hook:use_item_on"],
        "Le comportement du bloc répond lui-même à l'utilisation à main nue."),
    "horizon_client::game::native_hooks::Game<'_>::native_block_clone_item": ("public-api-direct",
        ["hook:clone_item_stack"],
        "Copie de l'item de bloc pour le pick-block."),
    "horizon_client_lib::save::decode_mod_block_entity": ("architectural",
        ["hook:block_entity_on_load", "hook:block_entity"],
        "Les données sauvegardées sont déclaratives ; on_load reçoit le block entity déjà restauré."),
    "horizon_client::game::Game<'_>::process_level_events": ("architectural",
        ["hook:level_tick_post"],
        "Pas de hook d'événements de niveau ; rafraîchir en fin de tick de niveau."),
    "horizon_client::game::block_ticks::Game<'_>::tick_blocks": ("renamed",
        ["hook:level_tick_pre"],
        "Pré-passe avant le tick du niveau et de ses blocs."),
    "horizon_client::game::machines::Game<'_>::hopper_eject_with_state": ("renamed",
        ["hook:prepare_hopper_transfer", "hook:hopper_inventory_search", "hook:inventory_move_item"],
        "Transferts de hopper exposés par trois hooks complémentaires."),
    "horizon_client::game::machines::Game<'_>::hopper_suck": ("renamed",
        ["hook:prepare_hopper_transfer", "hook:hopper_inventory_search"],
        "Aspiration de hopper couverte par prepare_hopper_transfer et hopper_inventory_search."),
    "horizon_client::game::lan_actions::Game<'_>::lan_guest_packet": ("engine-gap",
        [],
        "Aucun point d'extension pour intercepter un paquet d'invité LAN côté hôte."),
    "horizon_client::game::attachment_sync::Game<'_>::remote_attachment_sync": ("architectural",
        ["type:PayloadRegistrar", "type:ToClient"],
        "Les données de contraption doivent passer par un payload typé du mod."),
    "horizon_client::game::remote::Game<'_>::tick_remote_level": ("renamed",
        ["hook:level_tick_pre"],
        "Tick du niveau distant, avant la passe de tick."),
    "horizon_client::game::remote::Game<'_>::sync_block_entity": ("public-api-direct",
        ["hook:block_entity_data_received"],
        "Synchronisation de block entity reçue."),
    "horizon_client_render::streaming::take_resent_column": ("engine-gap",
        [],
        "Le streaming de colonnes n'expose aucun point de remplacement."),
    "horizon_client_render::streaming::Streaming::replace_remote": ("engine-gap",
        [],
        "Remplacement de colonne distante non exposé ; dépend du streaming."),
    "horizon_client::game::ghasts::Game<'_>::player_entity_collisions": ("engine-gap",
        [],
        "Aucun hook de collision joueur contre géométrie transformée ; entity_size ne règle qu'une AABB."),
    "horizon_client::game::ghasts::Game<'_>::item_entity_collisions": ("engine-gap",
        [],
        "Aucun hook de collision d'item contre géométrie transformée."),
    "horizon_client::game::item_entities::Game<'_>::tick_items": ("engine-gap",
        [],
        "Aucun tick d'entité item exposé pour le mouvement sur structure mobile."),
}


def load_surface(path):
    surface = json.loads(Path(path).read_text())
    ids = set()
    for key in ("hooks", "traits", "handles", "functions", "macros", "types",
                "parts", "capabilities", "behaviours"):
        for entry in surface.get(key, []):
            ids.add(entry["id"])
    return surface, ids


def classify(injection, ids):
    hook = injection.get("hook")
    target = injection.get("target")
    if hook:
        if f"hook:{hook}" in ids:
            return ("public-api-direct", [f"hook:{hook}"],
                    "Le hook existe sous le même nom dans la surface courante.", "high")
        if hook in NAMED_REPLACEMENTS:
            category, replacements, note = NAMED_REPLACEMENTS[hook]
            missing = [r for r in replacements if r not in ids]
            if missing:
                raise SystemExit(f"{injection['id']}: replacement(s) absent from surface: {missing}")
            return (category, replacements, note, "medium" if category != "public-api-direct" else "high")
        return ("unclassified", [], "Nom absent de la surface et de la table de correspondance.", "low")
    if target:
        if target in TARGET_REPLACEMENTS:
            category, replacements, note = TARGET_REPLACEMENTS[target]
            missing = [r for r in replacements if r not in ids]
            if missing:
                raise SystemExit(f"{injection['id']}: replacement(s) absent from surface: {missing}")
            return (category, replacements, note, "medium")
        return ("unclassified", [], "Cible interne sans correspondance connue.", "low")
    return ("unclassified", [], "Injection sans hook ni cible.", "low")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mixin", required=True, type=Path,
                        help="mixins/create/horizon-mixin.toml of a create-horizon checkout")
    parser.add_argument("--surface", required=True, type=Path,
                        help="surface.json of a horizon-mod SDK build")
    parser.add_argument("--out", required=True, type=Path, help="output directory")
    parser.add_argument("--sdk-json", type=Path, help="sdk.json of the same SDK build, for provenance")
    parser.add_argument("--strict", action="store_true", help="fail on unclassified injections")
    args = parser.parse_args()

    manifest_bytes = args.mixin.read_bytes()
    manifest = tomllib.loads(manifest_bytes.decode())
    surface, ids = load_surface(args.surface)
    sdk = json.loads(args.sdk_json.read_text()) if args.sdk_json else {}

    rows = []
    for injection in manifest["injection"]:
        category, replacements, note, confidence = classify(injection, ids)
        rows.append({
            "id": injection["id"],
            "kind": injection["kind"],
            "helper": injection["helper"],
            "hook": injection.get("hook"),
            "target": injection.get("target"),
            "category": category,
            "replacements": replacements,
            "note": note,
            "confidence": confidence,
        })

    counts = Counter(row["category"] for row in rows)
    if args.strict and counts.get("unclassified"):
        raise SystemExit(f"{counts['unclassified']} unclassified injections; see the report")

    report = {
        "schema": 1,
        "generated_by": "tools/audit_create_injections.py",
        "manifest": str(args.mixin),
        "manifest_sha256": hashlib.sha256(manifest_bytes).hexdigest(),
        "surface_hash": surface.get("hash"),
        "sdk_build": sdk.get("build"),
        "sdk_mixins": sdk.get("mixins"),        "counts": {
            "modules": len(manifest.get("module", [])),
            "injections": len(rows),
            "named_hooks": sum(1 for row in rows if row["hook"]),
            "unique_named_hooks": len({row["hook"] for row in rows if row["hook"]}),
            "direct_targets": sum(1 for row in rows if row["target"]),
            "unique_direct_targets": len({row["target"] for row in rows if row["target"]}),
            "bridges": len(manifest.get("bridge", [])),
            "by_category": dict(sorted(counts.items())),
        },
        "injections": rows,
    }
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "create-injections.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")

    lines = []
    lines.append("# Create → API Horizon : audit des injections\n")
    lines.append(f"Manifeste : `{args.mixin}`\n")
    lines.append(f"SHA-256 du manifeste : `{report['manifest_sha256']}`\n")
    build = report["sdk_build"] or {}
    build_label = f"{build.get('commit', 'inconnu')[:12]} ({build.get('date', '?')})" if build else "voir sdk.json"
    lines.append(f"Surface SDK : hash `{surface.get('hash')}`, build `{build_label}`\n")
    lines.append("\n## Synthèse\n\n")
    lines.append("| Catégorie | Injections | Part |\n|---|---:|---:|\n")
    total = len(rows)
    for category in ("public-api-direct", "renamed", "architectural", "engine-gap", "unclassified"):
        count = counts.get(category, 0)
        share = f"{100 * count / total:.1f}".replace(".", ",")
        lines.append(f"| {category} — {CATEGORIES[category]} | {count} | {share} % |\n")
    lines.append(f"\n{report['counts']['modules']} modules, {total} injections, "
                 f"{report['counts']['unique_named_hooks']} hooks nommés uniques, "
                 f"{report['counts']['unique_direct_targets']} cibles internes uniques, "
                 f"{report['counts']['bridges']} bridges.\n")

    lines.append("\n## Hooks nommés disparus\n\n")
    lines.append("| Hook legacy | Catégorie | Remplacement | Note |\n|---|---|---|---|\n")
    seen = set()
    for row in rows:
        hook = row["hook"]
        if not hook or hook in seen or row["category"] == "public-api-direct":
            continue
        seen.add(hook)
        repl = ", ".join(f"`{r}`" for r in row["replacements"]) or "—"
        lines.append(f"| `{hook}` | {row['category']} | {repl} | {row['note']} |\n")

    lines.append("\n## Cibles internes\n\n")
    lines.append("| Cible | Catégorie | Remplacement | Note |\n|---|---|---|---|\n")
    seen = set()
    for row in rows:
        target = row["target"]
        if not target or target in seen:
            continue
        seen.add(target)
        repl = ", ".join(f"`{r}`" for r in row["replacements"]) if row["replacements"] else "—"
        lines.append(f"| `{target}` | {row['category']} | {repl} | {row['note']} |\n")

    lines.append("\n## Les 114 injections\n\n")
    lines.append("| # | Injection | Type | Hook ou cible | Catégorie |\n|---:|---|---|---|---|\n")
    for index, row in enumerate(sorted(rows, key=lambda item: item["id"]), 1):
        hook = f"hook `{row['hook']}`" if row["hook"] else f"`{row['target']}`"
        lines.append(f"| {index} | `{row['id']}` | {row['kind']} | {hook} | {row['category']} |\n")

    lines.append("\n## Limites\n\n")
    lines.append("- Une correspondance dit qu'un point d'extension existe, pas que le port est fait :"
                 " chaque remplacement architectural demande une réécriture et une validation en jeu.\n")
    lines.append("- Les manques moteur listés supposent la surface du build ci-dessus ; ils doivent être"
                 " revérifiés à chaque Nightly.\n")
    (args.out / "create-injections.md").write_text("".join(lines))

    print(json.dumps({"counts": report["counts"], "out": str(args.out)}, indent=2))


if __name__ == "__main__":
    main()
