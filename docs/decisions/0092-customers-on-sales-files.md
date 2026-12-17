# 0092. Customers on sales files, and made-up customers for testing

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project thread "Build realistic test data for validation" (decision card "How should staging get customer visits for loyalty?", option "Customer column on sales file"; and "You can make up these synthetic data")

## Decision

The point-of-sale file import takes optional customer columns: the file's own customer id, the customer's name, email and phone (#675). A line that names a customer links its sale to a customer record as a visit, matched the same way Square customers are: an existing link, then email, then a phone that only one customer with the same first name has; otherwise a new customer at that place. Loyalty measures (decisions 0014 and 0016) then work for places that import files, not only Square places.

Test data uses made-up customers only: emails at example.com and phones in 555-0100 to 555-0199, both reserved so they never reach a real person (#676). No points or rewards program: loyalty stays visit based.

## Why

The app recorded a visit only from a Square sale with a customer on it, so file-import places and staging (which has no Square account) had empty loyalty screens. Many small shops export a sales file from their till, so this helps real use too, and staging needs no outside key.

## Rejected alternatives

- Connect a Square sandbox account on staging: needs a key pasted into staging and an outside service for test data.
- Loyalty data only in local tests: staging's loyalty screens would stay empty.
- A points program: new scope; the approved measures are visit based.

## Consequences

- `PosFileRow` gains `opt` customer fields and `PosFileResult` counts customers matched and added; old clients keep working.
- The sale stores only a keyed hash of the customer's id, email or phone (`file:` reference), never the contact itself; contact details live on the customer record as before. A customer deleted on request isn't read back in by a later file.
- Anyone who may import sales at a place (`sales.import`) can add customers through a file, as the Square timer does.
- Code: `bos_core::customers::{file_customer_ref, link_customers}`, `bos_core::sales::import_file_rows`, `frontend/src/imports/posfile.ts`.
