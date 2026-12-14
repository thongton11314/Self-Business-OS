# 0047. Resend is the email provider; test sender first, company domain later

- Status: Accepted
- Approved: 2026-12-14 by the owner in the project chat: "Which one is suitable for our application? Make it default and extending to company domain later if business owner want" (after being shown Resend and Brevo), for issue #398
- Builds on [0020](0020-integrations-and-test-merges.md) (Resend for Release 1)

## Decision

- Resend is the only email provider. Brevo and others are not supported.
- A new install sends with Resend's free test sender, `Business OS <onboarding@resend.dev>`, which needs no domain. It reaches only the address the Resend account was made with, which is enough for the owner's own confirmation link and alerts.
- When a business wants email to reach staff and clients, the owner adds their company domain in Resend, adds its DNS records, waits for Verified, and switches the sender on the Email card. The card walks through these steps.

## Why

Resend is built for app email such as sign-in links and alerts, is free up to 3,000 emails a month, and adds no branding. Brevo is aimed at newsletters, adds a footer on its free plan and isn't wired in. Starting with the test sender gets the owner's links working in minutes, without buying a domain.

## Rejected alternatives

- Brevo: marketing-first, branded footer, and new code for no gain.
- Requiring a domain before email works: blocks the owner's email confirmation (0042) on a purchase.

## Consequences

- Until a company domain is set up, invites and staff emails can't be delivered (Resend refuses them, and the card shows them as not sent). The card says so while the test sender is in use.
- A domain costs about $10 to $20 a year; Resend stays free to 3,000 emails a month.
