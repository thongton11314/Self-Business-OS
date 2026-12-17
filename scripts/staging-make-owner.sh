#!/usr/bin/env bash
# CI only (decision 0087): the manual "Staging: make owner now" workflow.
# Makes someone who already has access an owner of the staging organization at
# once, skipping the codes, emails and waits of the app's own offers, then puts
# back exactly the module staging ran before. Staging only: it uses the CI
# staging deploy key, which controls staging and nothing else.
#
#   scripts/staging-make-owner.sh <dir> <from> <to|handover> <owner|admin>
#
# <dir> holds the newest Deploy staging artifact (SHA256SUMS, organization.wasm)
# and staging-tools.wasm, the staging-tools variant built from the same commit.
# owner: <from> stays an owner too. admin: <from> becomes a Global Admin.
# Needs ICP_STAGING_DEPLOYER_PEM and target/debug/staging_make_owner.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
export BOS_ENV=staging
DIR="${1:?folder with the staging artifact and staging-tools.wasm}"
FROM="${2:?the current owner sign-in ID}"
TO="${3:?the new owner sign-in ID, or handover}"
THEN="${4:?owner or admin}"
ID=ci-deployer
[[ "$THEN" == owner || "$THEN" == admin ]] || { echo "the last argument is owner or admin" >&2; exit 1; }
[[ -x target/debug/staging_make_owner ]] || { echo "build staging_make_owner first" >&2; exit 1; }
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
note "Making the new owner."
if ICP_BIN=icp ICP_IDENTITY="$ID" target/debug/staging_make_owner "$FROM" "$TO" "$THEN"; then
  result=ok
else
  result=failed
fi
restore
if [[ "$result" == "ok" ]]; then
  {
    echo "### Staging: make owner now"
    echo
    if [[ "$TO" == handover ]]; then echo "The person in the open handover is now an owner of the staging organization (the handover is done)."; else echo "\`$TO\` is now an owner of the staging organization."; fi
    if [[ "$THEN" == admin ]]; then echo "\`$FROM\` is now a Global Admin."; else echo "\`$FROM\` stays an owner."; fi
  } >>"$summary"
else
  echo "### Staging: make owner now failed (see the log); nothing changed in the app." >>"$summary"
  exit 1
fi
