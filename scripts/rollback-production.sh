#!/usr/bin/env bash
# Restores production to the snapshots taken just before a named release was
# deployed. Owner only. Data written since that deploy is lost.
#
#   scripts/rollback-production.sh v0.3.0 [owner-identity]
#
# Every canister with a kept snapshot for v0.3.0 (directory, organization and
# frontend; files too if its upgrade snapshot still exists) is restored, or none
# is: the script checks that all of them exist before it changes anything. The
# files canister's snapshot is deleted once its upgrade is verified, so after a
# finished deploy files keeps its data and code; its interface stays backward
# compatible, and files uploaded since are simply not referenced.
#
# The snapshots come back frozen (the deploy froze before taking them), so
# nothing is written until the smoke test passes and the freeze is lifted.
# Settings: BOS_ENV, BOS_STATE_DIR, KEEP_FROZEN=1 (see production-lib.sh).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
source scripts/production-lib.sh

TAG="${1:-}"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "usage: scripts/rollback-production.sh <release tag, e.g. v0.3.0> [identity]"
ID="${2:-owner}"
log_init

# Every snapshot to restore must exist before anything changes: all or none.
targets=() ids=()
for c in "${CANISTERS[@]}"; do
  id="$(log_id "$TAG" "$c")"
  [[ -n "$id" ]] || continue
  snapshot_exists "$c" "$id" || die "$c's snapshot from before $TAG ($id) is no longer on ICP; nothing was changed."
  targets+=("$c"); ids+=("$id")
done
(( ${#targets[@]} > 0 )) || die "No snapshots recorded for $TAG in $SNAPSHOT_LOG; nothing was changed."
for need in directory organization; do
  [[ " ${targets[*]} " == *" $need "* ]] || die "No kept snapshot of $need from before $TAG; nothing was changed."
done

echo "Roll ${BOS_ENV^^} back to the state from before $TAG:"
for i in "${!targets[@]}"; do echo "  ${targets[$i]} <- snapshot ${ids[$i]}"; done
[[ " ${targets[*]} " == *" files "* ]] || echo "  files keeps its current data and code (its upgrade snapshot was deleted once verified)"
if [[ "${BOS_ROLLBACK_CONFIRMED:-}" != 1 ]]; then
  read -r -p "Data written since then is lost. Type 'rollback $TAG': " a
  [[ "$a" == "rollback $TAG" ]] || { echo "Cancelled."; exit 1; }
fi

# Freeze first so nothing is written while the others stop. Best effort: the
# broken release may not answer, and the snapshots come back frozen anyway.
freeze true "rollback to before $TAG" 2>/dev/null || echo "  (could not freeze the running app; continuing)"

for c in "${targets[@]}"; do icpe canister stop "$c"; done
for i in "${!targets[@]}"; do
  icpe canister snapshot restore "${targets[$i]}" "${ids[$i]}"
  echo "  ${targets[$i]} restored to ${ids[$i]}"
done
for c in "${targets[@]}"; do icpe canister start "$c"; done
# A backend outside the targets may still be stopped from the deploy.
for c in "${BACKEND_CANISTERS[@]}"; do icpe canister start "$c" >/dev/null 2>&1 || true; done

scripts/smoke-test.sh "$BOS_ENV" --identity "$ID" || die "Restored, but the smoke test failed. The app stays frozen."
if [[ "${KEEP_FROZEN:-}" == 1 ]]; then
  echo "KEEP_FROZEN=1: the app stays read-only."
else
  freeze false || die "Restored, but the freeze could not be lifted. Lift it in Admin, Operations."
fi
echo "$BOS_ENV is back to the state from before $TAG."
