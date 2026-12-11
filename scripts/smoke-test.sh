#!/usr/bin/env bash
# Calls health() on every backend canister in an environment and checks the
# reported name. Usage: scripts/smoke-test.sh <environment> [--identity NAME]
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
ENV="${1:?environment}"; shift || true
for c in "${BACKEND_CANISTERS[@]}"; do
  out="$(icp canister call "$c" health '()' -e "$ENV" "$@")"
  echo "$c: $out"
  grep -q "canister = \"$c\"" <<<"$out" || { echo "health check failed for $c" >&2; exit 1; }
done
echo "Smoke test passed for $ENV."
