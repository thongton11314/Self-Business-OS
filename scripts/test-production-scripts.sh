#!/usr/bin/env bash
# Tests for the owner's production scripts (deploy, rollback) against a fake
# icp-cli (scripts/testing/fake-icp) that keeps canister state in files. No
# network, Docker or keys. Run: scripts/test-production-scripts.sh
set -euo pipefail

src="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

# A throwaway copy of the scripts, with git, gh and the Docker build faked.
setup() {
  rm -rf "${work:?}/repo" "${work:?}/bin" "${work:?}/state" "${work:?}/icp"
  mkdir -p "$work/repo" "$work/bin" "$work/state"
  cp -r "$src/scripts" "$work/repo/scripts"
  mkdir -p "$work/repo/frontend/scripts"
  cp "$src/frontend/scripts/check-no-e2e.mjs" "$work/repo/frontend/scripts/"
  cp "$src/scripts/testing/fake-icp" "$work/bin/icp"
  cat >"$work/bin/git" <<'EOF'
#!/usr/bin/env bash
# merge-base --is-ancestor fails with FAKE_NOT_ON_MAIN; everything else succeeds.
[[ "$1" == merge-base && -n "${FAKE_NOT_ON_MAIN:-}" ]] && exit 1
exit 0
EOF
  cat >"$work/bin/gh" <<'EOF'
#!/usr/bin/env bash
# gh release view -> published; gh release download -D dir -> the release's sums.
case "$1 $2" in
  "release view") echo false ;;
  "release download") while (($#)); do [[ "$1" == -D ]] && cp "$FAKE_RELEASE_SUMS" "$2/SHA256SUMS"; shift; done ;;
esac
EOF
  cat >"$work/repo/scripts/reproducible-build.sh" <<'EOF'
#!/usr/bin/env bash
cd "$(dirname "$0")/.." && mkdir -p artifacts && cp "$FAKE_RELEASE_SUMS" artifacts/SHA256SUMS
EOF
  chmod +x "$work/bin/"* "$work/repo/scripts/reproducible-build.sh"
  export PATH="$work/bin:$PATH" FAKE_ICP="$work/icp" BOS_STATE_DIR="$work/state" HOME="$work"
  unset FAKE_WRONG_HASH FAKE_DEPLOY_FAIL FAKE_STOP_FAIL KEEP_FROZEN FAKE_NOT_ON_MAIN FAKE_E2E_BUILD FAKE_E2E_DEPLOY VITE_E2E
}

sums() { # version -> SHA256SUMS file for that release
  local f="$work/sums-$1"
  for c in directory organization files frontend; do
    printf '%s  %s.wasm\n' "$(printf '%s-%s' "$c" "$1" | sha256sum | cut -d' ' -f1)" "$c"
  done >"$f"
  echo "$f"
}

deploy() { # version [answers...]: runs the deploy, feeding the prompts
  local v="$1"; shift
  export FAKE_RELEASE_SUMS FAKE_DEPLOY_SUMS FAKE_DEPLOY_DATA="data-after-$v"
  FAKE_RELEASE_SUMS="$(sums "$v")"; FAKE_DEPLOY_SUMS="$FAKE_RELEASE_SUMS"
  printf '%s\n' "deploy $v" "$@" | "$work/repo/scripts/deploy-production.sh" "$v" owner >"$work/out" 2>&1
}
rollback() { # version
  printf '%s\n' "rollback $1" | "$work/repo/scripts/rollback-production.sh" "$1" owner >"$work/out" 2>&1
}

hash_of() { cat "$work/icp/$1/hash"; }
data_of() { cat "$work/icp/$1/data"; }
frozen() { cat "$work/icp/organization/frozen"; }
snaps() { find "$work/icp/$1/snaps" -type f | wc -l | tr -d ' '; }
want() { awk -v f="$2.wasm" '$2 == f { print $1 }' "$(sums "$1")"; }

check() { # name condition...
  local name="$1"; shift
  if "$@"; then echo "ok    $name"; else
    echo "FAIL  $name"; sed 's/^/      /' "$work/out" | tail -n 25; failures=$((failures + 1))
  fi
}
all_running() { for c in directory organization files frontend; do [[ "$(cat "$work/icp/$c/status")" == running ]] || return 1; done; }

# --- First install, then a normal upgrade --------------------------------
setup
deploy v0.1.0
check "first install deploys without freezing or snapshots" \
  bash -c "[[ \$(cat $work/icp/organization/hash) == $(want v0.1.0 organization) && \$(ls $work/icp/organization/snaps | wc -l) == 0 ]]"

deploy v0.2.0
check "upgrade runs the release, unfrozen and running" \
  bash -c "[[ '$(hash_of organization)' == '$(want v0.2.0 organization)' && '$(frozen)' == false ]]"
check "all canisters running after the upgrade" all_running
check "directory, organization and frontend keep a snapshot; files' is deleted once verified" \
  bash -c "[[ $(snaps directory) == 1 && $(snaps organization) == 1 && $(snaps frontend) == 1 && $(snaps files) == 0 ]]"
check "the snapshot was taken frozen, before the upgrade" \
  bash -c "id=\$(ls $work/icp/organization/snaps); [[ \$(sed -n 2p $work/icp/organization/snaps/\$id) == data-after-v0.1.0 && \$(sed -n 3p $work/icp/organization/snaps/\$id) == true ]]"
check "the snapshot is logged under the release it came before" \
  grep -qP '^v0\.2\.0\torganization\t' "$work/state/production-snapshots.tsv"

# --- A hash mismatch stops the deploy and offers rollback ----------------
export FAKE_WRONG_HASH=organization
code=0; deploy v0.3.0 "no" || code=$?
check "a hash mismatch exits non-zero" test "$code" -ne 0
check "a hash mismatch says so and offers the rollback" grep -q "does NOT run" "$work/out"
check "after a mismatch the app stays frozen" bash -c "[[ '$(frozen)' == true ]]"
unset FAKE_WRONG_HASH

# --- Two bad deploys in a row: the snapshot before the first is still there
rollback v0.3.0
check "rollback v0.3.0 returns to v0.2.0's code and data" \
  bash -c "[[ '$(hash_of organization)' == '$(want v0.2.0 organization)' && '$(data_of organization)' == data-after-v0.2.0 ]]"
check "rollback lifts the freeze after the smoke test" bash -c "[[ '$(frozen)' == false ]]"
check "rollback leaves every canister running" all_running

deploy v0.4.0
rollback v0.2.0
check "after two later deploys, rollback v0.2.0 returns to v0.1.0's code and data" \
  bash -c "[[ '$(hash_of organization)' == '$(want v0.1.0 organization)' && '$(data_of organization)' == data-after-v0.1.0 && '$(hash_of directory)' == '$(want v0.1.0 directory)' ]]"

# --- Only the last 3 release snapshots are kept --------------------------
for v in v0.5.0 v0.6.0 v0.7.0 v0.8.0; do deploy "$v"; done
check "at most 3 release snapshots per canister" \
  bash -c "[[ $(snaps organization) == 3 && $(snaps directory) == 3 && $(snaps frontend) == 3 && $(snaps files) == 0 ]]"
code=0; rollback v0.4.0 || code=$?
check "rollback to a pruned release changes nothing" \
  bash -c "[[ $code -ne 0 && '$(hash_of organization)' == '$(want v0.8.0 organization)' ]] && grep -q 'nothing was changed' $work/out"
check "an unknown release is refused" bash -c "! printf 'rollback v9.9.9\n' | $work/repo/scripts/rollback-production.sh v9.9.9 owner >/dev/null 2>&1"

# --- A canister that won't stop: nothing upgraded, app unfrozen ----------
export FAKE_STOP_FAIL=files
code=0; deploy v0.9.0 || code=$?
unset FAKE_STOP_FAIL
check "a canister that won't stop aborts before any snapshot or upgrade" \
  bash -c "[[ $code -ne 0 && '$(hash_of organization)' == '$(want v0.8.0 organization)' && '$(frozen)' == false ]] && ! grep -qP '^v0\.9\.0\t' $work/state/production-snapshots.tsv"
check "the canisters it stopped are started again" all_running

# --- Interrupted upgrade: a re-run reuses the snapshots from before it ----
export FAKE_DEPLOY_FAIL=files
code=0; deploy v1.0.0 "no" || code=$?
unset FAKE_DEPLOY_FAIL
first="$(grep -P '^v1\.0\.0\torganization\t' "$work/state/production-snapshots.tsv" | cut -f3)"
deploy v1.0.0
second="$(grep -P '^v1\.0\.0\torganization\t' "$work/state/production-snapshots.tsv" | cut -f3 | sort -u)"
check "an interrupted upgrade exits non-zero" test "$code" -ne 0
check "the re-run reuses the snapshot taken before the first try" test "$first" == "$second"
check "the re-run finishes the upgrade" \
  bash -c "[[ '$(hash_of files)' == '$(want v1.0.0 files)' && '$(frozen)' == false ]]"
rollback v1.0.0
check "rollback v1.0.0 restores v0.8.0's data, not the half-upgraded state" \
  bash -c "[[ '$(data_of organization)' == data-after-v0.8.0 ]]"

# --- Only tags on main; never the test sign-in (security review #48) ------
export FAKE_NOT_ON_MAIN=1
code=0; deploy v1.0.1 || code=$?
unset FAKE_NOT_ON_MAIN
check "a tag that isn't on main is refused before anything changes" \
  bash -c "[[ $code -ne 0 && '$(hash_of organization)' == '$(want v0.8.0 organization)' ]] && grep -q 'not on main' $work/out"
export FAKE_E2E_BUILD=1
code=0; deploy v1.0.2 || code=$?
unset FAKE_E2E_BUILD
check "a frontend build with the test sign-in is refused before the freeze" \
  bash -c "[[ $code -ne 0 && '$(hash_of organization)' == '$(want v0.8.0 organization)' && '$(frozen)' == false ]]"
touch "$work/repo/frontend/.env.local"
code=0; deploy v1.0.3 || code=$?
rm -f "$work/repo/frontend/.env.local"
check "an untracked frontend env file is refused" bash -c "[[ $code -ne 0 ]] && grep -q 'env files' $work/out"
export FAKE_E2E_DEPLOY=1
code=0; deploy v1.0.4 "no" || code=$?
unset FAKE_E2E_DEPLOY
check "a deployed frontend with the test sign-in stops before unfreezing" \
  bash -c "[[ $code -ne 0 && '$(frozen)' == true ]] && grep -q 'test sign-in' $work/out"
rollback v1.0.4
check "and rolls back to the release before it" bash -c "[[ '$(hash_of organization)' == '$(want v0.8.0 organization)' && '$(frozen)' == false ]]"

# --- KEEP_FROZEN leaves an incident freeze on ----------------------------
export KEEP_FROZEN=1
deploy v1.1.0
check "KEEP_FROZEN=1 leaves the app frozen" bash -c "[[ '$(frozen)' == true ]]"
unset KEEP_FROZEN

if ((failures)); then echo "$failures failed"; exit 1; fi
echo "All production script tests passed."
