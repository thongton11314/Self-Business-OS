#!/usr/bin/env bash
# Creates the first owner invite for an install (production or a customer
# install from scripts/new-install.sh) and writes the welcome link to a private
# file. The code is never printed. The owner runs this on their own computer, as
# a controller identity.
#
#   scripts/install-owner-invite.sh <install> [owner-identity]
#
# The link works once, within 24 hours; a new invite cancels the old one, and
# once the install has an owner the canister refuses new invites.
set -euo pipefail
cd "$(dirname "$0")/.."

INSTALL="${1:?usage: $0 <install> [owner-identity]}"
ID="${2:-owner}"
BOS_STATE_DIR="${BOS_STATE_DIR:-$HOME/.business-os}"
ids=".icp/data/mappings/$INSTALL.ids.json"
[[ -s "$ids" ]] || { echo "No canisters for $INSTALL yet ($ids is missing)." >&2; exit 1; }
frontend="$(jq -r '.frontend // empty' "$ids")"
[[ -n "$frontend" ]] || { echo "No frontend canister in $ids." >&2; exit 1; }

hide() { sed -E 's/[0-9a-f]{64}/<hidden>/g'; }
reply="$(icp canister call organization create_owner_invite '()' -e "$INSTALL" --identity "$ID" 2>&1)" || {
  echo "The canister call failed:" >&2
  hide <<<"$reply" >&2
  exit 1
}
code="$(grep -oE '"[0-9a-f]{64}"' <<<"$reply" | head -n1 | tr -d '"' || true)"
if [[ -z "$code" ]]; then
  echo "No invite was created. The canister said:" >&2
  hide <<<"$reply" >&2
  exit 1
fi

umask 077
mkdir -p "$BOS_STATE_DIR"
out="$BOS_STATE_DIR/$INSTALL-owner-invite.txt"
cat >"$out" <<EOF
Business OS owner invite ($INSTALL)

Open this link on the device you'll use, sign in with a passkey, name the business
and pick its time zone. It works once, within 24 hours. Creating another invite
cancels this one.

https://$frontend.icp0.io/welcome#$code
EOF
echo "Invite created. The link is in $out (only you can read it)."
echo "Send it to the new owner privately, then delete the file."
