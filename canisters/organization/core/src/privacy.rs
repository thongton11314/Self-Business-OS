//! The data map (#46; pre-production review S15, decisions 0014 and 0015): every
//! column that holds personal data, what it is, who can see it and how long it
//! is kept. `docs/design/privacy-notes.md` explains it for people; the tests
//! below keep the map and the schema in step, so a new personal column can't
//! land without an entry, and check that deleting a customer on request leaves
//! their name and contact nowhere.

/// What kind of personal data a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A name a person goes by.
    Name,
    /// Email, phone or a postal address.
    Contact,
    /// An identity number (a company's tax id can be a sole owner's SSN).
    Identity,
    /// An Internet Identity principal: pseudonymous, but it links to a person.
    Principal,
    /// Free text people type, which can contain anything.
    FreeText,
    /// What a person was paid: gross, taxes, deductions, net, tips and hours
    /// of paid time off. Readable in the canister (decision 0034); pay rates
    /// stay sealed with vetKeys.
    Pay,
    /// A profile picture: a face, stored as an image file (#389).
    Picture,
}

/// How long a column is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Wiped when the customer asks to be deleted; visits and totals stay.
    UntilDeletionRequest,
    /// Kept with the books and staff records: at least 7 years (decision 0002
    /// #7), then by the retention settings.
    WithTheRecords,
    /// Removed or replaced once its job is done.
    Short,
}

pub struct Field {
    pub table: &'static str,
    pub column: &'static str,
    pub class: Class,
    /// Who can read it in the app.
    pub seen_by: &'static str,
    pub kept: Kept,
}

const fn f(
    table: &'static str,
    column: &'static str,
    class: Class,
    seen_by: &'static str,
    kept: Kept,
) -> Field {
    Field {
        table,
        column,
        class,
        seen_by,
        kept,
    }
}

use Class::*;
use Kept::*;

