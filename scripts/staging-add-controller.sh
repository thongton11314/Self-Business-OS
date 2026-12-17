#!/usr/bin/env bash
# CI only (#124): adds one principal as a controller of every staging canister,
# as the CI staging deploy key. Existing controllers are kept; this never
# removes one. Used so the owner's NNS app principal can see balances and top up
# staging from a phone.
#
# Needs: ICP_STAGING_DEPLOYER_PEM (GitHub secret in the staging environment).
# Usage: scripts/staging-add-controller.sh <principal>
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
canisters_for staging

principal="${1:?usage: $0 <principal>}"
# A textual principal: lowercase base32 groups of up to 5, separated by dashes.
if [[ ! "$principal" =~ ^[a-z2-7]{1,5}(-[a-z2-7]{1,5}){1,12}$ ]]; then
  echo "::error::That doesn't look like a principal (groups of letters and digits separated by dashes)."
  exit 1
fi
ids=.icp/data/mappings/staging.ids.json
[[ -s "$ids" ]] || { echo "::error::Staging canisters are not created yet."; exit 1; }
: "${ICP_STAGING_DEPLOYER_PEM:?missing secret ICP_STAGING_DEPLOYER_PEM (runbook step 3)}"

export ICP_HOME
ICP_HOME="$(mktemp -d)"
trap 'rm -rf "$ICP_HOME"' EXIT
umask 077
printf "%s\n" "$ICP_STAGING_DEPLOYER_PEM" > "$ICP_HOME/deployer.pem"
unset ICP_STAGING_DEPLOYER_PEM
icp identity import ci-deployer --from-pem "$ICP_HOME/deployer.pem" --storage plaintext >/dev/null
rm -f "$ICP_HOME/deployer.pem"

summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
echo "### Added \`$principal\` as a staging controller" >> "$summary"
for c in "${CANISTERS[@]}"; do
  icp canister settings update "$c" -e staging --identity ci-deployer --add-controller "$principal"
  echo "- $c ($(jq -r --arg c "$c" '.[$c]' "$ids"))" >> "$summary"
done
echo "Done: $principal now controls ${CANISTERS[*]} on staging, alongside the existing controllers."
