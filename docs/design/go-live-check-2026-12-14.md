# Go-live readiness check, 2026-12-14

A second pass before production, after the [2026-12-12 review](production-readiness-review-2026-12-12.md) and the [2026-12-13 security review](../security/review-2026-12-13.md). Nothing was deployed and nothing was spent.

## Result

Every must-fix and should-fix item from 2026-12-12 is closed (#34 to #46, #48) except the offline backup key (#33, owner). All 2026-12-13 security findings are fixed. Four gaps remain, plus the owner's own steps.

| Gap | Why it matters | Issue |
|---|---|---|
| 51 commits since the security review weren't reviewed: adjustable roles and the Roles screen, payroll, the consent log, the new-install script, the message catalog | Roles and payroll are the most sensitive code added since | #287 |
| Authenticator codes for high-risk actions (0003 #4) aren't built | An approved Release 1 control | #288 |
| The quarterly access review (0003 #10) isn't built | An approved Release 1 control | #289 |
| The privacy data map says payroll holds no pay figures, but the register import and pay stubs keep each person's gross and net readable | The data map and privacy notice must be true | #290; storing them readable is owner question Q1 in #291 |

The recorded go-live candidate `78e849c` is out of date; which commit goes live is owner question Q2 in #291.

## Checked and sound

| Area | State |
|---|---|
| Deploy and rollback | Owner-run scripts freeze, snapshot all, upgrade, smoke test, then lift the freeze; hash mismatch stops; last 3 snapshots kept; rollback by release name (#35). Release workflow only builds a commit that passed CI with the reproducible build and deployed to staging (#43) |
| Upgrades | PocketIC install, upgrade with seeded data and Candid compatibility on every PR (#36, #53); staging upgrades on every deploy |
| Monitoring | Cycles monitor every 6 hours on staging, with an alert issue; it caught low staging cycles on 2026-12-13 and is green now. Production waits for the monitor key (#40, owner) |
| Backups | Weekly offsite snapshot script, nightly encrypted export, quarterly drill into an owner-only canister; the staging drill passes (#34, #227) |
| Security | Central guard on every method, role matrix tests, property and fuzz tests, strict headers on staging, no secrets in history (#39, #48) |
| Speed | First page load 241 KB of the 250 KB budget, so new screens must stay lazy-loaded |

## Owner steps before production

1. Add the offline backup key (#33).
2. Answer #291.
3. Create and fund the production canisters (runbook step 5), then the monitor key (#40).
4. Verify a Resend sending domain so invitations and alerts go out.
5. Tag the release and run `scripts/deploy-production.sh`.
