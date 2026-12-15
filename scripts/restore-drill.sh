#!/usr/bin/env bash
# Quarterly restore drill (#34, decision 0017 #4): proves a downloaded backup
# boots, in a temporary drill canister that only the owner and the offline
# backup key control. Never staging: production data must never reach a
# canister the CI key controls. Owner only; spends about 1T cycles (~$1.35),
# most of which comes back when the drill canister is deleted.
#
#   scripts/restore-drill.sh <backup-folder> <backup-principal> [owner-identity] [canister]
#
# canister defaults to organization (the books).
# 1. Checks the backup against its SHA256SUMS.
# 2. Creates a drill canister on the confidential subnet with exactly two
#    controllers (you and the backup principal), uploads the snapshot, loads it
#    and starts it.
# 3. Checks health() matches what production reported when the backup was taken
#    (name, version, schema, audit event count).
# 4. Deletes the drill canister. If a check fails it is left for inspection and
#    the delete command is printed.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

DIR="${1:?backup folder from scripts/backup-snapshots.sh}"
BACKUP_PRINCIPAL="${2:?principal of the offline backup identity (runbook step 2)}"
ID="${3:-owner}"
CAN="${4:-organization}"
NET="${DRILL_NETWORK:-ic}"
die() { echo "ERROR: $*" >&2; exit 1; }
icpn() { icp "$@" -n "$NET" --identity "$ID"; }

[[ -d "$DIR/$CAN" && -f "$DIR/SHA256SUMS" ]] || die "$DIR is not a complete backup of $CAN."
echo "==> Checking the backup's SHA-256 manifest."
(cd "$DIR" && sha256sum --quiet -c SHA256SUMS) || die "the backup doesn't match its manifest."

OWNER="$(icp identity principal --identity "$ID")"
[[ "$BACKUP_PRINCIPAL" != "$OWNER" ]] || die "the backup principal must differ from your own."
echo "Drill: restore $CAN from $DIR into a new canister controlled only by"
echo "  $OWNER (you) and $BACKUP_PRINCIPAL (backup key). Spends about 1T cycles."
read -r -p "Type 'drill' to continue: " a
[[ "$a" == drill ]] || { echo "Cancelled."; exit 1; }

drill="$(icpn canister create --detached --subnet "$SEV_SUBNET" --cycles 1t \
  --controller "$OWNER" --controller "$BACKUP_PRINCIPAL" | tail -n1 | tr -d '[:space:]')"
[[ -n "$drill" ]] || die "no canister id returned."
# Belt and braces: never a staging or production canister.
if grep -qF "\"$drill\"" .icp/data/mappings/*.json 2>/dev/null; then
  die "$drill is a staging or production canister; stopping without writing to it."
fi
echo "==> Drill canister: $drill"
report="$DIR/drill-$(date -u +%Y%m%dT%H%M%SZ).txt"
keep() {
  echo "Drill FAILED: $1" | tee -a "$report" >&2
  echo "The drill canister $drill is left for inspection. Delete it when done:" >&2
  echo "  icp canister stop $drill -n $NET --identity $ID && icp canister delete $drill -n $NET --identity $ID" >&2
  exit 1
}

snap="$(icpn canister snapshot upload "$drill" --input "$DIR/$CAN" --quiet | tail -n1 | tr -d '[:space:]')" || keep "upload failed"
icpn canister stop "$drill" || keep "could not stop the drill canister"
icpn canister snapshot restore "$drill" "$snap" || keep "could not load the snapshot"
icpn canister start "$drill" || keep "could not start the drill canister"

got="$(icpn canister call "$drill" health '()' --query)" || keep "health() failed"
want="$(cat "$DIR/health/$CAN.txt" 2>/dev/null || true)"
{
  echo "Restore drill $(date -u +%Y-%m-%dT%H:%MZ): $CAN from $DIR into $drill"
  echo "Production at backup time: $want"
  echo "Drill canister:            $got"
} >"$report"
grep -q "canister = \"$CAN\"" <<<"$got" || keep "health() names a different canister"
# The heap size (#40) moves with every call, so it is left out of the match.
sans_heap() { tr '\n' ' ' | sed -E 's/heap_bytes = opt \(?[0-9_]+( : nat64)?\)?;? *//g; s/  +/ /g'; }
[[ -z "$want" || "$(sans_heap <<<"$got")" == "$(sans_heap <<<"$want")" ]] ||
  keep "health() differs from production at backup time"

icpn canister stop "$drill"
icpn canister delete "$drill"
echo "PASSED; drill canister deleted." | tee -a "$report"
echo "Report: $report. Add a line to the drill log in docs/hosting-runbook.md."
