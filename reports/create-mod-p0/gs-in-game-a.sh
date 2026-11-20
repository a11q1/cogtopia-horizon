#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server6/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
C forceload add 288 0
C setblock 300 64 0 create:creative_motor
C setblock 301 64 0 create:shaft[axis=x]
C setblock 302 64 0 create:gearshift[axis=x]
C setblock 303 64 0 create:shaft[axis=x]
C create setrpm 16 300 64 0
sleep 2
echo "=== gearshift off: +16 ==="
C create info 300 64 0
C create info 302 64 0
C create info 303 64 0
echo "=== gearshift on: downstream reverses ==="
C setblock 302 65 0 minecraft:redstone_block
sleep 2
C create info 300 64 0
C create info 302 64 0
C create info 303 64 0
echo "=== gearshift off again ==="
C setblock 302 65 0 air
sleep 2
C create info 303 64 0
echo "=== motor reversed, gearshift off: -16 ==="
C create setrpm -16 300 64 0
sleep 2
C create info 300 64 0
C create info 303 64 0
echo "=== motor reversed, gearshift on: +16 ==="
C setblock 302 65 0 minecraft:redstone_block
sleep 2
C create info 303 64 0
echo "=== persistence with redstone on ==="
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create info 300 64 0
C create info 303 64 0
"$HS" --dir /work/create-run stop
