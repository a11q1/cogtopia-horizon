#!/bin/bash
set -e
HS=/root/.local/share/horizon-launcher/versions/nightly-2026-11-19-5ef7734/horizon-server
C() { "$HS" --dir /work/create-run cmd "$@"; }
"$HS" --dir /work/create-run start
sleep 18
C create setrpm 1 100 64 0
C setblock 104 65 1 create:shaft[axis=y]
C setblock 104 64 0 create:shaft[axis=z]
sleep 2
C create info 100 64 0
C create info 104 65 1
C setblock 104 65 1 air
C setblock 104 64 0 air
sleep 2
C create info 100 64 0
"$HS" --dir /work/create-run stop
