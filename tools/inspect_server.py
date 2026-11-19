#!/usr/bin/env python3
"""Read-only server discovery. Prints only selected, non-secret metadata."""
from pathlib import Path
import json
import os


def properties(path):
    wanted = {"level-name", "server-port", "gamemode", "difficulty", "online-mode", "max-players",
              "view-distance", "simulation-distance", "motd"}
    values = {}
    for line in path.read_text(errors="replace").splitlines():
        if line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        if key in wanted:
            values[key] = value
    return values


roots = [Path(p) for p in ("/opt", "/var/opt", "/srv", "/home/crafty", "/crafty", "/root/agency_tools")]
found = []
seen = set()
for root in roots:
    if not root.exists():
        continue
    for current, dirs, files in os.walk(root):
        parent = Path(current)
        depth = len(parent.relative_to(root).parts)
        dirs[:] = [d for d in dirs if d not in {"node_modules", ".git", "libraries", "venv", ".venv",
                                                "region", "entities", "poi", "logs", "backups"}]
        if depth >= 7:
            dirs.clear()
        if "server.properties" not in files or parent in seen:
            continue
        seen.add(parent)
        props = properties(parent / "server.properties")
        level = props.get("level-name", "world")
        world = parent / level
        mods = sorted(p.name for p in (parent / "mods").glob("*.jar"))
        found.append({
            "folder": str(parent), "properties": props,
            "world": str(world), "world_present": (world / "level.dat").is_file(),
            "world_modified": (world / "level.dat").stat().st_mtime if (world / "level.dat").is_file() else None,
            "mod_count": len(mods), "key_mods": [m for m in mods if m.lower().startswith(
                ("create-1.", "create-aeronautics", "sable-", "kubejs-", "ftb-"))],
        })

processes = []
for proc in Path("/proc").iterdir():
    if not proc.name.isdigit():
        continue
    try:
        if (proc / "comm").read_text().strip() != "java":
            continue
        processes.append({"pid": int(proc.name), "cwd": str((proc / "cwd").resolve())})
    except (OSError, PermissionError):
        continue
print(json.dumps({"servers": found, "java_processes": processes}, indent=2))
