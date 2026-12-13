# Outside accounts and keys

What the owner provides, when, and how. Outside-service keys the app uses (Square, banks, email, Claude, maps) are never put in chat, issues or GitHub secrets: the owner pastes them into the admin Integrations page, which stores them in the organization canister ([0020](decisions/0020-integrations-and-test-merges.md)). Owner-facing version: [accounts and keys doc](https://claude.ai/artifact/SRW3gzGeKWbFooLiURTxBn).

Checked 2026-12-12.

## Release 1

| Service | Used for | Needed when | Owner does | Cost |
| --- | --- | --- | --- | --- |
| Resend | Invitations, digest, reminders, security alerts | Sign-in and invitations (first R1 work) | Account, verify a sending domain (DNS), send-only API key | Free to 3,000 a month |
| Domain name | Email sender; later a custom web address | Before the Resend key | Buy one or name the existing one | About $10 to $20 a year |
| Square | Sales, refunds, tips, fees, customers per location | Customers and sales | Developer Dashboard app on the business's Square account; sandbox token for staging; production personal access token at go-live (Orders may need OAuth: check in #41) | Free |
| SimpleFIN Bridge | Bank feeds | At go-live; staging uses the public demo token | Sign up, connect banks, one-time setup token | About $15 a year |
| Plaid | Bank feeds (per bank, alongside SimpleFIN) | Bank inbox; staging uses Plaid Sandbox | Account on the free Trial (10 banks); Production application waits for the owner (irreversible, starts billing). The Integrations page has a live and a sandbox card (#88): paste `client_id:secret`, then connect banks with Plaid Link below the cards | Trial free, then pay as you go |
| Anthropic (Claude API) | Ask assistant | Assistant work | Console account, billing, monthly spend limit, staging key with a small limit, production key at go-live | Pay per use, $20 to $60 a month estimated |
| Google Maps | Locations map and address search | Locations map | Project, billing account, enable Maps JavaScript, Places API (New), Geocoding; browser key limited to our addresses and those APIs; about 300 requests a day per API; $1 budget alert; optional Map ID | $0 under the free amounts. **Key created by the owner 2026-12-12** (staging address only); The Integrations page has its card (#102): paste it into staging and open Locations to check the map; add the production address at go-live. Unlike the other keys, this browser key is given to signed-in people who see the map, because the browser loads the map with it |
| Monitor identity (GitHub secret) | Daily cycle and memory alerts (#40) | Before production | Add the read-only identity as a status viewer; save its key as a GitHub secret | Free |

## Connecting a service (Integrations page)

Admin > Integrations (`/admin/integrations`), owner and admins (#70). Each card shows status and the key's last four characters only; the key is never shown again, returned by any method or logged.

1. **Owner alerts:** the owner enters the address that receives settings-change alerts. Only the owner can change it; the old and new addresses are both told.
2. **Email (Resend):** create a free Resend account, add the sending domain and its DNS records until Resend says Verified, create a key with **Sending access** only, then paste the key and a sender such as `Business OS <hello@yourdomain.com>` and press **Test connection**. The test sends one email to Resend's test inbox (`delivered@resend.dev`), which no person receives. A refused key or an unverified domain shows as a plain problem on the card.
3. **Square:** in the Square Developer Dashboard, create an app on the business's Square account. For staging, copy the **sandbox** access token and paste it on the **Square sandbox (test data)** card; for real sales, paste the **production** personal access token on the **Square** card (it needs ORDERS_READ and MERCHANT_PROFILE_READ; CUSTOMERS_READ comes with customer records). Press **Test connection**: it lists the token's locations. Then an admin picks each location's Square location on the Sales screen, Point of sale tab. Square is read every 15 minutes with one replicated outcall for all locations, only while a token and a location are connected; each closed day posts to the books on its own (#90).
4. **Bank feeds (SimpleFIN):** sign up at SimpleFIN Bridge (about $15 a year) and connect the banks there. Under Apps, create a new setup token, paste it on the **Bank feeds (SimpleFIN)** card and save. Business OS trades it for a private access address at once (the token works only once) and keeps only that. After the 24-hour wait, press **Test connection** (it lists the accounts SimpleFIN sees). Then, under **Bank feed accounts** on the same page, give each account to its company; only that company's accountants see it, and an accountant links it on the Bank screen, Bank feeds tab (#195). Plaid accounts are given to a company the same way. Linked accounts are read 3 times a day with one replicated outcall, and every call to SimpleFIN is counted against Bridge's 24 requests a day; a call past it waits for the next day (#88, #195). Bridge's own messages, such as a bank that needs signing in again, show on the Bank feeds tab.
5. Every connect, test and disconnect is audited (without the key) and emails the owner. Bank and payroll connections wait 24 hours before they start; disconnecting cancels them.

Email waits in an outbox until Resend is connected, then goes out by timer, one email per non-replicated outcall with an idempotency key. Failures retry after 1 minute, 5 minutes, 30 minutes, 2 hours and 6 hours, then show on the card as "could not be sent".

## Release 2 and later

| Service | Used for | Note |
| --- | --- | --- |
| Gusto Plus | Payroll | API is partner-only; a company connecting its own account is not supported. Route decided before Release 2 (partner application, file export and import, or embedded provider). $80 a month plus $12 per person |
| Text messages (for example Twilio) | Booking reminders | Decided with booking; needs recorded consent |
| Claude API key (GitHub secret) | Release 3 translation Action | Separate key with a small limit |

Sources: [Square access tokens](https://developer.squareup.com/docs/build-basics/access-tokens), [SimpleFIN developers](https://beta-bridge.simplefin.org/info/developers), [Plaid billing](https://plaid.com/docs/account/billing), [Gusto app integrations](https://docs.gusto.com/app-integrations/docs/introduction), [Google Maps pricing](https://developers.google.com/maps/billing-and-pricing/pricing).
