#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server9/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
C forceload add 384 0
C setblock 400 64 0 create:creative_motor
C setblock 401 64 0 create:shaft[axis=x]
C setblock 402 64 0 create:mechanical_press
C create setrpm 16 400 64 0
sleep 2
echo "=== press connected ==="
C create info 400 64 0
C create info 402 64 0
echo "=== insert 3 cobblestone, run 4 s ==="
C create press insert minecraft:cobblestone 3 402 64 0
sleep 4
C create info 402 64 0
echo "=== stop the motor, insert 1 more ==="
C create setrpm 0 400 64 0
C create press insert minecraft:cobblestone 1 402 64 0
sleep 3
C create info 402 64 0
echo "=== run again ==="
C create setrpm 16 400 64 0
sleep 3
C create info 402 64 0
echo "=== restart ==="
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create info 400 64 0
C create info 402 64 0
"$HS" --dir /work/create-run stop
