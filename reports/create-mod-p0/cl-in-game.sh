#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server5/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
echo "=== clutch closed (no redstone) ==="
C forceload add 192 0
C setblock 200 64 0 create:creative_motor
C setblock 201 64 0 create:shaft[axis=x]
C setblock 202 64 0 create:clutch[axis=x]
C setblock 203 64 0 create:shaft[axis=x]
C create setrpm 16 200 64 0
sleep 2
C create info 200 64 0
C create info 202 64 0
C create info 203 64 0
echo "=== clutch open (redstone on) ==="
C setblock 202 65 0 minecraft:redstone_block
sleep 2
C create info 200 64 0
C create info 202 64 0
C create info 203 64 0
echo "=== clutch closed again ==="
C setblock 202 65 0 air
sleep 2
C create info 200 64 0
C create info 202 64 0
C create info 203 64 0
echo "=== persistence with redstone on ==="
C setblock 202 65 0 minecraft:redstone_block
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create info 200 64 0
C create info 202 64 0
C create info 203 64 0
"$HS" --dir /work/create-run stop
