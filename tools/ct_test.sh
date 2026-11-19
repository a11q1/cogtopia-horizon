#!/usr/bin/env bash
# Run one crate's tests on the Proxmox build node (CT 152, cogtopia-horizon-agents).
#
#   tools/ct_test.sh <agent-name> <crate> [extra cargo args...]
#
# Each agent name gets its own copy of `crates/` and its own target directory,
# so parallel workstreams never race on Cargo locks or incremental state.
set -euo pipefail

if [ "$#" -lt 2 ]; then
    echo "usage: $0 <agent-name> <crate> [cargo args...]" >&2
    exit 2
fi

name=$1
crate=$2
shift 2

root=$(cd "$(dirname "$0")/.." && pwd)
host=${CT_HOST:-root@10.10.10.60}
remote="/work/agents/$name"

if ! ssh -o BatchMode=yes -o ConnectTimeout=5 "$host" true 2>/dev/null; then
    echo "build node $host unreachable; run locally with:" >&2
    echo "  CARGO_TARGET_DIR=/root/work/target cargo test -p $crate $*" >&2
    exit 3
fi

ssh -o BatchMode=yes "$host" "mkdir -p '$remote/crates' '/work/target/$name'"

rsync -a --delete \
    --exclude 'target/' \
    "$root/crates/" "$host:$remote/crates/"

ssh -o BatchMode=yes "$host" \
    "cd '$remote/crates' && CARGO_BUILD_JOBS='${CT_JOBS:-2}' CARGO_TARGET_DIR='/work/target/$name' cargo test -p '$crate' $*"
