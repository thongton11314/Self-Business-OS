#!/usr/bin/env bash
# CI only (#120): asks the staging organization canister for a one-time owner
# invite, as the CI staging deploy key, and writes the welcome link to
# <out-dir>/owner-invite.txt. The code is never printed: it is masked in the log
# and kept out of the job summary.
#
# Needs: ICP_STAGING_DEPLOYER_PEM (GitHub secret in the staging environment).
# Usage: scripts/staging-owner-invite.sh <out-dir>
set -euo pipefail
cd "$(dirname "$0")/.."

out="${1:?usage: $0 <out-dir>}"
ids=.icp/data/mappings/staging.ids.json
: "${ICP_STAGING_DEPLOYER_PEM:?missing secret ICP_STAGING_DEPLOYER_PEM (runbook step 3)}"
[[ -s "$ids" ]] || { echo "::error::Staging canisters are not created yet."; exit 1; }
frontend="$(jq -r '.frontend // empty' "$ids")"
[[ -n "$frontend" ]] || { echo "::error::No frontend canister in $ids."; exit 1; }

export ICP_HOME
ICP_HOME="$(mktemp -d)"
trap 'rm -rf "$ICP_HOME"' EXIT
umask 077
printf "%s\n" "$ICP_STAGING_DEPLOYER_PEM" > "$ICP_HOME/deployer.pem"
unset ICP_STAGING_DEPLOYER_PEM
icp identity import ci-deployer --from-pem "$ICP_HOME/deployer.pem" --storage plaintext >/dev/null
rm -f "$ICP_HOME/deployer.pem"

reply="$(icp canister call organization create_owner_invite '()' -e staging --identity ci-deployer 2>&1)" || {
  echo "::error::The canister call failed."
  # A failed call has no code in it; show why without the raw reply, just in case.
  sed -E 's/[0-9a-f]{64}/<hidden>/g' <<<"$reply"
  exit 1
}
code="$(grep -oE "\"[0-9a-f]{64}\"" <<<"$reply" | head -n1 | tr -d "\"" || true)"
if [[ -z "$code" ]]; then
  echo "::error::No invite was created. The canister said:"
  sed -E 's/[0-9a-f]{64}/<hidden>/g' <<<"$reply"
  exit 1
fi
echo "::add-mask::$code"

mkdir -p "$out"
link="https://$frontend.icp0.io/welcome#$code"
cat > "$out/owner-invite.txt" <<EOF
Your Business OS staging owner invite

Open this link on the device you'll use, sign in with a passkey, name the business
and pick its time zone. It works once, within 24 hours. Creating another invite
cancels this one.

$link
EOF
{
  echo "### Staging owner invite created"
  echo
  echo "Download the **owner-invite** artifact below and open the link inside. It works once, within 24 hours, and the artifact is deleted after 1 day."
} >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
echo "Invite created; the link is in the owner-invite artifact."
