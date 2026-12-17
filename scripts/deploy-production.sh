#!/usr/bin/env bash
# Deploys a published release to production. Only the owner runs this, on their
# own computer, signed in with their controller identity.
#
#   scripts/deploy-production.sh v0.1.0 [owner-identity]
#
# 1. Checks the release was published in GitHub, rebuilds it in the pinned
#    image and compares hashes with what CI built.
# 2. Turns on the read-only freeze (writes refused, timer jobs paused), stops
#    the backend canisters and snapshots every canister. The frontend keeps
#    running and shows "Business OS is being updated" while backends are stopped.
# 3. Upgrades, then checks that ICP runs exactly the verified modules. Any
#    mismatch stops the script (non-zero exit) and offers a rollback.
# 4. Starts the backends still frozen, smoke-tests, then lifts the freeze.
#
# Snapshots are named by release in ~/.business-os/production-snapshots.tsv:
# directory, organization and frontend keep the last 3, so a bad deploy right
# after another still leaves the snapshot from before the first. The files
# canister keeps one only through its own upgrade (deleted once verified).
#
# Safe to re-run after an interruption (network error, closed laptop): a re-run
# of the same tag reuses the snapshots it already took, so they still hold the
# state from before this release.
#
# Settings: BOS_ENV=staging for a dry run on staging; KEEP_FROZEN=1 to leave the
# app frozen at the end (when it was already frozen for an incident).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
source scripts/production-lib.sh
# Staging-only builds (decision 0087) never reach production: the module hashes
# must equal the release's anyway, and no build feature may be set here.
[[ -z "${ORGANIZATION_FEATURES:-}${BOS_STAGING_TOOLS:-}" ]] || die "unset ORGANIZATION_FEATURES and BOS_STAGING_TOOLS: production builds use no features."

TAG="${1:?release tag, e.g. v0.1.0}"
ID="${2:-owner}"
REPO="${REPO:-thongton11314/Self-Business-OS}"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "release tag must look like v1.2.3"

[[ -z "$(git status --porcelain)" ]] || die "Working tree not clean."
git fetch --tags origin main
# Only a release cut from main (security review #48, decision 0028 #4).
git merge-base --is-ancestor "refs/tags/$TAG" origin/main || die "$TAG is not on main; refusing to deploy it."
git checkout --quiet "refs/tags/$TAG"

# 1. The release exists, is published (not a draft), so the Release workflow finished.
draft="$(gh release view "$TAG" -R "$REPO" --json isDraft --jq .isDraft)"
[[ "$draft" == "false" ]] || die "Release $TAG is not published yet."
rm -rf .release && mkdir .release
gh release download "$TAG" -R "$REPO" -p SHA256SUMS -D .release

# Rebuild locally and confirm a byte-for-byte match with what CI built and tested.
scripts/reproducible-build.sh --verify .release/SHA256SUMS
SUMS=artifacts/SHA256SUMS

# The frontend's assets are built here, outside the pinned image, and aren't in
# SHA256SUMS. Make sure the test sign-in (#51) can't slip in: no VITE_E2E from
# the shell or an untracked .env file, and the built bundle is checked.
unset VITE_E2E
for f in frontend/.env*; do [[ -e "$f" ]] && die "remove $f first: env files can change the production build."; done
check_frontend() {
  node frontend/scripts/check-no-e2e.mjs frontend/dist
}
icpe build frontend
check_frontend || die "the frontend build contains the test sign-in; nothing was changed."

echo
echo "About to deploy $TAG to ${BOS_ENV^^} as identity '$ID' ($(icp identity principal --identity "$ID"))."
read -r -p "Type 'deploy $TAG' to continue: " answer
[[ "$answer" == "deploy $TAG" ]] || { echo "Cancelled."; exit 1; }
log_init

verify_hashes() {
  local bad=0 c want
  for c in "${CANISTERS[@]}"; do
    want="$(want_hash "$SUMS" "$c")"
    if runs_hash "$c" "$want"; then
      echo "  $c runs $want"
    else
      echo "  $c does NOT run $want" >&2
      bad=1
    fi
  done
  return "$bad"
}

offer_rollback() { # reason
  echo >&2
  echo "STOPPED: $1" >&2
  echo "Backends may be stopped and the app is frozen (read-only)." >&2
  read -r -p "Roll back every canister to its snapshot from before $TAG now? Type 'rollback': " a || a=""
  if [[ "$a" == rollback ]]; then
    BOS_ROLLBACK_CONFIRMED=1 scripts/rollback-production.sh "$TAG" "$ID" || true
  else
    echo "Not rolled back. Re-run this script to try again, or later: scripts/rollback-production.sh $TAG $ID" >&2
  fi
  exit 1
}

