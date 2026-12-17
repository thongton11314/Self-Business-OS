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
  unset FAKE_STATUS_FAIL FAKE_LOW_CYCLES FAKE_HEAP_BYTES FAKE_NO_INVARIANTS FAKE_UNBALANCED FAKE_WRONG_HASH FAKE_DEPLOY_FAIL FAKE_STOP_FAIL KEEP_FROZEN FAKE_NOT_ON_MAIN FAKE_E2E_BUILD FAKE_E2E_DEPLOY VITE_E2E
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

# --- Invariants: books that don't balance stop the deploy (#42) ---------
freeze_off() { echo false >"$work/icp/organization/frozen"; }
freeze_off
export FAKE_UNBALANCED=1
code=0; deploy v1.2.0 "no" || code=$?
unset FAKE_UNBALANCED
check "books that don't balance after the upgrade stop the deploy, still frozen" \
  bash -c "[[ $code -ne 0 && '$(frozen)' == true ]] && grep -q 'do not balance' $work/out"
check "the table sizes from before were saved for the smoke test" test -s "$work/repo/.release/tables-before"
export FAKE_NO_INVARIANTS=1
rollback v1.2.0
unset FAKE_STATUS_FAIL FAKE_LOW_CYCLES FAKE_HEAP_BYTES FAKE_NO_INVARIANTS
check "rolling back to a release without invariants still passes the smoke test" \
  bash -c "[[ '$(frozen)' == false ]] && grep -q 'no invariants in this release' $work/out"

# --- Weekly backup and restore drill (#34) -------------------------------
setup
deploy v0.1.0
deploy v0.2.0
bk="$work/backups/2026-12-13"
export FAKE_DOWNLOAD_FAIL=1
export FAKE_HEAP_BYTES=65_536  # health at backup time reports a heap (#40)
code=0; "$work/repo/scripts/backup-snapshots.sh" owner "$bk" >"$work/out" 2>&1 || code=$?
unset FAKE_DOWNLOAD_FAIL
check "an interrupted download exits non-zero and leaves the app writable" \
  bash -c "[[ $code -ne 0 && '$(frozen)' == false ]]"
check "every canister is running after the interruption" all_running
"$work/repo/scripts/backup-snapshots.sh" owner "$bk" >"$work/out" 2>&1
check "the re-run resumes the download with the same snapshots" bash -c "[[ -s $work/icp/resumed && -f $bk/SHA256SUMS ]]"
check "the backup's manifest checks out" bash -c "cd $bk && sha256sum --quiet -c SHA256SUMS"
check "the backup was taken frozen and the app is writable again" \
  bash -c "[[ \$(sed -n 3p $bk/organization/snapshot.bin) == true && '$(frozen)' == false ]]"
check "backup snapshots are deleted from ICP once downloaded; release snapshots stay" \
  bash -c "[[ $(snaps organization) == 1 && $(snaps directory) == 1 ]]"

mkdir -p "$work/offsite"
age-keygen -o "$work/age.key" 2>/dev/null || true
if command -v age >/dev/null && [[ -s "$work/age.key" ]]; then
  bk2="$work/backups/2026-12-20"
  BACKUP_AGE_RECIPIENT="$(age-keygen -y "$work/age.key")" BACKUP_OFFSITE_DIR="$work/offsite" \
    "$work/repo/scripts/backup-snapshots.sh" owner "$bk2" >"$work/out" 2>&1
  enc="$work/offsite/business-os-production-2026-12-20.tar.age"
  check "the offsite copy is age-encrypted" bash -c "[[ -s $enc ]] && ! grep -q data-after $enc && head -c 21 $enc | grep -q age-encryption.org"
  check "the offsite copy opens with the private key" bash -c "age -d -i $work/age.key $enc | tar -t | grep -q organization/snapshot.bin"
fi

