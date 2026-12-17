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
    /// A changed books account waiting its 24 hours (#211).
    pub pending_ledger_account_id: Option<u64>,
    /// When the waiting change takes effect.
    pub pending_from_ns: Option<u64>,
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
            pending_ledger_account_id: a.pending_ledger.map(|p| p.0 as u64),
            pending_from_ns: a.pending_ledger.map(|p| p.1),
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

/// The possible other side of a transfer (#296).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TransferCandidateView {
    pub line: BankLineView,
    pub bank_account_name: String,
    pub legal_entity_id: u64,
    pub company_name: String,
    /// Already filed to 1095 Transfers in transit: matching clears it.
    pub in_transit: bool,
}

impl From<bos_core::matching::TransferCandidate> for TransferCandidateView {
    fn from(c: bos_core::matching::TransferCandidate) -> Self {
        Self {
            line: c.line.into(),
            bank_account_name: c.bank_account_name,
            legal_entity_id: c.legal_entity_id as u64,
            company_name: c.company_name,
            in_transit: c.in_transit,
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
    /// The customer on the sale, if the file has them (#675): the file's own
    /// customer id, the full name, email and phone. Any one of id, email or phone
    /// is enough to link the sale as a visit.
    pub customer_ref: Option<String>,
    pub customer_name: Option<String>,
    pub customer_email: Option<String>,
    pub customer_phone: Option<String>,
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
            customer: (r.customer_ref.is_some()
                || r.customer_email.is_some()
                || r.customer_phone.is_some())
            .then(|| sales::FileCustomer {
                reference: r.customer_ref.clone(),
                name: r.customer_name.clone().unwrap_or_default(),
                email: r.customer_email.clone(),
                phone: r.customer_phone.clone(),
            }),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PosFileResult {
    pub sales_new: u32,
    pub sales_seen: u32,
    /// Customers named in the file matched to existing records, and added (#675).
    pub customers_matched: u32,
    pub customers_added: u32,
}

// ---- bank feeds (#88) ----

/// A bank account's feed.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankFeedView {
    pub bank_account_id: u64,
    /// `simplefin` or `plaid`.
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

/// A company's feeds and how reads are going.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankFeedsView {
    pub feeds: Vec<BankFeedView>,
    pub last_read_ns: Option<u64>,
    pub last_error: Option<String>,
    /// SimpleFIN's own messages (for example a bank that needs signing in again)
    /// and each Plaid bank's last error.
    pub notes: Vec<String>,
}

/// An account SimpleFIN or Plaid sees, for the picker.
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

impl FeedAccountView {
    /// A Plaid account, named with its last digits.
    pub fn plaid(institution: String, a: bos_core::plaid::Account) -> Self {
        Self {
            id: a.id,
            name: if a.mask.is_empty() {
                a.name
            } else {
                format!("{} ending {}", a.name, a.mask)
            },
            institution,
            currency: a.currency,
            balance_cents: a.balance_cents,
        }
    }
}

/// Links a SimpleFIN or Plaid account to a bank account.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkBankFeed {
    pub bank_account_id: u64,
    pub provider_account_id: String,
    pub provider_name: String,
    /// `simplefin` (the default) or `plaid`.
    pub provider: Option<String>,
}

fn provider_of(key: Option<&str>) -> Result<bos_core::feeds::Provider, ApiError> {
    match key {
        None | Some("simplefin") => Ok(bos_core::feeds::Provider::SimpleFin),
        Some("plaid") => Ok(bos_core::feeds::Provider::Plaid),
        Some(_) => Err(ApiError::Invalid("unknown feed provider".into())),
    }
}

/// A feed account either provider sees and the company it belongs to (#195;
/// owner and admins).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FeedAccountCompanyView {
    /// `simplefin` or `plaid`.
    pub provider: String,
    pub account: FeedAccountView,
    /// None: not given to a company yet (only the owner and admins see it).
    pub legal_entity_id: Option<u64>,
    /// The bank account it fills, if linked.
    pub bank_account_id: Option<u64>,
}

