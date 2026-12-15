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
#   6. New organization migrations take the next free numbers on the base
#      branch, with no clash and no gap (several threads add migrations at once).
#   7. No merge-conflict markers in the lines the PR adds (#488): a line that is
#      '<<<<<<< ...', '>>>>>>> ...' or exactly '======='.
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
  base_ref="$(jq -r '.base.ref' <<<"$pr_json")"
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

migrations_dir="canisters/organization/core/src/migrations"
# Migration files on the base branch, one name per line.
base_migrations() {
  if [[ -n "$pr" ]]; then
    gh api "repos/$repo/contents/$migrations_dir?ref=$base_ref" --jq '.[].name' 2>/dev/null || true
  else
    git ls-tree --name-only "$base" "$migrations_dir/" 2>/dev/null | sed 's#.*/##' || true
  fi
}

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

# Rule 6: a new migration's number must be free on the base and follow on
# from its last one. Renamed files show up under their new name.
new_migrations="$(grep -E "^$migrations_dir/[0-9]{4}_[^/]+\.sql$" <<<"$files" | sed 's#.*/##' | sort -u || true)"
if [[ -z "$new_migrations" ]]; then
  ok "migration numbers (no migration changed)"
else
  on_base="$(base_migrations | grep -E '^[0-9]{4}_.+\.sql$' | sort -u || true)"
  added="$(comm -23 <(echo "$new_migrations") <(echo "$on_base") | sed '/^$/d')"
  last="$(sed -n 's/^\([0-9]\{4\}\)_.*/\1/p' <<<"$on_base" | sort -n | tail -1)"
  last=$((10#${last:-0}))
  next=$last bad=""
  for f in $added; do
    n=$((10#${f:0:4}))
    taken="$(grep -E "^${f:0:4}_" <<<"$on_base" | head -1 || true)"
    next=$((next + 1))
    if [[ -n "$taken" ]]; then
      bad+="$f clashes with $taken on the base. "
    elif (( n != next )); then
      bad+="$f should be $(printf '%04d' "$next"). "
    fi
  done
  if [[ -z "$bad" ]]; then
    ok "migration numbers (next free after $(printf '%04d' "$last"))"
  else
    fail "free, consecutive migration numbers: $bad" \
      "merge the base branch, rename the file to the next free number ($(printf '%04d' $((last + 1))) onward), update MIGRATIONS in migrate.rs and regenerate the .did"
  fi
fi

# Rule 7: lines the PR adds, as "file: line" (from the PR's patches on GitHub,
# or from git diff locally), checked for conflict markers. A squash merge put
# them in docs/STATUS.md twice (PRs 452 and 473 fixed it).
added_lines() {
  if [[ -n "$pr" ]]; then
    for page in $(seq 1 30); do
      # shellcheck disable=SC2016 # $f is jq's variable, not the shell's.
      batch="$(gh api "repos/$repo/pulls/$pr/files?per_page=100&page=$page" \
        --jq '.[] | .filename as $f | (.patch // "") | split("\n")[] | select(startswith("+") and (startswith("+++") | not)) | "\($f): \(.[1:])"')"
      [[ -z "$batch" ]] && break
      printf '%s\n' "$batch"
    done
  else
    git diff -U0 --no-color "$base"...HEAD | awk '
      /^\+\+\+ b\// { f = substr($0, 7); next }
      /^\+\+\+ / { f = ""; next }
      /^\+/ && f != "" { print f ": " substr($0, 2) }'
  fi
}
markers="$(added_lines | grep -E '^[^:]+: (<<<<<<<( |$)|>>>>>>>( |$)|=======$)' || true)"
if [[ -z "$markers" ]]; then
  ok "no merge-conflict markers"
else
  fail "no merge-conflict markers; found: $(head -5 <<<"$markers" | tr '\n' ';')" \
    "finish the merge in those files: keep the right text and delete the <<<<<<<, ======= and >>>>>>> lines"
fi

if (( fails )); then
  echo "$fails rule(s) missing. See CLAUDE.md, 'Opening a PR'."
  [[ -n "${GITHUB_ACTIONS:-}" ]] && echo "::error::Metadata: $fails rule(s) missing; the log above lists each one with its fix."
  exit 1
fi
echo "PR metadata complete."
