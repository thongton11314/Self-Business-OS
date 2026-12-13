#!/usr/bin/env bash
# Prints the organization canister's table row counts ("table rows" lines) for
# the smoke test to compare after a deploy (#42). Prints nothing when the
# canister doesn't exist yet or doesn't answer `invariants` (an older release).
# Usage: scripts/table-counts.sh <environment> [--identity NAME] > FILE
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
source scripts/invariants.sh
ENV="${1:?environment}"; shift || true
out="$(icp canister call organization invariants '()' --query -e "$ENV" "$@" 2>/dev/null)" || exit 0
table_rows <<<"$out"