/// Every column that holds personal data.
pub const DATA_MAP: &[Field] = &[
    // Customers (B2C, decision 0014).
    f(
        "customer",
        "first_name",
        Name,
        "staff at their places; Ask sends a placeholder",
        UntilDeletionRequest,
    ),
    f(
        "customer",
        "last_name",
        Name,
        "managers and the owner (logged)",
        UntilDeletionRequest,
    ),
    f(
        "customer",
        "phone",
        Contact,
        "managers and the owner (each view logged)",
        UntilDeletionRequest,
    ),
    f(
        "customer",
        "email",
        Contact,
        "managers and the owner (each view logged)",
        UntilDeletionRequest,
    ),
    // Staff.
    f(
        "person",
        "display_name",
        Name,
        "people with people.read where they work",
        WithTheRecords,
    ),
    f(
        "person",
        "legal_name",
        Name,
        "HR and the owner",
        WithTheRecords,
    ),
    f(
        "person",
        "work_email",
        Contact,
        "people with people.read where they work",
        WithTheRecords,
    ),
    f(
        "person",
        "work_phone",
        Contact,
        "people with people.read where they work",
        WithTheRecords,
    ),
    f(
        "person",
        "emergency_name",
        Name,
        "HR, the owner and the person",
        WithTheRecords,
    ),
    f(
        "person",
        "emergency_phone",
        Contact,
        "HR, the owner and the person",
        WithTheRecords,
    ),
    f(
        "person",
        "picture_file_id",
        Picture,
        "people with people.read where they work, and the person",
        WithTheRecords,
    ),
    f(
        "person",
        "principal",
        Principal,
        "admins and HR",
        WithTheRecords,
    ),
    // Pay, date of birth and home address, sealed in the browser with vetKeys:
    // the canister holds only ciphertext.
    f(
        "person_sensitive",
        "hr_ciphertext",
        Identity,
        "HR at the company, in their browser",
        WithTheRecords,
    ),
    f(
        "person_sensitive_history",
        "hr_ciphertext",
        Identity,
        "HR at the company, in their browser",
        WithTheRecords,
    ),
    f(
        "person_sensitive",
        "self_ciphertext",
        Identity,
        "the person, in their browser",
        WithTheRecords,
    ),
    f(
        "hire_request",
        "display_name",
        Name,
        "HR, the requesting manager and the owner",
        WithTheRecords,
    ),
    f(
        "hire_request",
        "email",
        Contact,
        "HR, the requesting manager and the owner",
        WithTheRecords,
    ),
    f(
        "staff_invite",
        "email",
        Contact,
        "admins and HR; the invite email goes there",
        WithTheRecords,
    ),
    f(
        "email_confirmation",
        "address",
        Contact,
        "the person themselves; the confirmation link goes there",
        WithTheRecords,
    ),
    f(
        "offboarding",
        "reason",
        FreeText,
        "HR and the owner",
        WithTheRecords,
    ),
    // Business contacts (often a sole proprietor's own name and email).
    f(
        "client",
        "name",
        Name,
        "people with invoices access at the company",
        WithTheRecords,
    ),
    f(
        "client",
        "email",
        Contact,
        "people with invoices access at the company",
        WithTheRecords,
    ),
    f(
        "vendor",
        "name",
        Name,
        "people with bills access at the company",
        WithTheRecords,
    ),
    f(
        "vendor",
        "email",
        Contact,
        "people with bills access at the company",
        WithTheRecords,
    ),
    f(
        "legal_entity",
        "tax_id",
        Identity,
        "owner and people with org.tax_id.read",
        WithTheRecords,
    ),
    // Client job sites (#330): can be a sole client's home.
    f(
        "client_site",
        "address",
        Contact,
        "people who read the client's company books or time at the place",
        WithTheRecords,
    ),
    f(
        "node",
        "address",
        Contact,
        "everyone with access to the place (a business address)",
        WithTheRecords,
    ),
    // Email sent by Business OS (to staff, clients and the owner).
    f(
        "email_outbox",
        "to_addr",
        Contact,
        "no screen; delivery record",
        WithTheRecords,
    ),
    f(
        "email_outbox",
        "body_text",
        FreeText,
        "no screen; removed once sent or given up",
        Short,
    ),
    f(
        "email_outbox",
        "body_html",
        FreeText,
        "no screen; removed once sent or given up",
        Short,
    ),
    // What each person was paid (payroll, decision 0034): readable in the
    // canister so the books can be posted and stubs shown; pay rates stay sealed.
    f(
        "payroll_register_row",
        "gross_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "cash_tips_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "paycheck_tips_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "reimbursement_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "employee_taxes_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "deductions_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "employer_taxes_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "net_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "cash_pay_cents",
        Pay,
        "the person, the owner and HR (payroll.read); other people's stub views logged",
        WithTheRecords,
    ),
    f(
        "pay_method",
        "method",
        Pay,
        "the person, the owner and HR",
        WithTheRecords,
    ),
    f(
        "pay_method",
        "cash_cents",
        Pay,
        "the person, the owner and HR",
        WithTheRecords,
    ),
    f(
        "pay_method",
        "pending_cash_cents",
        Pay,
        "the person, the owner and HR",
        WithTheRecords,
    ),
    f(
        "cash_pay_receipt",
        "amount_cents",
        Pay,
        "the person, the owner and HR (payroll.read)",
        WithTheRecords,
    ),
    f(
        "payroll_line",
        "tips_cents",
        Pay,
        "the owner and HR (payroll.read)",
        WithTheRecords,
    ),
    f(
        "time_entry",
        "cash_tips_cents",
        Pay,
        "the person and their approvers",
        WithTheRecords,
    ),
    f(
        "payroll_time_off",
        "kind",
        Pay,
        "the owner and HR (payroll.read); sick time is health-adjacent",
        WithTheRecords,
    ),
    f(
        "identity_link",
        "email",
        Contact,
        "the person, HR and the owner; Internet Identity's verified email for the provider they signed in with, never used to sign in",
        WithTheRecords,
    ),
    f(
        "identity_link_history",
        "email",
        Contact,
        "the person, HR and the owner; earlier verified emails of the same sign-in",
        WithTheRecords,
    ),
    f(
        "time_off_request",
        "kind",
        Pay,
        "the person, their approvers, HR and the owner; sick time is health-adjacent",
        WithTheRecords,
    ),
    f(
        "time_off_request",
        "note",
        FreeText,
        "the person, their approvers, HR and the owner; may mention health",
        WithTheRecords,
    ),
    f(
        "time_off_request",
        "reason",
        FreeText,
        "the person, their approvers, HR and the owner",
        WithTheRecords,
    ),
    f(
        "payroll_provider_id",
        "provider_id",
        Identity,
        "the owner and HR; in export files",
        WithTheRecords,
    ),
    f(
        "payroll_register_row",
        "provider_id",
        Identity,
        "the owner and HR (payroll.read)",
        WithTheRecords,
    ),
    // Free text that can name people.
    f(
        "claim",
        "vendor",
        FreeText,
        "the claimant and reviewers",
        WithTheRecords,
    ),
    f(
        "claim",
        "note",
        FreeText,
        "the claimant and reviewers",
        WithTheRecords,
    ),
    f(
        "claim",
        "decision_note",
        FreeText,
        "the claimant and reviewers",
        WithTheRecords,
    ),
    f(
        "time_entry",
        "note",
        FreeText,
        "the person and their approvers",
        WithTheRecords,
    ),
    f(
        "timesheet",
        "note",
        FreeText,
        "the person and their approvers",
        WithTheRecords,
    ),
    f(
        "hire_request",
        "note",
        FreeText,
        "HR, the requesting manager and the owner",
        WithTheRecords,
    ),
    f(
        "bank_line",
        "description",
        FreeText,
        "people with bank.read (a payee can be a person)",
        WithTheRecords,
    ),
    f(
        "invoice_line",
        "description",
        FreeText,
        "people with invoices access",
        WithTheRecords,
    ),
    // Who did what (Internet Identity principals).
    f(
        "access_grant",
        "principal",
        Principal,
        "admins and the owner",
        WithTheRecords,
    ),
    f(
        "audit_event",
        "actor",
        Principal,
        "the owner, admins, finance controller and CPA",
        WithTheRecords,
    ),
    f(
        "claim",
        "owner_principal",
        Principal,
        "reviewers",
        WithTheRecords,
    ),
    f(
        "file",
        "owner_principal",
        Principal,
        "no screen",
        WithTheRecords,
    ),
];

