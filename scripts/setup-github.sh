#!/usr/bin/env bash
# One-time GitHub settings for this repo. The owner runs this on their own
# computer with the GitHub CLI signed in as a repo admin:  gh auth login
#
# It protects main and creates the staging and production environments.
# Production has no required reviewer: that rule needs GitHub Enterprise on a
# private repo. The owner's gate is running scripts/deploy-production.sh.
set -euo pipefail
REPO="${REPO:-thongton11314/Self-Business-OS}"

echo "Protecting main on ${REPO}"
gh api -X PUT "repos/${REPO}/branches/main/protection" --input - <<JSON
{
  "required_status_checks": {"strict": true, "contexts": ["Rust", "Frontend", "Security", "Metadata"]},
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

echo "Creating environment: production (v* tags and main only)"
gh api -X PUT "repos/${REPO}/environments/production" --input - <<JSON
{
  "deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}
}
JSON
# Production runs only for version tags (v1.2.3) and for releases started from main.
for rule in "v*:tag" "main:branch"; do
  gh api -X POST "repos/${REPO}/environments/production/deployment-branch-policies" \
    -f name="${rule%%:*}" -f type="${rule##*:}" >/dev/null 2>&1 || true
done

echo "Setting the staging budget cap (about \$2 a month in cycles)"
gh variable set STAGING_MONTHLY_CYCLES_CAP -R "$REPO" --body 1450000000000

echo "Done. Next: docs/hosting-runbook.md, step 3 (staging deploy key)."
