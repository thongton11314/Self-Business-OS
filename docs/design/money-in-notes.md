# Money coming in: how the design is applied

How Release 1 step 3 (bank accounts and inbox #87, Square #90, point-of-sale file import #91, cash drawers #92, customers #93, feeds #88, matching #89) reads the design doc ("Bank connections", "Bank review", "Customers and sales, B2C", module 9) and decisions 0014, 0017 and 0020. Small choices made while building are listed here so the owner can overturn them.

## Bank accounts and the bank inbox (#87)

| Topic | What the code does |
|---|---|
| Module | `bos_core::bank` owns `bank_account`, `bank_account_unit`, `bank_mapping`, `bank_import`, `bank_import_batch` and `bank_line` (migration 14). It reads the chart (`account`) and places (`node`) to check choices but never writes them. |
| Who | `bank.read`: owner, finance controller, accountant, CPA. `bank.operate` (add accounts, save mappings, import): owner and accountant, at their company. Admins and location managers see nothing (admins are not bankers). |
| Accounts | Belong to one company and post to an active asset (bank) or liability (credit card) account from its chart; the form defaults to 1000 Operating bank account. Only the last 4 digits of the account number are stored. A bank account belongs to a location or office from a date on (dated history); `unit_on` gives the place for any date. Archived accounts keep their lines and take no imports. |
| File import | The browser reads CSV, OFX/QFX or Excel (.xlsx), applies the column mapping saved for that account (date, description, one signed amount column or separate money-out and money-in columns, optional transaction id, date format, sign convention), previews the first lines and lists skipped rows with the reason. OFX needs no mapping (FITID is the bank's id). Excel is read by a small built-in reader (no third-party spreadsheet library in the app). Files over 20 MB are refused. |
| Batches and resume | Lines go in batches of 1,000 (one call each, far under 1 MiB). `start_bank_import` returns the unfinished import of the same file (by SHA-256) with the batches already stored, so sending the same file again sends only what is missing. A batch sent twice stores nothing the second time; a bad line rolls its whole batch back and names the line. |
| Duplicates | A line is stored once per account: by the bank's transaction id when the file has one, else by date, amount, description (spaces and case ignored) and its occurrence in the file, so two identical coffees on one day stay two while the same file imported twice adds nothing. |
| Amounts | Integer cents; positive is money in. Accounting styles are read: `$1,250.50`, `(12.50)`, `12.50-`. |
| Not yet | Matching, rules and reconciliation (#89); feeds (#88). The original file is not kept yet; attaching statements comes with reconciliation and the files canister (#79). A benchmark scenario for imports and the inbox joins with the matching PR, once the dataset has bank lines. |
