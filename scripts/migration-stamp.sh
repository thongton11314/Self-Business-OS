#!/usr/bin/env bash
# Names a new organization migration with the current UTC time (#662, 0086):
#   scripts/migration-stamp.sh add_shift_swaps      # creates YYYYMMDDHHMM_add_shift_swaps.sql
#   scripts/migration-stamp.sh <existing file.sql>  # renames it to now (after merging main)
# The build picks the file up by itself; nothing else needs editing.
set -euo pipefail
cd "$(dirname "$0")/.."
dir="canisters/organization/core/src/migrations"
arg="${1:?usage: scripts/migration-stamp.sh <slug | existing .sql file>}"
stamp="$(date -u +%Y%m%d%H%M)"
newest="$(find "$dir" -maxdepth 1 -name '*.sql' -printf '%f\n' | sed -n 's/^\([0-9]\{12\}\)_.*/\1/p' | sort -n | tail -1)"
# Two in the same minute, or a clock behind main: one minute after the newest.
if [[ -n "$newest" ]] && (( 10#$stamp <= 10#$newest )); then
  stamp="$(date -u -d "${newest:0:8} ${newest:8:2}:${newest:10:2} +1 minute" +%Y%m%d%H%M)"
fi
if [[ -f "$arg" ]]; then
  base="$(basename "$arg")"
  slug="${base#*_}"
  git mv "$arg" "$dir/${stamp}_${slug}"
  echo "$dir/${stamp}_${slug}"
else
  slug="$(tr 'A-Z -' 'a-z__' <<<"$arg" | tr -cd 'a-z0-9_')"
  printf -- '-- %s\n' "$slug" >"$dir/${stamp}_${slug}.sql"
  echo "$dir/${stamp}_${slug}.sql"
fi
