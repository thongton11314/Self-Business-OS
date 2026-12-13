//! Candid types for money coming in: bank accounts and the bank inbox (#87),
//! point-of-sale connections and daily sales (#90).
//! Re-exported from `api`, so callers see one interface.

use crate::api::{id, ApiError};
use bos_core::{bank, sales};
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankAccountKind {
    Checking,
    Savings,
    CreditCard,
}

impl From<bank::AccountKind> for BankAccountKind {
    fn from(k: bank::AccountKind) -> Self {
        match k {
            bank::AccountKind::Checking => Self::Checking,
            bank::AccountKind::Savings => Self::Savings,
            bank::AccountKind::CreditCard => Self::CreditCard,
        }
    }
}

impl From<BankAccountKind> for bank::AccountKind {
    fn from(k: BankAccountKind) -> Self {
        match k {
            BankAccountKind::Checking => Self::Checking,
            BankAccountKind::Savings => Self::Savings,
            BankAccountKind::CreditCard => Self::CreditCard,
        }
    }
}

/// The location or office an account belongs to from a date (YYYY-MM-DD) on.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankUnitFrom {
    pub effective_on: String,
    pub unit_id: u64,
}

impl BankUnitFrom {
    pub fn to_core(&self) -> Result<bank::UnitFrom, ApiError> {
        Ok(bank::UnitFrom {
            effective_on: self.effective_on.clone(),
            unit_id: id(self.unit_id)?,
        })
    }
}

/// How a bank's files read. Amounts come from one signed column, or from a
/// money-out and a money-in column.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankMappingView {
    pub date_column: String,
    pub description_column: String,
    pub amount_column: Option<String>,
    pub debit_column: Option<String>,
    pub credit_column: Option<String>,
    pub id_column: Option<String>,
    /// For example MM/DD/YYYY.
    pub date_format: String,
    /// With one amount column: true when money out is shown as negative.
    pub money_out_negative: bool,
}

impl From<bank::Mapping> for BankMappingView {
    fn from(m: bank::Mapping) -> Self {
        Self {
            date_column: m.date_column,
            description_column: m.description_column,
            amount_column: m.amount_column,
            debit_column: m.debit_column,
            credit_column: m.credit_column,
            id_column: m.id_column,
            date_format: m.date_format,
            money_out_negative: m.money_out_negative,
        }
    }
}

impl BankMappingView {
    pub fn to_core(&self) -> bank::Mapping {
        bank::Mapping {
            date_column: self.date_column.clone(),
            description_column: self.description_column.clone(),
            amount_column: self.amount_column.clone(),
            debit_column: self.debit_column.clone(),
            credit_column: self.credit_column.clone(),
            id_column: self.id_column.clone(),
            date_format: self.date_format.clone(),
            money_out_negative: self.money_out_negative,
        }
    }
}

/// A bank or card account. Only the last four digits of its number are kept.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankAccountView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub name: String,
    pub institution: String,
    pub last4: String,
    pub kind: BankAccountKind,
    pub ledger_account_id: u64,
    pub archived: bool,
    /// Oldest first.
    pub units: Vec<BankUnitFrom>,
    pub mapping: Option<BankMappingView>,
    /// Lines waiting in the inbox.
    pub new_lines: u64,
}

impl From<bank::BankAccount> for BankAccountView {
    fn from(a: bank::BankAccount) -> Self {
        Self {
            id: a.id as u64,
            legal_entity_id: a.legal_entity_id as u64,
            name: a.name,
            institution: a.institution,
            last4: a.last4,
            kind: a.kind.into(),
            ledger_account_id: a.ledger_account_id as u64,
            archived: a.archived,
            units: a
                .units
                .into_iter()
                .map(|u| BankUnitFrom {
                    effective_on: u.effective_on,
                    unit_id: u.unit_id as u64,
                })
                .collect(),
            mapping: a.mapping.map(Into::into),
            new_lines: a.new_lines,
        }
    }
}