/// Column names that look personal but aren't.
pub const NOT_PERSONAL: &[(&str, &str)] = &[
    // An id of the email in the outbox, not an address.
    ("staff_invite", "email_id"),
    // Keyed hashes for matching; useless without the canister's key.
    ("customer", "phone_index"),
    ("customer", "email_index"),
    // A yes/no flag: whether the person confirmed their work email (#203).
    ("person", "work_email_confirmed"),
];

/// True for a column name that suggests personal data.
pub fn looks_personal(column: &str) -> bool {
    const HINTS: &[&str] = &[
        "email",
        "phone",
        "first_name",
        "last_name",
        "legal_name",
        "display_name",
        "emergency",
        "picture",
        "address",
        "to_addr",
        "tax_id",
        "birth",
        "salary",
        "ssn",
        // Pay figures (#290).
        "gross",
        "net_cents",
        "net_pay",
        "tips_cents",
        "taxes_cents",
        "deductions_cents",
        "cash_pay",
        "reimbursement_cents",
    ];
    HINTS.iter().any(|h| column.contains(h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customers;
    use crate::fixture::{ctx, sample, OWNER};
    use rusqlite::Connection;

    fn columns(conn: &Connection) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        let tables: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for t in tables {
            let mut stmt = conn
                .prepare(&format!("SELECT name, type FROM pragma_table_info('{t}')"))
                .unwrap();
            let cols: Vec<(String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            for (c, ty) in cols {
                out.push((t.clone(), c, ty));
            }
        }
        out
    }

    /// Every `table.column` (TEXT or BLOB) holding any of the needles.
    fn hits(conn: &Connection, needles: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        for (t, c, ty) in columns(conn) {
            if ty != "TEXT" && ty != "BLOB" {
                continue;
            }
            for needle in needles {
                let n: i64 = conn
                    .query_row(
                        &format!(
                            "SELECT count(*) FROM \"{t}\" WHERE CAST(\"{c}\" AS TEXT) LIKE ?1"
                        ),
                        [format!("%{needle}%")],
                        |r| r.get(0),
                    )
                    .unwrap();
                if n > 0 {
                    out.push(format!("{t}.{c} has {needle}"));
                }
            }
        }
        out
    }

    #[test]
    fn pay_figures_look_personal() {
        for c in [
            "gross_cents",
            "net_cents",
            "net_pay",
            "cash_tips_cents",
            "employer_taxes_cents",
            "cash_pay_cents",
        ] {
            assert!(looks_personal(c), "{c}");
        }
        assert!(!looks_personal("amount_cents"));
    }

    #[test]
    fn every_mapped_column_exists() {
        let s = sample();
        let cols = columns(&s.conn);
        for field in DATA_MAP {
            assert!(
                cols.iter()
                    .any(|(t, c, _)| t == field.table && c == field.column),
                "{}.{} is in the data map but not in the schema",
                field.table,
                field.column
            );
        }
    }

    #[test]
    fn every_personal_looking_column_is_mapped() {
        let s = sample();
        for (t, c, _) in columns(&s.conn) {
            if !looks_personal(&c) || NOT_PERSONAL.contains(&(t.as_str(), c.as_str())) {
                continue;
            }
            assert!(
                DATA_MAP.iter().any(|f| f.table == t && f.column == c),
                "{t}.{c} looks personal: add it to privacy::DATA_MAP (and privacy-notes.md) \
                 or to NOT_PERSONAL"
            );
        }
    }

    #[test]
    fn a_deleted_customer_is_nowhere_and_the_books_still_balance() {
        let s = sample();
        let o = ctx(OWNER);
        customers::set_index_key(&s.conn, &[7; 32]).unwrap();
        let id = customers::save(
            &s.conn,
            &o,
            &customers::Input {
                id: None,
                first_name: "Quillon".into(),
                last_name: "Vexmoor".into(),
                phone: Some("+1 (312) 555-0199".into()),
                email: Some("quillon.vexmoor@example.com".into()),
                home_unit_id: Some(s.location_1),
                consent_marketing: true,
                consent_reminders: true,
            },
        )
        .unwrap();
        // Seen on a sale from the point of sale.
        s.conn
            .execute(
                "INSERT INTO customer_link (customer_ref, customer_id) VALUES ('sq-1', ?1)",
                [id],
            )
            .unwrap();

        let needles = ["Quillon", "Vexmoor", "555-0199", "quillon.vexmoor"];
        assert!(
            !hits(&s.conn, &needles).is_empty(),
            "the scan finds the customer before"
        );
        customers::erase(&s.conn, &o, id).unwrap();
        assert_eq!(hits(&s.conn, &needles), Vec::<String>::new());
        // The point of sale sends the same customer again: still nowhere.
        let pos = customers::PosCustomer {
            customer_ref: "sq-1".into(),
            given_name: "Quillon".into(),
            family_name: "Vexmoor".into(),
            phone: Some("+1 312 555 0199".into()),
            email: Some("quillon.vexmoor@example.com".into()),
        };
        customers::link_pos_customers(&s.conn, &ctx(crate::audit::SYSTEM_ACTOR), &[pos]).unwrap();
        assert_eq!(hits(&s.conn, &needles), Vec::<String>::new());
        let (consent_m, consent_r, erased): (bool, bool, Option<i64>) = s
            .conn
            .query_row(
                "SELECT consent_marketing, consent_reminders, erased_at_ns FROM customer WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(!consent_m && !consent_r && erased.is_some());
        assert!(crate::metrics::invariants(&s.conn).unwrap().books_balance);
    }
}
