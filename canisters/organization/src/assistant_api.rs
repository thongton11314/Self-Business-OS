//! Ask Business OS (#105; decision 0015): the question loop over non-replicated
//! outcalls to Anthropic's Messages API, and the Candid types. The rules
//! (limits, redaction, tools, JSON) live in `bos_core::assistant`.

use crate::api::{ApiError, ApiResult, JournalLine, NewJournal};
use crate::invoices_api::{InvoiceDraft, InvoiceLineInput};
use crate::outcall::{self, Mode, Request};
use crate::scenarios_api::{LeverView, ScenarioOutcomeView};
use crate::{db, guard};
use bos_core::assistant as a;
use candid::CandidType;
use serde::Deserialize;

/// Replies are small (answers are short and thinking text isn't returned).
const MAX_REPLY_BYTES: u64 = 128 * 1024;
/// The reservation is sized for this round trip; most answers take a few seconds.
const EXPECTED_MS: u64 = 30_000;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskRequest {
    pub question: String,
    /// A what-if draft from an earlier answer that this question follows up
    /// (#332). Ask keeps no conversation, so the browser sends it back.
    pub follow_up: Option<ScenarioDraftView>,
    /// The app address of the screen the person asked from, such as
    /// `/bills?tab=bills&location=12` (#388, the Ask side panel).
    pub screen: Option<String>,
}

/// A what-if scenario Ask drafted (#332): not saved. The person saves it with
/// `save_scenario` or opens it in What-if.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScenarioDraftView {
    pub scope_id: u64,
    pub name: String,
    pub levers: Vec<LeverView>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskScenarioDraft {
    pub draft: ScenarioDraftView,
    pub outcome: ScenarioOutcomeView,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    pub token: String,
    pub value: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskLink {
    pub label: String,
    pub path: String,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskOutcome {
    Answered,
    /// Ask is off, unset, or over a limit; `answer` says why. Nothing was sent.
    Paused,
    /// Anthropic couldn't answer (busy, key refused, declined); `answer` says why.
    Failed,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskReply {
    pub outcome: AskOutcome,
    /// With placeholders such as [P1]; the browser puts `placeholders` back.
    pub answer: String,
    pub placeholders: Vec<Placeholder>,
    pub links: Vec<AskLink>,
    /// Drafts to open on the normal forms (#106). Nothing here is saved.
    pub drafts: Vec<AskDraft>,
    /// What-if drafts (#332), newest last. Nothing here is saved.
    pub scenarios: Vec<AskScenarioDraft>,
    /// The tools Ask ran, in order, for "How I worked this out" (#672).
    pub steps: Vec<AskStep>,
    /// Two or three questions the person might ask next (#672), with
    /// placeholders such as [P1] like `answer`.
    pub follow_ups: Vec<String>,
}

/// One tool Ask ran (#672): its name and the months asked for, never what it
/// returned. The browser words it.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskStep {
    pub tool: String,
    /// For financial_statement: pnl, balance_sheet or cash_flow.
    pub kind: Option<String>,
    /// YYYYMM.
    pub from_period: Option<u32>,
    pub to_period: Option<u32>,
    pub failed: bool,
}

impl From<a::Step> for AskStep {
    fn from(s: a::Step) -> Self {
        Self {
            tool: s.tool,
            kind: s.kind,
            from_period: s.from_period,
            to_period: s.to_period,
            failed: s.failed,
        }
    }
}

thread_local! {
    /// The steps of each caller's question being answered, for `ask_steps`
    /// while they wait (#672). In memory only: lost on upgrade, which only
    /// blanks the waiting steps. Newest question wins if one person asks twice.
    static STEPS: std::cell::RefCell<std::collections::BTreeMap<String, Vec<AskStep>>> =
        Default::default();
}

/// The caller's own question in progress: the tools run so far.
pub fn steps_of(actor: &str) -> Vec<AskStep> {
    STEPS.with(|s| s.borrow().get(actor).cloned().unwrap_or_default())
}

/// A draft the assistant prepared; the person checks it on the form and saves.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum AskDraft {
    Journal(NewJournal),
    Invoice(InvoiceDraftFor),
}

/// An invoice draft and the company its client belongs to.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvoiceDraftFor {
    pub company_id: u64,
    pub draft: InvoiceDraft,
}

