#!/usr/bin/env bash
# Restores every production canister to the snapshot taken just before the last
# deploy. Owner only. Data written since that snapshot is lost.
#
#   scripts/rollback-production.sh [owner-identity]
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
ID="${1:-owner}"
read -r -p "Roll production back to its last snapshot? Type 'rollback': " a
[[ "$a" == rollback ]] || { echo "Cancelled."; exit 1; }
for c in "${CANISTERS[@]}"; do
  snap="$(icp canister snapshot list "$c" -e production --identity "$ID" --json | jq -r '.[0].id')"
  icp canister stop "$c" -e production --identity "$ID"
  icp canister snapshot restore "$c" "$snap" -e production --identity "$ID"
  icp canister start "$c" -e production --identity "$ID"
  echo "$c restored to snapshot $snap"
done
scripts/smoke-test.sh production --identity "$ID"