: >"$work/icp/calls.log"
# The heap differs from the backup's health (#40); the drill ignores it.
printf 'drill\n' | FAKE_HEAP_BYTES=131_072 "$work/repo/scripts/restore-drill.sh" "$bk" backup-principal owner >"$work/out" 2>&1
check "the drill boots the backup and matches production's health" grep -q PASSED "$work/out"
check "the drill canister has only the owner and backup key as controllers" \
  bash -c "cat $work/icp/drill-*/controllers 2>/dev/null; grep -q 'controller aaaaa-owner-principal --controller backup-principal' $work/icp/calls.log"
check "the drill canister is deleted afterwards" bash -c "grep -q 'deleted drill-' $work/icp/deleted"
check "the drill never touches a staging or production canister" bash -c "! grep -q -- ' -e ' $work/icp/calls.log"
echo tampered >>"$bk/organization/snapshot.bin"
code=0; printf 'drill\n' | "$work/repo/scripts/restore-drill.sh" "$bk" backup-principal owner >"$work/out" 2>&1 || code=$?
check "a damaged backup is refused before anything is created" bash -c "[[ $code -ne 0 ]] && grep -q manifest $work/out"

# --- Cycles monitor (#155, #40) ---------------------------------------------
setup
icp canister status >/dev/null  # creates the fake canisters
for c in directory organization files frontend; do echo 0123 >"$work/icp/$c/hash"; done
mon() { # environment -> exit code; report in $work/report
  local code=0
  MONITOR_STATE_DIR="$work/monitor" MONITOR_REPORT="$work/report" \
    "$work/repo/scripts/cycles-monitor.sh" "$1" --identity monitor >"$work/out" 2>&1 || code=$?
  echo "$code"
}
export FAKE_HEAP_BYTES=3_211_264
check "healthy canisters pass, with each backend's heap against its limit" \
  bash -c "[[ $(mon production) == 0 ]] && grep -q '| organization |.*| 3 of 536 MB (0%) |' $work/report"
check "the monitor only reads: no call changes a canister" \
  bash -c "! grep -qE 'canister (install|stop|start|delete|top-up|settings)|deploy' $work/icp/calls.log"
FAKE_LOW_CYCLES=organization
export FAKE_LOW_CYCLES
check "under 60 days above the reserve in production raises an alert" \
  bash -c "[[ $(mon production) == 2 ]] && grep -q 'LOW: under 60 days' $work/report"
check "a customer install gets production's 60 days, not staging's 14" \
  bash -c "[[ $(mon acme-bakery) == 2 ]] && grep -q 'LOW: under 60 days' $work/report"
unset FAKE_LOW_CYCLES
FAKE_HEAP_BYTES=400_000_000
check "a heap over 70% of the Wasm memory limit raises an alert" \
  bash -c "[[ $(mon staging) == 2 ]] && grep -q 'HEAP: over 70%' $work/report"
FAKE_HEAP_BYTES=3_211_264
export FAKE_STATUS_FAIL=1
check "status unreadable once fails the run without an alert" \
  bash -c "[[ $(mon production) == 1 ]] && grep -q 'not allowed' $work/out"
echo $(( $(date -u +%s) - 3 * 86400 )) >"$work/monitor/production.unreadable-since"
check "status unreadable for two days raises an alert" \
  bash -c "[[ $(mon production) == 2 ]] && grep -q 'status unreadable' $work/report"
unset FAKE_STATUS_FAIL
check "a good read clears the unreadable clock" \
  bash -c "[[ $(mon production) == 0 && ! -e $work/monitor/production.unreadable-since ]]"
unset FAKE_HEAP_BYTES

