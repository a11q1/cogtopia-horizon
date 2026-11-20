#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server12/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
C forceload add 688 0
C setblock 700 64 0 create:belt[facing=east]
C setblock 701 64 0 create:belt[facing=east]
C setblock 702 64 0 minecraft:chest
sleep 1
echo "=== no kinetic source: belts hold ==="
C create belt insert minecraft:cobblestone 4 700 64 0
sleep 3
C create belt info 700 64 0
C data get block 702 64 0 Items
echo "=== motor at 699: power spreads ==="
C setblock 699 64 0 create:creative_motor
C create setrpm 16 699 64 0
sleep 8
C create belt info 700 64 0
C create belt info 701 64 0
C data get block 702 64 0 Items
echo "=== motor stopped: belts hold again ==="
C create setrpm 0 699 64 0
C create belt insert minecraft:cobblestone 4 700 64 0
sleep 3
C create belt info 700 64 0
C data get block 702 64 0 Items
echo "=== motor running again ==="
C create setrpm 16 699 64 0
sleep 8
C data get block 702 64 0 Items
echo "=== restart ==="
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C data get block 702 64 0 Items
C create belt info 700 64 0
"$HS" --dir /work/create-run stop
