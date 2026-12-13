#!/usr/bin/env bash
# Reads every canister's cycles, memory and idle burn in an environment, works out
# the real burn since the last run, and flags what needs the owner:
#   - fewer than MIN_DAYS of cycles left above the freezing reserve
#   - a burn spike: real burn over SPIKE x the idle burn (a runaway timer, #151)
#
#   scripts/cycles-monitor.sh <environment> [--identity NAME]
#
# State (the last reading) lives in $MONITOR_STATE_DIR; the workflow keeps it in
# the Actions cache. The report goes to stdout and $GITHUB_STEP_SUMMARY, and to
# $MONITOR_REPORT if set. Exit 0: healthy. Exit 2: alert. Anything else: could
# not read (the workflow alerts on that too). Read-only: never tops up or changes
# a canister. See docs/hosting-runbook.md#cycles-monitoring (#155).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

ENV="${1:?environment}"; shift || true
STATE_DIR="${MONITOR_STATE_DIR:-.monitor}"
REPORT="${MONITOR_REPORT:-/dev/null}"
SPIKE="${MONITOR_SPIKE_FACTOR:-5}"
# Below this real burn per day (0.5T, about 35 staging upgrades), never call it
# a spike: busy deploy days are normal. The #151 timer burned about 3.6T a day.
SPIKE_FLOOR="${MONITOR_SPIKE_FLOOR_PER_DAY:-500000000000}"
case "$ENV" in
  production) MIN_DAYS="${MONITOR_MIN_DAYS:-60}"; FREEZE_DAYS=180 ;;
  *)          MIN_DAYS="${MONITOR_MIN_DAYS:-14}"; FREEZE_DAYS=30 ;;
esac
mkdir -p "$STATE_DIR"
now="$(date -u +%s)"

raw="$(icp canister status -e "$ENV" --json "$@")"
# icp-cli 1.10 prints one JSON object per canister, numbers as strings with "_".
rows="$(jq -rs '
  def num: if . == null then null else (tostring | gsub("[_,]"; "") | tonumber) end;
  [.. | objects | select(has("cycles"))]
  | .[] | [ (.name // .canister // .canister_name // .id // .canister_id // "?"),
            (.cycles | num),
            ((.idle_cycles_burned_per_day // .settings.idle_cycles_burned_per_day) | num // 0),
            ((.memory_size // .memory) | num // 0) ]
  | @tsv' <<<"$raw")"
count="$(grep -c . <<<"$rows" || true)"
if (( count < ${#CANISTERS[@]} )); then
  echo "::error::Read $count of ${#CANISTERS[@]} canisters in $ENV." >&2
  echo "$raw" >&2
  exit 1
fi

alert=0
{
  echo "### Cycles in $ENV ($(date -u +%Y-%m-%dT%H:%MZ))"
  echo
  echo "| Canister | Cycles | Idle burn/day | Real burn/day | Days left above reserve | Memory | |"
  echo "|---|---|---|---|---|---|---|"
} > "$STATE_DIR/report.md"

while IFS=$'\t' read -r name cycles idle mem; do
  last="$STATE_DIR/$ENV.$name"
  real=""
  if [[ -f "$last" ]]; then
    read -r t0 c0 < "$last"
    dt=$(( now - t0 ))
    # A rise is a top-up: no burn to measure this time.
    if (( dt >= 600 && c0 >= cycles )); then
      real=$(( (c0 - cycles) * 86400 / dt ))
    fi
  fi
  echo "$now $cycles" > "$last"

  per_day=$(( idle > ${real:-0} ? idle : ${real:-0} ))
  reserve=$(( idle * FREEZE_DAYS ))
  if (( per_day > 0 )); then
    left=$(( cycles > reserve ? (cycles - reserve) / per_day : 0 ))
  else
    left=99999
  fi

  flag=""
  if (( left < MIN_DAYS )); then
    flag="LOW: under $MIN_DAYS days"; alert=1
  fi
  if [[ -n "$real" ]] && (( real > SPIKE_FLOOR && real > idle * SPIKE )); then
    flag="${flag:+$flag; }SPIKE: ${SPIKE}x+ idle"; alert=1
  fi
  t() { awk -v c="$1" 'BEGIN { printf "%.3fT", c/1e12 }'; }
  printf '| %s | %s | %s | %s | %s | %s MB | %s |\n' \
    "$name" "$(t "$cycles")" "$(t "$idle")" "${real:+$(t "$real")}" "$left" \
    "$(( mem / 1000000 ))" "$flag" >> "$STATE_DIR/report.md"
done <<<"$rows"

{
  echo
  echo "Real burn is measured since the last reading (top-ups skip one reading). 1T cycles is about \$1.35."
} >> "$STATE_DIR/report.md"

cat "$STATE_DIR/report.md" | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}" > "$REPORT"
cat "$STATE_DIR/report.md"
exit $(( alert ? 2 : 0 ))