/// A new account (no `id`, with `first_unit`) or changed details.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SaveBankAccount {
    pub id: Option<u64>,
    pub legal_entity_id: u64,
    pub name: String,
    pub institution: String,
    pub last4: String,
    pub kind: BankAccountKind,
    pub ledger_account_id: u64,
    pub first_unit: Option<BankUnitFrom>,
}

impl SaveBankAccount {
    pub fn to_core(&self) -> Result<bank::AccountInput, ApiError> {
        Ok(bank::AccountInput {
            id: self.id.map(id).transpose()?,
            legal_entity_id: id(self.legal_entity_id)?,
            name: self.name.clone(),
            institution: self.institution.clone(),
            last4: self.last4.clone(),
            kind: self.kind.into(),
            ledger_account_id: id(self.ledger_account_id)?,
            first_unit: self.first_unit.as_ref().map(|u| u.to_core()).transpose()?,
        })
    }
}

/// Starts a file import. `file_digest` is the SHA-256 of the file, so sending the
/// same file again resumes an unfinished import.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StartBankImport {
    pub bank_account_id: u64,
    pub file_name: String,
    pub file_digest: Vec<u8>,
    pub total_batches: u32,
}

/// One mapped line of a file. Positive amounts are money in.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankImportRow {
    pub posted_on: String,
    pub amount_cents: i64,
    pub description: String,
    pub provider_id: Option<String>,
    /// 1 for the first line in the file with this date, amount and description.
    pub occurrence: u32,
}

