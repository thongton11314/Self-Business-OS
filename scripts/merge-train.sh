#!/usr/bin/env bash
# The merge train (decision 0086, #662): merges PRs labeled `queue` one at a
# time, each tested exactly as it will land. GitHub's merge queue needs an
# organization-owned repo; this does the same job for one PR at a time.
#
# Each run looks at the oldest queued PR (lowest number) and takes one step:
#   1. Merge conflict with main, or a required check failed: take it off the
#      queue with a comment saying why, and look at the next one.
#   2. Behind main: bring it up to date (GitHub's "Update branch"), then start
#      the full CI and the Metadata check on the new head. Stop; the end of CI
#      runs the train again.
#   3. Up to date, checks still running or not started: start what's missing.
#   4. Up to date and every required check green on this exact head: squash
#      merge (pinned to that head), then start CI on main, which validates the
#      merge as a push would (a GITHUB_TOKEN merge starts no push run).
# Branch protection still decides: the train can't merge what it forbids.
#
# Run by .github/workflows/merge-train.yml. Needs GH_TOKEN and REPO.
# DRY_RUN=1 prints the step without changing anything.
set -euo pipefail

: "${REPO:?}"
dry="${DRY_RUN:-}"
required=(Rust Frontend Security Metadata)
label="queue"

say() { echo "$*"; [[ -n "${GITHUB_STEP_SUMMARY:-}" ]] && echo "- $*" >>"$GITHUB_STEP_SUMMARY"; return 0; }
act() { if [[ -n "$dry" ]]; then echo "DRY RUN: $*"; else "$@"; fi; }

drop() { # drop <pr> <reason>
  say "#$1 leaves the queue: $2"
  act gh api -X DELETE "repos/$REPO/issues/$1/labels/$label" >/dev/null || true
  act gh api "repos/$REPO/issues/$1/comments" -f body="The merge train took this PR off the queue: $2

Fix it, then add the \`$label\` label again.

---
_Merge train ([decision 0086](https://github.com/$REPO/blob/main/docs/decisions/0086-merge-train.md))_" >/dev/null
}

dispatch() { # dispatch <workflow file> <branch> [pr]
  if [[ -n "${3:-}" ]]; then
    act gh api -X POST "repos/$REPO/actions/workflows/$1/dispatches" -f ref="$2" -f "inputs[pr]=$3"
  else
    act gh api -X POST "repos/$REPO/actions/workflows/$1/dispatches" -f ref="$2"
  fi
}

# Newest check run per name on a commit: "name<TAB>conclusion-or-status".
# A tab, because names have spaces ("Rust build, unit and browser tests" must
# not be read as "Rust").
checks() {
  gh api "repos/$REPO/commits/$1/check-runs?per_page=100" --jq '
    [.check_runs[] | {name, s: (.conclusion // .status), t: .started_at}]
    | group_by(.name)[] | max_by(.t) | "\(.name)\t\(.s)"'
}

# Reads checks() output on stdin into the associative array named $1.
read_checks() {
  local -n into="$1"
  local name s
  # shellcheck disable=SC2034 # into is a nameref to the caller's array
  while IFS=$'\t' read -r name s; do [[ -n "$name" ]] && into["$name"]="$s"; done
  return 0
}

# MERGE_TRAIN_LIB=1 loads the functions only (scripts/test-merge-train.sh).
[[ -n "${MERGE_TRAIN_LIB:-}" ]] && return 0

# QUEUE="n1 n2" overrides the label lookup (for DRY_RUN checks).
queue="${QUEUE:-$(gh api "repos/$REPO/issues?state=open&labels=$label&per_page=100&sort=created&direction=asc" \
  --jq '[.[] | select(.pull_request) | .number] | sort | .[]')}"
[[ -n "$queue" ]] || { say "Queue empty."; exit 0; }

for n in $queue; do
  pr="$(gh api "repos/$REPO/pulls/$n")"
  head="$(jq -r .head.sha <<<"$pr")"
  branch="$(jq -r .head.ref <<<"$pr")"
  if [[ "$(jq -r .head.repo.full_name <<<"$pr")" != "$REPO" || "$(jq -r .draft <<<"$pr")" == true ]]; then
    drop "$n" "the train only merges ready (non-draft) PRs from branches in this repo."
    continue
  fi
  if ! jq -e '.labels | map(.name) | index("ready")' <<<"$pr" >/dev/null; then
    drop "$n" "it isn't labeled \`ready\`, so its full checks haven't run."
    continue
  fi
  # GitHub computes mergeability in the background; ask again until it knows.
  for _ in 1 2 3 4 5; do
    state="$(jq -r .mergeable_state <<<"$pr")"
    [[ "$state" != unknown ]] && break
    sleep 3
    pr="$(gh api "repos/$REPO/pulls/$n")"
  done
  if [[ "$state" == dirty ]]; then
    drop "$n" "it has a merge conflict with main. Merge main into the branch and resolve it."
    continue
  fi

  behind="$(gh api "repos/$REPO/compare/main...$head" --jq .behind_by)"
  if (( behind > 0 )); then
    say "#$n is $behind commit(s) behind main: updating it and starting its checks."
    act gh api -X PUT "repos/$REPO/pulls/$n/update-branch" -f expected_head_sha="$head" >/dev/null
    if [[ -z "$dry" ]]; then
      for _ in $(seq 1 30); do
        sleep 2
        new="$(gh api "repos/$REPO/pulls/$n" --jq .head.sha)"
        [[ "$new" != "$head" ]] && break
      done
    fi
    dispatch ci.yml "$branch"
    dispatch metadata.yml "$branch" "$n"
    exit 0
  fi

  declare -A got=()
  read_checks got < <(checks "$head")
  failed="" waiting=""
  for c in "${required[@]}"; do
    case "${got[$c]:-missing}" in
      success) ;;
      failure|cancelled|timed_out|action_required|startup_failure|stale) failed+="$c (${got[$c]}) " ;;
      *) waiting+="$c " ;;
    esac
  done
  if [[ -n "$failed" ]]; then
    drop "$n" "required checks failed on $head: $failed"
    unset got; continue
  fi
  if [[ -n "$waiting" ]]; then
    running="$(gh api "repos/$REPO/actions/runs?head_sha=$head&per_page=50" \
      --jq '[.workflow_runs[] | select(.status != "completed") | .name] | unique | .[]')"
    say "#$n is up to date; waiting on: $waiting(running: $(tr "\n" "," <<<"${running:-nothing}"))."
    if ! grep -qx 'CI' <<<"$running" && grep -Eq '(^| )(Rust|Frontend|Security) ' <<<"$waiting"; then
      dispatch ci.yml "$branch"
    fi
    if ! grep -qx 'PR and issue metadata' <<<"$running" && grep -q 'Metadata ' <<<"$waiting"; then
      dispatch metadata.yml "$branch" "$n"
    fi
    exit 0
  fi

  say "#$n: every required check passed on $head and it is up to date. Merging."
  title="$(jq -r .title <<<"$pr") (#$n)"
  if ! act gh api -X PUT "repos/$REPO/pulls/$n/merge" -f merge_method=squash -f sha="$head" -f commit_title="$title" >/dev/null; then
    drop "$n" "GitHub refused the merge (an unresolved conversation, a required review, or main moved). See the train's run log."
    unset got; continue
  fi
  dispatch ci.yml main
  say "#$n merged; CI started on main to validate it."
  # The next PR is now behind main: go on and bring it up to date.
  unset got
done
say "No mergeable PR left in the queue."
