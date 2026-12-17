#!/usr/bin/env bash
# CI only (decision 0093): the manual "Staging: create assistant gateway"
# workflow. Staging's main (organization) canister creates the assistant gateway
# (#522, #677) on its own subnet, paying from its own balance, with the same
# controllers it has itself, then staging gets back exactly the module it ran
# before. Staging only: it uses the CI staging deploy key, which controls
# staging and nothing else. It never installs code in the new canister; the next
# Deploy staging does that, once the id is in staging.ids.json.
#
#   scripts/staging-create-assistant.sh <dir> [cycles]
#
# <dir> holds the newest Deploy staging artifact (SHA256SUMS, organization.wasm)
# and staging-tools.wasm, the staging-tools variant built from the same commit.
# cycles: loaded into the gateway beyond the creation fee; default and most 1T.
# Needs ICP_STAGING_DEPLOYER_PEM and target/debug/staging_create_assistant.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
export BOS_ENV=staging
DIR="${1:?folder with the staging artifact and staging-tools.wasm}"
CYCLES="${2:-1000000000000}"
ID=ci-deployer
if ! [[ "$CYCLES" =~ ^[0-9]+$ ]] || (( CYCLES < 1 || CYCLES > 1000000000000 )); then
  echo "cycles is a number from 1 to 1000000000000 (1T)" >&2; exit 1
fi
[[ -x target/debug/staging_create_assistant ]] || { echo "build staging_create_assistant first" >&2; exit 1; }
: "${ICP_STAGING_DEPLOYER_PEM:?missing secret ICP_STAGING_DEPLOYER_PEM}"

export ICP_HOME
ICP_HOME="$(mktemp -d)"
(umask 077; printf "%s\n" "$ICP_STAGING_DEPLOYER_PEM" >"$ICP_HOME/deployer.pem")
unset ICP_STAGING_DEPLOYER_PEM
icp identity import "$ID" --from-pem "$ICP_HOME/deployer.pem" --storage plaintext >/dev/null
rm -f "$ICP_HOME/deployer.pem"
icp identity default "$ID"
scripts/staging-budget-guard.sh
source scripts/production-lib.sh
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"

# The organization canister's own controllers become the gateway's (0093): the
# owner identity, the owner's NNS principal (0021), the backup and this key.
# Every staging canister must have that same set (the owner asked), or nothing runs.
me="$(icp identity principal --identity "$ID")"
controllers_of() {
  icpe canister status "$1" --json | jq -r '
    [.. | objects | select(has("controllers")) | .controllers[]? | strings] | unique | .[]' |
    grep -E '^[a-z0-9]{5}(-[a-z0-9]{1,5})+$' || true
}
mapfile -t controllers < <(controllers_of organization)
for c in "${CANISTERS[@]}"; do
  [[ "$c" == assistant ]] && continue
  [[ "$(controllers_of "$c")" == "$(printf '%s\n' "${controllers[@]}")" ]] ||
    die "$c's controllers differ from the organization canister's; make them match (Add staging controller) and run this again"
done
(( ${#controllers[@]} >= 2 )) || die "couldn't read at least two controllers of the organization canister"
grep -qx "$me" < <(printf '%s\n' "${controllers[@]}") || die "the deploy key isn't among the organization canister's controllers"
note "Controllers for the gateway: ${controllers[*]}"

normal="$DIR/organization.wasm"
tools="$DIR/staging-tools.wasm"
want="$(want_hash "$DIR/SHA256SUMS" organization)"
[[ -s "$normal" && -s "$tools" ]] || die "missing organization.wasm or staging-tools.wasm in $DIR"
[[ "$(sha256sum "$normal" | cut -d' ' -f1)" == "$want" ]] || die "organization.wasm doesn't match SHA256SUMS"
runs_hash organization "$want" ||
  die "staging doesn't run the newest Deploy staging build; deploy staging first, then run this again."

restored=""
restore() {
  [[ -n "$restored" ]] && return 0
  note "Putting back the module staging ran before."
  icpe canister install organization --wasm "$normal" --mode upgrade --yes >/dev/null
  runs_hash organization "$want" || die "staging's organization module differs after putting it back; run Deploy staging."
  restored=1
  echo "- Staging runs its normal build again ($want)." >>"$summary"
}
trap 'restore || echo "::error::Could not put back the normal build; run Deploy staging." >&2' EXIT

note "Upgrading staging to the staging-tools build."
icpe canister install organization --wasm "$tools" --mode upgrade --yes >/dev/null
note "Creating the assistant gateway with $CYCLES cycles."
if new="$(ICP_BIN=icp ICP_IDENTITY="$ID" target/debug/staging_create_assistant "$CYCLES" "${controllers[@]}")"; then
  result=ok
else
  result=failed
fi
restore
if [[ "$result" == ok ]]; then
  {
    echo "### Staging: create assistant gateway"
    echo
    echo "The gateway canister is \`$new\`, on staging's subnet, with $CYCLES cycles and these controllers:"
    for c in "${controllers[@]}"; do echo "- \`$c\`"; done
    echo
    echo "Next: add \`\"assistant\": \"$new\"\` to \`.icp/data/mappings/staging.ids.json\` (PR for #677), merge it, then Deploy staging installs it."
  } >>"$summary"
  echo "Created: $new"
else
  echo "### Staging: create assistant gateway failed (see the log). No gateway id came back; the main canister refuses a second creation if one was made (decision 0093)." >>"$summary"
  exit 1
fi