impl AskDraft {
    /// The form drafts; what-if drafts travel in `AskReply::scenarios`.
    fn from_core(d: a::Draft) -> Option<Self> {
        let u = |v: i64| v.max(0) as u64;
        Some(match d {
            a::Draft::Scenario(_) => return None,
            a::Draft::Journal(j) => AskDraft::Journal(NewJournal {
                legal_entity_id: u(j.legal_entity_id),
                entry_date: j.entry_date,
                memo: j.memo,
                lines: j
                    .lines
                    .into_iter()
                    .map(|l| JournalLine {
                        account_id: u(l.account_id),
                        unit_id: u(l.unit_id),
                        debit_cents: u(l.debit_cents),
                        credit_cents: u(l.credit_cents),
                        memo: l.memo,
                        business_line_id: l.business_line_id.map(u),
                        program_id: l.program_id.map(u),
                    })
                    .collect(),
                submit: false,
            }),
            a::Draft::Invoice { company_id, draft } => AskDraft::Invoice(InvoiceDraftFor {
                company_id: u(company_id),
                draft: InvoiceDraft {
                    client_id: u(draft.client_id),
                    memo: draft.memo,
                    lines: draft
                        .lines
                        .into_iter()
                        .map(|l| InvoiceLineInput {
                            description: l.description,
                            quantity_milli: u(l.quantity_milli),
                            unit_price_cents: u(l.unit_price_cents),
                            account_id: l.account_id.map(u),
                        })
                        .collect(),
                },
            }),
        })
    }
}

/// A receipt photo or PDF for the claim form (#106), at most 1 MB.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReceiptRequest {
    /// The location the claim is for (its expense categories are offered).
    pub location_id: u64,
    /// image/jpeg, image/png, image/webp or application/pdf.
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// What was read off a receipt, to fill the claim form. Nothing is saved.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReceiptDraft {
    pub outcome: AskOutcome,
    /// Why, when the outcome isn't Answered.
    pub message: String,
    pub vendor: String,
    pub amount_cents: Option<u64>,
    /// YYYY-MM-DD.
    pub spent_on: Option<String>,
    /// One of the location's claim categories.
    pub account_id: Option<u64>,
    pub note: String,
}

impl ReceiptDraft {
    fn not_read(outcome: AskOutcome, message: impl Into<String>) -> Self {
        ReceiptDraft {
            outcome,
            message: message.into(),
            vendor: String::new(),
            amount_cents: None,
            spent_on: None,
            account_id: None,
            note: String::new(),
        }
    }
}

pub fn check_receipt(req: &ReceiptRequest) -> ApiResult<()> {
    a::check_receipt(&req.mime, &req.bytes).map_err(ApiError::from)
}

/// Reads a receipt in one call. The image can't have names taken out, so the
/// prompt asks for none back, and only the checked fields return.
pub async fn read_receipt(
    req: ReceiptRequest,
    begin: a::Begin,
    categories: Vec<bos_core::claims::Category>,
) -> ApiResult<ReceiptDraft> {
    let (model, key, today, slot) = match begin {
        a::Begin::Ready {
            model,
            key,
            today,
            slot,
            ..
        } => (model, key, today, Slot(slot)),
        a::Begin::Paused(why) => return Ok(ReceiptDraft::not_read(AskOutcome::Paused, why)),
    };
    let body = a::receipt_body(&model, &req.mime, &req.bytes, &categories, &today);
    // The file's tokens don't follow its size: count a fixed allowance for it.
    let text_len = body.len().saturating_sub(req.bytes.len() * 4 / 3);
    let tokens = text_len + a::RECEIPT_FILE_TOKENS as usize;
    if let Some(why) = hold("draft_claim_from_receipt", slot.0, &model, tokens)? {
        return Ok(ReceiptDraft::not_read(AskOutcome::Paused, why));
    }
    let resp = match outcall::send(&request(&key, body)).await {
        Ok((resp, _)) => resp,
        Err(_) => return Ok(ReceiptDraft::not_read(
            AskOutcome::Failed,
            "Anthropic couldn't be reached. Fill in the claim by hand or try again in a minute.",
        )),
    };
    let r = match a::parse_reply(resp.status, &resp.body) {
        Ok(r) => r,
        Err(why) => return Ok(ReceiptDraft::not_read(AskOutcome::Failed, why)),
    };
    guard::update("draft_claim_from_receipt", None, |c, ctx| {
        a::record_call(c, ctx, &model, &r.usage)
    })?;
    a::settle_call(slot.0);
    let f = a::parse_receipt(&r.text(), &categories);
    if r.stop_reason == "refusal" || f.unreadable {
        return Ok(ReceiptDraft::not_read(
            AskOutcome::Failed,
            "This couldn't be read as a receipt. Fill in the claim by hand.",
        ));
    }
    let u = |v: i64| v.max(0) as u64;
    Ok(ReceiptDraft {
        outcome: AskOutcome::Answered,
        message: String::new(),
        vendor: f.vendor,
        amount_cents: f.amount_cents.map(u),
        spent_on: f.spent_on,
        account_id: f.account_id.map(u),
        note: f.note,
    })
}

