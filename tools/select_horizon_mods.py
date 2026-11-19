#!/usr/bin/env python3
"""Build the curated Cogtopia Horizon mod selection from the pack audit.

The source pack is never modified.  The generated keep list is a translation/build
manifest; deferred and removed jars stay in the original pack for later review.
"""

from __future__ import annotations

import csv
import io
import json
from collections import Counter, defaultdict
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
AUDIT = ROOT / "reports" / "pack-audit.json"
REPORT_CSV = ROOT / "reports" / "horizon-mod-selection.csv"
REPORT_MD = ROOT / "reports" / "horizon-mod-selection.md"
KEEP_LIST = ROOT / "reports" / "horizon-mod-keep.txt"

BASE_MODS = {"minecraft", "neoforge", "forge", "javafml"}

# These are the features wanted in the first Horizon multiplayer build.  Required
# dependencies are added from neoforge.mods.toml automatically below.
PRIMARY_BY_GROUP = {
    "core-physics": {
        "create",
        "sable",
        "aeronautics_bundled",
        "goingnuclear",
    },
    "create-machinery": {
        "create_dragons_plus",
        "stam1ocreatetweaks",
        "create_enchantment_industry",
        "createshufflefilter",
        "create_pattern_schematics",
        "railways",
        "createrailwaysnavigator",
        "powergrid",
    },
    "food": {
        "farmersdelight",
        "create_central_kitchen",
        "sliceanddice",
    },
    "storage": {
        "storagedrawers",
        "mr_storage_drawerscreatecompat",
        "sophisticatedbackpacks",
        "sophisticatedbackpackscreateintegration",
        "sophisticatedcore",
    },
    "claims-quests": {"ftbchunks", "ftblibrary", "ftbquests", "ftbteams"},
    "client-essentials": {
        "jade",
        "jadeaddons",
        "emi",
        "emi_loot",
        # JEI stays only as EMI's compatibility provider. EMI remains the visible UI.
        "jei",
        "appleskin",
    },
    "server-essentials": {
        "polymorph",
        "gravestone",
        "gravestonecurioscompat",
        "mr_auth",
        "voicechat",
    },
}

GROUP_REASON = {
    "core-physics": "Cogtopia's defining Create/Aeronautics gameplay; Going Nuclear supplies the selected reactor stack.",
    "create-machinery": "Selected Create extension with a distinct role in the engineering progression.",
    "food": "One coherent Farmer's Delight automation stack.",
    "storage": "Storage Drawers is fixed bulk storage; Sophisticated Backpacks is portable storage. Sophisticated Storage is excluded.",
    "claims-quests": "One coherent FTB stack for teams, claims and the existing quest progression.",
    "client-essentials": "Minimal gameplay UI. EMI is visible; JEI is retained only so EMI can consume JEI-only recipe plugins.",
    "server-essentials": "Authentication, recipe-conflict handling, death recovery and proximity voice.",
}

# KotlinForForge declares itself through its language provider and was not exposed as a
# normal mod id by the offline inventory. Slice & Dice requires it explicitly.
MANUAL_KEEP = {
    "kotlinforforge-5.11.0-all.jar": (
        "dependency",
        "Required by Slice & Dice; the audit cannot resolve its language-provider id.",
    )
}

REWRITE_NATIVE = {
    "kubejs-neoforge-2101.7.2-build.368.jar": "Replace the three pack scripts with small native Horizon declarations/hooks.",
    "rhino-2101.2.7-build.85.jar": "KubeJS JavaScript runtime; unnecessary after the three scripts are rewritten.",
}