impl From<bos_core::feed_accounts::FeedAccount> for FeedAccountCompanyView {
    fn from(a: bos_core::feed_accounts::FeedAccount) -> Self {
        Self {
            provider: a.provider.key().into(),
            account: FeedAccountView {
                id: a.id,
                name: a.name,
                institution: a.institution,
                currency: a.currency,
                balance_cents: a.balance_cents,
            },
            legal_entity_id: a.legal_entity_id.map(|e| e as u64),
            bank_account_id: a.bank_account_id.map(|b| b as u64),
        }
    }
}

/// Gives a feed account to a company, or takes it back (`legal_entity_id` none).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AssignFeedAccount {
    /// `simplefin` or `plaid`.
    pub provider: String,
    pub provider_account_id: String,
    pub legal_entity_id: Option<u64>,
}

impl AssignFeedAccount {
    pub fn provider(&self) -> Result<bos_core::feeds::Provider, ApiError> {
        provider_of(Some(&self.provider))
    }
    pub fn entity(&self) -> Result<Option<i64>, ApiError> {
        self.legal_entity_id.map(id).transpose()
    }
}

/// A bank signed in through Plaid Link (no token).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaidBankView {
    pub item_id: String,
    pub institution: String,
    /// Made with the sandbox key (test data).
    pub sandbox: bool,
    pub accounts: Vec<FeedAccountView>,
    /// When a new live bank starts reading; none once started.
    pub starts_at_ns: Option<u64>,
    pub last_read_ns: Option<u64>,
    pub last_error: Option<String>,
}

impl From<bos_core::plaid::Item> for PlaidBankView {
    fn from(i: bos_core::plaid::Item) -> Self {
        Self {
            accounts: i
                .accounts
                .into_iter()
                .map(|a| FeedAccountView::plaid(i.institution.clone(), a))
                .collect(),
            item_id: i.item_id,
            institution: i.institution,
            sandbox: i.sandbox,
            starts_at_ns: i.starts_at_ns,
            last_read_ns: i.last_read_ns,
            last_error: i.last_error,
        }
    }
}

impl LinkBankFeed {
    pub fn account(&self) -> Result<i64, ApiError> {
        id(self.bank_account_id)
    }

    pub fn provider(&self) -> Result<bos_core::feeds::Provider, ApiError> {
        provider_of(self.provider.as_deref())
    }
}

// ---- bank matching and rules (#89) ----

/// What a bank line can match.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum BankMatchTarget {
    Bill(u64),
    Invoice(u64),
    /// A location's card deposit for a business day (YYYY-MM-DD).
    SalesDeposit {
        unit_id: u64,
        day: String,
    },
    Journal(u64),
    /// A location's cash deposit bag (cash drawers, #92).
    CashBag(u64),
}

impl From<bos_core::matching::Target> for BankMatchTarget {
    fn from(t: bos_core::matching::Target) -> Self {
        use bos_core::matching::Target as T;
        match t {
            T::Bill(i) => Self::Bill(i as u64),
            T::Invoice(i) => Self::Invoice(i as u64),
            T::SalesDeposit { unit_id, day } => Self::SalesDeposit {
                unit_id: unit_id as u64,
                day,
            },
            T::Journal(i) => Self::Journal(i as u64),
            T::CashBag(i) => Self::CashBag(i as u64),
        }
    }
}

