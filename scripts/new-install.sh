#!/usr/bin/env bash
# Sets up a new, separate Business OS install for another business (#126,
# decision 0022): its own canisters, data, owner and cycles. The owner runs this
# on their own computer. IT SPENDS CYCLES: --cycles is loaded into each of the 4
# new canisters (ICP keeps about 0.5T of each as the creation fee).
#
#   scripts/new-install.sh <install> <owner-identity> <backup-principal> --cycles <per-canister>
#   scripts/new-install.sh acme-bakery owner 2vxsx-...-cai --cycles 2t
#
# <install> is a short neutral name (lowercase letters, digits and dashes) that
# becomes the icp environment name. It is public (it's in icp.yaml), so use a
# code rather than the customer's legal name if that should stay private.
#
# 1. Adds the install to icp.yaml with production's settings, if it isn't there.
# 2. Creates its canisters on the confidential subnet with you and your backup
#    as controllers (scripts/create-canisters.sh), after you type its name.
# 3. Prints the next steps: commit, deploy the current release, invite its owner.
#
# Safe to re-run: an install already in icp.yaml is left alone, and canisters
# already created are kept, so a run that stopped part way only finishes.
# Nothing here touches another install's canisters or mapping.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() { echo "usage: $0 <install> <owner-identity> <backup-principal> --cycles <per-canister, e.g. 2t>" >&2; exit 1; }
INSTALL="${1:-}"; OWNER_IDENTITY="${2:-}"; BACKUP_PRINCIPAL="${3:-}"
[[ -n "$INSTALL" && -n "$OWNER_IDENTITY" && -n "$BACKUP_PRINCIPAL" ]] || usage
shift 3
CYCLES=""
while (($#)); do
  case "$1" in
    --cycles) CYCLES="${2:-}"; shift 2 || usage ;;
    *) usage ;;
  esac
done
[[ -n "$CYCLES" ]] || { echo "--cycles is required: choose how many cycles each canister starts with (for example 2t)." >&2; exit 1; }

[[ "$INSTALL" =~ ^[a-z][a-z0-9-]{1,29}$ && "$INSTALL" != *- ]] ||
  { echo "install name must be 2 to 30 lowercase letters, digits or dashes, starting with a letter" >&2; exit 1; }
case "$INSTALL" in
  staging | production | local | ic | directory | organization | files | frontend)
    echo "'$INSTALL' is reserved; pick another install name" >&2; exit 1 ;;
esac

has_env() { awk -v n="  - name: $1" '/^environments:/ { e = 1 } e && $0 == n { f = 1 } END { exit !f }' icp.yaml; }

if has_env "$INSTALL"; then
  echo "icp.yaml already has the $INSTALL install; keeping it."
else
  grep -q '&prod_backend' icp.yaml || { echo "icp.yaml has no production settings (&prod_backend) to copy" >&2; exit 1; }
  cat >>icp.yaml <<EOF

  # Customer install (#126, decision 0022), added by scripts/new-install.sh.
  # Same settings as production; deployed only by the owner.
  - name: $INSTALL
    network: ic
    canisters: [directory, organization, files, frontend]
    settings:
      directory: *prod_backend
      organization: *prod_backend
      files: *prod_backend
      frontend:
        freezing_threshold: 180d
EOF
  echo "Added the $INSTALL install to icp.yaml."
fi

CYCLES_PER_CANISTER="$CYCLES" scripts/create-canisters.sh "$INSTALL" "$OWNER_IDENTITY" "$BACKUP_PRINCIPAL"

cat <<EOF

Next steps for $INSTALL (docs/hosting-runbook.md, "New customer install"):
  1. Commit icp.yaml and .icp/data/mappings/$INSTALL.ids.json through a PR.
  2. Optional: its custom domains in frontend/domains/$INSTALL.txt.
  3. Deploy the current release:
       BOS_ENV=$INSTALL scripts/deploy-production.sh <vX.Y.Z> $OWNER_IDENTITY
  4. Invite its owner:
       scripts/install-owner-invite.sh $INSTALL $OWNER_IDENTITY
EOF