HORIZON_EQUIVALENT = {
    "ImmediatelyFast-NeoForge-1.6.10+1.21.1.jar": "Java renderer optimization replaced by Horizon's renderer.",
    "entityculling-neoforge-1.10.5-mc1.21.1.jar": "Java entity-culling optimization replaced by Horizon's renderer.",
    "fast-ip-ping-v1.0.11-mc1.21.1-neoforge.jar": "Launcher/server-list optimization is not useful in the native build.",
    "ferritecore-7.0.3-neoforge.jar": "Java memory optimization is not applicable to the Rust engine.",
    "lithium-neoforge-0.15.4+mc1.21.1.jar": "Java game-logic optimization is not applicable to the Rust engine.",
    "modernfix-neoforge-5.27.14+mc1.21.1.jar": "Java loading and memory fixes are not applicable to the Rust engine.",
    "reeses-sodium-options-neoforge-2.2.0+mc1.21.1.jar": "Sodium settings screen without Sodium.",
    "sodium-extra-neoforge-0.8.7+mc1.21.1.jar": "Sodium extension without Sodium.",
    "sodium-neoforge-0.8.12-beta.2+mc1.21.1.jar": "Java renderer replacement superseded by Horizon.",
    "iris-neoforge-1.8.14-beta.1+mc1.21.1.jar": "Iris' Java/OpenGL pipeline is not Horizon's shader pipeline.",
    "iris-flywheel-compat-NeoForge-2.4.0.jar": "Compatibility bridge for Iris/Flywheel, both outside the curated Horizon path.",
    "BetterF3-11.0.3-NeoForge-1.21.1.jar": "Use Horizon's native debug HUD while it matures.",
    "Controlling-neoforge-1.21.1-19.0.5.jar": "Use Horizon's native controls/settings search.",
    "cwb-neoforge-3.0.0+mc1.21.jar": "Use Horizon's native display/window settings.",
    "inventoryessentials-neoforge-1.21.1-21.1.16.jar": "Use Horizon's native inventory helpers.",
    "justzoom_neoforge_2.1.0_MC_1.21.1.jar": "Use Horizon's native zoom mod/extra.",
    "lambdynamiclights-4.8.10+1.21.1.jar": "Use Horizon's native dynamic lights.",
    "spark-1.10.124-neoforge.jar": "Use Horizon's native performance capture and server metrics.",
    "VanillaBackport-neoforge-1.21.1-1.1.7.10.jar": "Horizon targets Minecraft 26.3, so this 1.21.1 vanilla backport duplicates the engine.",
    "copperagebackport-neoforge-1.21.1-0.1.4.jar": "Horizon 26.3 already contains the newer vanilla content this backports.",
    "AdvancementPlaques-1.21.1-neoforge-1.6.8.jar": "Keep Horizon's native advancement presentation for the first build.",
    "ToastControl-1.21.1-9.0.1.jar": "Keep Horizon's native toast behaviour for the first build.",
    "xaerominimap-neoforge-1.21.1-26.1.0.jar": "Use Horizon's native minimap instead of translating a second minimap.",
}

DROP_VISUAL = {
    "CustomSkinLoader_Universal-15.0.1.jar": "Very low translator coverage; use Horizon's account/skin path.",
    "chat_heads-0.15.2-neoforge-1.21.jar": "Cosmetic client feature deferred to keep the first build small.",
    "entity_model_features-3.2.4-1.21-neoforge.jar": "Java entity-model compatibility layer; rendering translation remains risky.",
    "entity_texture_features_1.21-neoforge-7.1.jar": "Java entity-texture compatibility layer; rendering translation remains risky.",
    "notenoughanimations-neoforge-1.12.4-mc1.21.1.jar": "Optional animation layer excluded from the first build.",
    "skinlayers3d-neoforge-1.11.2-mc1.21.1.jar": "Optional player rendering layer excluded from the first build.",
    "watut-neoforge-1.21.0-1.2.7.jar": "Optional player activity rendering/network layer excluded from the first build.",
}

