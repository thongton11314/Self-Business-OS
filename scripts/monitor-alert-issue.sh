#!/usr/bin/env bash
# Opens, updates or closes the cycles monitor's alert issue (#155, #40), from
# the Cycles monitor workflow.
#
#   scripts/monitor-alert-issue.sh <title> <code> <report-file>
#
# code 2 (alert): comments on the open issue with this title, or opens one
# labeled needs-owner and assigned to the owner. Code 0 (healthy): comments and
# closes an open one. Needs GH_TOKEN, REPO and RUN_URL.
set -euo pipefail
title="${1:?title}" code="${2:?code}" report="${3:?report file}"
: "${REPO:?owner/repo}" "${RUN_URL:?run url}"

open=$(gh api "repos/$REPO/issues?state=open&labels=needs-owner&per_page=100" \
  --jq ".[] | select(.title == \"$title\") | .number" | head -n 1)
body="$(cat "$report")

Run: $RUN_URL. What to do: docs/hosting-runbook.md#cycles-monitoring. Incidents: docs/hosting-incidents.md."
if [[ "$code" == 2 ]]; then
  if [[ -n "$open" ]]; then
    gh api "repos/$REPO/issues/$open/comments" -f body="$body" >/dev/null
  else
    gh api "repos/$REPO/issues" -f title="$title" -f body="$body" \
      -f "labels[]=needs-owner" -f "assignees[]=thongton11314" >/dev/null
  fi
  echo "::warning::$title: see the issue."
elif [[ -n "$open" ]]; then
  gh api "repos/$REPO/issues/$open/comments" -f body="Healthy again.

$body" >/dev/null
  gh api -X PATCH "repos/$REPO/issues/$open" -f state=closed >/dev/null
fi
