//! Candid types for business-client invoices (#86). Kept apart from `api.rs` so
//! the invoice screens can grow without touching the shared types. Amounts are
//! whole cents; quantities are thousandths (1.5 hours = 1500).

use crate::api::{id, ApiError};
use bos_core::invoices as inv;
use candid::CandidType;
use serde::Deserialize;

fn cents(v: u64) -> Result<i64, ApiError> {
    i64::try_from(v).map_err(|_| ApiError::Invalid("an amount is out of range".into()))
}

fn opt_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingMethod {
    Hourly,
    Fixed,
    Retainer,
    Mix,
}

impl From<BillingMethod> for inv::BillingMethod {
    fn from(b: BillingMethod) -> Self {
        match b {
            BillingMethod::Hourly => inv::BillingMethod::Hourly,
            BillingMethod::Fixed => inv::BillingMethod::Fixed,
            BillingMethod::Retainer => inv::BillingMethod::Retainer,
            BillingMethod::Mix => inv::BillingMethod::Mix,
        }
    }
}

impl From<inv::BillingMethod> for BillingMethod {
    fn from(b: inv::BillingMethod) -> Self {
        match b {
            inv::BillingMethod::Hourly => BillingMethod::Hourly,
            inv::BillingMethod::Fixed => BillingMethod::Fixed,
            inv::BillingMethod::Retainer => BillingMethod::Retainer,
            inv::BillingMethod::Mix => BillingMethod::Mix,
        }
    }
}

/// How the client gets invoices: a PDF by email, a private link, or both.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvoiceDelivery {
    Pdf,
    Link,
    Both,
}

impl From<InvoiceDelivery> for inv::Delivery {
    fn from(d: InvoiceDelivery) -> Self {
        match d {
            InvoiceDelivery::Pdf => inv::Delivery::Pdf,
            InvoiceDelivery::Link => inv::Delivery::Link,
            InvoiceDelivery::Both => inv::Delivery::Both,
        }
    }
}

impl From<inv::Delivery> for InvoiceDelivery {
    fn from(d: inv::Delivery) -> Self {
        match d {
            inv::Delivery::Pdf => InvoiceDelivery::Pdf,
            inv::Delivery::Link => InvoiceDelivery::Link,
            inv::Delivery::Both => InvoiceDelivery::Both,
        }
    }
}

/// A business client. `id` 0 adds a new one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClientView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub name: String,
    /// Empty: invoices go by private link only.
    pub email: String,
    pub billing_method: BillingMethod,
    pub hourly_rate_cents: u64,
    pub terms_days: u32,
    pub delivery: InvoiceDelivery,
    /// The office or location the client's revenue belongs to.
    pub unit_id: u64,
    pub business_line_id: Option<u64>,
    pub archived: bool,
}

impl From<inv::Client> for ClientView {
    fn from(c: inv::Client) -> Self {
        ClientView {
            id: c.id as u64,
            legal_entity_id: c.legal_entity_id as u64,
            name: c.name,
            email: c.email,
            billing_method: c.billing_method.into(),
            hourly_rate_cents: c.hourly_rate_cents as u64,
            terms_days: c.terms_days,
            delivery: c.delivery.into(),
            unit_id: c.unit_id as u64,
            business_line_id: c.business_line_id.map(|v| v as u64),
            archived: c.archived,
        }
    }
}

