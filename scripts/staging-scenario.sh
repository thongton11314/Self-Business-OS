#!/usr/bin/env bash
# CI only (#431): runs one stage of the real-world scenario (docs/scenario.md)
# on staging, through the manual "Scenario on staging" workflow.
#
# Every scenario person signs with a key derived from the staging deploy key, so
# the same people come back on each run and nothing is stored between stages.
# Whoever holds the deploy key controls staging already; the derived keys are
# app sign-ins only, never canister controllers, and the owner can take the
# runner's Admin role away in the app at any time.
#
# Needs: ICP_STAGING_DEPLOYER_PEM (GitHub secret in the staging environment).
# Usage: scripts/staging-scenario.sh <principal|setup|quarter|grant-admin>
# (grant-admin reads the sign-in ID from GRANT_PRINCIPAL, #658)
set -euo pipefail
cd "$(dirname "$0")/.."

stage="${1:?usage: $0 <principal|setup|quarter|grant-admin>}"
: "${ICP_STAGING_DEPLOYER_PEM:?missing secret ICP_STAGING_DEPLOYER_PEM}"
# shellcheck source=scripts/invariants.sh
source scripts/invariants.sh

export ICP_HOME
ICP_HOME="$(mktemp -d)"
trap 'rm -rf "$ICP_HOME"' EXIT
umask 077

# One secret for the scenario's keys, derived from (never equal to) the deploy key.
secret="$(printf '%s' "$ICP_STAGING_DEPLOYER_PEM" | sha256sum | cut -c1-64)"
secret="$(printf 'business-os-scenario/%s' "$secret" | sha256sum | cut -c1-64)"
echo "::add-mask::$secret"

printf "%s\n" "$ICP_STAGING_DEPLOYER_PEM" > "$ICP_HOME/deployer.pem"
unset ICP_STAGING_DEPLOYER_PEM
icp identity import ci-deployer --from-pem "$ICP_HOME/deployer.pem" --storage plaintext >/dev/null
rm -f "$ICP_HOME/deployer.pem"

cargo build -q -p integration-tests --bin scenario_staging --locked
SCENARIO_SECRET="$secret" ICP_BIN="$(command -v icp)" \
  target/debug/scenario_staging "$stage"

if [[ "$stage" == "quarter" ]]; then
  reply="$(icp canister call organization invariants '()' -e staging --identity ci-deployer --query)"
  if books_balance <<<"$reply"; then
    echo "| Every company's books balance (invariants) | passed | |" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
  else
    echo "| Every company's books balance (invariants) | **failed** | |" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
    echo "::error::The invariants check failed after the scenario."
    exit 1
  fi
fi
