#!/usr/bin/env bash
# Tests the smoke test's reading of the `invariants` reply (#42).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/invariants.sh
fail() { echo "FAIL: $*" >&2; exit 1; }

reply='(
  variant {
    Ok = record {
      schema = 41 : nat32;
      unbalanced = vec {};
      tables = vec {
        record { rows = 1_204 : nat64; table = "audit_event" };
        record { table = "journal_line"; rows = 12 : nat64 };
        record { rows = 3 : nat64; table = "node" };
      };
      books_balance = true;
    }
  },
)'
books_balance <<<"$reply" || fail "balanced reply read as unbalanced"
books_balance <<<"${reply/books_balance = true/books_balance = false}" && fail "unbalanced reply read as balanced"

got="$(table_rows <<<"$reply")"
want=$'audit_event 1204\njournal_line 12\nnode 3'
[[ "$got" == "$want" ]] || fail "table rows: got [$got]"

before="$(mktemp)"
printf 'audit_event 1200\njournal_line 13\nnode 3\nold_table 2\n' > "$before"
lost="$(lost_rows "$before" <<<"$got")"
[[ "$lost" == $'journal_line 13 -> 12\nold_table 2 -> 0' ]] || fail "lost rows: got [$lost]"
printf 'node 3\n' > "$before"
[[ -z "$(lost_rows "$before" <<<"$got")" ]] || fail "no loss reported as loss"
rm -f "$before"
echo "invariants parsing: ok"