impl BankImportRow {
    pub fn to_core(&self) -> bank::ImportRow {
        bank::ImportRow {
            posted_on: self.posted_on.clone(),
            amount_cents: self.amount_cents,
            description: self.description.clone(),
            provider_id: self.provider_id.clone(),
            occurrence: self.occurrence,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankImportProgress {
    pub import_id: u64,
    pub total_batches: u32,
    pub done_batches: Vec<u32>,
    pub lines_new: u64,
    pub lines_duplicate: u64,
    pub finished: bool,
}

impl From<bank::ImportProgress> for BankImportProgress {
    fn from(p: bank::ImportProgress) -> Self {
        Self {
            import_id: p.import_id as u64,
            total_batches: p.total_batches,
            done_batches: p.done_batches,
            lines_new: p.lines_new,
            lines_duplicate: p.lines_duplicate,
            finished: p.finished,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankLineSource {
    File,
    SimpleFin,
    Plaid,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankLineStatus {
    New,
    Matched,
    Categorized,
    Excluded,
}

impl From<bank::LineStatus> for BankLineStatus {
    fn from(s: bank::LineStatus) -> Self {
        match s {
            bank::LineStatus::New => Self::New,
            bank::LineStatus::Matched => Self::Matched,
            bank::LineStatus::Categorized => Self::Categorized,
            bank::LineStatus::Excluded => Self::Excluded,
        }
    }
}

impl From<BankLineStatus> for bank::LineStatus {
    fn from(s: BankLineStatus) -> Self {
        match s {
            BankLineStatus::New => Self::New,
            BankLineStatus::Matched => Self::Matched,
            BankLineStatus::Categorized => Self::Categorized,
            BankLineStatus::Excluded => Self::Excluded,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankLineView {
    pub id: u64,
    pub bank_account_id: u64,
    pub posted_on: String,
    /// Positive is money in.
    pub amount_cents: i64,
    pub description: String,
    pub source: BankLineSource,
    pub status: BankLineStatus,
}

impl From<bank::BankLine> for BankLineView {
    fn from(l: bank::BankLine) -> Self {
        Self {
            id: l.id as u64,
            bank_account_id: l.bank_account_id as u64,
            posted_on: l.posted_on,
            amount_cents: l.amount_cents,
            description: l.description,
            source: match l.source {
                bank::Source::File => BankLineSource::File,
                bank::Source::SimpleFin => BankLineSource::SimpleFin,
                bank::Source::Plaid => BankLineSource::Plaid,
            },
            status: l.status.into(),
        }
    }
}

/// Which inbox lines to list: newest first, `before_id` for the next page.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankLineFilter {
    pub bank_account_id: Option<u64>,
    pub status: Option<BankLineStatus>,
    pub before_id: Option<u64>,
    pub limit: u32,
}

impl BankLineFilter {
    pub fn to_core(&self) -> Result<bank::LineFilter, ApiError> {
        Ok(bank::LineFilter {
            bank_account_id: self.bank_account_id.map(id).transpose()?,
            status: self.status.map(Into::into),
            before_id: self.before_id.map(id).transpose()?,
            limit: self.limit,
        })
    }
}

// ---- point of sale and daily sales (#90) ----

/// Where a location's sales come from.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosProvider {
    Square,
    File,
}

impl From<sales::Provider> for PosProvider {
    fn from(p: sales::Provider) -> Self {
        match p {
            sales::Provider::Square => Self::Square,
            sales::Provider::File => Self::File,
        }
    }
}

impl From<PosProvider> for sales::Provider {
    fn from(p: PosProvider) -> Self {
        match p {
            PosProvider::Square => Self::Square,
            PosProvider::File => Self::File,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PosConnectionView {
    pub unit_id: u64,
    pub unit_name: String,
    pub provider: PosProvider,
    pub square_location_id: Option<String>,
    pub default_business_line_id: Option<u64>,
    pub last_posted_day: Option<String>,
}

impl From<sales::PosConnection> for PosConnectionView {
    fn from(c: sales::PosConnection) -> Self {
        Self {
            unit_id: c.unit_id as u64,
            unit_name: c.unit_name,
            provider: c.provider.into(),
            square_location_id: c.square_location_id,
            default_business_line_id: c.default_business_line_id.map(|l| l as u64),
            last_posted_day: c.last_posted_day,
        }
    }
}

/// Every connection the caller may see, and how the Square read is going.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PosConnectionsView {
    pub connections: Vec<PosConnectionView>,
    pub square_last_read_ns: Option<u64>,
    pub square_error: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavePosConnection {
    pub unit_id: u64,
    pub provider: PosProvider,
    pub square_location_id: Option<String>,
    pub default_business_line_id: Option<u64>,
}

impl SavePosConnection {
    pub fn to_core(&self) -> Result<sales::ConnectionInput, ApiError> {
        Ok(sales::ConnectionInput {
            unit_id: id(self.unit_id)?,
            provider: self.provider.into(),
            square_location_id: self.square_location_id.clone(),
            default_business_line_id: self.default_business_line_id.map(id).transpose()?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SquareLocationView {
    pub id: String,
    pub name: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PosItemView {
    pub item_key: String,
    pub name: String,
    pub business_line_id: Option<u64>,
}

impl From<sales::Item> for PosItemView {
    fn from(i: sales::Item) -> Self {
        Self {
            item_key: i.item_key,
            name: i.name,
            business_line_id: i.business_line_id.map(|l| l as u64),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SalesByLine {
    /// `None`: not tagged with a business line.
    pub business_line_id: Option<u64>,
    pub net_cents: i64,
}

/// One location's day of sales (mockup board 18).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SalesDayView {
    pub unit_id: u64,
    pub unit_name: String,
    pub day: String,
    pub sales_cents: i64,
    pub tax_cents: i64,
    pub tips_cents: i64,
    pub card_cents: i64,
    pub cash_cents: i64,
    pub other_cents: i64,
    pub fees_cents: i64,
    pub refunds_cents: i64,
    pub refund_count: u32,
    pub visits: u32,
    pub new_customers: u32,
    pub by_line: Vec<SalesByLine>,
    pub expected_deposit_cents: i64,
    /// The posted journal, once the day has closed and posted.
    pub journal_id: Option<u64>,
}

impl From<sales::DaySummary> for SalesDayView {
    fn from(d: sales::DaySummary) -> Self {
        Self {
            unit_id: d.unit_id as u64,
            unit_name: d.unit_name,
            day: d.day,
            sales_cents: d.sales_cents,
            tax_cents: d.tax_cents,
            tips_cents: d.tips_cents,
            card_cents: d.card_cents,
            cash_cents: d.cash_cents,
            other_cents: d.other_cents,
            fees_cents: d.fees_cents,
            refunds_cents: d.refunds_cents,
            refund_count: d.refund_count,
            visits: d.visits,
            new_customers: d.new_customers,
            by_line: d
                .by_line
                .into_iter()
                .map(|(l, v)| SalesByLine {
                    business_line_id: l.map(|l| l as u64),
                    net_cents: v,
                })
                .collect(),
            expected_deposit_cents: d.expected_deposit_cents,
            journal_id: d.journal_id.map(|j| j as u64),
        }
    }
}

// ---- point-of-sale file import (#91) ----

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosTender {
    Card,
    Cash,
    Other,
}

/// One file line after the mapping: lines of one sale share `sale_id`.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PosFileRow {
    pub sale_id: String,
    /// Local date at the location, YYYY-MM-DD.
    pub day: String,
    pub item: String,
    pub net_cents: i64,
    pub tax_cents: i64,
    pub tip_cents: i64,
    pub tender: PosTender,
    pub fee_cents: i64,
    pub refund_cents: i64,
}

impl From<&PosFileRow> for sales::FileRow {
    fn from(r: &PosFileRow) -> Self {
        Self {
            sale_id: r.sale_id.clone(),
            day: r.day.clone(),
            item: r.item.clone(),
            net_cents: r.net_cents,
            tax_cents: r.tax_cents,
            tip_cents: r.tip_cents,
            tender: match r.tender {
                PosTender::Card => bos_core::square::TenderKind::Card,
                PosTender::Cash => bos_core::square::TenderKind::Cash,
                PosTender::Other => bos_core::square::TenderKind::Other,
            },
            fee_cents: r.fee_cents,
            refund_cents: r.refund_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PosFileResult {
    pub sales_new: u32,
    pub sales_seen: u32,
}

// ---- bank feeds (#88) ----

/// A bank account's feed.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankFeedView {
    pub bank_account_id: u64,
    /// `simplefin` (Plaid joins later).
    pub provider: String,
    pub provider_account_id: String,
    pub provider_name: String,
    pub lines_added: u64,
}

impl From<bos_core::feeds::Feed> for BankFeedView {
    fn from(f: bos_core::feeds::Feed) -> Self {
        Self {
            bank_account_id: f.bank_account_id as u64,
            provider: f.provider.key().into(),
            provider_account_id: f.provider_account_id,
            provider_name: f.provider_name,
            lines_added: f.lines_added,
        }
    }
}

/// A company's feeds and how SimpleFIN reads are going.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankFeedsView {
    pub feeds: Vec<BankFeedView>,
    pub last_read_ns: Option<u64>,
    pub last_error: Option<String>,
    /// SimpleFIN's own messages (for example a bank that needs signing in again).
    pub notes: Vec<String>,
}

/// An account SimpleFIN sees, for the picker.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FeedAccountView {
    pub id: String,
    pub name: String,
    pub institution: String,
    pub currency: String,
    pub balance_cents: Option<i64>,
}

impl From<bos_core::simplefin::Account> for FeedAccountView {
    fn from(a: bos_core::simplefin::Account) -> Self {
        Self {
            id: a.id,
            name: a.name,
            institution: a.institution,
            currency: a.currency,
            balance_cents: a.balance_cents,
        }
    }
}

/// Links a SimpleFIN account to a bank account.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkBankFeed {
    pub bank_account_id: u64,
    pub provider_account_id: String,
    pub provider_name: String,
}

impl LinkBankFeed {
    pub fn account(&self) -> Result<i64, ApiError> {
        id(self.bank_account_id)
    }
}