DEFER_OPTIONAL = {
    "Design-n-Decor-1.21.1-2.2b.jar": "Factory decoration is outside the first playable Cogtopia Horizon build.",
    "DnDesires-1.21.1-2.3a-BETA.jar": "Factory decoration is outside the first playable Cogtopia Horizon build.",
    "copycats-3.0.4+mc.1.21.1-neoforge.jar": "Decorative shape variants are outside the first playable Cogtopia Horizon build.",
    "Create Encased-1.21.1-1.8.1.jar": "Decorative Create casing variants are outside the first playable Cogtopia Horizon build.",
}

DROP_DUPLICATE = {
    "bountiful-neoforge-8.0.0-beta.2.jar": "Use FTB Quests as the single quest system.",
    "create-new-age-1.2.0+neoforge-mc1.21.1.jar": "Use Power Grid for electricity and Going Nuclear for reactors.",
    "createaddition-1.6.0.jar": "Use Power Grid as the single electricity network.",
    "createdieselgenerators-1.21.1-1.3.14.jar": "Power generation overlaps the selected Power Grid/Going Nuclear progression.",
    "createliquidfuel-2.1.1-1.21.1.jar": "Fuel-power extension only supported the removed parallel generator stack.",
    "tfmg-1.2.0.jar": "Large parallel industrial/power tree; keep Create + Power Grid as the single engineering backbone.",
    "sophisticatedstorage-1.21.1-1.5.64.1881.jar": "Use Storage Drawers for fixed bulk storage; keep Sophisticated only for backpacks.",
    "sophisticatedstoragecreateintegration-1.21.1-0.1.17.132.jar": "Integration for the removed Sophisticated Storage jar.",
    "create_ratatouille-1.21.1-1.3.9-2.jar": "Use Farmer's Delight + Central Kitchen + Slice & Dice as the single food automation stack.",
    "createdeco-2.1.3.jar": "Factory decoration is outside the first playable Cogtopia Horizon build.",
    "create_hypertube-0.5.0-ALPHA-NEOFORGE.jar": "Fast transport overlaps the selected Create railway progression.",
    "create_jetpack-forge-5.1.2.jar": "Personal flight bypasses the selected Aeronautics vehicle progression.",
    "create_jetpack_curios-1.2.0-neoforge-1.21.1.jar": "Integration for the removed Create Jetpack.",
    "elytraslot-neoforge-9.0.2+1.21.1.jar": "Extra personal-flight slot is outside the Aeronautics-first progression.",
    "create-stuff-additions1.21.1_v2.1.4a.jar": "Overlapping personal equipment and gadgets; keep the engineering stack focused.",
    "extra_gauges-2.1.2.jar": "Create already supplies the selected speed/stress instrumentation.",
    "create_vibrant_vaults-0.3.2.jar": "Cosmetic variants of the existing Create item-vault storage.",
    "createcobblestone-1.4.11+neoforge-1.21.1-140.jar": "Duplicates vanilla/Create resource-generation contraptions.",
    "Terralith_1.21.1_v2.6.2_Neoforge.jar": "The imported Earth world supplies the terrain and biomes; do not run a second Overworld generator.",
    "tectonic-3.0.22-neoforge-21.1.jar": "The imported Earth world supplies the terrain shape; Tectonic would only affect newly generated seams.",
    "lithostitched-1.7.12-neoforge-21.1.jar": "World-generation library no longer required after Terralith and Tectonic are removed.",
}


def top_level_jars(audit: dict) -> list[dict]:
    return [jar for jar in audit["jars"] if "!/" not in jar["origin"]]


def filename(jar: dict) -> str:
    return jar["origin"].rsplit("/", 1)[-1]


