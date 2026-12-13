//! Square's API, read-only (#90; decision 0014): the request bodies and headers
//! for searching orders and listing locations, and parsing their replies into
//! the few fields Business OS keeps. No ICP code; the canister makes the call.
//!
//! One Orders search covers up to 10 Square locations, newest changes last, so
//! one replicated call every 15 minutes reads every connected location.

use crate::localtime;
use serde::{Deserialize, Serialize};

pub const LIVE_URL: &str = "https://connect.squareup.com";
pub const SANDBOX_URL: &str = "https://connect.squareupsandbox.com";
/// The API version these requests and parsers are written against.
pub const VERSION: &str = "2025-10-16";
/// Orders per page: a page stays well under the 256 KB reply cap.
pub const PAGE_LIMIT: u32 = 25;
/// Square accepts up to 10 locations per search.
pub const MAX_LOCATIONS: usize = 10;
/// How far back the first sync reads.
pub const FIRST_SYNC_DAYS: i64 = 7;

/// How a sale was paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TenderKind {
    Card,
    Cash,
    /// Gift cards and other prepaid or outside tenders.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tender {
    pub id: String,
    pub kind: TenderKind,
    /// Includes the tip.
    pub amount_cents: i64,
    pub fee_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// The catalog item id, or the lowercased name for custom amounts.
    pub item_key: String,
    pub name: String,
    /// The line's sale after discounts, before tax.
    pub net_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refund {
    pub tender_id: String,
    pub amount_cents: i64,
    pub created_at_ns: u64,
}

/// A completed order, as Business OS keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub id: String,
    pub location_id: String,
    pub closed_at_ns: u64,
    pub updated_at: String,
    pub customer_id: Option<String>,
    pub tax_cents: i64,
    pub tip_cents: i64,
    pub lines: Vec<Line>,
    pub tenders: Vec<Tender>,
    /// Completed refunds only.
    pub refunds: Vec<Refund>,
}

pub fn base_url(sandbox: bool) -> &'static str {
    if sandbox {
        SANDBOX_URL
    } else {
        LIVE_URL
    }
}

/// Headers for every call. Never log them: they hold the token.
pub fn headers(token: &str) -> Vec<(String, String)> {
    vec![
        ("authorization".into(), format!("Bearer {token}")),
        ("content-type".into(), "application/json".into()),
        ("square-version".into(), VERSION.into()),
    ]
}

/// Where a sync is: changes since `start_at`, and Square's page cursor within them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub start_at: String,
    pub page: Option<String>,
}

impl Cursor {
    pub fn decode(saved: Option<&str>, now_ns: u64) -> Cursor {
        match saved.and_then(|s| s.split_once('|')) {
            Some((start, page)) if !start.is_empty() => Cursor {
                start_at: start.into(),
                page: (!page.is_empty()).then(|| page.to_string()),
            },
            _ => Cursor {
                start_at: localtime::to_rfc3339(
                    now_ns.saturating_sub(FIRST_SYNC_DAYS as u64 * 86_400 * 1_000_000_000),
                ),
                page: None,
            },
        }
    }

    pub fn encode(&self) -> String {
        format!("{}|{}", self.start_at, self.page.as_deref().unwrap_or(""))
    }

    /// Where the next run starts: Square's next page, or, at the end of the
    /// pages, a new search from the newest change seen (that order is read again
    /// and skipped as unchanged). `None` when nothing moved.
    pub fn next(&self, orders: &[Order], square_cursor: Option<String>) -> Option<String> {
        if let Some(page) = square_cursor {
            return Some(
                Cursor {
                    start_at: self.start_at.clone(),
                    page: Some(page),
                }
                .encode(),
            );
        }
        let newest = orders
            .iter()
            .map(|o| o.updated_at.as_str())
            .filter(|u| localtime::parse_rfc3339(u).is_some())
            .max_by_key(|u| localtime::parse_rfc3339(u));
        match newest {
            Some(n) if n != self.start_at || self.page.is_some() => Some(
                Cursor {
                    start_at: n.into(),
                    page: None,
                }
                .encode(),
            ),
            None if self.page.is_some() => Some(
                Cursor {
                    start_at: self.start_at.clone(),
                    page: None,
                }
                .encode(),
            ),
            _ => None,
        }
    }
}

