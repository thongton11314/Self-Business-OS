#!/usr/bin/env bash
# The rules behind the required "Metadata" check, in one place. CI runs this
# file from the base branch; run it yourself before opening or pushing a PR.
#
# Before opening a PR (files come from git diff BASE...HEAD):
#   scripts/check-pr-metadata.sh --title "feat(books): add periods" \
#     --body-file /tmp/pr.md --labels "type: feature" [--base origin/main]
# Against an open PR (reads title, body, labels and files live from GitHub):
#   scripts/check-pr-metadata.sh --pr 128 [--wait 60] [--repo owner/name]
#
# --wait N re-reads the labels for up to N seconds while the type label is the
# only thing missing. The create-PR API can't set labels, so the label always
# lands a few seconds after the "opened" event; CI uses --wait 60 for that.
# Rules (see CLAUDE.md "Opening a PR"):
#   1. Conventional-commit title.
#   2. A linked issue line: Closes/Fixes/Resolves/Refs #N.
#   3. A "type: ..." label.
#   4. Text under "## Risk and security impact" (HTML comments don't count).
#   5. A docs/ change when icp.yaml, deny.toml, build/, scripts/,
#      .github/workflows/ or a .did file changes, unless labeled no-docs-needed.
set -euo pipefail

title="" body="" labels="" files="" pr="" wait=0 base="origin/main" author=""
repo="${REPO:-${GITHUB_REPOSITORY:-thongton11314/Self-Business-OS}}"
have_title=0 have_body=0 have_labels=0
while (( $# )); do
  case "$1" in
    --pr) pr="$2"; shift 2 ;;
    --repo) repo="$2"; shift 2 ;;
    --wait) wait="$2"; shift 2 ;;
    --title) title="$2"; have_title=1; shift 2 ;;
    --body-file) body="$(cat "$2")"; have_body=1; shift 2 ;;
    --labels) labels="$(tr ',' '\n' <<<"$2" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"; have_labels=1; shift 2 ;;
    --base) base="$2"; shift 2 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "Unknown argument: $1 (see --help)" >&2; exit 2 ;;
  esac
done

read_labels() { gh api "repos/$repo/issues/$pr/labels?per_page=100" --jq '.[].name'; }

if [[ -n "$pr" ]]; then
  pr_json="$(gh api "repos/$repo/pulls/$pr")"
  author="$(jq -r '.user.login' <<<"$pr_json")"
  if [[ "$author" == "dependabot[bot]" ]]; then
    echo "Dependabot PR: metadata not required."; exit 0
  fi
  title="$(jq -r '.title' <<<"$pr_json")"
  body="$(jq -r '.body // ""' <<<"$pr_json")"
  labels="$(read_labels)"
  for page in $(seq 1 30); do
    batch="$(gh api "repos/$repo/pulls/$pr/files?per_page=100&page=$page" --jq '.[].filename')"
    [[ -z "$batch" ]] && break
    files+="$batch"$'\n'
  done
else
  if (( !have_title || !have_body || !have_labels )); then
    echo "Give --pr N, or all of --title, --body-file and --labels (see --help)." >&2; exit 2
  fi
  files="$(git diff --name-only "$base"...HEAD)"
fi

has_type() { grep -Eq '^type: ' <<<"$labels"; }
if [[ -n "$pr" ]] && ! has_type && (( wait > 0 )); then
  echo "No type label yet; re-reading labels for up to ${wait}s (it is usually added right after the PR is created)."
  for (( waited=0; waited<wait; waited+=10 )); do
    sleep 10
    labels="$(read_labels)"
    has_type && { echo "Type label found after $((waited + 10))s."; break; }
  done
fi

fails=0
ok()   { echo "  ok    $1"; }
fail() { echo "  MISS  $1"; echo "        fix: $2"; fails=$((fails + 1)); }

echo "Metadata check for: ${title:-<no title>}"

if grep -Eq '^(feat|fix|chore|docs|refactor|test|ci|build|perf|security|revert)(\([a-z0-9-]+\))?!?: .+' <<<"$title"; then
  ok "conventional-commit title"
else
  fail "conventional-commit title (got: '$title')" \
    "use 'type(scope): summary', lowercase scope, e.g. 'feat(expenses): add receipt upload'"
fi

if grep -Eiq '(close[sd]?|fix(e[sd])?|resolve[sd]?|refs?) #[0-9]+' <<<"$body"; then
  ok "linked issue line"
else
  fail "linked issue line" "make the body's first line 'Closes #<issue>' (or 'Refs #<issue>'); the template's bare 'Closes #' doesn't count"
fi

if has_type; then
  ok "type label ($(grep -E '^type: ' <<<"$labels" | head -1))"
else
  fail "a 'type: ...' label" \
    "gh api repos/$repo/issues/${pr:-<pr>}/labels -f 'labels[]=type: feature' (same type as the issue: feature, bug, chore, docs, security, spike)"
fi

risk="$(awk '/^## /{p=0} /^## Risk and security impact/{p=1; next} p' <<<"$body" \
  | perl -0pe 's/<!--.*?-->//gs' | grep -v '^[[:space:]]*$' || true)"
if [[ -n "$risk" ]]; then
  ok "Risk and security impact section"
else
  fail "a filled 'Risk and security impact' section" \
    "write text under '## Risk and security impact' outside the HTML comment, e.g. 'Low: docs only'"
fi

governed="$(grep -E '^(icp\.yaml|deny\.toml|build/|scripts/|\.github/workflows/)|\.did$' <<<"$files" | sort -u | tr '\n' ' ' || true)"
if [[ -z "$governed" ]]; then
  ok "docs rule (no governed paths changed)"
elif grep -q '^docs/' <<<"$files"; then
  ok "docs rule (governed paths changed, docs/ changed too)"
elif grep -qx 'no-docs-needed' <<<"$labels"; then
  ok "docs rule (labeled no-docs-needed)"
else
  fail "a docs/ change for: $governed" \
    "update docs/STATUS.md, a decision record or the runbook in the same PR; use the no-docs-needed label only if no doc is affected, and say why in the PR"
fi

if (( fails )); then
  echo "$fails rule(s) missing. See CLAUDE.md, 'Opening a PR'."
  [[ -n "${GITHUB_ACTIONS:-}" ]] && echo "::error::Metadata: $fails rule(s) missing; the log above lists each one with its fix."
  exit 1
fi
echo "PR metadata complete."