# --- Nightly encrypted export (#227) -------------------------------------
if command -v age >/dev/null && command -v node >/dev/null; then
  setup
  deploy v0.1.0
  age-keygen -o "$work/nightly.key" 2>/dev/null
  head -c 300000 /dev/urandom >"$work/plain.db"
  age -r "$(age-keygen -y "$work/nightly.key")" -o "$work/export.age" "$work/plain.db"
  export FAKE_EXPORT_FILE="$work/export.age"
  "$work/repo/scripts/export-nightly.sh" owner "$work/exports" >"$work/out" 2>&1 || true
  saved="$(find "$work/exports" -name 'business-os-production-*.db.age' | head -n1)"
  check "the nightly export saves the encrypted file byte for byte" cmp -s "$saved" "$work/export.age"
  check "it opens with the private key and only with it" \
    bash -c "age -d -i $work/nightly.key '$saved' | cmp -s - $work/plain.db && ! grep -q . <(age -d -i <(age-keygen 2>/dev/null) '$saved' 2>/dev/null)"
  check "the export is finished on the canister" bash -c "[[ \$(cat $work/icp/export) == finished ]]"
  rm -f "$saved"
  export FAKE_EXPORT_FAIL=1
  code=0; "$work/repo/scripts/export-nightly.sh" owner "$work/exports" >"$work/out" 2>&1 || code=$?
  unset FAKE_EXPORT_FAIL
  check "an interrupted download fails, leaves no file, and ends the export" \
    bash -c "[[ $code -ne 0 && -z \$(ls $work/exports) && \$(cat $work/icp/export) == finished ]]"
  for d in 01 02 03 04; do touch "$work/exports/business-os-production-2026-01-$d.db.age"; done
  BOS_EXPORT_KEEP=3 "$work/repo/scripts/export-nightly.sh" owner "$work/exports" >"$work/out" 2>&1
  check "only the newest exports are kept" \
    bash -c "[[ \$(ls $work/exports | wc -l) == 3 && ! -e $work/exports/business-os-production-2026-01-02.db.age ]]"
  unset FAKE_EXPORT_FILE
fi

