#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server7/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
echo "=== existing gearshift with redstone on ==="
C create info 302 64 0
C create info 303 64 0
echo "=== redstone off ==="
C setblock 302 65 0 air
sleep 2
C create info 302 64 0
C create info 303 64 0
"$HS" --dir /work/create-run stop
