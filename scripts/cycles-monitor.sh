#!/usr/bin/env bash
# Reads every canister's cycles, memory and idle burn in an environment, works out
# the real burn since the last run, and flags what needs the owner:
#   - fewer than MIN_DAYS of cycles left above the freezing reserve
#   - a burn spike: real burn over SPIKE x the idle burn (a runaway timer, #151)
#   - a backend's Wasm heap over HEAP_PCT (70) percent of its Wasm memory limit,
#     read from the public health() query (#40)
#   - status unreadable for UNREADABLE_DAYS (2) days in a row (#40)
#
#   scripts/cycles-monitor.sh <environment> [--identity NAME]
#
# State (the last reading) lives in $MONITOR_STATE_DIR; the workflow keeps it in
# the Actions cache. The report goes to stdout and $GITHUB_STEP_SUMMARY, and to
# $MONITOR_REPORT if set. Exit 0: healthy. Exit 2: alert. Anything else: could
# not read this time (an alert once it lasts UNREADABLE_DAYS). Read-only: never
# tops up or changes a canister. See docs/hosting-runbook.md#cycles-monitoring
# (#155, #40).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

ENV="${1:?environment}"; shift || true
canisters_for "$ENV"
STATE_DIR="${MONITOR_STATE_DIR:-.monitor}"
REPORT="${MONITOR_REPORT:-/dev/null}"
SPIKE="${MONITOR_SPIKE_FACTOR:-5}"
# Below this real burn per day (0.5T, about 35 staging upgrades), never call it
# a spike: busy deploy days are normal. The #151 timer burned about 3.6T a day.
SPIKE_FLOOR="${MONITOR_SPIKE_FLOOR_PER_DAY:-500000000000}"
HEAP_PCT="${MONITOR_HEAP_PERCENT:-70}"
UNREADABLE_DAYS="${MONITOR_UNREADABLE_DAYS:-2}"
# Wasm memory limit when a canister has none set: wasm32's 4 GiB.
HEAP_LIMIT_DEFAULT=4294967296
case "$ENV" in
  # Staging is the test copy; production and customer installs (#126) share
  # production's settings in icp.yaml.
  staging) MIN_DAYS="${MONITOR_MIN_DAYS:-14}"; FREEZE_DAYS=30 ;;
  *)       MIN_DAYS="${MONITOR_MIN_DAYS:-60}"; FREEZE_DAYS=180 ;;
esac
mkdir -p "$STATE_DIR"
now="$(date -u +%s)"

# Status unreadable: fail this run; alert once it has lasted UNREADABLE_DAYS.
unreadable() {
  local since="$STATE_DIR/$ENV.unreadable-since" first
  [[ -s "$since" ]] || echo "$now" >"$since"
  first="$(cat "$since")"
  echo "::error::Could not read canister status in $ENV: $1" >&2
  if (( now - first >= UNREADABLE_DAYS * 86400 )); then
    {
      echo "### Cycles in $ENV: status unreadable"
      echo
      echo "The monitor hasn't been able to read canister status since $(date -u -d "@$first" +%Y-%m-%dT%H:%MZ 2>/dev/null || echo "$first") (over $UNREADABLE_DAYS days)."
      echo "Last error: \`$(head -n 1 <<<"$1" | cut -c1-200)\`"
      echo
      echo "Check that the monitor key is still a status viewer of every canister (runbook, Cycles monitoring)."
    } | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}" >"$REPORT"
    exit 2
  fi
  exit 1
}

raw="$(icp canister status -e "$ENV" --json "$@" 2>&1)" || unreadable "$raw"
# icp-cli 1.10 prints one JSON object per canister, numbers as strings with "_".
rows="$(jq -rs '
  def num: if . == null then null else (tostring | gsub("[_,]"; "") | tonumber) end;
  [.. | objects | select(has("cycles"))]
  | .[] | [ (.name // .canister // .canister_name // .id // .canister_id // "?"),
            (.cycles | num),
            ((.idle_cycles_burned_per_day // .settings.idle_cycles_burned_per_day) | num // 0),
            ((.memory_size // .memory) | num // 0),
            ((.settings.wasm_memory_limit // null) | num // 0) ]
  | @tsv' <<<"$raw")"
count="$(grep -c . <<<"$rows" || true)"
if (( count < ${#CANISTERS[@]} )); then
  echo "$raw" >&2
  unreadable "read $count of ${#CANISTERS[@]} canisters (is the key a status viewer of each?)"
fi
rm -f "$STATE_DIR/$ENV.unreadable-since"

# Wasm heap in bytes from a backend's public health() query; empty if unknown.
heap_of() {
  local out
  out="$(icp canister call "$1" health '()' --query -e "$ENV" "${ARGS[@]}" </dev/null 2>/dev/null)" || return 0
  tr '\n' ' ' <<<"$out" | grep -oE 'heap_bytes = opt \(?[0-9_]+' | sed -E 's/.*[ (]//; s/_//g'
}
ARGS=("$@")

alert=0
{
  echo "### Cycles in $ENV ($(date -u +%Y-%m-%dT%H:%MZ))"
  echo
  echo "| Canister | Cycles | Idle burn/day | Real burn/day | Days left above reserve | Memory | Heap | |"
  echo "|---|---|---|---|---|---|---|---|"
} > "$STATE_DIR/report.md"

while IFS=$'\t' read -r name cycles idle mem limit; do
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
  heap_cell=""
  if [[ " ${BACKEND_CANISTERS[*]} " == *" $name "* ]]; then
    heap="$(heap_of "$name")"
    (( limit > 0 )) || limit=$HEAP_LIMIT_DEFAULT
    if [[ -n "$heap" ]]; then
      pct=$(( heap * 100 / limit ))
      heap_cell="$(( heap / 1000000 )) of $(( limit / 1000000 )) MB ($pct%)"
      if (( pct >= HEAP_PCT )); then
        flag="${flag:+$flag; }HEAP: over $HEAP_PCT% of its limit"; alert=1
      fi
    else
      heap_cell="?"
    fi
  fi
  t() { awk -v c="$1" 'BEGIN { printf "%.3fT", c/1e12 }'; }
  printf '| %s | %s | %s | %s | %s | %s MB | %s | %s |\n' \
    "$name" "$(t "$cycles")" "$(t "$idle")" "${real:+$(t "$real")}" "$left" \
    "$(( mem / 1000000 ))" "$heap_cell" "$flag" >> "$STATE_DIR/report.md"
done <<<"$rows"

{
  echo
  echo "Real burn is measured since the last reading (top-ups skip one reading). 1T cycles is about \$1.35."
} >> "$STATE_DIR/report.md"

tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}" < "$STATE_DIR/report.md" > "$REPORT"
cat "$STATE_DIR/report.md"
exit $(( alert ? 2 : 0 ))
