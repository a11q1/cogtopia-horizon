#!/usr/bin/env bash
set -euo pipefail

FIXED_HOST="aq0@100.77.61.32"
PVE_HOST="root@100.110.103.44"
PVE_CT_ID="137"
PREGEN_UNIT="cogtopia-earth-pregen-chain.service"

REMOTE_SERVER_DIR="/home/aq0/.local/share/horizon-launcher/servers/cogtopia-earth-pregen"
WORLD_NAME="earth24kdappledforests"
REMOTE_WORLD_DIR="${REMOTE_SERVER_DIR}/${WORLD_NAME}"
WORLD_REGION_REL="dimensions/minecraft/overworld/region"
EXPECTED_REGION_COUNT="1728"
REMOTE_ARCHIVE="/home/aq0/Downloads/Cogtopia-Earth26.3-Pregen.tar.zst"

PVE_TRANSFER_DIR="/var/lib/vz/cogtopia-transfer"
ARCHIVE_NAME="$(basename "${REMOTE_ARCHIVE}")"
PVE_ARCHIVE="${PVE_TRANSFER_DIR}/${ARCHIVE_NAME}"

CT_STAGE_DIR="/srv/cogtopia-horizon-staging"
CT_ARCHIVE="${CT_STAGE_DIR}/${ARCHIVE_NAME}"
CT_WORLD_DIR="${CT_STAGE_DIR}/${WORLD_NAME}"

log() {
    printf '%s %s\n' "$(date --iso-8601=seconds)" "$*"
}

fixed_ssh() {
    ssh -o BatchMode=yes -o ConnectTimeout=15 "${FIXED_HOST}" "$@"
}

pve_ssh() {
    ssh -o BatchMode=yes -o ConnectTimeout=15 "${PVE_HOST}" "$@"
}

log "Preflight: source world, CT137, free space, and staging targets"
fixed_ssh "test -f '${REMOTE_WORLD_DIR}/level.dat'"
pve_ssh "pct status '${PVE_CT_ID}' | grep -q '^status: running$'"
pve_ssh "pct exec '${PVE_CT_ID}' -- test ! -e '${CT_WORLD_DIR}'"
pve_ssh "test ! -e '${PVE_ARCHIVE}'"

log "Waiting for the two-area Horizon pregen chain to finish"
while fixed_ssh "systemctl --user is-active --quiet '${PREGEN_UNIT}'"; do
    fixed_ssh "systemctl --user status '${PREGEN_UNIT}' --no-pager -n 3" | tail -n 5 || true
    sleep 30
done

if fixed_ssh "systemctl --user is-failed --quiet '${PREGEN_UNIT}'"; then
    log "ERROR: pregen chain failed; refusing to transfer an incomplete world"
    fixed_ssh "systemctl --user status '${PREGEN_UNIT}' --no-pager -n 50" || true
    exit 1
fi

log "Pregen unit finished; checking that the Horizon server is stopped"
server_status="$(fixed_ssh "/home/aq0/Applications/horizon-launcher.AppImage servers run 'Cogtopia Earth Pregen' -- status")"
printf '%s\n' "${server_status}"
if ! grep -qi 'stopped' <<<"${server_status}"; then
    log "ERROR: Horizon server is not stopped; refusing to archive a live world"
    exit 1
fi

region_count="$(fixed_ssh "find '${REMOTE_WORLD_DIR}/${WORLD_REGION_REL}' -maxdepth 1 -type f -name 'r.*.*.mca' -printf . | wc -c")"
if [[ "${region_count}" != "${EXPECTED_REGION_COUNT}" ]]; then
    log "ERROR: expected ${EXPECTED_REGION_COUNT} overworld region files, got ${region_count}"
    exit 1
fi

log "Creating the compressed world archive on the fixed PC"
fixed_ssh "test ! -e '${REMOTE_ARCHIVE}'"
fixed_ssh "tar -C '${REMOTE_SERVER_DIR}' -cf - '${WORLD_NAME}' | zstd -T0 -3 -o '${REMOTE_ARCHIVE}'"

expected_sha="$(fixed_ssh "sha256sum '${REMOTE_ARCHIVE}'" | awk '{print $1}')"
archive_bytes="$(fixed_ssh "stat -c %s '${REMOTE_ARCHIVE}'")"
log "Archive ready: ${archive_bytes} bytes, SHA-256 ${expected_sha}"

log "Copying archive from fixed PC to the Proxmox host"
pve_ssh "install -d -m 0750 '${PVE_TRANSFER_DIR}'"
scp -3 -o BatchMode=yes -o ConnectTimeout=15 \
    "${FIXED_HOST}:${REMOTE_ARCHIVE}" \
    "${PVE_HOST}:${PVE_ARCHIVE}"

pve_sha="$(pve_ssh "sha256sum '${PVE_ARCHIVE}'" | awk '{print $1}')"
if [[ "${pve_sha}" != "${expected_sha}" ]]; then
    log "ERROR: Proxmox archive checksum mismatch"
    exit 1
fi

log "Pushing verified archive into CT137 staging"
pve_ssh "pct exec '${PVE_CT_ID}' -- install -d -m 0750 '${CT_STAGE_DIR}'"
pve_ssh "pct push '${PVE_CT_ID}' '${PVE_ARCHIVE}' '${CT_ARCHIVE}'"

ct_sha="$(pve_ssh "pct exec '${PVE_CT_ID}' -- sha256sum '${CT_ARCHIVE}'" | awk '{print $1}')"
if [[ "${ct_sha}" != "${expected_sha}" ]]; then
    log "ERROR: CT137 archive checksum mismatch"
    exit 1
fi

log "Extracting the verified archive in CT137 staging"
pve_ssh "pct exec '${PVE_CT_ID}' -- bash -lc \"zstd -dc '${CT_ARCHIVE}' | tar -C '${CT_STAGE_DIR}' -xf -\""

pve_ssh "pct exec '${PVE_CT_ID}' -- test -f '${CT_WORLD_DIR}/level.dat'"
ct_region_count="$(pve_ssh "pct exec '${PVE_CT_ID}' -- find '${CT_WORLD_DIR}/${WORLD_REGION_REL}' -maxdepth 1 -type f -name 'r.*.*.mca' -printf ." | wc -c)"
if [[ "${ct_region_count}" != "${EXPECTED_REGION_COUNT}" ]]; then
    log "ERROR: expected ${EXPECTED_REGION_COUNT} extracted overworld region files, got ${ct_region_count}"
    exit 1
fi

completion_text="archive=${ARCHIVE_NAME}\nsha256=${expected_sha}\nbytes=${archive_bytes}\nregions=${ct_region_count}\ncompleted=$(date --iso-8601=seconds)"
printf '%b\n' "${completion_text}" | pve_ssh "pct exec '${PVE_CT_ID}' -- tee '${CT_STAGE_DIR}/TRANSFER-COMPLETE.txt' >/dev/null"

log "Transfer complete and verified"
pve_ssh "pct exec '${PVE_CT_ID}' -- du -sh '${CT_STAGE_DIR}' '${CT_WORLD_DIR}'"
pve_ssh "pct exec '${PVE_CT_ID}' -- df -h '${CT_STAGE_DIR}'"
