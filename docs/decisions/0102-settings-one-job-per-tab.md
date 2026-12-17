# 0102. Settings: one job per tab

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdWficU4wGcNPVRAnbAS2hMY): asked "each tab information and content should be in it's own section ... Like each tab do one things? give me mockup", then picked "Approve, build it" on the decision card "Approve this Settings layout so I can build it?". Mockup: [Settings: one job per tab](https://claude.ai/artifact/QfP7Qw83pVbvCD58HSZfdw), boards 1 to 4. Issue [#733](https://github.com/thongton11314/Self-Business-OS/issues/733)
- Amends [0067](0067-left-menu-grouped-by-the-work.md) (the Settings row of the menu table)

## Decision

1. **Settings opens on a home** that lists every tab the person can open, under three headings, with one line on what each does. The cards come from the same list as the menu.
2. **Twelve tabs, one job each**, in this order. The menu shows the same three headings when a person sees tabs from two or more of them.

| Heading | Tab | Its one job | Address | Came from |
|---|---|---|---|---|
| Your business | Business profile | Organization name, companies, locations, regions, how the team works | `/admin/business` | Business setup |
| | Lists | Business lines, job titles and pay bands, programs | `/admin/lists` | Business setup |
| People | People and access | Who has access, waiting grants, adding someone (existing user or invite), link to the 90-day review | `/admin/access` | Settings page, Invitations, Access review |
| | Owners and Global Admins | Adding and removing the top roles | `/admin/owner` | Owners |
| | Roles | What each role can do | `/admin/roles` | Roles and access |
| | Approval rules | Approval limits, who checks bookkeeping | `/admin/approvals` | Settings page |
| The app | Connections | Outside services, keys, company email domain, point of sale | `/admin/integrations` | Integrations |
| | Ask assistant | Model, spend limit, outside assistants | `/admin/ask` | Integrations |
| | Alerts and emails | Owner alert address, weekly digest | `/admin/alerts` | Integrations, Settings page |
| | Security | Authenticator codes, session length, how long data is kept | `/admin/security` | Operations |
| | App health | Hosting health, top-up, read-only freeze, backups | `/admin/operations` | Operations |
| | Audit trail | Who did what, when | `/admin/audit` | Audit trail |

3. **Moved out of Settings:** Dashboards builder is reached from Insights › Dashboards ("Build dashboards"; the menu marks Dashboards there). Loans and Past years are Accounting › Loans and past years (`/accounting/loans`), for the owner and Global Admins.
4. **Old addresses keep working:** `/admin/invitations` opens People and access on the invite form; `/admin/access-review` and `/admin/dashboards` stay where they are.
5. **Who sees which tabs is unchanged.** Owner and Global Admin: all twelve. While a Global Admin exists, an owner doesn't see Roles, Security or App health (0088 point 6, which hid Roles and Operations), and always sees Connections (0066). Location manager: People and access. Finance controller: Audit trail.

## Why

Five of the ten Settings places did two or more jobs, and the page Settings opened on held four sections the menu didn't name. Giving someone access was spread over four pages. One job per tab lets the owner find a setting by its name.

## Rejected alternatives

- Keep the pages and add a table of contents: the mixing stays.
- Fewer, bigger tabs (for example Access holding roles and limits): the owner asked for one job per tab.

## Consequences

- Code: `nav/menus.ts` (`SETTINGS_SECTION`, `sectionHeadings`, new sub-items, `SETTINGS_SUBS` now Roles, Security and App health), `shell/ShellView.tsx` (headings), `pages/AdminPage.tsx` (`AdminPage` is the Settings home; `AccessPage`, `ApprovalsPage`, `AlertsPage`), `pages/BusinessSetupPage.tsx` (`ListsPage`, `OwnerMoneyPage`), `pages/IntegrationsPage.tsx` (`AskSettingsPage`, `OwnerAlerts`), `ops/OperationsPage.tsx` (`SecurityPage`), `router.tsx`. No canister, Candid or permission change: every screen keeps its own check.
- Status lines on the home's cards ("2 invites waiting") are later work.
- Staging and production get it with their next deploy.
