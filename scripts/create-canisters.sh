#!/usr/bin/env bash
# Creates the Business OS canisters for one environment on the confidential subnet.
# The owner runs this on their own computer. IT SPENDS CYCLES: about 2T cycles
# (roughly $2.70) is loaded into each new canister, from which ICP takes the
# creation fee (about $0.70) and the rest stays as the canister's balance.
#
#   scripts/create-canisters.sh staging    <owner-identity> <backup-principal> <staging-deployer-principal>
#   scripts/create-canisters.sh production <owner-identity> <backup-principal>
#
# Afterwards, commit .icp/data/mappings/<env>.ids.json (it holds the canister IDs).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

ENV="${1:?staging or production}"
OWNER_IDENTITY="${2:?name of your icp identity, e.g. owner}"
BACKUP_PRINCIPAL="${3:?principal of your offline backup identity}"
DEPLOYER_PRINCIPAL="${4:-}"
CYCLES_PER_CANISTER="${CYCLES_PER_CANISTER:-2t}"
[[ "$ENV" == staging ]] && CYCLES_PER_CANISTER="${CYCLES_PER_CANISTER_STAGING:-1t}"

case "$ENV" in
  staging) [[ -n "$DEPLOYER_PRINCIPAL" ]] || { echo "staging needs the deployer principal" >&2; exit 1; } ;;
  production) [[ -z "$DEPLOYER_PRINCIPAL" ]] || { echo "production must not have a CI deployer controller" >&2; exit 1; } ;;
  *) echo "unknown environment: $ENV" >&2; exit 1 ;;
esac

OWNER_PRINCIPAL="$(icp identity principal --identity "$OWNER_IDENTITY")"
echo "Environment:   $ENV"
echo "Subnet:        $SEV_SUBNET (confidential)"
echo "Controllers:   $OWNER_PRINCIPAL (you), $BACKUP_PRINCIPAL (backup)${DEPLOYER_PRINCIPAL:+, $DEPLOYER_PRINCIPAL (CI, staging only)}"
echo "Cycles each:   $CYCLES_PER_CANISTER  x ${#CANISTERS[@]} canisters"
echo "Your balance:  $(icp cycles balance -n ic --identity "$OWNER_IDENTITY")"
read -r -p "Type the environment name to confirm: " answer
[[ "$answer" == "$ENV" ]] || { echo "Cancelled."; exit 1; }

controllers=(--controller "$OWNER_PRINCIPAL" --controller "$BACKUP_PRINCIPAL")
[[ -n "$DEPLOYER_PRINCIPAL" ]] && controllers+=(--controller "$DEPLOYER_PRINCIPAL")

for c in "${CANISTERS[@]}"; do
  icp canister create "$c" -e "$ENV" --identity "$OWNER_IDENTITY" \
    --subnet "$SEV_SUBNET" --cycles "$CYCLES_PER_CANISTER" "${controllers[@]}"
done

echo
echo "Created. Canister IDs are in .icp/data/mappings/${ENV}.ids.json; commit that file."
icp canister status -e "$ENV" --identity "$OWNER_IDENTITY" --id-only
