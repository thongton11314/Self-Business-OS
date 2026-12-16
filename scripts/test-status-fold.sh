#!/usr/bin/env bash
# Tests scripts/status-fold.sh (#557).
set -euo pipefail
cd "$(dirname "$0")/.."
fail() { echo "FAIL: $*" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export STATUS_FILE="$work/STATUS.md" STATUS_DIR="$work/status"
mkdir -p "$STATUS_DIR"
cat >"$STATUS_FILE" <<'MD'
# Status

Last folded: 2026-01-01. Rows waiting to be folded in are in docs/status/.

## Done

| Date | What | Where |
|---|---|---|
| 2026-12-11 | First | #1 |

## In progress

- nothing
MD

# Nothing waiting: no change.
scripts/status-fold.sh >/dev/null
grep -q '^| 2026-12-11 | First | #1 |$' "$STATUS_FILE" || fail "table changed with nothing to fold"

# Two rows fold in file-name order, after the last row, before the next heading.
echo '| 2026-12-17 | Third | #3 |' >"$STATUS_DIR/2026-12-17-3-third.md"
echo '| 2026-12-16 | Second | #2 |' >"$STATUS_DIR/2026-12-16-2-second.md"
echo 'keep me' >"$STATUS_DIR/README.md"
scripts/status-fold.sh --check >/dev/null || fail "--check refused good rows"
scripts/status-fold.sh >/dev/null
expected='| 2026-12-11 | First | #1 |
| 2026-12-16 | Second | #2 |
| 2026-12-17 | Third | #3 |

## In progress'
actual=$(sed -n '/^| 2026-12-11/,/^## In progress/p' "$STATUS_FILE")
[[ "$actual" == "$expected" ]] || fail "unexpected table: $actual"
[[ ! -e "$STATUS_DIR/2026-12-16-2-second.md" && ! -e "$STATUS_DIR/2026-12-17-3-third.md" ]] || fail "row files not deleted"
[[ -e "$STATUS_DIR/README.md" ]] || fail "README deleted"
grep -q "^Last folded: $(date -u +%Y-%m-%d)\." "$STATUS_FILE" || fail "Last folded date not updated"

# A malformed row is refused and nothing changes.
before=$(cat "$STATUS_FILE")
printf 'Did a thing\n' >"$STATUS_DIR/2026-12-18-4-bad.md"
if scripts/status-fold.sh >/dev/null 2>&1; then fail "malformed row accepted"; fi
[[ "$(cat "$STATUS_FILE")" == "$before" ]] || fail "STATUS changed on a malformed row"

echo "status-fold tests passed."