/// The Orders search body: completed orders at these locations changed since
/// the cursor's start, oldest change first.
pub fn search_body(location_ids: &[String], c: &Cursor) -> Vec<u8> {
    let mut v = serde_json::json!({
        "location_ids": location_ids,
        "limit": PAGE_LIMIT,
        "return_entries": false,
        "query": {
            "filter": {
                "state_filter": { "states": ["COMPLETED"] },
                "date_time_filter": { "updated_at": { "start_at": c.start_at } }
            },
            "sort": { "sort_field": "UPDATED_AT", "sort_order": "ASC" }
        }
    });
    if let Some(p) = &c.page {
        v["cursor"] = serde_json::Value::String(p.clone());
    }
    serde_json::to_vec(&v).expect("a JSON value always serializes")
}

#[derive(Deserialize, Default)]
struct Money {
    #[serde(default)]
    amount: i64,
}

#[derive(Deserialize)]
struct RawLine {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    catalog_object_id: Option<String>,
    #[serde(default)]
    total_money: Money,
    #[serde(default)]
    total_tax_money: Money,
}

#[derive(Deserialize)]
struct RawTender {
    #[serde(default)]
    id: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    amount_money: Money,
    #[serde(default)]
    processing_fee_money: Money,
}

#[derive(Deserialize)]
struct RawRefund {
    #[serde(default)]
    tender_id: String,
    #[serde(default)]
    amount_money: Money,
    #[serde(default)]
    status: String,
    #[serde(default)]
    created_at: String,
}

#[derive(Deserialize)]
struct RawOrder {
    id: String,
    location_id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    closed_at: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    customer_id: Option<String>,
    #[serde(default)]
    total_tax_money: Money,
    #[serde(default)]
    total_tip_money: Money,
    #[serde(default)]
    line_items: Vec<RawLine>,
    #[serde(default)]
    tenders: Vec<RawTender>,
    #[serde(default)]
    refunds: Vec<RawRefund>,
}

#[derive(Deserialize)]
struct SearchReply {
    #[serde(default)]
    orders: Vec<RawOrder>,
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Deserialize, Default)]
struct ErrorItem {
    #[serde(default)]
    code: String,
    #[serde(default)]
    detail: String,
}

#[derive(Deserialize, Default)]
struct ErrorReply {
    #[serde(default)]
    errors: Vec<ErrorItem>,
}

/// A plain message for a failed call, for the status card.
pub fn error_text(status: u16, body: &[u8]) -> String {
    let e: ErrorReply = serde_json::from_slice(body).unwrap_or_default();
    let first = e.errors.first();
    match (status, first.map(|e| e.code.as_str())) {
        (401, _) | (_, Some("UNAUTHORIZED")) => {
            "Square did not accept the token. Paste a new access token in Integrations.".into()
        }
        (403, _) => {
            "The Square token is missing a permission: it needs ORDERS_READ, MERCHANT_PROFILE_READ and CUSTOMERS_READ.".into()
        }
        (429, _) => "Square asked us to slow down; the next run tries again.".into(),
        _ => format!(
            "Square answered {status}{}",
            first
                .map(|e| format!(": {}", e.detail.chars().take(120).collect::<String>()))
                .unwrap_or_default()
        ),
    }
}

fn tender_kind(t: &str) -> TenderKind {
    match t {
        "CARD" => TenderKind::Card,
        "CASH" => TenderKind::Cash,
        _ => TenderKind::Other,
    }
}

