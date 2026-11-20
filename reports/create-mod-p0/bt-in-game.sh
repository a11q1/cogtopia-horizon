#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server10/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
C forceload add 496 0
C setblock 500 64 0 create:belt[facing=east]
C setblock 501 64 0 create:belt[facing=east]
C setblock 502 64 0 minecraft:chest
sleep 1
echo "=== insert 8 cobblestone at the first belt ==="
C create belt insert minecraft:cobblestone 8 500 64 0
sleep 2
C create belt info 500 64 0
C create belt info 501 64 0
C data get block 502 64 0 Items
echo "=== wait 8 s ==="
sleep 8
C create belt info 500 64 0
C create belt info 501 64 0
C data get block 502 64 0 Items
echo "=== restart ==="
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create belt info 500 64 0
C create belt info 501 64 0
C data get block 502 64 0 Items
"$HS" --dir /work/create-run stop
