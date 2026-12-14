# Sign-in resilience: no single phone, person or platform locks anyone out

Kept for reference at the owner's request (2026-12-14). Decisions: [0043](../decisions/0043-staff-sign-in-stays-internet-identity.md), [0045](../decisions/0045-identity-link-beside-internet-identity.md), [0046](../decisions/0046-staff-phone-one-tap-sign-in-and-today.md). Build: #393, #394.

```mermaid
flowchart TD
    subgraph everyday["Everyday sign-in on ICP"]
        A1["Tap Continue with Google, Apple or Microsoft"] --> A2["Internet Identity signs the person in"]
        A2 --> A3["App keeps the ICP ID, plus the provider and its verified email (identity link)"]
        A3 --> A4["Signed in"]
    end

    subgraph lost["Lost or new phone"]
        B1["Manager sends a New device link (#376)"] --> B2["Person signs in on the new phone"]
        B2 --> B3["Same record: access and history move over; the old sign-in stops working"]
    end

    subgraph move["If the app ever moves off ICP"]
        C1["Same Google, Apple or Microsoft button on the new host"] --> C2["Provider confirms the email"]
        C2 --> C3["App matches the saved provider and verified email"]
        C3 --> C4["One-time check: a link to that mailbox or a manager's OK"]
        C4 --> C5["Same history, no re-invite"]
    end

    subgraph owner["Owner recovery"]
        D1["Two or more passkeys on separate devices"] --> D0["Owner back in"]
        D2["Internet Identity recovery phrase"] --> D0
        D3["Offline backup key as a controller (#33)"] --> D0
    end
```

## Limits

- An Internet Identity outage still stops everyone signing in until it's back. No data or account is lost. Removing this would mean running a second sign-in system beside ICP at all times, which adds cost and more ways in for attackers, so it's not planned.
- The identity link is never used to sign anyone in on ICP; it only matters for a move.
- Matching on a new host never relies on the email alone, because work addresses can be reassigned (0045).
- The other single points of failure (data only on ICP, vetKeys-sealed fields, code hosted as canisters) and their recommendations are in [0045](../decisions/0045-identity-link-beside-internet-identity.md#single-points-of-failure).
