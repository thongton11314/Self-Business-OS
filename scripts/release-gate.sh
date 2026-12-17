#!/usr/bin/env bash
# Release gate (#43): a release is only built for a commit on main that
#   1. passed CI on main, including the Reproducible build job (two builds in
#      fresh containers gave the same hashes), and
#   2. was deployed to staging by the Deploy staging workflow (automatic,
#      catch-up or the button), and that run passed, smoke test included. A deploy the budget guard refused fails, so it
#      doesn't count. The deploy's Wasm hashes are saved for the comparison.
# The Release workflow then rebuilds the commit and checks that its hashes equal
# the ones staging runs, so what the owner deploys is what was tested.
#
#   scripts/release-gate.sh <commit-sha> <dir for staging.SHA256SUMS>
#
# Needs GH_TOKEN with actions:read. REPO defaults to this repository.
set -euo pipefail
SHA="${1:?commit sha}"
OUT="${2:?directory for the staging hashes}"
REPO="${REPO:-thongton11314/Self-Business-OS}"
mkdir -p "$OUT"

fail() {
  echo "::error::$1"
  { echo "### Release stopped"; echo; echo "$1"; } >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
  exit 1
}
short="${SHA:0:7}"

# 1. CI on main for this commit, with Reproducible build.
# A push to main, or the merge train's dispatch on main after its merge (0086).
runs="$(gh api "repos/$REPO/actions/workflows/ci.yml/runs?head_sha=$SHA&branch=main&per_page=20" \
  --jq '[.workflow_runs[] | select(.conclusion == "success" and (.event == "push" or .event == "workflow_dispatch")) | .id] | .[]')"
[[ -n "$runs" ]] || fail "Commit $short has no successful CI run on main. Release only a commit that merged to main and passed CI."
built=""
for run in $runs; do
  c="$(gh api "repos/$REPO/actions/runs/$run/jobs?per_page=100" \
    --jq '.jobs[] | select(.name == "Reproducible build") | .conclusion')"
  if [[ "$c" == success ]]; then built="$run"; break; fi
done
[[ -n "$built" ]] || fail "Reproducible build did not pass on main for $short (it is skipped for docs-only commits). Release the newest commit where it passed."
echo "CI run $built passed on main for $short, with Reproducible build."

# 2. A successful staging deploy of this commit (its artifact exists only then).
name="staging-wasm-$SHA"
art="$(gh api "repos/$REPO/actions/artifacts?name=$name&per_page=20" \
  --jq '[.artifacts[] | select(.expired == false) | .id] | .[]' | while read -r a; do
    run="$(gh api "repos/$REPO/actions/artifacts/$a" --jq .workflow_run.id)"
    # The whole Deploy staging run must have passed, including the browser smoke test (#188).
    [[ "$(gh api "repos/$REPO/actions/runs/$run" --jq .conclusion)" == success ]] && { echo "$a"; break; }
  done || true)"
[[ -n "$art" ]] || fail "Commit $short has no successful staging deploy in the last 30 days (skipped, refused by the budget guard, failed, or its smoke test failed). Deploy it to staging first (Actions, Deploy staging, Run workflow), check it there, then release."
tmp="$(mktemp -d)"
gh api "repos/$REPO/actions/artifacts/$art/zip" >"$tmp/staging.zip"
unzip -p "$tmp/staging.zip" SHA256SUMS >"$OUT/staging.SHA256SUMS"
rm -rf "$tmp"
[[ -s "$OUT/staging.SHA256SUMS" ]] || fail "The staging deploy of $short saved no hashes."
echo "Staging runs $short with these modules:"
cat "$OUT/staging.SHA256SUMS"
