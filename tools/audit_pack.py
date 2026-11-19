#!/usr/bin/env python3
"""Inspect a private bundled pack without executing mod code or modifying it."""
from __future__ import annotations

import argparse
import collections
import csv
import hashlib
import io
import json
from pathlib import Path
import re
import tomllib
import zipfile


def read_metadata(archive):
    names = set(archive.namelist())
    for manifest in ("META-INF/neoforge.mods.toml", "META-INF/mods.toml"):
        if manifest not in names:
            continue
        data = tomllib.loads(archive.read(manifest).decode("utf-8-sig"))
        dependencies = data.get("dependencies", {})
        mods = []
        for mod in data.get("mods", []):
            identity = mod.get("modId", "")
            mods.append({
                "id": identity,
                "name": mod.get("displayName", identity),
                "version": mod.get("version", ""),
                "license": data.get("license", "unspecified"),
                "loader": data.get("modLoader", ""),
                "dependencies": dependencies.get(identity, []),
            })
        nested = []
        if "META-INF/jarjar/metadata.json" in names:
            nested = [j["path"] for j in json.loads(archive.read("META-INF/jarjar/metadata.json"))["jars"]]
        return mods, nested
    if "fabric.mod.json" in names:
        data = json.loads(archive.read("fabric.mod.json"))
        return [{
            "id": data["id"], "name": data.get("name", data["id"]),
            "version": data.get("version", ""), "license": data.get("license", "unspecified"),
            "loader": "fabric", "environment": data.get("environment", "*"),
            "dependencies": [{"modId": k, "versionRange": v, "type": "required"}
                             for k, v in data.get("depends", {}).items()],
        }], [j["file"] for j in data.get("jars", [])]
    return [], []


def inspect_jar(raw, origin, depth=0):
    if depth > 6:
        raise ValueError(f"Nested JAR depth exceeded: {origin}")
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        mods, nested_paths = read_metadata(archive)
        names = archive.namelist()
        nested = []
        for name in nested_paths:
            nested.append(inspect_jar(archive.read(name), f"{origin}!/{name}", depth + 1))
        return {
            "origin": origin, "bytes": len(raw),
            "sha1": hashlib.sha1(raw).hexdigest(),
            "sha256": hashlib.sha256(raw).hexdigest(),
            "mods": mods, "class_count": sum(n.endswith(".class") for n in names),
            "asset_files": sum(n.startswith("assets/") and not n.endswith("/") for n in names),
            "data_files": sum(n.startswith("data/") and not n.endswith("/") for n in names),
            "nested": nested,
        }


PERFORMANCE = {"sodium", "sodium_extra", "sodiumextras", "reeses_sodium_options", "lithium",
               "ferritecore", "modernfix", "immediatelyfast", "entityculling", "fastipping"}
LIBRARIES = {"architectury", "balm", "kotlinforforge", "iceberg", "puzzleslib", "rhino",
             "ftblibrary", "framework", "geckolib", "cloth_config", "collective", "moonlight",
             "fzzy_config", "placebo", "curios", "caelus", "coroutil", "searchables", "konkrete",
             "kambrik", "dragonlib", "ash_api", "baguettelib", "ritchiesprojectilelib", "platform"}


def migration(row):
    ids = {m["id"] for m in row["mods"]}
    if "create" in ids:
        return "native-port-partial", "Upstream Create Rust exists; verify build API, machines, saves and multiplayer."
    if ids & {"sable", "aeronautics_bundled", "simulated", "aeronautics", "offroad"}:
        return "physics-runtime-required", "Physics, moving worlds, vehicles and networking require a native runtime port."
    if "kubejs" in ids:
        return "scripts-rewrite-required", "Translate the actual pack scripts and verify their events/registrations."
    if ids & PERFORMANCE:
        return "engine-equivalent-review", "Review the Horizon equivalent; Java optimization code cannot be executed."
    if ids & LIBRARIES:
        return "library-api-review", "Map the API required by dependents to Rust; a missing library is not automatically harmless."
    if ids & {"terralith", "tectonic", "lithostitched", "terrablender"}:
        return "worldgen-parity-required", "Inspect data vs custom generator code; verify seeds, dimensions and structures."
    if any("create" in x for x in ids) or ids & {"tfmg", "railways", "sliceanddice", "copycats", "powergrid", "goingnuclear"}:
        return "create-addon-runtime-required", "Requires its own behavior port and the supported Create Rust extension contract."
    return "runtime-port-review", "Inspect behavior and client/server requirements; asset import alone proves no gameplay compatibility."