/// Parses an Orders search reply. Orders that aren't completed are left out.
pub fn parse_search(status: u16, body: &[u8]) -> Result<(Vec<Order>, Option<String>), String> {
    if status != 200 {
        return Err(error_text(status, body));
    }
    let r: SearchReply = serde_json::from_slice(body)
        .map_err(|_| "Square sent a reply Business OS couldn't read".to_string())?;
    let mut out = Vec::new();
    for o in r.orders {
        if o.state != "COMPLETED" {
            continue;
        }
        let closed = o
            .closed_at
            .as_deref()
            .or(o.created_at.as_deref())
            .and_then(localtime::parse_rfc3339)
            .ok_or_else(|| format!("order {} has no closing time", o.id))?;
        out.push(Order {
            id: o.id,
            location_id: o.location_id,
            closed_at_ns: closed,
            updated_at: o.updated_at,
            customer_id: o.customer_id.filter(|c| !c.is_empty()),
            tax_cents: o.total_tax_money.amount,
            tip_cents: o.total_tip_money.amount,
            lines: o
                .line_items
                .into_iter()
                .map(|l| {
                    let name = l.name.unwrap_or_else(|| "Custom amount".into());
                    Line {
                        item_key: l
                            .catalog_object_id
                            .filter(|c| !c.is_empty())
                            .unwrap_or_else(|| format!("name:{}", name.trim().to_lowercase())),
                        name: name.chars().take(120).collect(),
                        net_cents: l.total_money.amount - l.total_tax_money.amount,
                    }
                })
                .collect(),
            tenders: o
                .tenders
                .into_iter()
                .map(|t| Tender {
                    id: t.id,
                    kind: tender_kind(&t.kind),
                    amount_cents: t.amount_money.amount,
                    fee_cents: t.processing_fee_money.amount,
                })
                .collect(),
            refunds: o
                .refunds
                .into_iter()
                .filter(|r| r.status == "COMPLETED")
                .filter_map(|r| {
                    Some(Refund {
                        created_at_ns: localtime::parse_rfc3339(&r.created_at)?,
                        tender_id: r.tender_id,
                        amount_cents: r.amount_money.amount,
                    })
                })
                .collect(),
        });
    }
    Ok((out, r.cursor.filter(|c| !c.is_empty())))
}

/// A Square location, for the connection picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
struct RawLocation {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
}

#[derive(Deserialize)]
struct LocationsReply {
    #[serde(default)]
    locations: Vec<RawLocation>,
}

/// Parses a List locations reply (active locations only).
pub fn parse_locations(status: u16, body: &[u8]) -> Result<Vec<Location>, String> {
    if status != 200 {
        return Err(error_text(status, body));
    }
    let r: LocationsReply = serde_json::from_slice(body)
        .map_err(|_| "Square sent a reply Business OS couldn't read".to_string())?;
    Ok(r.locations
        .into_iter()
        .filter(|l| l.status.is_empty() || l.status == "ACTIVE")
        .map(|l| Location {
            id: l.id,
            name: l.name.chars().take(120).collect(),
        })
        .collect())
}

/// Most customers one Bulk retrieve call asks for (Square's limit is 100).
pub const CUSTOMERS_PER_CALL: usize = 100;

/// The Bulk retrieve customers body.
pub fn customers_body(ids: &[String]) -> Vec<u8> {
    serde_json::json!({ "customer_ids": ids })
        .to_string()
        .into_bytes()
}

#[derive(Deserialize, Default)]
struct RawCustomer {
    id: String,
    #[serde(default)]
    given_name: Option<String>,
    #[serde(default)]
    family_name: Option<String>,
    #[serde(default)]
    email_address: Option<String>,
    #[serde(default)]
    phone_number: Option<String>,
}

#[derive(Deserialize, Default)]
struct CustomerResponse {
    #[serde(default)]
    customer: Option<RawCustomer>,
}

#[derive(Deserialize)]
struct CustomersReply {
    #[serde(default)]
    responses: std::collections::BTreeMap<String, CustomerResponse>,
}

