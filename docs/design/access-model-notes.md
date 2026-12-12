# Access model: how the code applies the approved rules

Written 2026-12-12 with issue #39. The approved rules are in the design doc ("Access model", "Roles") and decisions 0003 #4 to #7; this note records how the code reads them where the design leaves room. Code: `canisters/organization/core/src/access.rs`.

| Topic | How it works | Why |
|---|---|---|
| Capability kinds | Read, Review, Operate, Manage, Browse | The design's two modes need to know what an action is |
| Operate mode | Read, Review and Operate at the exact node; Manage (settings) at the node and everything under it | An admin operating the organization manages its companies and locations |
| Oversee mode | Read and Review at the node and everything under it; never Operate or Manage | "Granting oversee on a region never lets someone post" |
| Browse | Structure, settings and team lists: the node and everything under it, in either mode | An admin or accountant must see the locations they work with |
| Ledger target | Ledger actions are checked at the legal entity, since one ledger serves its units | "One ledger per legal entity, every line tagged with its unit" |
| Who grants what | Owner: any role. Admin: any role except Owner and Admin. Location manager: Staff at their own location only. Others: none. The owner role is given only for the whole organization, and a location manager only at a location | Design "Admin portal" (Owner and Admin grants are owner-only) and "Delegation" |
| Self | Nobody grants or revokes their own access. Someone must always keep a started, permanent owner grant in operate mode, so a temporary owner can't remove the permanent ones and leave the organization locked out | 0003 #6 |
| Tax ids | Shown to owner, admin, accountant and CPA only (#67); the finance controller and everyone else see companies without them | Issue #67 |
| Dates | Start and end times are checked to fit the stored range; grants that haven't started yet don't count and aren't listed | Review of PR 109 |
| Modes per role | Controller and CPA: oversee only; CPA needs an end date; Owner either; the rest operate | Roles table |
| Denied calls | Denied updates are audited after the change rolls back. Denied queries are refused but can't be audited, because ICP discards query state; reads that must be logged (customer contacts, salaries) are update calls | ICP query semantics |
| inspect_message | Drops update calls from anonymous callers and principals with no grant, to save cycles. Not a security check; every method checks again | Review P8 |
| First owner | A canister controller calls `create_owner_invite` (32 random bytes from the management canister; only the SHA-256 is stored; works once, for 24 hours; a new invite cancels the earlier one; refused once an owner exists) and sends the owner `https://<frontend>/welcome#<code>`. The owner signs in, names the business and calls `redeem_owner_invite`, which creates the organization and the owner's grants and uses up the invite, all audited. `bootstrap_owner` stays for controllers, since removing it would break the Candid compatibility check (#69) | Somebody must hold the first grant; the code goes in the link's fragment so it never reaches a server log or Referer header |
| Invite redemption | `redeem_owner_invite` accepts any signed-in caller; the code is the credential. The cost filter only lets it through while an unused invite exists. Every unusable code gets the same message | 2^256 codes can't be guessed; nothing leaks about which codes existed |
| Session length | Owner, Admin and HR: 1 hour; everyone else 8 hours (design doc, Access #8). The canister sees only the caller, so the length is the Internet Identity sign-in's expiry, set by the browser (review S14). The app asks for 8 hours, then signs a 1-hour role out after an hour and asks for 1 hour on that device from then on. Lengths become adjustable (1 to 24 hours) in the admin portal later | A stolen session lasts at most its length |
| Sign-in origin | Internet Identity derives principals for the frontend canister's own `icp0.io` address (`derivationOrigin`), read from the `ic_env` cookie the asset canister serves, so a person keeps the same principal from any address. A custom domain will list itself in `/.well-known/ii-alternative-origins` (#37) | Grants are keyed by principal |
