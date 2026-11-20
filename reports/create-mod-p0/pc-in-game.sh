#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server11/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
C forceload add 592 0
C setblock 600 64 0 create:belt[facing=east]
C setblock 601 64 0 create:belt[facing=east]
C setblock 602 64 0 create:mechanical_press
C setblock 603 64 0 create:creative_motor
C setblock 602 63 0 minecraft:hopper[facing=down]
C setblock 602 62 0 minecraft:chest
C create setrpm 16 603 64 0
sleep 2
echo "=== feed 8 cobblestone ==="
C create belt insert minecraft:cobblestone 8 600 64 0
sleep 12
C create belt info 600 64 0
C create belt info 601 64 0
C create info 602 64 0
C data get block 602 62 0 Items
echo "=== restart ==="
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create info 602 64 0
C data get block 602 62 0 Items
"$HS" --dir /work/create-run stop
