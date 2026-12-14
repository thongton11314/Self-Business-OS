//! US small-business chart of accounts template (design doc "Books": "chart of
//! accounts from a US small-business template, editable"). Seeded for each new
//! legal entity; accountants add, rename and archive accounts afterwards.

use crate::ledger::AccountType::{self, *};

/// (code, name, type). Codes follow the common 1000/2000/... blocks.
pub const US_SMALL_BUSINESS: &[(&str, &str, AccountType)] = &[
    ("1000", "Operating bank account", Asset),
    ("1010", "Savings account", Asset),
    ("1050", "Cash drawers", Asset),
    ("1060", "Petty cash", Asset),
    ("1090", "Deposits in transit", Asset),
    ("1095", "Transfers in transit", Asset),
    ("1100", "Accounts receivable", Asset),
    ("1200", "Prepaid expenses", Asset),
    ("1300", "Inventory and supplies", Asset),
    ("1400", "Due from related companies", Asset),
    ("1500", "Equipment", Asset),
    ("1510", "Furniture and fixtures", Asset),
    ("1520", "Leasehold improvements", Asset),
    ("1590", "Accumulated depreciation", Asset),
    ("2000", "Accounts payable", Liability),
    ("2010", "Employee reimbursements payable", Liability),
    ("2100", "Credit cards payable", Liability),
    ("2200", "Sales tax payable", Liability),
    ("2300", "Payroll liabilities", Liability),
    ("2310", "Tips payable", Liability),
    ("2400", "Customer deposits and prepaid packages", Liability),
    ("2450", "Due to related companies", Liability),
    ("2500", "Loans payable, current", Liability),
    ("2700", "Loans payable, long term", Liability),
    ("3000", "Owner's equity", Equity),
    ("3100", "Owner contributions", Equity),
    ("3200", "Owner draws and distributions", Equity),
    ("3900", "Retained earnings", Equity),
    ("3950", "Opening balance equity", Equity),
    ("4000", "Service revenue", Revenue),
    ("4100", "Product sales", Revenue),
    ("4200", "Memberships and packages", Revenue),
    ("4800", "Refunds and discounts", Revenue),
    ("4900", "Other income", Revenue),
    ("5000", "Cost of services", Expense),
    ("5100", "Cost of products sold", Expense),
    ("5200", "Card processing fees", Expense),
    ("6000", "Wages and salaries", Expense),
    ("6010", "Payroll taxes", Expense),
    ("6020", "Employee benefits", Expense),
    ("6100", "Rent", Expense),
    ("6110", "Utilities", Expense),
    ("6120", "Internet and phone", Expense),
    ("6200", "Supplies", Expense),
    ("6210", "Repairs and maintenance", Expense),
    ("6300", "Insurance", Expense),
    ("6400", "Advertising and marketing", Expense),
    ("6500", "Professional fees", Expense),
    ("6510", "Software and subscriptions", Expense),
    ("6600", "Travel and parking", Expense),
    ("6610", "Meals", Expense),
    ("6700", "Bank fees", Expense),
    ("6800", "Depreciation", Expense),
    ("6900", "Interest expense", Expense),
    ("6950", "Cash over and short", Expense),
    ("6990", "Other expenses", Expense),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_ordered() {
        let codes: Vec<&str> = US_SMALL_BUSINESS.iter().map(|a| a.0).collect();
        let mut sorted = codes.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(codes, sorted);
    }
}
