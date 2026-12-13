# shellcheck shell=bash disable=SC2034
# Shared steps for the owner's production scripts: deploy, rollback, backup and
# restore drill. Sourced after scripts/config.sh, never run on its own.
#
# Needs: ID (the controller identity) set by the calling script.
# Settings (environment variables, all optional):
#   BOS_ENV        icp environment, default production (staging for a dry run)
#   BOS_STATE_DIR  where the snapshot log lives, default ~/.business-os
#
# The snapshot log ($BOS_STATE_DIR/<env>-snapshots.tsv) names each snapshot by
# the release it was taken before. ICP only knows snapshot ids and times, so this
# log is how rollback finds "the snapshot taken before v0.3.0". Columns:
#   tag  canister  snapshot_id  taken_at_utc  kept|deleted

BOS_ENV="${BOS_ENV:-production}"
BOS_STATE_DIR="${BOS_STATE_DIR:-$HOME/.business-os}"
SNAPSHOT_LOG="$BOS_STATE_DIR/$BOS_ENV-snapshots.tsv"
# Release snapshots kept per canister. ICP allows 10; the files canister keeps
# one only through its own upgrade (storage cost, #35).
KEEP_RELEASE_SNAPSHOTS=3
ICP_SNAPSHOT_LIMIT=10

die() { echo "ERROR: $*" >&2; exit 1; }
note() { echo "==> $*"; }

# icp against the chosen environment as the controller identity.
icpe() { icp "$@" -e "$BOS_ENV" --identity "$ID"; }

# Snapshots of a canister on ICP, oldest first: "<id>\t<taken_at>" per line.
# Accepts both a bare JSON list and {"snapshots": [...]} (icp-cli 1.10).
snapshot_list() {
  icpe canister snapshot list "$1" --json | jq -r '
    (if type == "array" then . else (.snapshots // []) end)
    | map({id: (.snapshot_id // .id), t: ((.taken_at_timestamp // 0) | tostring | gsub("[_,]"; "") | tonumber)})
    | sort_by(.t) | .[] | "\(.id)\t\(.t)"'
}

snapshot_exists() { snapshot_list "$1" | cut -f1 | grep -qxF "$2"; }

snapshot_count() { snapshot_list "$1" | grep -c . || true; }

# True when the canister has code installed (false before the first deploy).
installed() {
  icpe canister status "$1" --json | jq -e '
    [.. | objects | select(has("module_hash")) | .module_hash
     | select(. != null and . != "" and . != [])] | length > 0' >/dev/null
}

# True when the canister runs the module with this SHA-256 (hex).
runs_hash() {
  local want="$2"
  [[ -n "$want" ]] || return 1
  icpe canister status "$1" --json | tr 'A-F' 'a-f' | grep -q "${want,,}"
}

# Read-only freeze of the organization canister (0003 #22): every change is
# refused with a read-only message and timer jobs pause. Stored in the
# canister's database, so it survives the upgrade and comes back with a restore.
freeze() {
  local on="$1" reason="${2:-}" out arg
  if [[ "$on" == true ]]; then arg="(true, opt \"$reason\")"; else arg="(false, null)"; fi
  out="$(icpe canister call organization freeze_by_controller "$arg" 2>&1)" || {
    echo "$out" >&2
    return 1
  }
  grep -q "frozen = $on" <<<"$out" || { echo "$out" >&2; return 1; }
}

log_init() { mkdir -p "$BOS_STATE_DIR"; touch "$SNAPSHOT_LOG"; }

log_add() { # tag canister id
  printf '%s\t%s\t%s\t%s\tkept\n' "$1" "$2" "$3" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >>"$SNAPSHOT_LOG"
}

log_mark_deleted() { # canister id
  local tmp="$SNAPSHOT_LOG.tmp"
  awk -F'\t' -v OFS='\t' -v c="$1" -v id="$2" '$2 == c && $3 == id { $5 = "deleted" } { print }' \
    "$SNAPSHOT_LOG" >"$tmp" && mv "$tmp" "$SNAPSHOT_LOG"
}

# Kept snapshot id recorded for a release and canister (empty if none).
log_id() { # tag canister
  awk -F'\t' -v t="$1" -v c="$2" '$1 == t && $2 == c && $5 == "kept" { id = $3 } END { if (id) print id }' \
    "$SNAPSHOT_LOG"
}

# Kept release snapshot ids of a canister that still exist on ICP, oldest first.
kept_release_snapshots() { # canister
  local on_chain
  on_chain="$(snapshot_list "$1" | cut -f1)"
  awk -F'\t' -v c="$1" '$2 == c && $5 == "kept" { print $3 }' "$SNAPSHOT_LOG" |
    while read -r id; do grep -qxF "$id" <<<"$on_chain" && echo "$id"; done
}

# Makes room for one more release snapshot: deletes the oldest kept release
# snapshots beyond KEEP-1. Never deletes a snapshot this log didn't record.
prune_release_snapshots() { # canister keep
  local c="$1" keep="$2" ids n id
  ids="$(kept_release_snapshots "$c")"
  n="$(grep -c . <<<"$ids" || true)"
  while (( n >= keep )); do
    id="$(head -n1 <<<"$ids")"
    note "Deleting the oldest release snapshot of $c ($id); $((keep - 1)) newer ones stay."
    icpe canister snapshot delete "$c" "$id"
    log_mark_deleted "$c" "$id"
    ids="$(tail -n +2 <<<"$ids")"
    n=$((n - 1))
  done
  if (( $(snapshot_count "$c") >= ICP_SNAPSHOT_LIMIT )); then
    die "$c already has $ICP_SNAPSHOT_LIMIT snapshots (ICP's limit), not all recorded in $SNAPSHOT_LOG. Delete one with: icp canister snapshot delete $c <id> -e $BOS_ENV --identity $ID"
  fi
}

# Wasm hash for a canister from a SHA256SUMS file.
want_hash() { awk -v f="$2.wasm" '$2 == f { print $1 }' "$1"; }