def main() -> None:
    audit = json.loads(AUDIT.read_text())
    jars = top_level_jars(audit)
    by_id: dict[str, tuple[dict, dict]] = {}
    for jar in jars:
        for mod in jar["mods"]:
            by_id[mod["id"]] = (jar, mod)

    primary_group: dict[str, str] = {}
    for group, ids in PRIMARY_BY_GROUP.items():
        for mod_id in ids:
            if mod_id in primary_group:
                raise SystemExit(f"duplicate primary mod id: {mod_id}")
            primary_group[mod_id] = group

    selected_ids = set(primary_group)
    changed = True
    while changed:
        changed = False
        for mod_id in tuple(selected_ids):
            entry = by_id.get(mod_id)
            if entry is None:
                continue
            for dep in entry[1].get("dependencies", []):
                dep_id = dep["modId"]
                if dep.get("type") == "required" and dep_id not in BASE_MODS and dep_id not in selected_ids:
                    selected_ids.add(dep_id)
                    changed = True

    selected_files: set[str] = set(MANUAL_KEEP)
    file_groups: dict[str, set[str]] = defaultdict(set)
    for mod_id in selected_ids:
        entry = by_id.get(mod_id)
        if entry is None:
            continue  # Create's nested Flywheel/Ponder jars are handled with Create.
        name = filename(entry[0])
        selected_files.add(name)
        if mod_id in primary_group:
            file_groups[name].add(primary_group[mod_id])

    rows = []
    for jar in sorted(jars, key=lambda item: filename(item).lower()):
        name = filename(jar)
        mod_ids = ";".join(mod["id"] for mod in jar["mods"])
        if name in selected_files:
            groups = sorted(file_groups.get(name, {"dependency"}))
            group = ";".join(groups)
            if name in MANUAL_KEEP:
                reason = MANUAL_KEEP[name][1]
            elif groups == ["dependency"]:
                reason = "Required dependency of a selected gameplay mod."
            else:
                reason = " ".join(GROUP_REASON[g] for g in groups)
            action = "keep"
        elif name in REWRITE_NATIVE:
            action, group, reason = "rewrite-native", "scripts", REWRITE_NATIVE[name]
        elif name in HORIZON_EQUIVALENT:
            action, group, reason = "drop", "horizon-equivalent", HORIZON_EQUIVALENT[name]
        elif name in DROP_VISUAL:
            action, group, reason = "drop", "optional-visual", DROP_VISUAL[name]
        elif name in DEFER_OPTIONAL:
            action, group, reason = "defer", "optional-decoration", DEFER_OPTIONAL[name]
        elif name in DROP_DUPLICATE:
            action, group, reason = "drop", "duplicate-gameplay", DROP_DUPLICATE[name]
        else:
            action = "defer"
            group = "optional-or-unproven"
            reason = "Distinct or uncertain feature, but not required for the first Horizon multiplayer build."
        rows.append(
            {
                "jar": name,
                "mod_ids": mod_ids,
                "action": action,
                "group": group,
                "reason": reason,
            }
        )

    output = io.StringIO()
    writer = csv.DictWriter(output, fieldnames=["jar", "mod_ids", "action", "group", "reason"])
    writer.writeheader()
    writer.writerows(rows)
    REPORT_CSV.write_text(output.getvalue())

    kept = [row for row in rows if row["action"] == "keep"]
    KEEP_LIST.write_text("".join(f"overrides/mods/{row['jar']}\n" for row in kept))

    counts = Counter(row["action"] for row in rows)
    lines = [
        "# Cogtopia Horizon — sélection de mods",
        "",
        "Cette sélection est **non destructive** : le pack source et le serveur public ne sont pas modifiés. "
        "`horizon-mod-keep.txt` est la liste d'entrée du futur build traduit.",
        "",
        "## Résultat",
        "",
        f"- **{counts['keep']} JAR conservés** pour le premier build Horizon.",
        f"- **{counts['drop']} JAR retirés** car doublons, visuels optionnels ou remplacés par Horizon.",
        f"- **{counts['rewrite-native']} JAR remplacés par du natif** (KubeJS/Rhino).",
        f"- **{counts['defer']} JAR différés** : réintroduction seulement après la validation multijoueur du socle.",
        "",
        "## Arbitrages entre mods similaires",
        "",
        "| Besoin | Choix retenu | Écarté | Motif |",
        "|---|---|---|---|",
        "| Recettes | EMI visible + JEI en backend | Deux interfaces visibles | EMI masque JEI mais récupère les plugins qui n'existent qu'en JEI. |",
        "| Électricité | Power Grid | Create New Age, Crafts & Additions | Une seule simulation électrique ; Power Grid a aussi une compatibilité Sable. |",
        "| Nucléaire | Going Nuclear | Réacteur New Age, arbre TFMG | Going Nuclear reste le réacteur du pack et produit pour Power Grid. |",
        "| Stockage fixe | Storage Drawers | Sophisticated Storage | Un seul stockage fixe ; moins de menus et de block entities complexes. |",
        "| Stockage mobile | Sophisticated Backpacks | Autres sacs | Rôle distinct du stockage fixe, avec son intégration Create. |",
        "| Quêtes | FTB Quests | Bountiful | Préserve la progression existante et les équipes/claims FTB. |",
        "| Décoration industrielle | Aucune dans le premier build | Design n' Decor, Dreams & Desires, Copycats, Create Encased, Create Deco | Le MVP privilégie les systèmes jouables ; la décoration reste différée. |",
        "| Transport rapide | Create Railways | Hypertubes | Les trains restent le réseau longue distance du pack. |",
        "| Vol | Aeronautics | Create Jetpack, Elytra Slot | Le vol doit passer par les véhicules construits par les joueurs. |",
        "| Cuisine automatisée | Farmer's Delight + Central Kitchen + Slice & Dice | Ratatouille | Une seule pile de cuisine/automatisation. |",
        "| Monde | Earth Diamond Edition 1:1500 | Terralith, Tectonic, Lithostitched | Le terrain vient d'une sauvegarde complète, pas d'une seed ni d'un second générateur. |",
        "| Performance/client | Horizon natif | Sodium, Lithium, ModernFix, Iris, etc. | Ne pas traduire des optimisations écrites pour le moteur Java. |",
        "| Carte | Minimap Horizon | Xaero Minimap | Une seule minimap ; Xaero World Map reste différé séparément. |",
        "",
        "## JAR conservés",
        "",
    ]
    by_group: dict[str, list[str]] = defaultdict(list)
    for row in kept:
        by_group[row["group"]].append(row["jar"])
    for group in sorted(by_group):
        lines.append(f"### {group}")
        lines.append("")
        lines.extend(f"- `{name}`" for name in by_group[group])
        lines.append("")

    for title, action, group_filter in (
        ("Doublons retirés", "drop", "duplicate-gameplay"),
        ("Remplacés par Horizon", "drop", "horizon-equivalent"),
        ("Visuels optionnels retirés", "drop", "optional-visual"),
        ("À réécrire nativement", "rewrite-native", None),
        ("Différés", "defer", None),
    ):
        lines.append(f"## {title}")
        lines.append("")
        matching = [
            row
            for row in rows
            if row["action"] == action and (group_filter is None or row["group"] == group_filter)
        ]
        for row in matching:
            lines.append(f"- `{row['jar']}` — {row['reason']}")
        lines.append("")

    lines.extend(
        [
            "## Règles de réintroduction",
            "",
            "Un mod différé revient seulement s'il apporte un rôle absent, si ses dépendances sont ajoutées avec lui, "
            "et après un test serveur + deux clients couvrant sauvegarde, redémarrage et déchargement de chunks. "
            "Un mod de performance Java ne revient jamais dans le build Horizon.",
            "",
            "Le manifeste détaillé et les raisons machine-lisibles sont dans `horizon-mod-selection.csv`.",
            "",
        ]
    )
    REPORT_MD.write_text("\n".join(lines))

    print(
        f"selected {counts['keep']} / {len(rows)} jars; "
        f"drop {counts['drop']}, rewrite {counts['rewrite-native']}, defer {counts['defer']}"
    )


if __name__ == "__main__":
    main()
