#!/usr/bin/env bash
# Staging drill: runs the owner's production deploy, rollback and nightly
# export logic against staging with the real icp-cli, as the CI staging key,
# so the owner's first production run isn't the first real run.
#
#   scripts/staging-drill.sh <dir with staging's SHA256SUMS and *.wasm> [identity]
#
# Uses the Wasm staging already runs (the Deploy staging artifact), so nothing
# new is built or shipped:
#  1. checks ICP runs those hashes (status parsing);
#  2. freezes, stops the backends, snapshots them (snapshot create and list);
#  3. upgrades each backend to the same Wasm (one normal upgrade, ~17B cycles
#     in all), verifies hashes, starts them frozen, smoke-tests, unfreezes;
#  4. rolls back to the snapshots with scripts/rollback-production.sh
#     (restore, freeze carried in the snapshot, smoke test, unfreeze);
#  5. deletes the drill snapshots;
#  6. if the owner has set staging's export key, runs scripts/export-nightly.sh
#     into a temporary folder, checks the file and deletes it.
# Writes made to staging during the few minutes between 2 and 4 are rolled back.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
export BOS_ENV=staging
DIR="${1:?folder with the SHA256SUMS and Wasm that staging runs}"
ID="${2:-ci-deployer}"
own_home=""
export BOS_STATE_DIR="${BOS_STATE_DIR:-$(mktemp -d)}"
# In CI the staging deploy key comes in as a secret; import it into a throwaway
# icp home, as scripts/staging-add-controller.sh does. It controls staging only.
if [[ -n "${ICP_STAGING_DEPLOYER_PEM:-}" ]]; then
  export ICP_HOME
  ICP_HOME="$(mktemp -d)"; own_home=1
  (umask 077; printf "%s\n" "$ICP_STAGING_DEPLOYER_PEM" >"$ICP_HOME/deployer.pem")
  unset ICP_STAGING_DEPLOYER_PEM
  icp identity import "$ID" --from-pem "$ICP_HOME/deployer.pem" --storage plaintext >/dev/null
  rm -f "$ICP_HOME/deployer.pem"
  icp identity default "$ID"
  # Same monthly cap as the staging deploy (STAGING_MONTHLY_CYCLES_CAP).
  scripts/staging-budget-guard.sh
fi
source scripts/production-lib.sh
TAG=v0.0.0
SUMS="$DIR/SHA256SUMS"
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
step() { echo "==> $*"; echo "- $*" >>"$summary"; }
log_init
cleanup() {
  for c in "${BACKEND_CANISTERS[@]}"; do icpe canister start "$c" >/dev/null 2>&1 || true; done
  freeze false >/dev/null 2>&1 || true
  # The upgrade reinstalled the same Wasm, so the snapshots aren't needed to
  # recover: delete this run's, so storage doesn't keep costing cycles.
  local c id
  for c in "${BACKEND_CANISTERS[@]}"; do
    id="$(log_id "$TAG" "$c" 2>/dev/null)" || continue
    [[ -n "$id" ]] || continue
    if icpe canister snapshot delete "$c" "$id" >/dev/null 2>&1; then
      echo "  $c: deleted drill snapshot $id" >&2
    else
      echo "  $c: could not delete drill snapshot $id; run the drill with delete_leftover_snapshots" >&2
    fi
  done
}
# On any failure (a failed command or die) between the freeze and the
# rollback: restart, unfreeze and delete this run's snapshots. A failed
# rollback keeps them, in case they're needed.
phase=""
on_exit() {
  local status=$?
  if [[ $status -ne 0 && "$phase" == drill ]]; then
    echo "Drill failed; starting the backends, lifting the freeze and deleting its snapshots." >&2
    cleanup
  fi
  [[ -z "$own_home" ]] || rm -rf "$ICP_HOME"
}
trap on_exit EXIT

# DELETE_LEFTOVER_SNAPSHOTS=1: first delete every snapshot of the staging
# backends. Only drills take snapshots on staging, so these are left over from
# a drill that stopped before it could clean up.
if [[ -n "${DELETE_LEFTOVER_SNAPSHOTS:-}" ]]; then
  step "Delete leftover staging snapshots"
  for c in "${BACKEND_CANISTERS[@]}"; do
    for id in $(snapshot_list "$c" | cut -f1); do
      icpe canister snapshot delete "$c" "$id"
      echo "  $c: deleted $id"
    done
  done
fi

step "Staging runs the expected modules"
for c in "${BACKEND_CANISTERS[@]}"; do
  runs_hash "$c" "$(want_hash "$SUMS" "$c")" || die "$c doesn't run $(want_hash "$SUMS" "$c")"
done

step "Freeze, stop and snapshot the backends"
phase=drill
freeze true "staging drill"
for c in "${BACKEND_CANISTERS[@]}"; do icpe canister stop "$c"; done
for c in "${BACKEND_CANISTERS[@]}"; do
  (( $(snapshot_count "$c") < ICP_SNAPSHOT_LIMIT )) || die "$c has no free snapshot slot"
  id="$(icpe canister snapshot create "$c" --quiet | tail -n1 | tr -d '[:space:]')"
  if [[ -z "$id" ]] || ! snapshot_exists "$c" "$id"; then die "snapshot of $c not listed"; fi
  log_add "$TAG" "$c" "$id"
  echo "  $c: snapshot $id"
done

step "Upgrade the backends to the same Wasm, verify, start frozen, smoke test, unfreeze"
for c in "${BACKEND_CANISTERS[@]}"; do
  icpe canister install "$c" --wasm "$DIR/$c.wasm" --mode upgrade --yes
  runs_hash "$c" "$(want_hash "$SUMS" "$c")" || die "$c hash differs after the upgrade"
done
for c in "${BACKEND_CANISTERS[@]}"; do icpe canister start "$c"; done
scripts/smoke-test.sh staging --identity "$ID"
freeze false

step "Roll back to the drill snapshots (scripts/rollback-production.sh)"
phase=rollback
BOS_ROLLBACK_CONFIRMED=1 scripts/rollback-production.sh "$TAG" "$ID"
phase=finished

step "Delete the drill snapshots"
for c in "${BACKEND_CANISTERS[@]}"; do
  id="$(log_id "$TAG" "$c")"
  icpe canister snapshot delete "$c" "$id"
  ! snapshot_exists "$c" "$id" || die "snapshot $id of $c still listed"
done

step "Nightly export trial (scripts/export-nightly.sh)"
out="$(mktemp -d)"
if res="$(scripts/export-nightly.sh "$ID" "$out" 2>&1)"; then
  f="$(find "$out" -name '*.db.age' | head -n1)"
  echo "  saved $(wc -c <"$f" | tr -d ' ') bytes, age header: $(head -c 21 "$f")"
  echo "  Export trial passed: $(wc -c <"$f" | tr -d ' ') bytes, encrypted to the owner's key." >>"$summary"
elif grep -q "export key" <<<"$res"; then
  echo "  skipped: $res"
  echo "  Export trial skipped: the owner hasn't set staging's export key yet." >>"$summary"
else
  echo "$res" >&2
  rm -rf "$out"
  die "the nightly export failed"
fi
rm -rf "$out"
step "Staging drill passed"
