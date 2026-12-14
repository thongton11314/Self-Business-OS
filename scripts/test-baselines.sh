#!/usr/bin/env bash
# CI: collects what the integration tests compare against.
#   <out>/candid/main/*.did      Candid files on main (pull requests only)
#   <out>/candid/release/*.did   Candid files at the last release tag
#   <out>/release-wasm/*.wasm    Wasm modules from the last GitHub release
# Missing baselines (no release yet) are skipped with a notice, not an error.
# Usage: scripts/test-baselines.sh <out-dir>     Needs: GH_TOKEN (read-only is enough).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
OUT="${1:?output directory}"
mkdir -p "$OUT/candid"

copy_dids() { # <git-ref> <dest>
  mkdir -p "$2"
  for c in "${BACKEND_CANISTERS[@]}"; do
    git show "$1:canisters/$c/$c.did" > "$2/$c.did" 2>/dev/null || rm -f "$2/$c.did"
  done
}

# Any run that isn't on main compares with main: the pull_request quick run and
# the full run the `ready` label starts (workflow_dispatch on the PR's branch).
# Staging deploys refuse a break too, so it must fail here first (#346).
# The baseline is where the branch left main (the merge base), so a PR that is
# only behind main doesn't fail when main adds a field to a returned record
# (#354); main's tip is used if no merge base is found.
if [[ "${GITHUB_EVENT_NAME:-}" == pull_request || "${GITHUB_REF_NAME:-main}" != main ]]; then
  git fetch --quiet --depth=200 origin main
  main_tip="$(git rev-parse FETCH_HEAD)"
  if [[ "$(git rev-parse --is-shallow-repository)" == true ]]; then
    git fetch --quiet --deepen=200 origin "$(git rev-parse HEAD)" 2>/dev/null || true
  fi
  base="$(git merge-base HEAD "$main_tip" 2>/dev/null || true)"
  copy_dids "${base:-$main_tip}" "$OUT/candid/main"
  echo "Candid baseline: main at ${base:-$main_tip (tip; no merge base found)}"
fi

# Latest published release with a version tag (vX.Y.Z) and Wasm assets; other releases are ignored.
tag="$(gh api "repos/${GITHUB_REPOSITORY:?}/releases?per_page=100" --jq \
  '[.[] | select(.draft == false and (.tag_name | test("^v[0-9]+\\.[0-9]+\\.[0-9]+$"))
        and ([.assets[].name | select(endswith(".wasm"))] | length > 0))][0].tag_name // empty')"
if [[ -z "$tag" ]]; then
  echo "::notice::No published vX.Y.Z release with Wasm yet; upgrade-from-release and release Candid checks skipped."
  exit 0
fi
git fetch --quiet --depth=1 origin "refs/tags/$tag:refs/tags/$tag"
copy_dids "$tag" "$OUT/candid/release"
for attempt in 1 2 3; do
  if gh release download "$tag" --pattern '*.wasm' --dir "$OUT/release-wasm" --clobber; then
    echo "Release baseline: $tag"
    exit 0
  fi
  echo "Download of $tag failed (attempt $attempt); retrying."
  sleep $((attempt * 5))
done
echo "::error::Could not download the Wasm of release $tag." >&2
exit 1
