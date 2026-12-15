#!/usr/bin/env bash
# Weekly offsite backup (#34, decision 0017 #3): snapshots every production
# canister and downloads the snapshots to the owner's computer, with a SHA-256
# manifest. Owner only, run from their own computer.
#
#   scripts/backup-snapshots.sh [owner-identity] [backup-folder]
#
# The folder defaults to ~/business-os-backups/production/<UTC date>.
#
# 1. Freezes the app (read-only), records each backend's health, then stops,
#    snapshots and restarts each canister in turn (snapshots of stopped
#    canisters only), and lifts the freeze. The app is read-only for a minute
#    or two.
# 2. Downloads each snapshot (resumable: run the same command again after an
#    interruption and it continues where it stopped).
# 3. Writes SHA256SUMS over every downloaded file, then deletes the backup
#    snapshots from ICP: the copy is off ICP now, and release snapshots keep
#    their slots (ICP allows 10 per canister).
# 4. With BACKUP_AGE_RECIPIENT=age1... and BACKUP_OFFSITE_DIR=<cloud drive
#    folder>, also writes an age-encrypted copy there. The cloud drive only ever
#    holds encrypted files (0017 #3); the private key stays offline with you.
#
# Settings: BOS_ENV=staging to try it on staging (stays on your computer;
# nothing is written to any canister but the snapshots it deletes again).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
source scripts/production-lib.sh

ID="${1:-owner}"
DEST="${2:-$HOME/business-os-backups/$BOS_ENV/$(date -u +%Y-%m-%d)}"
mkdir -p "$DEST"
STATE="$DEST/state.tsv"   # canister  snapshot_id  downloaded|on-chain-deleted
umask 077

if [[ -f "$DEST/SHA256SUMS" ]]; then
  echo "$DEST is already complete. Check it with: (cd '$DEST' && sha256sum -c SHA256SUMS)"
  exit 0
fi

# 1. Snapshots (skipped on a re-run that already took them).
if [[ ! -s "$STATE" ]]; then
  note "Freezing the app (read-only) for the weekly backup."
  frozen=0
  if installed organization; then freeze true "weekly backup" && frozen=1; fi
  restore_app() {
    for c in "${CANISTERS[@]}"; do icpe canister start "$c" >/dev/null 2>&1 || true; done
    if (( frozen )) && [[ "${KEEP_FROZEN:-}" != 1 ]]; then freeze false || true; fi
  }
  trap 'echo "Backup stopped; starting canisters and lifting the freeze." >&2; restore_app' ERR
  mkdir -p "$DEST/health"
  for c in "${BACKEND_CANISTERS[@]}"; do
    icpe canister call "$c" health '()' --query >"$DEST/health/$c.txt"
  done
  : >"$STATE.partial"
  for c in "${CANISTERS[@]}"; do
    (( $(snapshot_count "$c") < ICP_SNAPSHOT_LIMIT )) || die "$c has $ICP_SNAPSHOT_LIMIT snapshots already (ICP's limit)."
    icpe canister stop "$c"
    id="$(icpe canister snapshot create "$c" --quiet | tail -n1 | tr -d '[:space:]')"
    icpe canister start "$c"
    [[ -n "$id" ]] || die "no snapshot id returned for $c"
    printf '%s\t%s\ttaken\n' "$c" "$id" >>"$STATE.partial"
    echo "  $c: snapshot $id"
  done
  mv "$STATE.partial" "$STATE"
  trap - ERR
  if (( frozen )) && [[ "${KEEP_FROZEN:-}" != 1 ]]; then freeze false; fi
  note "Snapshots taken; the app is writable again."
fi

# 2. Download (resumable).
while IFS=$'\t' read -r c id _; do
  resume=()
  [[ -d "$DEST/$c" ]] && resume=(--resume)
  note "Downloading $c ($id)."
  icpe canister snapshot download "$c" "$id" --output "$DEST/$c" "${resume[@]}"
done <"$STATE"

# 3. Manifest, then free the slots on ICP.
(cd "$DEST" && find "${CANISTERS[@]}" health -type f -print0 | sort -z | xargs -0 sha256sum) >"$DEST/SHA256SUMS.tmp"
mv "$DEST/SHA256SUMS.tmp" "$DEST/SHA256SUMS"
while IFS=$'\t' read -r c id _; do
  if snapshot_exists "$c" "$id"; then icpe canister snapshot delete "$c" "$id"; fi
done <"$STATE"
echo "Backup complete: $DEST"
echo "Check it any time with: (cd '$DEST' && sha256sum -c SHA256SUMS)"

# 4. Encrypted copy for the cloud drive.
if [[ -n "${BACKUP_AGE_RECIPIENT:-}" ]]; then
  : "${BACKUP_OFFSITE_DIR:?set BACKUP_OFFSITE_DIR to your cloud drive folder}"
  command -v age >/dev/null || die "install age (https://age-encryption.org) for the encrypted copy"
  out="$BACKUP_OFFSITE_DIR/business-os-$BOS_ENV-$(basename "$DEST").tar.age"
  tar -C "$(dirname "$DEST")" -cf - "$(basename "$DEST")" | age -r "$BACKUP_AGE_RECIPIENT" -o "$out.tmp"
  mv "$out.tmp" "$out"
  echo "Encrypted copy: $out (opens only with your age private key)"
fi
