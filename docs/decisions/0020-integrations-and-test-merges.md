# 0020. Outside services for Release 1, where keys live, and test-only CI merges

- Status: Accepted
- Approved: 2026-12-12 by the owner, on decision cards in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdPktnMsFSSZ5DoXpXBPrXV1) (owner access only). Amends [0002](0002-architecture.md) #12 (names the email service and bank providers) and [0009](0009-claude-merges-to-main.md) (test-only CI changes).

## Decision

| # | Topic | Decision |
| --- | --- | --- |
| 1 | Email service | **Resend** sends invitations, the Monday digest, reminders and security alerts. Free up to 3,000 emails a month. Needs a sending domain the owner controls. |
| 2 | Bank feeds | **SimpleFIN and Plaid both ship in Release 1**, chosen per bank account, with file import as the fallback (as the design says). Plaid starts on its free Trial (10 banks); applying for Plaid Production cannot be undone and starts billing, so it waits for the owner. |
| 3 | Locations map | **Google Maps** (Maps JavaScript, Places API (New), Geocoding), at $0: one browser key limited to our web addresses and those three APIs, a daily cap of about 300 requests per API (under the 10,000 free a month), and a $1 budget alert. The owner first picked the open map, then chose Google "if it's free". The open map stays as the admin fallback setting. |
| 4 | Where keys live | Outside-service keys are pasted by the owner into the admin Integrations page and stored in the organization canister (0002 #12, threat #5). Never in chat, issues or GitHub secrets. Sandbox or demo keys go to staging; live keys to production at go-live. This covers outside-service keys the app uses at run time. GitHub keeps only infrastructure credentials: the existing staging deploy key (`ICP_STAGING_DEPLOYER_PEM`) and board token (`GH_PROJECT_KEY`), plus the read-only monitor key (#40) and the Release 3 translation key. |
| 5 | Test-only CI merges | Claude may merge a PR that changes CI only to add tests or checks once the required checks pass, without the owner's GitHub review. Deploy, release, hosting and security config (`build/`, `scripts/` deploy and release scripts, `icp.yaml`, deploy and release workflows, branch protection) still wait for the owner's review, and so does any CI change that adds access to a secret, a deployment environment or broader token permissions. A merge still deploys staging as usual. |

List of accounts, timing and steps: [docs/integrations.md](../integrations.md).

## Why

- Resend's free tier covers our volume; switching later changes one connector.
- The owner wants both feed providers so every bank works on day one.
- Google gives business-name search and matches the approved mockups; daily caps keep it free.
- Keys in GitHub would sit one leaked CI secret away from exposure; the canister on the confidential subnet is the approved place.
- The owner is the only developer; a change that only adds tests or checks, and no secret access, deployment or permissions, does not change what CI can reach.

## Rejected alternatives

- Postmark (about $15 a month) and Amazon SES (more setup).
- SimpleFIN first and Plaid only if needed; file import only.
- Open map only (no business-name search).
- Owner review of every workflow change.

## Consequences

- Release 1 builds connectors for Resend, SimpleFIN, Plaid, Square and Anthropic, plus the Google map.
- The owner needs a domain for email before invitations ship.
- Release 2 risk found: Gusto's API is restricted to approved partners and lists a company connecting its own account as not supported. A decision on the payroll route (partner application, file export and import, or an embedded provider) comes before Release 2 starts.
- CLAUDE.md "Opening a PR" updated for rule 5. PR #53 was the first merge under it (it also added a one-crate license exception in `deny.toml` for a test-only dependency).
