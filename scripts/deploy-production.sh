#!/usr/bin/env bash
# Deploys an approved release to production. Only the owner runs this, on their
# own computer, signed in with their controller identity.
#
#   scripts/deploy-production.sh v0.1.0 [owner-identity]
#
# Steps: check the release was approved and published in GitHub, rebuild it in
# the pinned image and compare hashes, snapshot every canister, upgrade, verify
# the on-chain module hashes, and run the smoke test.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh

TAG="${1:?release tag, e.g. v0.1.0}"
ID="${2:-owner}"
REPO="${REPO:-thongton11314/Self-Business-OS}"

[[ -z "$(git status --porcelain)" ]] || { echo "Working tree not clean." >&2; exit 1; }
git fetch --tags origin
git checkout --quiet "refs/tags/$TAG"

# 1. The release exists, is published (not a draft), so it passed the production approval.
draft="$(gh release view "$TAG" -R "$REPO" --json isDraft --jq .isDraft)"
[[ "$draft" == "false" ]] || { echo "Release $TAG is not approved and published yet." >&2; exit 1; }
rm -rf .release && mkdir .release
gh release download "$TAG" -R "$REPO" -p SHA256SUMS -D .release

# 2. Rebuild locally and confirm byte-for-byte match with what CI built and tested.
scripts/reproducible-build.sh --verify .release/SHA256SUMS

echo
echo "About to deploy $TAG to PRODUCTION as identity '$ID' ($(icp identity principal --identity "$ID"))."
read -r -p "Type 'deploy $TAG' to continue: " answer
[[ "$answer" == "deploy $TAG" ]] || { echo "Cancelled."; exit 1; }

# 3. Snapshot every canister so a bad release can be rolled back in minutes.
for c in "${CANISTERS[@]}"; do
  icp canister stop "$c" -e production --identity "$ID"
  old="$(icp canister snapshot list "$c" -e production --identity "$ID" --json | jq -r '.[0].id // empty' 2>/dev/null || true)"
  icp canister snapshot create "$c" -e production --identity "$ID" ${old:+--replace "$old"}
  icp canister start "$c" -e production --identity "$ID"
done

# 4. Install or upgrade. The default "auto" mode never reinstalls, so data is kept.
icp deploy -e production --identity "$ID"

# 5. Check that ICP runs exactly the modules we verified, then smoke test.
status="$(icp canister status -e production --identity "$ID" --json)"
for c in "${CANISTERS[@]}"; do
  want="$(awk -v f="$c.wasm" '$2==f {print $1}' artifacts/SHA256SUMS)"
  grep -qi "$want" <<<"$status" || { echo "WARNING: on-chain hash for $c does not match $want" >&2; }
done
scripts/smoke-test.sh production --identity "$ID"
echo "Production is on $TAG."