/// Parses a Bulk retrieve customers reply. Ids Square no longer has (deleted
/// customers) come back with no customer and are left out.
pub fn parse_customers(
    status: u16,
    body: &[u8],
) -> Result<Vec<crate::customers::PosCustomer>, String> {
    if status != 200 {
        return Err(error_text(status, body));
    }
    let r: CustomersReply = serde_json::from_slice(body)
        .map_err(|_| "Square sent a reply Business OS couldn't read".to_string())?;
    Ok(r.responses
        .into_values()
        .filter_map(|c| c.customer)
        .map(|c| crate::customers::PosCustomer {
            customer_ref: c.id,
            given_name: c.given_name.unwrap_or_default(),
            family_name: c.family_name.unwrap_or_default(),
            phone: c.phone_number,
            email: c.email_address,
        })
        .collect())
}

#[cfg(test)]
pub(crate) mod fixtures {
    /// A Square sandbox-shaped search reply: a card sale with a tip and a fee,
    /// a cash sale, a refunded sale, and an open order that is skipped.
    pub const SEARCH: &str = r#"{
      "orders": [
        {"id": "ORD-1", "location_id": "SQ-L1", "state": "COMPLETED",
         "created_at": "2026-05-01T22:00:00Z", "closed_at": "2026-05-01T22:05:00Z",
         "updated_at": "2026-05-01T22:05:00Z", "customer_id": "CUST-1",
         "total_money": {"amount": 11800, "currency": "USD"},
         "total_tax_money": {"amount": 800}, "total_tip_money": {"amount": 1000},
         "line_items": [
           {"name": "Haircut", "catalog_object_id": "ITEM-CUT", "total_money": {"amount": 6480}, "total_tax_money": {"amount": 480}},
           {"name": "Color", "catalog_object_id": "ITEM-COLOR", "total_money": {"amount": 4320}, "total_tax_money": {"amount": 320}}
         ],
         "tenders": [{"id": "T1", "type": "CARD", "amount_money": {"amount": 11800}, "processing_fee_money": {"amount": 330}}]},
        {"id": "ORD-2", "location_id": "SQ-L1", "state": "COMPLETED",
         "closed_at": "2026-05-02T02:30:00Z", "updated_at": "2026-05-02T02:30:00Z",
         "total_money": {"amount": 5400}, "total_tax_money": {"amount": 400}, "total_tip_money": {"amount": 0},
         "line_items": [{"name": "Trim", "total_money": {"amount": 5400}, "total_tax_money": {"amount": 400}}],
         "tenders": [{"id": "T2", "type": "CASH", "amount_money": {"amount": 5400}}]},
        {"id": "ORD-3", "location_id": "SQ-L1", "state": "COMPLETED",
         "closed_at": "2026-05-01T18:00:00Z", "updated_at": "2026-05-03T15:00:00Z",
         "total_money": {"amount": 2160}, "total_tax_money": {"amount": 160}, "total_tip_money": {"amount": 0},
         "line_items": [{"name": "Shampoo", "catalog_object_id": "ITEM-SHAMPOO", "total_money": {"amount": 2160}, "total_tax_money": {"amount": 160}}],
         "tenders": [{"id": "T3", "type": "CARD", "amount_money": {"amount": 2160}, "processing_fee_money": {"amount": 70}}],
         "refunds": [{"id": "R1", "tender_id": "T3", "amount_money": {"amount": 2160}, "status": "COMPLETED", "created_at": "2026-05-03T15:00:00Z"},
                     {"id": "R2", "tender_id": "T3", "amount_money": {"amount": 99}, "status": "REJECTED", "created_at": "2026-05-03T15:00:00Z"}]},
        {"id": "ORD-4", "location_id": "SQ-L1", "state": "OPEN", "updated_at": "2026-05-03T16:00:00Z"}
      ],
      "cursor": "PAGE-2"
    }"#;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_orders_tenders_fees_and_completed_refunds() {
        let (orders, cursor) = parse_search(200, fixtures::SEARCH.as_bytes()).unwrap();
        assert_eq!(cursor.as_deref(), Some("PAGE-2"));
        assert_eq!(orders.len(), 3, "the open order is skipped");
        let o = &orders[0];
        assert_eq!((o.tax_cents, o.tip_cents), (800, 1000));
        assert_eq!(o.lines[0].net_cents, 6000);
        assert_eq!(o.lines[0].item_key, "ITEM-CUT");
        assert_eq!(o.tenders[0].kind, TenderKind::Card);
        assert_eq!(o.tenders[0].fee_cents, 330);
        assert_eq!(orders[1].lines[0].item_key, "name:trim");
        assert_eq!(orders[1].tenders[0].kind, TenderKind::Cash);
        assert_eq!(orders[2].refunds.len(), 1, "rejected refunds are left out");
    }

    #[test]
    fn errors_are_plain() {
        assert!(error_text(401, b"{}").contains("did not accept the token"));
        let e = parse_search(
            400,
            br#"{"errors":[{"code":"BAD_REQUEST","detail":"bad cursor"}]}"#,
        );
        assert_eq!(e.unwrap_err(), "Square answered 400: bad cursor");
        assert!(parse_search(200, b"not json").is_err());
    }

    #[test]
    fn the_cursor_pages_then_moves_its_start_to_the_newest_change() {
        let now = localtime::parse_rfc3339("2026-05-10T00:00:00Z").unwrap();
        let first = Cursor::decode(None, now);
        assert_eq!(first.start_at, "2026-05-03T00:00:00Z");
        let (orders, page) = parse_search(200, fixtures::SEARCH.as_bytes()).unwrap();
        let next = first.next(&orders, page).unwrap();
        assert_eq!(next, "2026-05-03T00:00:00Z|PAGE-2");
        let paging = Cursor::decode(Some(&next), now);
        let end = paging.next(&orders, None).unwrap();
        assert_eq!(end, "2026-05-03T15:00:00Z|");
        let caught_up = Cursor::decode(Some(&end), now);
        assert_eq!(caught_up.next(&[], None), None, "nothing new");
        let body: serde_json::Value =
            serde_json::from_slice(&search_body(&["SQ-L1".into()], &paging)).unwrap();
        assert_eq!(body["cursor"], "PAGE-2");
        assert_eq!(
            body["query"]["filter"]["date_time_filter"]["updated_at"]["start_at"],
            "2026-05-03T00:00:00Z"
        );
    }

    #[test]
    fn locations_are_listed() {
        let l = parse_locations(
            200,
            br#"{"locations":[{"id":"A","name":"Downtown","status":"ACTIVE"},{"id":"B","name":"Old","status":"INACTIVE"}]}"#,
        )
        .unwrap();
        assert_eq!(
            l,
            vec![Location {
                id: "A".into(),
                name: "Downtown".into()
            }]
        );
    }
}

#[cfg(test)]
mod customer_tests {
    use super::*;

    #[test]
    fn customers_parse_and_missing_ones_are_left_out() {
        let body = br#"{"responses": {
            "C1": {"customer": {"id": "C1", "given_name": "Anna", "family_name": "Nguyen",
                    "email_address": "anna@example.com", "phone_number": "+13125550101"}},
            "C2": {"errors": [{"code": "NOT_FOUND", "detail": "gone"}]},
            "C3": {"customer": {"id": "C3"}}
        }}"#;
        let c = parse_customers(200, body).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].customer_ref, "C1");
        assert_eq!(c[0].phone.as_deref(), Some("+13125550101"));
        assert_eq!(c[1].given_name, "");
        assert!(parse_customers(403, b"{}")
            .unwrap_err()
            .contains("permission"));
        assert_eq!(
            String::from_utf8(customers_body(&["C1".into()])).unwrap(),
            r#"{"customer_ids":["C1"]}"#
        );
    }
}
