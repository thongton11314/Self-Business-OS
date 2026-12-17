#!/usr/bin/env bash
# Creates the Business OS canisters for one environment on the confidential subnet.
# The owner runs this on their own computer. IT SPENDS CYCLES: about 2T cycles
# (roughly $2.70) is loaded into each new canister, from which ICP takes the
# creation fee (about $0.70) and the rest stays as the canister's balance.
#
#   scripts/create-canisters.sh staging    <owner-identity> <backup-principal> <staging-deployer-principal>
#   scripts/create-canisters.sh production <owner-identity> <backup-principal>
#   CYCLES_PER_CANISTER=2t scripts/create-canisters.sh <install> <owner-identity> <backup-principal>
#
# <install> is a customer install added by scripts/new-install.sh (#126). It is
# set up like production (no CI controller) and needs CYCLES_PER_CANISTER: there
# is no default, so every install's spend is chosen on purpose.
#
# Safe to re-run: canisters already in the mapping are kept and listed, and only
# the missing ones are created (say, after a run that stopped part way).
#
# Afterwards, commit .icp/data/mappings/<env>.ids.json (it holds the canister IDs).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

ENV="${1:?staging, production or an install name}"
OWNER_IDENTITY="${2:?name of your icp identity, e.g. owner}"
BACKUP_PRINCIPAL="${3:?principal of your offline backup identity}"
DEPLOYER_PRINCIPAL="${4:-}"
MAPPING=".icp/data/mappings/${ENV}.ids.json"
canisters_for "$ENV"

case "$ENV" in
  staging)
    [[ -n "$DEPLOYER_PRINCIPAL" ]] || { echo "staging needs the deployer principal" >&2; exit 1; }
    CYCLES_PER_CANISTER="${CYCLES_PER_CANISTER_STAGING:-1t}" ;;
  production)
    [[ -z "$DEPLOYER_PRINCIPAL" ]] || { echo "production must not have a CI deployer controller" >&2; exit 1; }
    CYCLES_PER_CANISTER="${CYCLES_PER_CANISTER:-2t}" ;;
  *)
    # A customer install: it must already be an environment in icp.yaml.
    [[ "$ENV" =~ ^[a-z][a-z0-9-]{1,29}$ ]] || { echo "unknown environment: $ENV" >&2; exit 1; }
    awk -v n="  - name: $ENV" '/^environments:/ { e = 1 } e && $0 == n { f = 1 } END { exit !f }' icp.yaml ||
      { echo "unknown environment: $ENV (add it with scripts/new-install.sh)" >&2; exit 1; }
    [[ -z "$DEPLOYER_PRINCIPAL" ]] || { echo "an install must not have a CI deployer controller" >&2; exit 1; }
    [[ -n "${CYCLES_PER_CANISTER:-}" ]] || { echo "set CYCLES_PER_CANISTER (for example 2t): an install has no default spend" >&2; exit 1; } ;;
esac
[[ "$CYCLES_PER_CANISTER" =~ ^[0-9]+(\.[0-9]+)?[kmbt]?$ ]] || { echo "CYCLES_PER_CANISTER must look like 2t or 500b" >&2; exit 1; }

# Canisters this environment already has (from an earlier, maybe partial, run).
existing_id() {
  if [[ -s "$MAPPING" ]]; then jq -r --arg c "$1" '.[$c] // empty' "$MAPPING"; fi
}
missing=()
for c in "${CANISTERS[@]}"; do
  id="$(existing_id "$c")"
  if [[ -n "$id" ]]; then echo "Exists:        $c $id"; else missing+=("$c"); fi
done
if ((${#missing[@]} == 0)); then
  echo "Every $ENV canister exists already; nothing to create."
  exit 0
fi

OWNER_PRINCIPAL="$(icp identity principal --identity "$OWNER_IDENTITY")"
echo "Environment:   $ENV"
echo "Subnet:        $SEV_SUBNET (confidential)"
echo "Controllers:   $OWNER_PRINCIPAL (you), $BACKUP_PRINCIPAL (backup)${DEPLOYER_PRINCIPAL:+, $DEPLOYER_PRINCIPAL (CI, staging only)}"
echo "To create:     ${missing[*]}"
echo "Cycles each:   $CYCLES_PER_CANISTER  x ${#missing[@]} canisters"
echo "Your balance:  $(icp cycles balance -n ic --identity "$OWNER_IDENTITY")"
read -r -p "Type the environment name to confirm: " answer
[[ "$answer" == "$ENV" ]] || { echo "Cancelled."; exit 1; }

controllers=(--controller "$OWNER_PRINCIPAL" --controller "$BACKUP_PRINCIPAL")
[[ -n "$DEPLOYER_PRINCIPAL" ]] && controllers+=(--controller "$DEPLOYER_PRINCIPAL")

for c in "${missing[@]}"; do
  if ! icp canister create "$c" -e "$ENV" --identity "$OWNER_IDENTITY" \
    --subnet "$SEV_SUBNET" --cycles "$CYCLES_PER_CANISTER" "${controllers[@]}"; then
    echo >&2
    echo "Could not create $c. Created so far (in $MAPPING):" >&2
    for e in "${CANISTERS[@]}"; do id="$(existing_id "$e")"; [[ -z "$id" ]] || echo "  $e $id" >&2; done
    echo "Fix the cause (for example, top up cycles) and run the same command again: it creates only what is missing." >&2
    exit 1
  fi
done

echo
echo "Created. Canister IDs are in $MAPPING; commit that file."
icp canister status -e "$ENV" --identity "$OWNER_IDENTITY" --id-only
