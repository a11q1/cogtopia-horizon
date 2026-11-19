#!/usr/bin/env python3
"""Exercise bounded Create behavior in a disposable headless native world."""
import argparse
import json
import math
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
UPSTREAM = ROOT / "upstream/create-horizon"
sys.path.insert(0, str(UPSTREAM / "tools"))
from native_check_session import NativeCheckSession, wait_loaded


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client-bundle", type=Path)
    args = parser.parse_args()
    (UPSTREAM / ".local").mkdir(exist_ok=True)
    bundle = args.client_bundle or ROOT / "build/create-server"
    kind = "client" if args.client_bundle else "server"
    report_path = ROOT / "reports" / ("create-client-native-smoke.json" if args.client_bundle else "create-native-smoke.json")
    report = {"passed": False, "checks": [], "scope": "Native headless integration only; no Java comparison, rendering or multiplayer parity."}
    session = NativeCheckSession(
        bundle / ("horizon-client" if args.client_bundle else "horizon-engine"), bundle / ".local/horizon-client/26.3", bundle / "horizon-ctl",
        ROOT / "source-pack/overrides/mods/create-1.21.1-6.0.10.jar",
        name=f"cogtopia-{kind}-smoke", graphics=False, world="CogtopiaCreateSmoke")
    report["scratch"] = str(session.scratch)

    def record(text):
        report["checks"].append(text)
        report_path.write_text(json.dumps(report, indent=2) + "\n")

    try:
        with session as game:
            state = game.call("state")
            assert state["world"] == "CogtopiaCreateSmoke", state
            record("Fresh private headless world started with the native Create engine.")
            x, y, z = [math.floor(v) for v in state["player"]["position"]]
            y += 3
            motor, shaft, basin = (x, y, z), (x, y + 1, z), (x + 2, y, z)
            wait_loaded(game.call, [motor, shaft, basin])

            def command(text):
                reply = game.call("command", text)
                assert not any("Unknown block" in s or "not loaded" in s for s in reply.get("chat", [])), reply
                return reply

            command(f"setblock {x} {y} {z} create:creative_motor[facing=up]")
            command(f"setblock {x} {y + 1} {z} create:shaft[axis=y,waterlogged=false]")
            command(f"setblock {x + 2} {y} {z} create:basin[facing=down]")
            game.call("wait", 20)

            def check_machine_state():
                observed = game.call("block", *shaft)
                assert observed["state"].startswith("create:shaft["), observed
                data = " ".join(command(f"data get block {x} {y + 1} {z}").get("chat", []))
                match = re.search(r"\bSpeed:\s*(-?[\d.]+)", data)
                # Ordinary placement initializes a motor to 16 RPM. Editing its
                # NBT afterwards is not the same as using Create's value UI.
                assert match and abs(float(match[1])) == 16, data
                slots = game.call("container", *basin)["slots"]
                assert len(slots) == 18, slots
                return {"shaft_speed": float(match[1]), "basin_slots": len(slots)}

            report["first_start"] = check_machine_state()
            record("An ordinarily placed 16 RPM Creative Motor drives a shaft; the Basin exposes 18 slots.")
            game.restart()
            wait_loaded(game.call, [motor, shaft, basin])
            game.call("wait", 20)
            report["after_restart"] = check_machine_state()
            record("A real exit/restart restores the motor, shaft speed and Basin inventory shape.")
            report["passed"] = True
    except BaseException as error:
        report["error"] = str(error)
        raise
    finally:
        report["game_log"] = str(session.log)
        report["transcript"] = str(session.scratch / "transcript.json")
        report_path.write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
