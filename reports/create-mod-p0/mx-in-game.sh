#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server13/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
C forceload add 896 0
C setblock 901 64 0 create:basin
C setblock 901 65 0 create:mechanical_mixer
C setblock 902 65 0 create:creative_motor
C setblock 901 63 0 minecraft:hopper[facing=down]
C setblock 901 62 0 minecraft:chest
C create setrpm 16 902 65 0
sleep 2
echo "=== mix 3 wheat ==="
C create basin insert minecraft:wheat 3 901 64 0
sleep 4
C create basin info 901 64 0
C data get block 901 62 0 Items
echo "=== motor stopped, 3 wheat inserted ==="
C create setrpm 0 902 65 0
C create basin insert minecraft:wheat 3 901 64 0
sleep 4
C create basin info 901 64 0
C data get block 901 62 0 Items
echo "=== motor running again ==="
C create setrpm 16 902 65 0
sleep 4
C create basin info 901 64 0
C data get block 901 62 0 Items
echo "=== restart ==="
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create basin info 901 64 0
C data get block 901 62 0 Items
"$HS" --dir /work/create-run stop
