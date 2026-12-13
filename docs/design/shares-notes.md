# Attachments and share links (#80)

Decision [0003](../decisions/0003-security-by-design.md) #14: CPA share links expire after 7 days, can be revoked, and every download is logged. Code: `bos_core::shares` and its `shares` migration (tables `attachment`, `share_link`, `share_link_file` and `share_access`), Candid types in `shares_api.rs`, screens in `frontend/src/shares/`, the visitor page at `/share#<code>`. Files themselves are #79 (`bos_core::files`, the files canister).

## Rules

| Rule | How |
|---|---|
| Attach | A stored file of the record's company can be attached to a journal or an invoice by someone with `ledger.draft` there who may open the file. Anyone with `ledger.read` sees the list. Removing marks the row removed, so the history stays. Audited (`attachment.add`, `attachment.remove`). |
| Who shares | New capability `files.share` (Review): owner, accountant (their company), CPA (oversee). They pick 1 to 50 stored files of one company that they may open. |
| Expiry | 1 to 7 days, 7 by default. No link lasts longer (0003 #14). |
| The code | 32 bytes from `raw_rand`; only the SHA-256 of its hex is stored. The link is shown once to its maker. |
| Opening | `view_shared_files` is a query anyone may make with the code: company name, the link's name, expiry and file names. Expired and turned-off links show nothing. |
| Downloading | The visitor signs in with Internet Identity (any principal, no grant needed), because the files canister opens a download to one caller. `download_shared_file` logs the attempt in `share_access` and the audit trail, then returns a normal five-minute, single-use download ticket for that caller (`files::issue_ticket`). Refusals (expired, turned off, a file not in the link) are logged and committed before the error goes back. Anonymous update calls are dropped at ingress. |
| Revoke | Anyone with `files.share` at the company turns a link off at once (`share.revoke`). |
| Log | The links list shows downloads and refused attempts. Each link's log shows when, what, who (principal) and the outcome. |

## Choices made (reversible)

- Visitors sign in rather than download anonymously: the files canister keeps each open download per caller, so a shared anonymous principal would mix visitors up. Signing in needs no account or grant.
- A link is for files of one company. A firm-wide CPA package comes with #98.
- Attachments for journals and invoices first. Bills and claims can add their record kinds the same way.
