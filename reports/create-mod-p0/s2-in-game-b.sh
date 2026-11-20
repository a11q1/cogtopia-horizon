#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
echo "=== true overstress ==="
C setblock 106 64 1 create:shaft[axis=x]
sleep 2
C create info 100 64 0
C create info 106 64 1
C setblock 106 64 1 air
sleep 2
C create info 100 64 0
echo "=== persistence of ratio and turn ==="
C create setrpm 32 100 64 0
C save-all >/dev/null
sleep 1
"$HS" --dir /work/create-run stop
sleep 3
"$HS" --dir /work/create-run start
sleep 18
C create info 100 64 0
C create info 102 64 1
C create info 104 64 2
echo "=== stop ==="
"$HS" --dir /work/create-run stop