/// Frees the question's place in the spend holds however the answer ends (#201).
struct Slot(u64);

impl Drop for Slot {
    fn drop(&mut self) {
        a::finish_question(self.0);
    }
}

/// Holds the worst case of one model call against the monthly cap; `Some(why)` when it can't go.
fn hold(method: &str, slot: u64, model: &str, input_tokens: usize) -> ApiResult<Option<String>> {
    guard::update(method, None, |c, ctx| {
        a::hold_call(c, ctx, slot, model, input_tokens as i64)
    })
}

/// What the tools turned up during one question.
#[derive(Default)]
struct Found {
    links: Vec<a::Link>,
    drafts: Vec<a::Draft>,
    steps: Vec<AskStep>,
}

fn reply(outcome: AskOutcome, answer: String, red: &a::Redactor, found: Found) -> AskReply {
    let mut seen = std::collections::BTreeSet::new();
    let (answer, follow_ups) = match outcome {
        AskOutcome::Answered => a::split_follow_ups(&answer),
        _ => (answer, vec![]),
    };
    AskReply {
        outcome,
        answer,
        follow_ups,
        steps: found.steps,
        placeholders: red
            .map
            .iter()
            .map(|(token, value)| Placeholder {
                token: token.clone(),
                value: value.clone(),
            })
            .collect(),
        scenarios: found
            .drafts
            .iter()
            .filter_map(|d| match d {
                a::Draft::Scenario(x) => Some(AskScenarioDraft {
                    draft: ScenarioDraftView {
                        scope_id: x.scope_id.max(0) as u64,
                        name: x.name.clone(),
                        levers: x.levers.iter().cloned().map(LeverView::from).collect(),
                    },
                    outcome: x.outcome.clone().into(),
                }),
                _ => None,
            })
            .collect(),
        drafts: found
            .drafts
            .into_iter()
            .filter_map(AskDraft::from_core)
            .collect(),
        links: found
            .links
            .into_iter()
            .filter(|l| seen.insert(l.path.clone()))
            .map(|l| AskLink {
                label: l.label,
                path: l.path,
            })
            .collect(),
    }
}

/// One Messages API call. The key goes in a header and never into an error.
pub fn request(key: &str, body: Vec<u8>) -> Request {
    Request {
        url: a::API_URL.into(),
        post_body: Some(body),
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("x-api-key".into(), key.into()),
            ("anthropic-version".into(), a::API_VERSION.into()),
            ("anthropic-beta".into(), a::FALLBACK_BETA.into()),
        ],
        mode: Mode::NonReplicated,
        max_response_bytes: MAX_REPLY_BYTES,
        expected_ms: EXPECTED_MS,
    }
}

/// Test connection: a tiny Messages call with the model and headers Ask uses
/// (#740). Listing models passed for a key whose questions Anthropic refused.
pub fn test_request(key: &str, model: &str) -> Request {
    let mut r = request(key, a::test_body(model));
    r.max_response_bytes = 16 * 1024;
    r.expected_ms = 10_000;
    r
}

/// Tests the Anthropic key with a question of a few tokens; a refusal comes
/// back in Anthropic's words, as Ask would show it.
pub async fn test_key(key: &str, model: &str) -> Result<String, String> {
    let (resp, _) = outcall::send(&test_request(key, model)).await?;
    test_outcome(resp.status, &resp.body, model)
}

/// What Test connection says for Anthropic's answer.
pub fn test_outcome(status: u16, body: &[u8], model: &str) -> Result<String, String> {
    a::parse_reply(status, body)
        .map(|_| format!("Anthropic answered a test question with {model}."))
}

