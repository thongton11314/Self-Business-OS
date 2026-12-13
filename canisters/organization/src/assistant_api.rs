//! Ask Business OS (#105; decision 0015): the question loop over non-replicated
//! outcalls to Anthropic's Messages API, and the Candid types. The rules
//! (limits, redaction, tools, JSON) live in `bos_core::assistant`.

use crate::api::{ApiError, ApiResult};
use crate::outcall::{self, Mode, Request};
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
}

fn reply(outcome: AskOutcome, answer: String, red: &a::Redactor, links: Vec<a::Link>) -> AskReply {
    let mut seen = std::collections::BTreeSet::new();
    AskReply {
        outcome,
        answer,
        placeholders: red
            .map
            .iter()
            .map(|(token, value)| Placeholder {
                token: token.clone(),
                value: value.clone(),
            })
            .collect(),
        links: links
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

/// The free check behind Test connection: lists models with the key.
pub fn test_request(key: &str) -> Request {
    Request {
        url: "https://api.anthropic.com/v1/models?limit=1".into(),
        post_body: None,
        headers: vec![
            ("x-api-key".into(), key.into()),
            ("anthropic-version".into(), a::API_VERSION.into()),
        ],
        mode: Mode::NonReplicated,
        max_response_bytes: 16 * 1024,
        expected_ms: 10_000,
    }
}

/// Tests the Anthropic key (no tokens are used).
pub async fn test_key(key: &str) -> Result<String, String> {
    let (resp, _) = outcall::send(&test_request(key)).await?;
    match resp.status {
        200 => Ok("Anthropic accepted the key.".into()),
        401 | 403 => Err("Anthropic refused the key.".into()),
        s => Err(format!("Anthropic answered with an error ({s}).")),
    }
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

/// Answers one question with the caller's access, once `begin` (the limits and
/// the audit, run by the `ask` method's guard) lets it go ahead. See
/// `bos_core::assistant` and docs/design/assistant-notes.md.
pub async fn answer(question: String, begin: a::Begin) -> ApiResult<AskReply> {
    let (model, key, today, roles) = match begin {
        a::Begin::Ready {
            model,
            key,
            today,
            roles,
        } => (model, key, today, roles),
        a::Begin::Paused(why) => {
            return Ok(reply(
                AskOutcome::Paused,
                why,
                &a::Redactor::default(),
                vec![],
            ))
        }
    };
    let mut red = db::with_conn(|c| a::Redactor::new(c)).map_err(ApiError::from)?;
    let q = red.text(&question);
    let mut messages = a::first_messages(&q, &today, &roles);
    let mut links = Vec::new();
    for call in 0..a::MAX_CALLS {
        let sent = outcall::send(&request(&key, a::request_body(&model, &messages))).await;
        let resp = match sent {
            Ok((resp, _)) => resp,
            Err(_) => {
                return Ok(reply(
                    AskOutcome::Failed,
                    "Anthropic couldn't be reached. Try again in a minute.".into(),
                    &red,
                    links,
                ))
            }
        };
        let r = match a::parse_reply(resp.status, &resp.body) {
            Ok(r) => r,
            Err(why) => return Ok(reply(AskOutcome::Failed, why, &red, links)),
        };
        guard::update("ask", None, |c, ctx| {
            a::record_call(c, ctx, &model, &r.usage)
        })?;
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
                links.extend(results.iter().filter_map(|(_, o)| o.link.clone()));
                messages.push(r.assistant_turn());
                messages.push(a::tool_results(&results));
            }
            "tool_use" => {
                return Ok(reply(
                    AskOutcome::Failed,
                    "This needed more steps than Ask takes for one question. Try a narrower question, such as one place or one month.".into(),
                    &red,
                    links,
                ))
            }
            "refusal" => {
                return Ok(reply(
                    AskOutcome::Failed,
                    "Ask can't help with that question.".into(),
                    &red,
                    links,
                ))
            }
            "max_tokens" => {
                let text = format!("{}\n\n(The answer was cut short.)", r.text());
                return Ok(reply(AskOutcome::Answered, text, &red, links));
            }
            _ => return Ok(reply(AskOutcome::Answered, r.text(), &red, links)),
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
        let t = test_request("k");
        assert!(t.post_body.is_none() && t.url.contains("/v1/models"));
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
            vec![link.clone(), link],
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