# --- Staging drill (the same logic with the real icp-cli in a workflow) ----
setup
w="$work/wasm"; mkdir -p "$w"
for c in directory organization files frontend; do echo "$c module" >"$w/$c.wasm"; done
(cd "$w" && sha256sum ./*.wasm | sed "s# \./# #") >"$w/SHA256SUMS"
export FAKE_RELEASE_SUMS="$w/SHA256SUMS" FAKE_DEPLOY_SUMS="$w/SHA256SUMS" FAKE_DEPLOY_DATA=staging-data
printf 'deploy v0.1.0\n' | "$work/repo/scripts/deploy-production.sh" v0.1.0 owner >/dev/null 2>&1
export BOS_ENV=staging
"$work/repo/scripts/staging-drill.sh" "$w" ci-deployer >"$work/out" 2>&1 && code=0 || code=$?
check "the staging drill passes and skips the export without a key" \
  bash -c "[[ $code -eq 0 ]] && grep -q 'Staging drill passed' $work/out && grep -q 'skipped' $work/out"
check "it rolls back to the data from before the drill" bash -c "[[ '$(data_of organization)' == staging-data && '$(frozen)' == false ]]"
check "it leaves no snapshots behind" bash -c "[[ $(snaps organization) == 0 && $(snaps directory) == 0 && $(snaps files) == 0 ]]"
check "every canister is running afterwards" all_running

FAKE_UNBALANCED=1 "$work/repo/scripts/staging-drill.sh" "$w" ci-deployer >"$work/out" 2>&1 && code=0 || code=$?
check "a failed drill starts the backends, lifts the freeze and deletes its snapshots" \
  bash -c "[[ $code -ne 0 && '$(frozen)' == false && $(snaps organization) == 0 && $(snaps directory) == 0 && $(snaps files) == 0 ]] && grep -q 'deleted drill snapshot' $work/out"
check "every canister is running after a failed drill" all_running

for c in organization files; do
  icp canister stop "$c" -e staging >/dev/null
  icp canister snapshot create "$c" -e staging >/dev/null
  icp canister start "$c" -e staging >/dev/null
done
DELETE_LEFTOVER_SNAPSHOTS=1 "$work/repo/scripts/staging-drill.sh" "$w" ci-deployer >"$work/out" 2>&1 && code=0 || code=$?
check "with DELETE_LEFTOVER_SNAPSHOTS it deletes leftover snapshots first, then passes" \
  bash -c "[[ $code -eq 0 && $(snaps organization) == 0 && $(snaps files) == 0 ]] && grep -q 'Delete leftover staging snapshots' $work/out"
unset BOS_ENV FAKE_RELEASE_SUMS FAKE_DEPLOY_SUMS FAKE_DEPLOY_DATA

# --- New customer install (#126) --------------------------------------------
setup
r="$work/repo"
cp "$src/icp.yaml" "$r/icp.yaml"
mkdir -p "$r/.icp/data/mappings"
cp "$src/.icp/data/mappings/staging.ids.json" "$r/.icp/data/mappings/"
staging_ids="$(cat "$r/.icp/data/mappings/staging.ids.json")"
yaml_before="$(cat "$r/icp.yaml")"
newinst() { # answer args...: runs new-install.sh, typing the answer at its prompt
  local a="$1"; shift
  printf '%s\n' "$a" | "$r/scripts/new-install.sh" "$@" >"$work/out" 2>&1
}
created() { grep -c " $1 " "$work/icp/created" 2>/dev/null || echo 0; }
ids() { jq -r 'keys | join(",")' "$r/.icp/data/mappings/$1.ids.json" 2>/dev/null; }

newinst x acme-bakery owner backup-principal && code=0 || code=$?
check "an install without --cycles is refused before anything changes" \
  bash -c "[[ $code -ne 0 && '$(created acme-bakery)' == 0 ]] && grep -q 'cycles is required' $work/out && [[ \"\$(cat $r/icp.yaml)\" == \"\$0\" ]]" "$yaml_before"
bad=0
for n in Acme staging production files a x- 1shop acme_bakery; do
  if newinst x "$n" owner backup-principal --cycles 2t; then bad=1; fi
done
check "bad or reserved install names are refused" bash -c "[[ $bad == 0 && \"\$(cat $r/icp.yaml)\" == \"\$0\" ]]" "$yaml_before"

newinst no acme-bakery owner backup-principal --cycles 2t && code=0 || code=$?
check "answering anything but the install name spends nothing" \
  bash -c "[[ $code -ne 0 && '$(created acme-bakery)' == 0 ]] && grep -q Cancelled $work/out"

newinst acme-bakery acme-bakery owner backup-principal --cycles 2t && code=0 || code=$?
check "a new install gets its own four canisters and mapping" \
  bash -c "[[ $code -eq 0 && '$(ids acme-bakery)' == 'directory,files,frontend,organization' ]]"
check "they are created on the confidential subnet with 2t each" \
  bash -c "[[ \$(grep -c 'canister create .*-e acme-bakery.*--subnet re2t4-.*--cycles 2t' $work/icp/calls.log) == 4 ]]"
check "the controllers are you and your backup only" \
  bash -c "[[ \$(grep -c ' acme-bakery aaaaa-owner-principal,backup-principal,$' $work/icp/created) == 4 ]]"
check "icp.yaml gains the install once, with production's settings" \
  bash -c "[[ \$(grep -cx '  - name: acme-bakery' $r/icp.yaml) == 1 ]] && python3 -c '
import sys, yaml
envs = {e[\"name\"]: e for e in yaml.safe_load(open(sys.argv[1]))[\"environments\"]}
assert envs[\"acme-bakery\"][\"settings\"] == envs[\"production\"][\"settings\"], envs[\"acme-bakery\"]
assert envs[\"acme-bakery\"][\"network\"] == \"ic\"
' $r/icp.yaml"
check "no other install's mapping is touched" \
  bash -c "[[ \"\$(cat $r/.icp/data/mappings/staging.ids.json)\" == \"\$0\" && ! -e $r/.icp/data/mappings/production.ids.json ]]" "$staging_ids"
check "it prints the deploy and invite steps for this install" \
  grep -q "BOS_ENV=acme-bakery scripts/deploy-production.sh" "$work/out"

newinst x acme-bakery owner backup-principal --cycles 2t && code=0 || code=$?
check "re-running a finished install creates nothing and asks nothing" \
  bash -c "[[ $code -eq 0 && '$(created acme-bakery)' == 4 && \$(grep -cx '  - name: acme-bakery' $r/icp.yaml) == 1 ]] && grep -q 'nothing to create' $work/out"

FAKE_CREATE_FAIL=files newinst beta-shop beta-shop owner backup-principal --cycles 1.5t && code=0 || code=$?
check "a run that stops part way says what exists and how to finish" \
  bash -c "[[ $code -ne 0 && '$(ids beta-shop)' == 'directory,organization' ]] && grep -q 'run the same command again' $work/out"
newinst beta-shop beta-shop owner backup-principal --cycles 1.5t && code=0 || code=$?
check "the re-run creates only the missing canisters" \
  bash -c "[[ $code -eq 0 && '$(ids beta-shop)' == 'directory,files,frontend,organization' && '$(created beta-shop)' == 4 ]] && grep -q 'Exists: *directory' $work/out"

CYCLES_PER_CANISTER='' "$r/scripts/create-canisters.sh" acme-bakery owner backup-principal </dev/null >"$work/out" 2>&1 && code=0 || code=$?
check "creating an install's canisters needs an explicit cycles amount" \
  bash -c "[[ $code -ne 0 ]] && grep -q 'no default spend' $work/out"
check "an install that isn't in icp.yaml is refused" \
  bash -c "! CYCLES_PER_CANISTER=2t $r/scripts/create-canisters.sh gamma owner backup-principal </dev/null >$work/out 2>&1 && grep -q 'new-install.sh' $work/out"

echo deployed >"$work/icp/organization/hash" # the release is deployed first
"$r/scripts/install-owner-invite.sh" acme-bakery owner >"$work/out" 2>&1 && code=0 || code=$?
inv="$BOS_STATE_DIR/acme-bakery-owner-invite.txt"
front="$(jq -r .frontend "$r/.icp/data/mappings/acme-bakery.ids.json")"
check "the owner invite link goes to a private file for this install's frontend" \
  bash -c "[[ $code -eq 0 && \$(stat -c %a $inv) == 600 ]] && grep -q \"https://$front.icp0.io/welcome#[0-9a-f]\\{64\\}\" $inv"
check "the invite code is never printed" bash -c "! grep -qE '[0-9a-f]{64}' $work/out"
check "an install with no canisters can't be invited to" \
  bash -c "! $r/scripts/install-owner-invite.sh gamma owner >/dev/null 2>&1"

# --- Staging-only builds never reach production (decision 0087) -------------
check "the production deploy refuses a build feature" \
  bash -c "! ORGANIZATION_FEATURES=staging-tools $r/scripts/deploy-production.sh v0.1.0 owner </dev/null >$work/out 2>&1 && grep -q 'production builds use no features' $work/out"
check "the staging-tools variant isn't built without the workflow's switch" \
  bash -c "! ORGANIZATION_FEATURES=staging-tools $r/scripts/build-organization.sh >$work/out 2>&1 && grep -q 'decision 0087' $work/out"

# --- The assistant gateway is on staging only (#677, decision 0085) ----------
cans() { (cd "$src" && source scripts/config.sh && canisters_for "$1" && echo "${CANISTERS[*]} / ${BACKEND_CANISTERS[*]}"); }
check "staging has the assistant gateway as a backend canister" \
  bash -c "[[ '$(cans staging)' == 'directory organization files frontend assistant / directory organization files assistant' ]]"
check "production keeps its four canisters until the owner approves the gateway there" \
  bash -c "[[ '$(cans production)' == 'directory organization files frontend / directory organization files' ]]"
check "the gateway creator refuses more than the 1T the owner approved (decision 0093)" \
  bash -c "! $r/scripts/staging-create-assistant.sh $work 1000000000001 >$work/out 2>&1 && grep -q '(1T)' $work/out"
check "the gateway creator refuses a cycles amount that isn't a number" \
  bash -c "! $r/scripts/staging-create-assistant.sh $work lots >$work/out 2>&1 && grep -q '(1T)' $work/out"

if ((failures)); then echo "$failures failed"; exit 1; fi
echo "All production script tests passed."
