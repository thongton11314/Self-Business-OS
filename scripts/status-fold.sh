#!/usr/bin/env bash
# Folds the "Done" rows waiting in docs/status/ into the Done table of
# docs/STATUS.md, oldest file name first, then deletes those files (#557,
# decision 0074).
#
# Each PR that finishes something adds its row as its own file,
# docs/status/YYYY-MM-DD-<issue>-<slug>.md, instead of appending to the table,
# so PRs stop colliding on the table's last line. Run this now and then in a
# docs PR (or any PR) to keep STATUS.md whole:
#
#   scripts/status-fold.sh            # fold into docs/STATUS.md
#   scripts/status-fold.sh --check    # exit 1 if a row file is malformed
#
# STATUS_FILE and STATUS_DIR override the paths (used by the tests).
set -euo pipefail
cd "$(dirname "$0")/.."

status="${STATUS_FILE:-docs/STATUS.md}"
dir="${STATUS_DIR:-docs/status}"
check_only=false
[[ "${1:-}" == "--check" ]] && check_only=true

shopt -s nullglob
rows=("$dir"/[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]-*.md)
shopt -u nullglob

bad=0
for f in "${rows[@]}"; do
  # One or more table rows: "| date | what | where |"; nothing else.
  if grep -qvE '^\|.*\|[[:space:]]*$' "$f" || ! grep -qE '^\| [0-9]{4}-[0-9]{2}-[0-9]{2} \|' "$f"; then
    echo "Not a Done row: $f (each line must be | YYYY-MM-DD | what | where |)" >&2
    bad=1
  fi
done
(( bad )) && exit 1
if $check_only; then
  echo "${#rows[@]} row file(s) waiting in $dir."
  exit 0
fi
if (( ${#rows[@]} == 0 )); then
  echo "Nothing to fold."
  exit 0
fi

# The Done table: the table rows after "## Done", up to the next heading.
last=$(awk '/^## Done/ { f = 1; next } f && /^## / { exit } f && /^\|/ { n = NR } END { print n + 0 }' "$status")
if (( last == 0 )); then
  echo "No Done table found in $status" >&2
  exit 1
fi

tmp=$(mktemp)
{
  head -n "$last" "$status"
  for f in "${rows[@]}"; do cat "$f"; done
  tail -n "+$((last + 1))" "$status"
} >"$tmp"
today=$(date -u +%Y-%m-%d)
sed -i -E "s/^Last folded: [0-9]{4}-[0-9]{2}-[0-9]{2}\./Last folded: $today./" "$tmp"
mv "$tmp" "$status"
rm -- "${rows[@]}"
echo "Folded ${#rows[@]} row file(s) into $status."
