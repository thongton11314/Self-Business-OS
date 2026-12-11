#!/usr/bin/env bash
# One-time GitHub settings for this repo. The owner runs this on their own
# computer with the GitHub CLI signed in as a repo admin:  gh auth login
#
# It protects main, creates the staging and production environments, and makes
# the owner the only person who can approve production.
set -euo pipefail
REPO="${REPO:-thongton11314/Self-Business-OS}"
OWNER_LOGIN="${OWNER_LOGIN:-thongton11314}"
OWNER_ID="$(gh api "users/${OWNER_LOGIN}" --jq .id)"

echo "Protecting main on ${REPO}"
gh api -X PUT "repos/${REPO}/branches/main/protection" --input - <<JSON
{
  "required_status_checks": {"strict": true, "contexts": ["Rust", "Frontend", "Security"]},
  "enforce_admins": false,
  "required_pull_request_reviews": {
    "dismiss_stale_reviews": true,
    "require_code_owner_reviews": false,
    "required_approving_review_count": 0
  },
  "restrictions": null,
  "required_linear_history": true,
  "allow_force_pushes": false,
  "allow_deletions": false,
  "required_conversation_resolution": true
}
JSON

echo "Creating environment: staging (deploys from main only)"
gh api -X PUT "repos/${REPO}/environments/staging" --input - <<JSON
{"deployment_branch_policy": {"protected_branches": true, "custom_branch_policies": false}}
JSON

echo "Creating environment: production (owner approval required)"
gh api -X PUT "repos/${REPO}/environments/production" --input - <<JSON
{
  "reviewers": [{"type": "User", "id": ${OWNER_ID}}],
  "prevent_self_review": false,
  "deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}
}
JSON
# Production approvals run for version tags (v1.2.3) and for releases started from main.
for rule in "v*:tag" "main:branch"; do
  gh api -X POST "repos/${REPO}/environments/production/deployment-branch-policies" \
    -f name="${rule%%:*}" -f type="${rule##*:}" >/dev/null 2>&1 || true
done

echo "Setting the staging budget cap (about \$2 a month in cycles)"
gh variable set STAGING_MONTHLY_CYCLES_CAP -R "$REPO" --body 1450000000000

echo "Done. Next: docs/hosting-runbook.md, step 3 (staging deploy key)."
