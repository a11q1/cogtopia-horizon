#!/usr/bin/env python3
"""Reproduce the isolated pinned Create build without downgrading Horizon Launcher."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=("client", "server"))
    parser.add_argument("--jobs", type=int, default=1)
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    root = Path(__file__).resolve().parents[1]
    pins = json.loads((root / "targets.json").read_text())
    archive = root / f"tools/launcher-{pins['create_build_launcher']}.tar.gz"
    if hashlib.sha256(archive.read_bytes()).hexdigest() != pins["create_build_launcher_sha256"]:
        raise RuntimeError("Archived launcher checksum mismatch")
    launcher = root / f"tools/launcher-{pins['create_build_launcher']}/horizon-launcher"
    upstream = root / "upstream/create-horizon"
    revision = subprocess.check_output(["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True).strip()
    if revision != pins["create_rust_revision"]:
        raise RuntimeError("Create checkout does not match targets.json")
    # Keep development builds from monopolizing the user's interactive laptop.
    # A failed scope setup must fail the command, not silently remove these limits.
    command = ["systemd-run", "--user", "--scope", "--quiet",
               "--property=MemoryHigh=3G", "--property=MemoryMax=4G", "--property=CPUQuota=100%",
               "nice", "-n", "15", str(launcher), "native-build", str(upstream), "--version", pins["horizon_version"],
               "--trust-native-code", "--profile", "performance"]
    if args.target == "server":
        command += ["--server-output", str(root / "build/create-server")]
    else:
        command += ["--instance", pins["lab_instance"]]
    env = os.environ.copy()
    env["CARGO_BUILD_JOBS"] = str(args.jobs)
    env["RAYON_NUM_THREADS"] = "1"
    log = root / f"reports/create-{args.target}-build.log"
    started = time.time()
    print(f"Building pinned Create {args.target}; log: {log}", flush=True)
    with log.open("w") as stream:
        result = subprocess.run(command, env=env, stdout=stream, stderr=subprocess.STDOUT)
    record = {"command": command, "exit_code": result.returncode,
              "seconds": round(time.time() - started, 3), "horizon_revision": pins["horizon_revision"],
              "create_revision": revision,
              "resource_limits": {"memory_high_bytes": 3221225472, "memory_max_bytes": 4294967296,
                                  "cpu_quota": "100%", "nice": 15, "jobs": args.jobs},
              "scope": "Create foundation only; no Sable, Simulated, Aeronautics or addons are implemented by this build."}
    (root / f"reports/create-{args.target}-build-result.json").write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps(record, indent=2))
    return result.returncode


if __name__ == "__main__":
    sys.exit(main())
