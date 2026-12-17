#!/usr/bin/env bash
# Calls health() on every backend canister in an environment and checks the
# reported name, then checks the organization canister's invariants (#42): every
# company's books balance, and, given the table sizes from before the deploy, no
# table lost rows.
# Usage: scripts/smoke-test.sh <environment> [--before FILE] [--identity NAME]
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
source scripts/invariants.sh
ENV="${1:?environment}"; shift || true
canisters_for "$ENV"
BEFORE=""
if [[ "${1:-}" == --before ]]; then BEFORE="${2:?file}"; shift 2; fi
for c in "${BACKEND_CANISTERS[@]}"; do
  out="$(icp canister call "$c" health '()' --query -e "$ENV" "$@")"
  echo "$c: $out"
  grep -q "canister = \"$c\"" <<<"$out" || { echo "health check failed for $c" >&2; exit 1; }
done

if ! inv="$(icp canister call organization invariants '()' --query -e "$ENV" "$@" 2>&1)"; then
  # A release from before #42 (say, after a rollback) has no `invariants`.
  if grep -qiE "no (query |update )?method|method .*not found" <<<"$inv"; then
    echo "organization: no invariants in this release; skipped"
    echo "Smoke test passed for $ENV."
    exit 0
  fi
  echo "invariants failed: $inv" >&2
  exit 1
fi
# --query: icp-cli sends an update otherwise, which the canister refuses while
# frozen, and the deploy smoke-tests before lifting the freeze (#247).
books_balance <<<"$inv" || { echo "the books do not balance after the deploy: $inv" >&2; exit 1; }
echo "organization: books balance"
if [[ -n "$BEFORE" && -s "$BEFORE" ]]; then
  lost="$(table_rows <<<"$inv" | lost_rows "$BEFORE")"
  if [[ -n "$lost" ]]; then
    echo "tables lost rows in the deploy:" >&2
    echo "$lost" >&2
    exit 1
  fi
  echo "organization: no table lost rows"
fi
echo "Smoke test passed for $ENV."