/// The question, trimmed, if it can be asked.
pub fn check_question(q: &str) -> ApiResult<String> {
    let question = q.trim().to_string();
    if question.is_empty() {
        return Err(ApiError::Invalid("type a question".into()));
    }
    if question.chars().count() > a::MAX_QUESTION {
        return Err(ApiError::Invalid(format!(
            "questions can be up to {} characters",
            a::MAX_QUESTION
        )));
    }
    Ok(question)
}

/// Puts a what-if draft the person is following up in front of the question.
pub fn with_follow_up(question: &str, f: ScenarioDraftView) -> ApiResult<String> {
    let levers: Vec<bos_core::scenarios::Lever> = f.levers.into_iter().map(Into::into).collect();
    let scope = i64::try_from(f.scope_id).map_err(|_| ApiError::Invalid("scope".into()))?;
    a::with_scenario(question, scope, &f.name, &levers).map_err(ApiError::from)
}

/// Answers one question with the caller's access, once `begin` (the limits and
/// the audit, run by the `ask` method's guard) lets it go ahead. See
/// `bos_core::assistant` and docs/design/assistant-notes.md.
pub async fn answer(question: String, begin: a::Begin) -> ApiResult<AskReply> {
    let actor = guard::ctx().actor;
    STEPS.with(|s| s.borrow_mut().insert(actor.clone(), vec![]));
    let out = answer_steps(question, begin, &actor).await;
    STEPS.with(|s| s.borrow_mut().remove(&actor));
    out
}

async fn answer_steps(question: String, begin: a::Begin, actor: &str) -> ApiResult<AskReply> {
    let (model, key, today, roles, slot) = match begin {
        a::Begin::Ready {
            model,
            key,
            today,
            roles,
            slot,
        } => (model, key, today, roles, Slot(slot)),
        a::Begin::Paused(why) => {
            return Ok(reply(
                AskOutcome::Paused,
                why,
                &a::Redactor::default(),
                Found::default(),
            ))
        }
    };
    let ctx = guard::ctx();
    let mut red = db::with_conn(|c| a::Redactor::new(c, &ctx)).map_err(ApiError::from)?;
    let q = red.text(&question);
    let mut messages = a::first_messages(&q, &today, &roles);
    let mut found = Found::default();
    for call in 0..a::MAX_CALLS {
        let body = a::request_body(&model, &messages);
        if let Some(why) = hold("ask", slot.0, &model, body.len())? {
            return Ok(reply(AskOutcome::Paused, why, &red, found));
        }
        let sent = outcall::send(&request(&key, body)).await;
        let resp = match sent {
            Ok((resp, _)) => resp,
            Err(_) => {
                return Ok(reply(
                    AskOutcome::Failed,
                    "Anthropic couldn't be reached. Try again in a minute.".into(),
                    &red,
                    found,
                ))
            }
        };
        let r = match a::parse_reply(resp.status, &resp.body) {
            Ok(r) => r,
            Err(why) => return Ok(reply(AskOutcome::Failed, why, &red, found)),
        };
        guard::update("ask", None, |c, ctx| {
            a::record_call(c, ctx, &model, &r.usage)
        })?;
        a::settle_call(slot.0);
        match r.stop_reason.as_str() {
            "tool_use" if call + 1 < a::MAX_CALLS => {
                let calls = r.tool_calls();
                let results = guard::update("ask", None, |c, ctx| {
                    Ok(calls
                        .iter()
                        .map(|(id, name, input)| {
                            (id.clone(), a::run_tool(c, ctx, &mut red, name, input))
                        })
                        .collect::<Vec<_>>())
                })?;
                for ((_, o), (_, name, input)) in results.iter().zip(&calls) {
                    found.links.extend(o.link.clone());
                    found.drafts.extend(o.draft.clone());
                    found.steps.push(a::step(name, input, o).into());
                }
                STEPS.with(|s| s.borrow_mut().insert(actor.to_string(), found.steps.clone()));
                messages.push(r.assistant_turn());
                messages.push(a::tool_results(&results));
            }
            "tool_use" => {
                return Ok(reply(
                    AskOutcome::Failed,
                    "This needed more steps than Ask takes for one question. Try a narrower question, such as one place or one month.".into(),
                    &red,
                    found,
                ))
            }
            "refusal" => {
                return Ok(reply(
                    AskOutcome::Failed,
                    "Ask can't help with that question.".into(),
                    &red,
                    found,
                ))
            }
            "max_tokens" => {
                let text = format!("{}\n\n(The answer was cut short.)", r.text());
                return Ok(reply(AskOutcome::Answered, text, &red, found));
            }
            _ => return Ok(reply(AskOutcome::Answered, r.text(), &red, found)),
        }
    }
    unreachable!("the loop returns on its last call")
}

