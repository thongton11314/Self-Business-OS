//! Candid types for frozen month-end versions, the CPA package and the sales
//! tax report (#98).

use crate::api::BasisKey;
use bos_core::report_versions as v;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportSheet {
    Pnl,
    PnlYtd,
    BalanceSheet,
    CashFlow,
}

impl From<v::Sheet> for ReportSheet {
    fn from(s: v::Sheet) -> Self {
        match s {
            v::Sheet::Pnl => ReportSheet::Pnl,
            v::Sheet::PnlYtd => ReportSheet::PnlYtd,
            v::Sheet::BalanceSheet => ReportSheet::BalanceSheet,
            v::Sheet::CashFlow => ReportSheet::CashFlow,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SalesTaxRow {
    /// Two-letter state from the location's address; "" when it has none.
    pub state: String,
    pub unit_id: u64,
    pub unit_name: String,
    pub sales_cents: i64,
    pub tax_cents: i64,
}

impl From<v::TaxRow> for SalesTaxRow {
    fn from(t: v::TaxRow) -> Self {
        SalesTaxRow {
            state: t.state,
            unit_id: t.unit_id as u64,
            unit_name: t.unit_name,
            sales_cents: t.sales_cents,
            tax_cents: t.tax_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReportVersionSummary {
    pub id: u64,
    pub legal_entity_id: u64,
    pub period: u32,
    pub version_no: u32,
    pub basis: BasisKey,
    pub signed_off_by: String,
    pub signed_off_at_ns: u64,
    pub content_sha256: Vec<u8>,
    pub superseded: bool,
}

impl From<v::VersionSummary> for ReportVersionSummary {
    fn from(s: v::VersionSummary) -> Self {
        ReportVersionSummary {
            id: s.id as u64,
            legal_entity_id: s.legal_entity_id as u64,
            period: s.period,
            version_no: s.version_no,
            basis: s.basis.into(),
            signed_off_by: s.signed_off_by,
            signed_off_at_ns: s.signed_off_at_ns,
            content_sha256: s.content_sha256,
            superseded: s.superseded,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReportVersionLine {
    pub sheet: ReportSheet,
    pub section: String,
    pub code: String,
    pub name: String,
    pub amount_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReportVersionTotal {
    pub sheet: ReportSheet,
    pub name: String,
    pub amount_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReportVersionView {
    pub summary: ReportVersionSummary,
    pub company_name: String,
    pub lines: Vec<ReportVersionLine>,
    pub totals: Vec<ReportVersionTotal>,
    pub tax: Vec<SalesTaxRow>,
}

impl From<v::Version> for ReportVersionView {
    fn from(x: v::Version) -> Self {
        ReportVersionView {
            summary: x.summary.into(),
            company_name: x.company_name,
            lines: x
                .lines
                .into_iter()
                .map(|l| ReportVersionLine {
                    sheet: l.sheet.into(),
                    section: l.section,
                    code: l.code,
                    name: l.name,
                    amount_cents: l.amount_cents,
                })
                .collect(),
            totals: x
                .totals
                .into_iter()
                .map(|t| ReportVersionTotal {
                    sheet: t.sheet.into(),
                    name: t.name,
                    amount_cents: t.amount_cents,
                })
                .collect(),
            tax: x.tax.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageFormat {
    Pdf,
    Xlsx,
}

impl From<PackageFormat> for v::Format {
    fn from(f: PackageFormat) -> Self {
        match f {
            PackageFormat::Pdf => v::Format::Pdf,
            PackageFormat::Xlsx => v::Format::Xlsx,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PackageChunk {
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub chunks: u32,
    pub sha256: Vec<u8>,
    pub bytes: Vec<u8>,
}

impl From<v::PackageChunk> for PackageChunk {
    fn from(p: v::PackageChunk) -> Self {
        PackageChunk {
            name: p.name,
            mime: p.mime,
            size: p.size,
            chunks: p.chunks,
            sha256: p.sha256,
            bytes: p.bytes,
        }
    }
}
