#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run stop >/dev/null 2>&1 || true
"$HS" --dir /work/create-run config set engine.path=/work/create-server4/horizon-engine
"$HS" --dir /work/create-run start
sleep 18
echo "=== migrated old network ==="
C create info 0 64 0
C create info 2 64 0
echo "=== build cog/gearbox line ==="
C forceload add 96 0
C setblock 100 64 0 create:creative_motor
C setblock 101 64 0 create:shaft[axis=x]
C setblock 102 64 0 create:cogwheel[axis=x]
C setblock 102 64 1 create:large_cogwheel[axis=x]
C setblock 103 64 1 create:shaft[axis=x]
C setblock 104 64 1 create:gearbox
C setblock 104 64 2 create:shaft[axis=z]
C create setrpm 16 100 64 0
sleep 2
C create info 100 64 0
C create info 102 64 0
C create info 102 64 1
C create info 103 64 1
C create info 104 64 2
echo "=== overstress at 1 rpm ==="
C create setrpm 1 100 64 0
C setblock 105 64 1 create:shaft[axis=x]
sleep 2
C create info 100 64 0
C create info 105 64 1
echo "=== remove extra shaft ==="
C setblock 105 64 1 air
sleep 2
C create info 100 64 0