// ---------------------------------------------------------------- settings

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AssistantModel {
    pub id: String,
    pub name: String,
    pub input_cents_per_million: i64,
    pub output_cents_per_million: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AssistantSettings {
    pub enabled: bool,
    pub model: String,
    pub daily_limit: u32,
    pub monthly_cap_cents: i64,
    pub roles_off: Vec<String>,
}

impl From<a::Settings> for AssistantSettings {
    fn from(s: a::Settings) -> Self {
        Self {
            enabled: s.enabled,
            model: s.model,
            daily_limit: s.daily_limit,
            monthly_cap_cents: s.monthly_cap_cents,
            roles_off: s.roles_off,
        }
    }
}

impl AssistantSettings {
    pub fn to_core(&self) -> a::Settings {
        a::Settings {
            enabled: self.enabled,
            model: self.model.clone(),
            daily_limit: self.daily_limit,
            monthly_cap_cents: self.monthly_cap_cents,
            roles_off: self.roles_off.clone(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AssistantOverview {
    pub settings: AssistantSettings,
    pub models: Vec<AssistantModel>,
    /// The Anthropic key is connected.
    pub connected: bool,
    /// YYYY-MM.
    pub month: String,
    pub questions: u32,
    /// Estimated at list price, in millionths of a dollar.
    pub spent_micros: i64,
    /// The caller is an owner (only owners change the limit or the model).
    pub can_set_cap: bool,
    /// This month's thumbs up and down on answers (#672). Counts only.
    pub thumbs_up: u32,
    pub thumbs_down: u32,
}

impl From<a::Overview> for AssistantOverview {
    fn from(o: a::Overview) -> Self {
        Self {
            settings: o.settings.into(),
            models: a::MODELS
                .iter()
                .map(|m| AssistantModel {
                    id: m.0.into(),
                    name: m.1.into(),
                    input_cents_per_million: m.2,
                    output_cents_per_million: m.3,
                })
                .collect(),
            connected: o.connected,
            month: o.month,
            questions: o.questions,
            spent_micros: o.spent_micros,
            can_set_cap: o.can_set_cap,
            thumbs_up: o.thumbs_up,
            thumbs_down: o.thumbs_down,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_go_once_with_the_key_only_in_a_header() {
        let r = request("sk-ant-secret", b"{}".to_vec());
        assert_eq!(
            r.mode,
            Mode::NonReplicated,
            "one question, one paid request"
        );
        assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
        assert!(r
            .headers
            .contains(&("x-api-key".into(), "sk-ant-secret".into())));
        assert!(!String::from_utf8(r.post_body.unwrap())
            .unwrap()
            .contains("sk-ant"));
        // #740: Test connection asks a tiny question with Ask's model and headers.
        let t = test_request("k", "claude-haiku-5-5");
        assert_eq!(t.url, "https://api.anthropic.com/v1/messages");
        assert_eq!(t.headers, request("k", Vec::new()).headers);
        let body = String::from_utf8(t.post_body.unwrap()).unwrap();
        assert!(
            body.contains("\"model\":\"claude-haiku-5-5\"") && body.contains("\"max_tokens\":16")
        );
        // A refusal reads as Ask would show it, so "working" means Ask works.
        let refused = test_outcome(
            403,
            br#"{"error":{"type":"permission_error","message":"No access to this model."}}"#,
            "claude-opus-5-5",
        )
        .unwrap_err();
        assert!(
            refused.contains("Anthropic said: No access to this model."),
            "{refused}"
        );
        let ok = test_outcome(
            200,
            br#"{"content":[{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{}}"#,
            "claude-opus-5-5",
        );
        assert_eq!(
            ok.unwrap(),
            "Anthropic answered a test question with claude-opus-5-5."
        );
    }

    #[test]
    fn replies_carry_placeholders_and_each_link_once() {
        let mut red = a::Redactor::default();
        let t = red.token("Anna Smith");
        let link = a::Link {
            label: "Open Home".into(),
            path: "/".into(),
        };
        let r = reply(
            AskOutcome::Answered,
            format!("{t} is fine"),
            &red,
            Found {
                links: vec![link.clone(), link],
                drafts: vec![],
                steps: vec![],
            },
        );
        assert_eq!(r.links.len(), 1);
        assert_eq!(
            r.placeholders,
            vec![Placeholder {
                token: "[P1]".into(),
                value: "Anna Smith".into()
            }]
        );
    }
}

// ---------------------------------------------------------------- month in review (#392)

/// A written Month in review.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MonthReviewView {
    pub id: u64,
    pub version_id: u64,
    pub legal_entity_id: u64,
    pub company_name: String,
    /// YYYYMM.
    pub period: u32,
    /// Markdown with the five headings.
    pub body: String,
    pub written_at_ns: u64,
}

impl From<bos_core::month_review::MonthReview> for MonthReviewView {
    fn from(r: bos_core::month_review::MonthReview) -> Self {
        Self {
            id: r.id as u64,
            version_id: r.version_id as u64,
            legal_entity_id: r.legal_entity_id as u64,
            company_name: r.company_name,
            period: r.period,
            body: r.body,
            written_at_ns: r.written_at_ns,
        }
    }
}

/// How writing a review went: written, nothing to do, or a plain note.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MonthReviewOutcome {
    pub written: bool,
    /// Why nothing was written (no key, limit reached, a failure); empty otherwise.
    pub message: String,
}

/// Writes a version's review with one model call within the owner's Ask limits.
/// Writes the review that `start` (taken through the guard by the endpoint)
/// cleared to go ahead.
pub async fn write_month_review(
    version: i64,
    start: bos_core::month_review::Start,
) -> ApiResult<MonthReviewOutcome> {
    use bos_core::month_review as m;
    let note = |written: bool, message: &str| MonthReviewOutcome {
        written,
        message: message.into(),
    };
    let (model, key, slot, body) = match start {
        m::Start::Done => return Ok(note(false, "")),
        m::Start::Paused(why) => return Ok(note(false, &why)),
        m::Start::Write {
            begin: a::Begin::Ready {
                model, key, slot, ..
            },
            body,
        } => (model, key, Slot(slot), body),
        m::Start::Write { .. } => return Ok(note(false, "")),
    };
    let failed = |why: &str| -> ApiResult<MonthReviewOutcome> {
        guard::update("write_month_review", None, |c, _| m::fail(c, version))?;
        Ok(note(false, why))
    };
    if let Some(why) = hold("write_month_review", slot.0, &model, body.len())? {
        return failed(&why);
    }
    let resp = match outcall::send(&request(&key, body)).await {
        Ok((resp, _)) => resp,
        Err(_) => {
            return failed("Anthropic couldn't be reached. The review will be tried again later.")
        }
    };
    let r = match a::parse_reply(resp.status, &resp.body) {
        Ok(r) => r,
        Err(why) => return failed(&why),
    };
    guard::update("write_month_review", None, |c, ctx| {
        a::record_call(c, ctx, &model, &r.usage)
    })?;
    a::settle_call(slot.0);
    if r.stop_reason == "refusal" || r.text().trim().is_empty() {
        return failed("The review couldn't be written this time.");
    }
    let text = r.text();
    guard::update("write_month_review", None, |c, ctx| {
        m::finish(c, ctx, version, &text, &model)
    })?;
    Ok(note(true, ""))
}

// ------------------------------------------------- outside assistants (#522)

/// A tool call the `assistant` gateway canister forwards (decision 0085).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GatewayCall {
    /// The person who called the gateway; the call runs with their access.
    pub person: candid::Principal,
    /// The gateway's interface version (`bos_core::outside_assistant::INTERFACE_VERSION`).
    pub version: u32,
    pub tool: String,
    /// A JSON object as text.
    pub input: String,
}

/// What the tool returned, already redacted.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GatewayReply {
    /// JSON as text.
    pub content: String,
    pub is_error: bool,
    /// The screen that shows the same numbers.
    pub link: Option<AskLink>,
}

impl From<bos_core::outside_assistant::Reply> for GatewayReply {
    fn from(r: bos_core::outside_assistant::Reply) -> Self {
        GatewayReply {
            content: r.content,
            is_error: r.is_error,
            link: r.link.map(|l| AskLink {
                label: l.label,
                path: l.path,
            }),
        }
    }
}

/// Outside assistants' switch, for Admin › Ask.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OutsideAssistantStatus {
    pub enabled: bool,
    /// The caller is the owner, who alone turns it on or off.
    pub can_change: bool,
    /// The gateway exists on this network, so assistants can reach it.
    pub gateway: Option<candid::Principal>,
}
