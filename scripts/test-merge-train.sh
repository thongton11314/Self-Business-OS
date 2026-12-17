#!/usr/bin/env bash
# Tests for scripts/merge-train.sh's reading of check runs (#685).
# Check names have spaces; "Rust build, unit and browser tests" must not be
# read as a second "Rust". Runs offline: gh is replaced by a stub.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT

cat >"$tmp/gh" <<'STUB'
#!/usr/bin/env bash
# Stub: `gh api .../check-runs --jq <filter>` applies the filter to a fixture.
for ((i = 1; i <= $#; i++)); do
  if [[ "${!i}" == --jq ]]; then j=$((i + 1)); exec jq -r "${!j}" "$FIXTURE"; fi
done
echo "unexpected gh call: $*" >&2; exit 1
STUB
chmod +x "$tmp/gh"

cat >"$tmp/runs.json" <<'JSON'
{"check_runs": [
  {"name": "Rust", "conclusion": "success", "status": "completed", "started_at": "2026-12-17T09:46:05Z"},
  {"name": "Rust build, unit and browser tests", "conclusion": null, "status": "in_progress", "started_at": "2026-12-17T10:19:25Z"},
  {"name": "PocketIC tests (1 of 2)", "conclusion": "failure", "status": "completed", "started_at": "2026-12-17T10:01:13Z"},
  {"name": "Frontend", "conclusion": "failure", "status": "completed", "started_at": "2026-12-17T09:31:01Z"},
  {"name": "Frontend", "conclusion": "success", "status": "completed", "started_at": "2026-12-17T10:01:06Z"},
  {"name": "Security", "conclusion": null, "status": "queued", "started_at": "2026-12-17T10:19:12Z"}
]}
JSON

fails=0
expect() { # expect <check> <want> <got>
  if [[ "$3" == "$2" ]]; then echo "ok    $1 = $2"; else echo "FAIL  $1: want '$2', got '$3'"; fails=$((fails + 1)); fi
}

export PATH="$tmp:$PATH" FIXTURE="$tmp/runs.json" REPO=example/repo MERGE_TRAIN_LIB=1
# shellcheck disable=SC1091
source "$here/merge-train.sh"
set +e
declare -A got=()
read_checks got < <(checks deadbeef)
expect "Rust (not overwritten by the build job)" success "${got[Rust]:-missing}"
expect "Rust build, unit and browser tests" in_progress "${got[Rust build, unit and browser tests]:-missing}"
expect "Frontend (newest run wins)" success "${got[Frontend]:-missing}"
expect "Security" queued "${got[Security]:-missing}"
expect "PocketIC tests (1 of 2)" failure "${got[PocketIC tests (1 of 2)]:-missing}"
expect "Metadata (no run)" missing "${got[Metadata]:-missing}"

if (( fails )); then echo "$fails merge-train test(s) failed."; exit 1; fi
echo "All merge-train tests passed."
