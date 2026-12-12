# 0003. Security by design: the 24 controls

- Status: Accepted
- Approved: 2026-12-11 by the owner, with two changes: hardware keys deferred in favor of passkeys, and admin and owner session length adjustable ([design doc, "Security decisions"](../design/business-os-design.md#security-decisions))

| # | Area | Control |
|---|---|---|
| 1 | Keys | Controller identity is the owner's passkey-protected Internet Identity, plus an encrypted offline backup key. Hardware keys can be added later without redesign |
| 2 | Keys | Production upgrades need the owner's signature; CI can only deploy staging |
| 3 | Keys | Owner is the only upgrade approver for now; a multi-approval wallet can come later |
| 4 | Sign-in | Users can add several passkeys and a recovery phrase. Optional authenticator codes for high-risk actions; admin can require it per role |
| 5 | Access | Deny by default; callers with no role are rejected before any work |
| 6 | Access | Nobody approves their own entries or grants themselves access |
| 7 | Access | Approval limits enforced by the canister, not just the UI |
| 8 | Access | Session length in the admin portal: staff and managers 8h default; Admin, HR, Owner 1h default, adjustable 1 to 24h |
| 9 | Access | Every settings change emails the owner; risky ones (bank or payroll connection, Admin grants) wait 24h and can be cancelled |
| 10 | Access | Quarterly access review by the owner |
| 11 | Data | Collect the minimum: no SSNs or pay bank details |
| 12 | Data | Salary, date of birth, home address encrypted end to end with vetKeys; every view logged |
| 13 | Data | Amounts on approvals and payroll come only from certified reads |
| 14 | Data | CPA share links expire after 7 days, revocable, every download logged |
| 15 | Integrations | Keys write-only: entered once, never shown or logged; read-only scopes |
| 16 | Integrations | Inbound data size-limited, validated and de-duplicated |
| 17 | App | Strict CSP, no tracking or ad scripts; outside scripts only where needed (Plaid on the bank page) |
| 18 | App | Per-user rate limits and upload size caps to protect cycles |
| 19 | Build | Locked dependencies and vulnerability scans on every change. Merge review is governed by [0006](0006-ci-cd-and-releases.md): Claude reviews and merges to main; the owner reviews hosting, release and security config via CODEOWNERS |
| 20 | Build | Reproducible builds so anyone can verify the running Wasm |
| 21 | Operations | Snapshot before every upgrade, tested on a production copy first, one-click rollback |
| 22 | Operations | Read-only freeze switch for the owner, plus the five-step incident plan |
| 23 | Operations | Quarterly restore drill, results in the admin portal |
| 24 | Go-live | Independent security review of canister code before staff use it |

Note on #19: the security table approved on 2026-12-11 said "your review before anything merges to main". The release pipeline approved the same day ([0006](0006-ci-cd-and-releases.md)) lets Claude merge once CI passes. This record follows the later pipeline decision. If the owner wants every merge reviewed, record that as a new decision.
