# shellcheck shell=bash
# Reads the organization canister's `invariants` reply (Candid text) for the
# smoke test (#42). Sourced, not executed. Tested by scripts/test-invariants.sh.

# Exit 0 when the reply says every company's books balance.
books_balance() {
  tr '\n' ' ' | grep -qE 'books_balance = true'
}

# "table rows" lines, sorted by table, from the reply on stdin.
table_rows() {
  tr '\n' ' ' | grep -oE 'record \{[^{}]*\}' | grep 'table = ' |
    sed -E 's/.*rows = ([0-9_]+).*table = "([^"]+)".*/\2 \1/; t; s/.*table = "([^"]+)".*rows = ([0-9_]+).*/\1 \2/' |
    awk '{ gsub("_", "", $2); print $1, $2 }' | sort
}

# Given the counts now on stdin and the counts before in $1, prints
# "table before -> now" for each table that has fewer rows (or is gone).
lost_rows() {
  awk 'NR == FNR { now[$1] = $2; next } { n = ($1 in now) ? now[$1] : 0; if (n + 0 < $2 + 0) print $1, $2, "->", n }' - "$1"
}
