#!/usr/bin/env bash
# Keeps staging hosting spend under the monthly cap (default about $2).
#
# Spend this month = (total cycles across staging canisters at the first deploy
# of the month) - (total now). The baseline lives in $BUDGET_STATE_DIR, which
# the workflow persists per calendar month with actions/cache. If anything
# cannot be measured, the guard fails closed and the deploy is skipped.
#
# The pipeline's deploy key can only upgrade staging canisters. It never tops
# them up or creates canisters, so the most it can ever spend is what the owner
# loaded into staging.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

CAP="${STAGING_MONTHLY_CYCLES_CAP:-$STAGING_MONTHLY_CYCLES_CAP_DEFAULT}"
STATE_DIR="${BUDGET_STATE_DIR:-.budget}"
MONTH="$(date -u +%Y-%m)"
mkdir -p "$STATE_DIR"

status_json="$(icp canister status -e staging --json)"
# Sum every "cycles" number in the status output (one per canister).
total="$(jq -s '[.. | objects | .cycles? | select(. != null) | tostring | gsub("[_,]"; "") | tonumber] | add // empty' <<<"$status_json")"
count="$(jq -s '[.. | objects | select(has("cycles"))] | length' <<<"$status_json")"
if [[ -z "$total" || "$count" -lt "${#CANISTERS[@]}" ]]; then
  echo "::error::Could not read cycle balances for all staging canisters; skipping deploy."
  echo "$status_json" >&2
  exit 1
fi

baseline_file="$STATE_DIR/$MONTH.baseline"
last_file="$STATE_DIR/$MONTH.last"
[[ -f "$baseline_file" ]] || echo "$total" > "$baseline_file"
baseline="$(cat "$baseline_file")"
# A rise since the last deploy is a top-up, not negative spend: move the baseline
# up by it, so cycles the owner adds don't hide what was already spent (#155).
if [[ -f "$last_file" ]]; then
  last="$(cat "$last_file")"
  if (( total > last )); then
    baseline=$(( baseline + total - last ))
    echo "$baseline" > "$baseline_file"
  fi
fi
echo "$total" > "$last_file"
spent=$(( baseline > total ? baseline - total : 0 ))

fmt() { awk -v c="$1" 'BEGIN { printf "%.3fT cycles (~$%.2f)", c/1e12, c/1e12*1.35 }'; }
{
  echo "### Staging budget ($MONTH)"
  echo "- Spent this month: $(fmt "$spent")"
  echo "- Cap: $(fmt "$CAP")"
  echo "- Balance across canisters: $(fmt "$total")"
} | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"

if (( spent >= CAP )); then
  echo "::error::Staging has used its monthly hosting budget. Deploys resume next month, or raise STAGING_MONTHLY_CYCLES_CAP."
  exit 1
fi
