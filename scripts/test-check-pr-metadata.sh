#!/usr/bin/env bash
# Tests for scripts/check-pr-metadata.sh rules that read git, run against small
# throwaway repositories. Run: scripts/test-check-pr-metadata.sh
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/check-pr-metadata.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
dir="canisters/organization/core/src/migrations"
body="$work/body.md"
printf 'Closes #1\n\n## Risk and security impact\nLow: test\n' >"$body"
failures=0

# A repo whose main has migrations 0001 and 0002, then a branch adding $@.
repo_with() {
  local r="$work/repo-$RANDOM"
  git init -q -b main "$r"
  (
    cd "$r"
    git config user.email t@example.com && git config user.name t
    mkdir -p "$dir"
    touch "$dir/0001_a.sql" "$dir/0002_b.sql"
    git add -A && git commit -qm base
    git checkout -qb feature
    for f in "$@"; do touch "$dir/$f"; done
    echo x >other.txt
    git add -A && git commit -qm feature
  )
  echo "$r"
}

expect() { # expect pass|fail "case" files...
  local want="$1" name="$2"; shift 2
  local r out code=0
  r="$(repo_with "$@")"
  out="$(cd "$r" && bash "$script" --title "feat(x): y" --body-file "$body" --labels "type: feature" --base main 2>&1)" || code=$?
  if [[ "$want" == pass && $code -eq 0 ]] || [[ "$want" == fail && $code -ne 0 && "$out" == *"migration numbers"* ]]; then
    echo "ok    $name"
  else
    echo "FAIL  $name (exit $code)"; printf '      %s\n' "${out//$'\n'/$'\n      '}"
    failures=$((failures + 1))
  fi
}

expect pass "no migration"
expect pass "next free number" 0003_c.sql
expect pass "two in a row" 0003_c.sql 0004_d.sql
expect fail "number taken on main" 0002_c.sql
expect fail "gap" 0004_c.sql

if (( failures )); then
  echo "$failures failed."
  exit 1
fi
echo "All metadata script tests passed."
