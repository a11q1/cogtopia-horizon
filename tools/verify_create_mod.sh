#!/bin/bash
# Verify one Create mod checkout on the CT152 build node.
#
# Usage: tools/verify_create_mod.sh [MOD_DIR] [REMOTE_NAME]
#   MOD_DIR      mod project to verify (default: mods/create)
#   REMOTE_NAME  scratch folder under /work on CT152 (default: verify-create)
#
# Runs horizon-mod check, fmt --check, tests, clippy -D warnings and build.
# Never exports a server, never touches /work/create* or another agent's folder.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MOD_DIR="${1:-$ROOT/mods/create}"
REMOTE_NAME="${2:-verify-create}"
PROXMOX="${PROXMOX_HOST:-root@100.110.103.44}"
CONTAINER="${CT_ID:-152}"

if [ ! -f "$MOD_DIR/horizon-mod.toml" ]; then
    echo "not a Horizon mod: $MOD_DIR" >&2
    exit 2
fi
case "$REMOTE_NAME" in
    create|create-*|agent-saw|agent-fan|agent-render)
        echo "refusing to reuse $REMOTE_NAME; pick a scratch name" >&2
        exit 2
        ;;
esac

WORK="$(mktemp -d)"
echo "scratch archive: $WORK" >&2
PARENT="$(dirname "$MOD_DIR")"
NAME="$(basename "$MOD_DIR")"
ARCHIVE="$WORK/$REMOTE_NAME.tgz"

tar czf "$ARCHIVE" --exclude=target --exclude=.horizon -C "$PARENT" "$NAME"
scp -q "$ARCHIVE" "$PROXMOX:/tmp/$REMOTE_NAME.tgz"

ssh "$PROXMOX" "pct push $CONTAINER /tmp/$REMOTE_NAME.tgz /tmp/$REMOTE_NAME.tgz && pct exec $CONTAINER -- bash -lc 'set -e
mkdir -p /work/$REMOTE_NAME
tar xzf /tmp/$REMOTE_NAME.tgz -C /work/$REMOTE_NAME --strip-components=1
cd /work/$REMOTE_NAME
echo \"== check ==\"
cargo horizon-mod check
echo \"== fmt ==\"
cargo fmt --package mod-create -- --check
echo \"== test ==\"
cargo test --package mod-create
echo \"== clippy ==\"
cargo clippy --package mod-create --all-targets -- -D warnings
echo \"== build ==\"
cargo horizon-mod build
sha256sum target/horizon-mod/*.hmod
ls -l target/horizon-mod/*.hmod'"