impl ClientView {
    pub fn to_core(&self) -> Result<inv::Client, ApiError> {
        Ok(inv::Client {
            id: id(self.id)?,
            legal_entity_id: id(self.legal_entity_id)?,
            name: self.name.clone(),
            email: self.email.clone(),
            billing_method: self.billing_method.into(),
            hourly_rate_cents: cents(self.hourly_rate_cents)?,
            terms_days: self.terms_days,
            delivery: self.delivery.into(),
            unit_id: id(self.unit_id)?,
            business_line_id: opt_id(self.business_line_id)?,
            archived: self.archived,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceLineInput {
    pub description: String,
    /// Thousandths: 1.5 hours is 1500.
    pub quantity_milli: u64,
    pub unit_price_cents: u64,
    /// Revenue account; the company's 4000 when absent.
    pub account_id: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceDraft {
    pub client_id: u64,
    pub memo: String,
    pub lines: Vec<InvoiceLineInput>,
}

impl InvoiceDraft {
    pub fn to_core(&self) -> Result<inv::Draft, ApiError> {
        Ok(inv::Draft {
            client_id: id(self.client_id)?,
            memo: self.memo.clone(),
            lines: self
                .lines
                .iter()
                .map(|l| {
                    Ok(inv::Line {
                        description: l.description.clone(),
                        quantity_milli: cents(l.quantity_milli)?,
                        unit_price_cents: cents(l.unit_price_cents)?,
                        account_id: opt_id(l.account_id)?,
                    })
                })
                .collect::<Result<_, ApiError>>()?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvoiceStatus {
    Draft,
    Sent,
    Paid,
    Void,
}

impl From<inv::Status> for InvoiceStatus {
    fn from(s: inv::Status) -> Self {
        match s {
            inv::Status::Draft => InvoiceStatus::Draft,
            inv::Status::Sent => InvoiceStatus::Sent,
            inv::Status::Paid => InvoiceStatus::Paid,
            inv::Status::Void => InvoiceStatus::Void,
        }
    }
}

impl From<InvoiceStatus> for inv::Status {
    fn from(s: InvoiceStatus) -> Self {
        match s {
            InvoiceStatus::Draft => inv::Status::Draft,
            InvoiceStatus::Sent => inv::Status::Sent,
            InvoiceStatus::Paid => inv::Status::Paid,
            InvoiceStatus::Void => inv::Status::Void,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceLineView {
    pub description: String,
    pub quantity_milli: u64,
    pub unit_price_cents: u64,
    pub amount_cents: u64,
    pub account_id: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentView {
    pub id: u64,
    pub paid_on: String,
    pub amount_cents: u64,
    pub journal_id: u64,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditStatus {
    WaitingOwner,
    Applied,
    Declined,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceCreditView {
    pub id: u64,
    pub amount_cents: u64,
    pub reason: String,
    pub status: CreditStatus,
    pub requested_by: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub client_id: u64,
    pub client_name: String,
    pub unit_id: u64,
    /// Given when sent.
    pub number: Option<u64>,
    pub status: InvoiceStatus,
    pub issue_date: Option<String>,
    pub due_date: Option<String>,
    pub memo: String,
    pub total_cents: u64,
    pub paid_cents: u64,
    pub credited_cents: u64,
    pub balance_cents: u64,
    pub lines: Vec<InvoiceLineView>,
    pub payments: Vec<InvoicePaymentView>,
    pub credits: Vec<InvoiceCreditView>,
    pub has_link: bool,
    pub last_reminded_at_ns: Option<u64>,
    /// When the private link stops working: 90 days after full payment.
    pub link_ends_at_ns: Option<u64>,
    /// The last views through the private link, newest first (time only).
    pub link_views_ns: Vec<u64>,
}

impl From<inv::Invoice> for InvoiceView {
    fn from(i: inv::Invoice) -> Self {
        let balance = i.balance_cents().max(0) as u64;
        InvoiceView {
            id: i.id as u64,
            legal_entity_id: i.legal_entity_id as u64,
            client_id: i.client_id as u64,
            client_name: i.client_name,
            unit_id: i.unit_id as u64,
            number: i.number.map(|n| n as u64),
            status: i.status.into(),
            issue_date: i.issue_date,
            due_date: i.due_date,
            memo: i.memo,
            total_cents: i.total_cents as u64,
            paid_cents: i.paid_cents as u64,
            credited_cents: i.credited_cents as u64,
            balance_cents: balance,
            lines: i
                .lines
                .into_iter()
                .map(|(l, amount)| InvoiceLineView {
                    description: l.description,
                    quantity_milli: l.quantity_milli as u64,
                    unit_price_cents: l.unit_price_cents as u64,
                    amount_cents: amount as u64,
                    account_id: l.account_id.unwrap_or_default() as u64,
                })
                .collect(),
            payments: i
                .payments
                .into_iter()
                .map(|p| InvoicePaymentView {
                    id: p.id as u64,
                    paid_on: p.paid_on,
                    amount_cents: p.amount_cents as u64,
                    journal_id: p.journal_id as u64,
                })
                .collect(),
            credits: i
                .credits
                .into_iter()
                .map(|c| InvoiceCreditView {
                    id: c.id as u64,
                    amount_cents: c.amount_cents as u64,
                    reason: c.reason,
                    status: match c.status {
                        inv::CreditStatus::WaitingOwner => CreditStatus::WaitingOwner,
                        inv::CreditStatus::Applied => CreditStatus::Applied,
                        inv::CreditStatus::Declined => CreditStatus::Declined,
                    },
                    requested_by: c.requested_by,
                })
                .collect(),
            has_link: i.has_link,
            last_reminded_at_ns: i.last_reminded_at_ns,
            link_ends_at_ns: i.link_ends_at_ns,
            link_views_ns: i.link_views_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceListRequest {
    pub legal_entity_id: u64,
    pub status: Option<InvoiceStatus>,
    /// Next page: the last id of the page before.
    pub before_id: Option<u64>,
    pub limit: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SendInvoiceRequest {
    pub invoice_id: u64,
    /// YYYY-MM-DD; the books entry is dated this day.
    pub issue_date: String,
    /// The app's address, for the private link.
    pub app_origin: String,
}

/// The private link is shown once, so it can be copied for a client without email.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SentInvoice {
    pub number: u64,
    pub journal_id: u64,
    pub emailed: bool,
    pub link: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentRequest {
    pub invoice_id: u64,
    pub paid_on: String,
    pub amount_cents: u64,
    /// Where the money went; the company's 1000 when absent.
    pub deposit_account_id: Option<u64>,
}

impl InvoicePaymentRequest {
    pub fn amount(&self) -> Result<i64, ApiError> {
        cents(self.amount_cents)
    }
    pub fn deposit(&self) -> Result<Option<i64>, ApiError> {
        opt_id(self.deposit_account_id)
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceCreditRequest {
    pub invoice_id: u64,
    pub amount_cents: u64,
    pub reason: String,
    pub date: String,
}

impl InvoiceCreditRequest {
    pub fn amount(&self) -> Result<i64, ApiError> {
        cents(self.amount_cents)
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditOutcome {
    Applied,
    /// Over the accountant's $500: the owner decides.
    WaitingOwner,
}

impl From<inv::CreditOutcome> for CreditOutcome {
    fn from(o: inv::CreditOutcome) -> Self {
        match o {
            inv::CreditOutcome::Applied => CreditOutcome::Applied,
            inv::CreditOutcome::WaitingOwner => CreditOutcome::WaitingOwner,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CreditDecision {
    pub credit_id: u64,
    pub approve: bool,
    /// The books entry's date when approved.
    pub date: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgingRowView {
    pub client_id: u64,
    pub client_name: String,
    pub current_cents: u64,
    pub days_1_30_cents: u64,
    pub days_31_60_cents: u64,
    pub over_60_cents: u64,
}

impl From<inv::AgingRow> for AgingRowView {
    fn from(r: inv::AgingRow) -> Self {
        AgingRowView {
            client_id: r.client_id as u64,
            client_name: r.client_name,
            current_cents: r.current_cents as u64,
            days_1_30_cents: r.days_1_30_cents as u64,
            days_31_60_cents: r.days_31_60_cents as u64,
            over_60_cents: r.over_60_cents as u64,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PublicInvoiceLine {
    pub description: String,
    pub quantity_milli: u64,
    pub unit_price_cents: u64,
    pub amount_cents: u64,
}

/// What the client sees through the private link: no internal ids or people.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PublicInvoiceView {
    pub company_name: String,
    pub client_name: String,
    pub number: u64,
    pub issue_date: String,
    pub due_date: String,
    pub memo: String,
    pub lines: Vec<PublicInvoiceLine>,
    pub total_cents: u64,
    pub paid_cents: u64,
    pub credited_cents: u64,
    pub paid: bool,
}

impl From<inv::PublicInvoice> for PublicInvoiceView {
    fn from(p: inv::PublicInvoice) -> Self {
        PublicInvoiceView {
            company_name: p.company_name,
            client_name: p.client_name,
            number: p.number as u64,
            issue_date: p.issue_date,
            due_date: p.due_date,
            memo: p.memo,
            lines: p
                .lines
                .into_iter()
                .map(|(d, q, u, a)| PublicInvoiceLine {
                    description: d,
                    quantity_milli: q as u64,
                    unit_price_cents: u as u64,
                    amount_cents: a as u64,
                })
                .collect(),
            total_cents: p.total_cents as u64,
            paid_cents: p.paid_cents as u64,
            credited_cents: p.credited_cents as u64,
            paid: p.paid,
        }
    }
}

// ---------------------------------------------------------------- retainers (#301)

use bos_core::retainers as rt;

/// A retainer client's monthly amount, line and day of the month.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RetainerInput {
    pub amount_cents: u64,
    pub description: String,
    /// 1 to 31; a 29th to 31st falls on the last day of shorter months.
    pub day: u8,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetainerState {
    Active,
    Paused,
    Stopped,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetainerAction {
    Pause,
    Resume,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RetainerDraftView {
    /// YYYY-MM the invoice is for.
    pub month: String,
    pub invoice_id: u64,
    pub total_cents: u64,
    pub status: InvoiceStatus,
    pub prepared_on: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RetainerView {
    pub client_id: u64,
    pub amount_cents: u64,
    pub description: String,
    pub day: u8,
    pub next_on: Option<String>,
    pub state: RetainerState,
    /// Why it stopped, such as the client changing to hourly billing.
    pub stopped_reason: Option<String>,
    /// The last 12 months' drafts, newest first.
    pub drafts: Vec<RetainerDraftView>,
}

impl RetainerInput {
    pub fn to_core(&self) -> Result<rt::RetainerInput, ApiError> {
        Ok(rt::RetainerInput {
            amount_cents: i64::try_from(self.amount_cents)
                .map_err(|_| ApiError::Invalid("the amount is too large".into()))?,
            description: self.description.clone(),
            day: self.day as u32,
        })
    }
}

impl From<rt::Retainer> for RetainerView {
    fn from(r: rt::Retainer) -> Self {
        Self {
            client_id: r.client_id as u64,
            amount_cents: r.amount_cents as u64,
            description: r.description,
            day: r.day as u8,
            next_on: r.next_on,
            state: match r.state {
                rt::State::Active => RetainerState::Active,
                rt::State::Paused => RetainerState::Paused,
                rt::State::Stopped => RetainerState::Stopped,
            },
            stopped_reason: r.stopped_reason,
            drafts: r
                .prepared
                .into_iter()
                .map(|p| RetainerDraftView {
                    month: p.month,
                    invoice_id: p.invoice_id as u64,
                    total_cents: p.total_cents as u64,
                    status: p.status.into(),
                    prepared_on: p.prepared_on,
                })
                .collect(),
        }
    }
}