# First deploy into empty canisters: nothing to freeze, snapshot or roll back.
if ! installed organization; then
  note "First install: the canisters have no code yet."
  icpe deploy
  verify_hashes || die "on-chain module hashes differ from $SUMS"
  check_frontend || die "the deployed frontend contains the test sign-in; reinstall it from a clean build."
  scripts/smoke-test.sh "$BOS_ENV" --identity "$ID"
  echo "$BOS_ENV is on $TAG."
  exit 0
fi

# 2. Freeze, then stop the backends, so no write lands after the snapshot.
note "Freezing the app (read-only) for $TAG."
if [[ -n "$(log_id "$TAG" organization)" ]]; then
  # Re-run: an interrupted try may have left the organization canister stopped.
  # It was frozen before it stopped, so starting it lets no write in.
  icpe canister start organization >/dev/null 2>&1 || true
fi
freeze true "release $TAG" || die "Could not freeze the organization canister; nothing was changed."

# Table sizes once frozen, for the smoke test to compare after the upgrade (#42).
# Empty when this release's canister predates `invariants`; the smoke test then
# skips the row comparison.
scripts/table-counts.sh "$BOS_ENV" --identity "$ID" > .release/tables-before

stopped=()
for c in "${BACKEND_CANISTERS[@]}"; do
  if icpe canister stop "$c"; then
    stopped+=("$c")
  else
    echo "Could not stop $c. Starting the others again and lifting the freeze." >&2
    for s in "${stopped[@]}"; do icpe canister start "$s" || true; done
    [[ "${KEEP_FROZEN:-}" == 1 ]] || freeze false || true
    die "$c did not stop; nothing was upgraded. Try again in a few minutes."
  fi
done

# Snapshots: reuse this tag's snapshots on a re-run, otherwise take new ones.
resume=1
for c in "${CANISTERS[@]}"; do
  id="$(log_id "$TAG" "$c")"
  if [[ -z "$id" ]] || ! snapshot_exists "$c" "$id"; then resume=0; break; fi
done
if (( resume )); then
  note "Re-run of $TAG: keeping the snapshots already taken before it."
else
  for c in "${CANISTERS[@]}"; do
    old="$(log_id "$TAG" "$c")"
    [[ -z "$old" ]] || snapshot_exists "$c" "$old" || old=""
    if [[ -n "$old" ]]; then
      echo "  $c: keeping snapshot $old from the earlier try"
      continue
    fi
    replace=""
    if [[ "$c" == files ]]; then
      # One snapshot at most: replace any earlier one still kept.
      replace="$(kept_release_snapshots files | tail -n1)"
    else
      prune_release_snapshots "$c" "$KEEP_RELEASE_SNAPSHOTS"
    fi
    if [[ "$c" == frontend ]]; then icpe canister stop frontend; fi
    id="$(icpe canister snapshot create "$c" --quiet ${replace:+--replace "$replace"} | tail -n1 | tr -d '[:space:]')"
    if [[ "$c" == frontend ]]; then icpe canister start frontend; fi
    [[ -n "$id" ]] || die "no snapshot id returned for $c"
    [[ -z "$replace" ]] || log_mark_deleted "$c" "$replace"
    log_add "$TAG" "$c" "$id"
    echo "  $c: snapshot $id (before $TAG)"
  done
fi

# 3. Upgrade. The default "auto" mode never reinstalls, so data is kept.
note "Upgrading to $TAG."
icpe deploy || offer_rollback "the upgrade failed part way. Re-running this script is safe."

note "Checking the module hashes on ICP."
verify_hashes || offer_rollback "ICP does not run the modules built for $TAG."

check_frontend || offer_rollback "the deployed frontend contains the test sign-in."

# 4. Start still frozen, smoke-test, then lift the freeze.
for c in "${BACKEND_CANISTERS[@]}"; do icpe canister start "$c"; done
scripts/smoke-test.sh "$BOS_ENV" --before .release/tables-before --identity "$ID" || offer_rollback "the smoke test failed."

if [[ "${KEEP_FROZEN:-}" == 1 ]]; then
  note "KEEP_FROZEN=1: the app stays read-only. Lift it in Admin, Operations or with freeze_by_controller."
else
  freeze false || die "Upgraded, but the freeze could not be lifted. Lift it in Admin, Operations."
fi

# The files canister's snapshot was only for this upgrade (storage cost).
id="$(log_id "$TAG" files)"
if [[ -n "$id" ]] && snapshot_exists files "$id"; then
  icpe canister snapshot delete files "$id"
  log_mark_deleted files "$id"
fi

echo
echo "$BOS_ENV is on $TAG. Roll back with: scripts/rollback-production.sh $TAG $ID"