def flatten(jar):
    yield jar
    for nested in jar["nested"]:
        yield from flatten(nested)


def audit(root, reports):
    index = json.loads((root / "modrinth.index.json").read_text())
    overrides = root / "overrides"
    jars = []
    for path in sorted((overrides / "mods").glob("*.jar")):
        entry = inspect_jar(path.read_bytes(), path.relative_to(root).as_posix())
        entry["migration_status"], entry["migration_reason"] = migration(entry)
        jars.append(entry)
    flattened = [inner for jar in jars for inner in flatten(jar)]
    providers = collections.defaultdict(list)
    for jar in flattened:
        for mod in jar["mods"]:
            providers[mod["id"]].append({"origin": jar["origin"], "version": mod["version"]})
    required = []
    for jar in flattened:
        for mod in jar["mods"]:
            for dep in mod["dependencies"]:
                if dep.get("type", "required" if dep.get("mandatory", True) else "optional") != "required":
                    continue
                required.append({"mod": mod["id"], "dependency": dep.get("modId"),
                                 "range": dep.get("versionRange", "*"), "side": dep.get("side", "BOTH")})
    platform = {"minecraft", "neoforge", "forge", "java", "fabricloader"}
    missing = [d for d in required if d["dependency"] not in providers and d["dependency"] not in platform]
    platform_issues = []
    actual_neoforge = index.get("dependencies", {}).get("neoforge", "")
    if re.fullmatch(r"\d+\.\d+\.\d+", actual_neoforge):
        for dep in required:
            if dep["dependency"] != "neoforge" or not isinstance(dep["range"], str):
                continue
            minimum = re.fullmatch(r"\[(\d+\.\d+\.\d+),\)", dep["range"])
            if minimum and tuple(map(int, actual_neoforge.split("."))) < tuple(map(int, minimum[1].split("."))):
                platform_issues.append({**dep, "actual": actual_neoforge,
                                        "issue": "Source pack NeoForge is below the mod's declared required minimum."})
    file_manifest = []
    for path in sorted(root.rglob("*")):
        if path.is_file():
            raw = path.read_bytes()
            file_manifest.append({"path": path.relative_to(root).as_posix(), "bytes": len(raw),
                                  "sha256": hashlib.sha256(raw).hexdigest()})
    report = {
        "pack": index, "top_level_jars": len(jars), "all_archives_including_nested": len(flattened),
        "declared_mod_ids_including_nested": len(providers),
        "migration_summary": dict(collections.Counter(j["migration_status"] for j in jars)),
        "required_dependencies": required,
        "unresolved_declared_dependencies": missing,
        "platform_version_issues": platform_issues,
        "duplicate_declared_ids": {k: v for k, v in providers.items() if len(v) > 1},
        "kubejs_scripts": [p.relative_to(overrides).as_posix() for p in sorted((overrides / "kubejs").rglob("*.js"))],
        "world_files": [f["path"] for f in file_manifest if f["path"].endswith("level.dat")],
        "jars": jars,
        "limitations": ["Offline metadata inventory; no Java bytecode or native library was executed.",
                        "Only simple numeric NeoForge [minimum,) ranges are checked; other dependency ranges and side behavior are not validated.",
                        "A migration category is a work queue, not a compatibility or parity verdict."],
    }
    reports.mkdir(parents=True, exist_ok=True)
    (reports / "pack-audit.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    (reports / "source-sha256.json").write_text(json.dumps(file_manifest, indent=2) + "\n")
    with (reports / "mods.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["jar", "mod_ids", "versions", "java_classes", "nested_jars", "migration_status", "reason", "sha256"])
        for jar in jars:
            writer.writerow([jar["origin"], ";".join(m["id"] for m in jar["mods"]),
                             ";".join(m["version"] for m in jar["mods"]), jar["class_count"], len(jar["nested"]),
                             jar["migration_status"], jar["migration_reason"], jar["sha256"]])
    summary = {k: v for k, v in report.items() if k not in {"jars", "required_dependencies", "pack"}}
    print(json.dumps(summary, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--reports", type=Path, required=True)
    args = parser.parse_args()
    audit(args.root.resolve(), args.reports.resolve())