impl BankMatchTarget {
    pub fn to_core(&self) -> Result<bos_core::matching::Target, ApiError> {
        use bos_core::matching::Target as T;
        Ok(match self {
            Self::Bill(i) => T::Bill(id(*i)?),
            Self::Invoice(i) => T::Invoice(id(*i)?),
            Self::SalesDeposit { unit_id, day } => T::SalesDeposit {
                unit_id: id(*unit_id)?,
                day: day.clone(),
            },
            Self::Journal(i) => T::Journal(id(*i)?),
            Self::CashBag(i) => T::CashBag(id(*i)?),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankCandidateView {
    pub target: BankMatchTarget,
    pub label: String,
    pub date: String,
    pub open_cents: i64,
}

impl From<bos_core::matching::Candidate> for BankCandidateView {
    fn from(c: bos_core::matching::Candidate) -> Self {
        Self {
            target: c.target.into(),
            label: c.label,
            date: c.date,
            open_cents: c.open_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankMatchPart {
    pub target: BankMatchTarget,
    pub amount_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankMatchView {
    /// `bill`, `invoice`, `sales_deposit`, `journal` or `category`.
    pub kind: String,
    pub ref_id: u64,
    pub ref_day: Option<String>,
    pub amount_cents: i64,
    pub journal_id: Option<u64>,
    pub rule_id: Option<u64>,
    pub label: String,
}

impl From<bos_core::matching::Match> for BankMatchView {
    fn from(m: bos_core::matching::Match) -> Self {
        Self {
            kind: m.kind,
            ref_id: m.ref_id as u64,
            ref_day: m.ref_day,
            amount_cents: m.amount_cents,
            journal_id: m.journal_id.map(|j| j as u64),
            rule_id: m.rule_id.map(|r| r as u64),
            label: m.label,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankLineDetailView {
    pub line: BankLineView,
    pub matches: Vec<BankMatchView>,
    /// Exact-amount candidates, closest date first.
    pub suggestions: Vec<BankCandidateView>,
    /// Open bills or invoices in the line's direction, for a split.
    pub open: Vec<BankCandidateView>,
    /// Close matches with a difference to book, and card days that add up (#639).
    pub close: Vec<BankCloseView>,
}

/// A close match (#639): its parts, the difference (positive: a cost such as a
/// card fee) and where the difference goes.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankCloseView {
    pub label: String,
    pub date: String,
    pub parts: Vec<BankMatchPart>,
    pub difference_cents: i64,
    pub account_id: Option<u64>,
    pub unit_id: Option<u64>,
    pub processor: Option<String>,
    pub rule_id: Option<u64>,
}

impl From<bos_core::matching::Close> for BankCloseView {
    fn from(c: bos_core::matching::Close) -> Self {
        Self {
            label: c.label,
            date: c.date,
            parts: c
                .parts
                .into_iter()
                .map(|p| BankMatchPart {
                    target: p.target.into(),
                    amount_cents: p.amount_cents,
                })
                .collect(),
            difference_cents: c.difference_cents,
            account_id: c.account_id.map(|a| a as u64),
            unit_id: c.unit_id.map(|u| u as u64),
            processor: c.processor,
            rule_id: c.rule_id.map(|r| r as u64),
        }
    }
}

/// Where a close match's difference goes (#639).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankDifference {
    pub account_id: u64,
    pub unit_id: Option<u64>,
    pub cents: i64,
}

impl From<bos_core::matching::Detail> for BankLineDetailView {
    fn from(d: bos_core::matching::Detail) -> Self {
        Self {
            line: d.line.into(),
            matches: d.matches.into_iter().map(Into::into).collect(),
            suggestions: d.suggestions.into_iter().map(Into::into).collect(),
            open: d.open.into_iter().map(Into::into).collect(),
            close: d.close.into_iter().map(Into::into).collect(),
        }
    }
}

/// Why the inbox thinks a line is what it says (#638).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum BankGuessReason {
    Bill,
    Invoice,
    CardDeposit,
    CashBag,
    Check,
    Journal,
    History { lines: u32 },
    Close { difference_cents: i64 },
    Several { candidates: u32 },
    Nothing,
}

/// The inbox's best guess for one new line (#638, board 121).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankGuessView {
    pub line_id: u64,
    pub reason: BankGuessReason,
    pub label: String,
    pub date: Option<String>,
    /// One exact candidate: what Confirm matches; Confirm sure matches takes it.
    pub sure: bool,
    pub target: Option<BankMatchTarget>,
    /// A guess from lines filed the same way: where Confirm files it.
    pub account_id: Option<u64>,
    pub unit_id: Option<u64>,
    /// A close match (#639): Confirm with fee matches these parts and books the difference.
    pub close: Option<BankCloseView>,
}

impl From<bos_core::inbox::Guess> for BankGuessView {
    fn from(g: bos_core::inbox::Guess) -> Self {
        use bos_core::inbox::Reason as R;
        Self {
            line_id: g.line_id as u64,
            sure: g.reason.is_sure(),
            reason: match g.reason {
                R::Bill => BankGuessReason::Bill,
                R::Invoice => BankGuessReason::Invoice,
                R::CardDeposit => BankGuessReason::CardDeposit,
                R::CashBag => BankGuessReason::CashBag,
                R::Check => BankGuessReason::Check,
                R::Journal => BankGuessReason::Journal,
                R::History { lines } => BankGuessReason::History { lines },
                R::Close { difference_cents } => BankGuessReason::Close { difference_cents },
                R::Several { candidates } => BankGuessReason::Several { candidates },
                R::Nothing => BankGuessReason::Nothing,
            },
            label: g.label,
            date: g.date,
            target: g.target.map(Into::into),
            account_id: g.account_id.map(|a| a as u64),
            unit_id: g.unit_id.map(|u| u as u64),
            close: g.close.map(Into::into),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankLeftView {
    pub line_id: u64,
    pub why: String,
}

/// What Confirm sure matches did.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankSureView {
    pub matched: Vec<u64>,
    pub left: Vec<BankLeftView>,
}

impl From<bos_core::inbox::SureOutcome> for BankSureView {
    fn from(o: bos_core::inbox::SureOutcome) -> Self {
        Self {
            matched: o.matched.into_iter().map(|i| i as u64).collect(),
            left: o
                .left
                .into_iter()
                .map(|(i, why)| BankLeftView {
                    line_id: i as u64,
                    why,
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankAutoFiledView {
    pub line: BankLineView,
    pub label: String,
    pub rule_id: Option<u64>,
    pub rule: Option<String>,
    pub at_ns: u64,
}

/// Lines the system filed by itself (rules), newest first, and this week's count.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankDoneView {
    pub lines: Vec<BankAutoFiledView>,
    pub this_week: u32,
}

impl From<bos_core::inbox::DoneByItself> for BankDoneView {
    fn from(d: bos_core::inbox::DoneByItself) -> Self {
        Self {
            lines: d
                .lines
                .into_iter()
                .map(|a| BankAutoFiledView {
                    line: a.line.into(),
                    label: a.label,
                    rule_id: a.rule.as_ref().map(|r| r.0 as u64),
                    rule: a.rule.map(|r| r.1),
                    at_ns: a.at_ns,
                })
                .collect(),
            this_week: d.this_week,
        }
    }
}

/// Record money in plain words (#640, boards 123 and 124).
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordMoneyKind {
    MoneyOut,
    MoneyIn,
    Move,
}

/// Where the money came from (money out) or went (money in).
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordMoneyVia {
    Bank(u64),
    /// A petty cash fund (money out, with a receipt).
    PettyCash(u64),
    /// The person's own pocket: the company owes it back.
    Pocket,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RecordMoneyInput {
    pub legal_entity_id: u64,
    pub kind: RecordMoneyKind,
    /// YYYY-MM-DD.
    pub date: String,
    pub amount_cents: u64,
    pub payee: String,
    pub via: RecordMoneyVia,
    /// What it was for: an account of the company's chart.
    pub account_id: Option<u64>,
    /// For a move: the bank account the money went to.
    pub to_bank_account_id: Option<u64>,
    pub unit_id: u64,
    pub note: String,
    pub receipt_file_id: Option<u64>,
}

impl RecordMoneyInput {
    pub fn to_core(&self) -> Result<bos_core::record_money::Input, ApiError> {
        use bos_core::record_money::{Kind, Via};
        Ok(bos_core::record_money::Input {
            legal_entity_id: id(self.legal_entity_id)?,
            kind: match self.kind {
                RecordMoneyKind::MoneyOut => Kind::MoneyOut,
                RecordMoneyKind::MoneyIn => Kind::MoneyIn,
                RecordMoneyKind::Move => Kind::Move,
            },
            date: self.date.clone(),
            amount_cents: i64::try_from(self.amount_cents)
                .map_err(|_| ApiError::Invalid("amount too large".into()))?,
            payee: self.payee.clone(),
            via: match self.via {
                RecordMoneyVia::Bank(b) => Via::Bank(id(b)?),
                RecordMoneyVia::PettyCash(f) => Via::PettyCash(id(f)?),
                RecordMoneyVia::Pocket => Via::Pocket,
            },
            account_id: self.account_id.map(id).transpose()?,
            to_bank_account_id: self.to_bank_account_id.map(id).transpose()?,
            unit_id: id(self.unit_id)?,
            note: self.note.clone(),
            receipt_file_id: self.receipt_file_id.map(id).transpose()?,
        })
    }
}

/// One line of "What it records". Positive is a debit.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RecordMoneyLine {
    pub account_id: u64,
    pub label: String,
    pub cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RecordedMoney {
    pub journal_id: Option<u64>,
    pub petty_cash_entry_id: Option<u64>,
    /// Posted now; false: waits for a second person (decision 0083).
    pub posted: bool,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankRuleDirection {
    In,
    Out,
    Any,
}

/// A rule: lines whose description contains the text are filed to the account.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankRuleView {
    pub id: Option<u64>,
    pub legal_entity_id: u64,
    /// None: every bank account of the company.
    pub bank_account_id: Option<u64>,
    pub contains: String,
    pub direction: BankRuleDirection,
    pub account_id: u64,
    /// None: the bank account's location on the line's date.
    pub unit_id: Option<u64>,
    pub archived: bool,
    pub lines_matched: u64,
    /// Someone other than its last editor approved it, so it also files lines
    /// from imported files (#211). Ignored when saving.
    pub approved: Option<bool>,
    /// Only books the difference of a close match (#639); never files a line.
    pub for_difference: Option<bool>,
}

impl From<bos_core::matching::Rule> for BankRuleView {
    fn from(r: bos_core::matching::Rule) -> Self {
        use bos_core::matching::Direction as D;
        Self {
            id: r.id.map(|i| i as u64),
            legal_entity_id: r.legal_entity_id as u64,
            bank_account_id: r.bank_account_id.map(|i| i as u64),
            contains: r.contains,
            direction: match r.direction {
                D::In => BankRuleDirection::In,
                D::Out => BankRuleDirection::Out,
                D::Any => BankRuleDirection::Any,
            },
            account_id: r.account_id as u64,
            unit_id: r.unit_id.map(|i| i as u64),
            archived: r.archived,
            lines_matched: r.lines_matched,
            approved: Some(r.approved),
            for_difference: Some(r.for_difference),
        }
    }
}

impl BankRuleView {
    pub fn to_core(&self) -> Result<bos_core::matching::Rule, ApiError> {
        use bos_core::matching::Direction as D;
        Ok(bos_core::matching::Rule {
            id: self.id.map(id).transpose()?,
            legal_entity_id: id(self.legal_entity_id)?,
            bank_account_id: self.bank_account_id.map(id).transpose()?,
            contains: self.contains.clone(),
            direction: match self.direction {
                BankRuleDirection::In => D::In,
                BankRuleDirection::Out => D::Out,
                BankRuleDirection::Any => D::Any,
            },
            account_id: id(self.account_id)?,
            unit_id: self.unit_id.map(id).transpose()?,
            archived: self.archived,
            lines_matched: 0,
            approved: false,
            for_difference: self.for_difference.unwrap_or(false),
        })
    }
}

/// A bank account's month against its statement (#89).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankReconciliationView {
    pub bank_account_id: u64,
    /// YYYY-MM.
    pub month: String,
    pub book_end_cents: i64,
    pub lines_to_review: u32,
    pub statement_end_cents: Option<i64>,
    pub statement_file_id: Option<u64>,
    pub prepared_by: Option<String>,
    pub signed_off_by: Option<String>,
    /// Book entries not on the statement yet (#641). The books for cleared
    /// items are `book_end_cents` less this.
    pub outstanding_cents: Option<i64>,
}

/// A book entry on the bank account, for the reconcile tick list (#641).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankReconcileItemView {
    pub journal_id: u64,
    pub date: String,
    pub label: String,
    pub amount_cents: i64,
    /// Matched to a bank line: it ticks itself.
    pub by_line: bool,
    pub ticked: bool,
    pub check_number: Option<u64>,
}

/// Why a month's difference isn't $0.00 (#641).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum BankReconcileReason {
    NotInBooks {
        line_id: u64,
        date: String,
        description: String,
        amount_cents: i64,
    },
    AmountDiffers {
        line_id: u64,
        journal_id: u64,
        date: String,
        line_cents: i64,
        book_cents: i64,
    },
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankReconcileChangeView {
    pub journal_id: u64,
    pub date: String,
    pub label: String,
    pub amount_cents: i64,
    pub who: String,
    pub at_ns: u64,
}

/// The reconcile screen for a month (#641, board 125).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankReconcileWorkView {
    pub month: BankReconciliationView,
    pub items: Vec<BankReconcileItemView>,
    pub reasons: Vec<BankReconcileReason>,
    /// The month before (YYYY-MM), when it was signed off.
    pub previous: Option<String>,
    pub changes: Vec<BankReconcileChangeView>,
}

impl From<bos_core::reconcile::Workbench> for BankReconcileWorkView {
    fn from(w: bos_core::reconcile::Workbench) -> Self {
        use bos_core::reconcile::Reason as R;
        Self {
            month: w.month.into(),
            items: w
                .items
                .into_iter()
                .map(|i| BankReconcileItemView {
                    journal_id: i.journal_id as u64,
                    date: i.date,
                    label: i.label,
                    amount_cents: i.amount_cents,
                    by_line: i.by_line,
                    ticked: i.ticked,
                    check_number: i.check_number.map(|n| n as u64),
                })
                .collect(),
            reasons: w
                .reasons
                .into_iter()
                .map(|r| match r {
                    R::NotInBooks {
                        line_id,
                        date,
                        description,
                        amount_cents,
                    } => BankReconcileReason::NotInBooks {
                        line_id: line_id as u64,
                        date,
                        description,
                        amount_cents,
                    },
                    R::AmountDiffers {
                        line_id,
                        journal_id,
                        date,
                        line_cents,
                        book_cents,
                    } => BankReconcileReason::AmountDiffers {
                        line_id: line_id as u64,
                        journal_id: journal_id as u64,
                        date,
                        line_cents,
                        book_cents,
                    },
                })
                .collect(),
            previous: w.previous.map(|p| format!("{:04}-{:02}", p / 100, p % 100)),
            changes: w
                .changes
                .into_iter()
                .map(|c| BankReconcileChangeView {
                    journal_id: c.journal_id as u64,
                    date: c.date,
                    label: c.label,
                    amount_cents: c.amount_cents,
                    who: c.who,
                    at_ns: c.at_ns,
                })
                .collect(),
        }
    }
}

impl From<bos_core::reconcile::Month> for BankReconciliationView {
    fn from(m: bos_core::reconcile::Month) -> Self {
        Self {
            bank_account_id: m.bank_account_id as u64,
            month: format!("{:04}-{:02}", m.period / 100, m.period % 100),
            book_end_cents: m.book_end_cents,
            lines_to_review: m.lines_to_review,
            statement_end_cents: m.statement_end_cents,
            statement_file_id: m.statement_file_id.map(|f| f as u64),
            prepared_by: m.prepared_by,
            signed_off_by: m.signed_off_by,
            outstanding_cents: Some(m.outstanding_cents),
        }
    }
}

/// What a check pays (#302): a bill, or an expense account for a unit.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum CheckPays {
    Bill(u64),
    Account { account_id: u64, unit_id: u64 },
}

impl From<bos_core::checks::Pays> for CheckPays {
    fn from(p: bos_core::checks::Pays) -> Self {
        match p {
            bos_core::checks::Pays::Bill(b) => Self::Bill(b as u64),
            bos_core::checks::Pays::Account {
                account_id,
                unit_id,
            } => Self::Account {
                account_id: account_id as u64,
                unit_id: unit_id as u64,
            },
        }
    }
}

/// A paper check to record. `payee` may be empty when it pays a bill.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewBankCheck {
    pub bank_account_id: u64,
    pub number: u64,
    pub issued_on: String,
    pub payee: String,
    pub amount_cents: u64,
    pub memo: String,
    pub pays: CheckPays,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankCheckStatus {
    Outstanding,
    Cleared,
    Voided,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankCheckView {
    pub id: u64,
    pub bank_account_id: u64,
    pub number: u64,
    pub issued_on: String,
    pub payee: String,
    pub amount_cents: u64,
    pub memo: String,
    pub pays: CheckPays,
    pub journal_id: u64,
    pub status: BankCheckStatus,
    pub cleared_by_line: Option<u64>,
    pub voided_on: Option<String>,
    pub stale: bool,
}

impl From<bos_core::checks::Check> for BankCheckView {
    fn from(c: bos_core::checks::Check) -> Self {
        use bos_core::checks::CheckStatus as S;
        Self {
            id: c.id as u64,
            bank_account_id: c.bank_account_id as u64,
            number: c.number as u64,
            issued_on: c.issued_on,
            payee: c.payee,
            amount_cents: c.amount_cents as u64,
            memo: c.memo,
            pays: c.pays.into(),
            journal_id: c.journal_id as u64,
            status: match c.status {
                S::Outstanding => BankCheckStatus::Outstanding,
                S::Cleared => BankCheckStatus::Cleared,
                S::Voided => BankCheckStatus::Voided,
            },
            cleared_by_line: c.cleared_by_line.map(|l| l as u64),
            voided_on: c.voided_on,
            stale: c.stale,
        }
    }
}

impl NewBankCheck {
    pub fn into_core(self) -> Result<bos_core::checks::CheckInput, ApiError> {
        let big =
            |v: u64| i64::try_from(v).map_err(|_| ApiError::Invalid("number too large".into()));
        Ok(bos_core::checks::CheckInput {
            bank_account_id: id(self.bank_account_id)?,
            number: big(self.number)?,
            issued_on: self.issued_on,
            payee: self.payee,
            amount_cents: big(self.amount_cents)?,
            memo: self.memo,
            pays: match self.pays {
                CheckPays::Bill(b) => bos_core::checks::Pays::Bill(id(b)?),
                CheckPays::Account {
                    account_id,
                    unit_id,
                } => bos_core::checks::Pays::Account {
                    account_id: id(account_id)?,
                    unit_id: id(unit_id)?,
                },
            },
        })
    }
}

/// A rule Business OS offers because lines were filed the same way (#303).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BankRuleSuggestionView {
    pub legal_entity_id: u64,
    pub contains: String,
    pub direction: BankRuleDirection,
    pub account_id: u64,
    pub unit_id: u64,
    /// Lines filed this way in the last 90 days.
    pub lines: u32,
    pub last_on: String,
}

impl From<bos_core::rule_suggestions::Suggestion> for BankRuleSuggestionView {
    fn from(s: bos_core::rule_suggestions::Suggestion) -> Self {
        use bos_core::matching::Direction as D;
        Self {
            legal_entity_id: s.legal_entity_id as u64,
            contains: s.contains,
            direction: match s.direction {
                D::In => BankRuleDirection::In,
                D::Out => BankRuleDirection::Out,
                D::Any => BankRuleDirection::Any,
            },
            account_id: s.account_id as u64,
            unit_id: s.unit_id as u64,
            lines: s.lines,
            last_on: s.last_on,
        }
    }
}

impl BankRuleSuggestionView {
    pub fn to_core(&self) -> Result<bos_core::rule_suggestions::Suggestion, ApiError> {
        use bos_core::matching::Direction as D;
        Ok(bos_core::rule_suggestions::Suggestion {
            legal_entity_id: id(self.legal_entity_id)?,
            contains: self.contains.clone(),
            direction: match self.direction {
                BankRuleDirection::In => D::In,
                BankRuleDirection::Out => D::Out,
                BankRuleDirection::Any => D::Any,
            },
            account_id: id(self.account_id)?,
            unit_id: id(self.unit_id)?,
            lines: self.lines,
            last_on: self.last_on.clone(),
        })
    }
}
