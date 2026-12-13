#!/usr/bin/env bash
# Prettier check on the frontend files this branch changes (#52).
# The existing code predates the formatter, so only touched files must be
# formatted; that way the rule lands without one giant reformat that would
# clash with every open branch. Usage: scripts/format-check-changed.sh [base]
set -euo pipefail
cd "$(dirname "$0")/.."
base="${1:-origin/main}"
mapfile -t files < <(git diff --name-only --diff-filter=ACMR "$base"...HEAD -- . \
  | sed 's|^frontend/||' \
  | grep -E '\.(ts|tsx|mts|js|mjs|css|json)$' \
  | grep -v -E '^(src/bindings/|package-lock\.json$)' || true)
if [[ ${#files[@]} -eq 0 ]]; then
  echo "No changed frontend files to check."
  exit 0
fi
npx prettier --check "${files[@]}"
