//! Google Gemini with a key of the teacher, through its own interface `generateContent`.
//! Documentation: <https://ai.google.dev/gemini-api/docs/generate-content/tool-combination>.

use std::sync::Arc;

use reqwest::RequestBuilder;
use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::chat::{FROM_APP, Message, OnText, Picture, Request, Round, Text, ToolCall, ToolResult};
use super::http::{Http, Refusal, log, send, send_short, unless_cancelled};
use super::sse::Events;
use super::{Account, Model, Problem};
use crate::key_store::Keys;

/// Google does not say whether a key has billing. A request to this model needs it.
const NEEDS_BILLING: Model = Model::Neon;
/// The model of Google's free plan.
const FREE: Model = Model::Helium;
/// Takes the place of the signature with which Gemini proves its own calls, for calls of another model. See
/// <https://aistudio.google.com/docs/thought-signatures?generate-content=true>.
const FOREIGN_CALL: &str = "skip_thought_signature_validator";
/// The entry in the key store.
const KEY: &str = "gemini";
/// Google's keys are much shorter. Longer is something else that was pasted.
const MAX_KEY_CHARS: usize = 512;
/// Keeps the request that tries a key cheap.
const TRIAL_TOKENS: u32 = 16;

/// What is kept in the key store.
#[derive(Serialize, Deserialize)]
struct Kept {
    key: String,
    /// The key had no billing when it was connected. Then there is one model and no web search.
    free: bool,
}

pub(super) struct Gemini {
    pub(super) http: Arc<Http>,
    /// The address of the interface up to the version.
    pub(super) api: String,
    pub(super) keys: Keys,
}

impl Gemini {
    pub(super) async fn account(&self) -> Account {
        match self.kept().await {
            Ok(Kept { free, .. }) => Account::Connected { email: None, free },
            Err(Problem::NotConnected) => Account::NotConnected,
            Err(_) => Account::Unreadable,
        }
    }

    async fn kept(&self) -> Result<Kept, Problem> {
        let kept = self.keys.read(KEY).await?.ok_or(Problem::NotConnected)?;
        serde_json::from_slice(&kept).map_err(|_| {
            log("the stored Gemini key cannot be understood", &[]);
            Problem::KeyStore
        })
    }

    /// Stores the key after a tiny request has worked with it. Google's list of models would also accept a key
    /// that cannot be used. A key without billing is tried with the model of the free plan.
    pub(super) async fn connect(&self, key: &str) -> Result<Account, Problem> {
        let key = key.trim();
        if key.is_empty()
            || key.len() > MAX_KEY_CHARS
            || !key.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(Problem::KeyRejected);
        }
        let mut kept = Kept {
            key: key.into(),
            free: false,
        };
        match self.try_out(&kept, NEEDS_BILLING).await {
            Err(Problem::BillingNeeded) => {
                kept.free = true;
                self.try_out(&kept, FREE).await?;
            }
            tried => tried?,
        }
        let entry = serde_json::to_vec(&kept).map_err(|_| Problem::Failed)?;
        self.keys.write(KEY, entry).await?;
        Ok(Account::Connected {
            email: None,
            free: kept.free,
        })
    }

    async fn try_out(&self, kept: &Kept, model: Model) -> Result<(), Problem> {
        let body = json!({
            "contents": [{ "role": "user", "parts": [{ "text": "Hallo" }] }],
            "generationConfig": { "maxOutputTokens": TRIAL_TOKENS },
        });
        let response = send_short(self.post("generateContent", kept, model, &body)?).await?;
        if !response.status().is_success() {
            let refusal = Refusal::read(response).await;
            refusal.log(&format!("a key for {}", model.id()), &[&kept.key]);
            return Err(classify(&refusal, kept.free, false));
        }
        Ok(())
    }

    pub(super) async fn disconnect(&self) -> Result<(), Problem> {
        Ok(self.keys.delete(KEY).await?)
    }

    fn post(
        &self,
        method: &str,
        kept: &Kept,
        model: Model,
        body: &Value,
    ) -> Result<RequestBuilder, Problem> {
        // In the address the key would end up in logs.
        let mut key = HeaderValue::from_str(&kept.key).map_err(|_| Problem::KeyRejected)?;
        key.set_sensitive(true);
        let address = format!("{}/models/{}:{method}", self.api, model.id());
        let post = self.http.post(&address)?;
        Ok(post.header("x-goog-api-key", key).json(body))
    }

    pub(super) async fn round(
        &self,
        request: &Request<'_>,
        on_text: &mut OnText<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Round, Problem> {
        let kept = self.kept().await?;
        let model = request.choice.model;
        // Google would only answer that a limit is reached.
        if kept.free && model != FREE {
            return Err(Problem::BillingNeeded);
        }
        if kept.free && request.web_search {
            return Err(Problem::SearchNotInPlan);
        }
        let body = body(request);
        let post = self.post("streamGenerateContent?alt=sse", &kept, model, &body)?;
        let response = send(post, cancellation).await?;
        if !response.status().is_success() {
            let refusal = unless_cancelled(cancellation, Refusal::read(response)).await?;
            refusal.log(&format!("a request to {}", model.id()), &[&kept.key]);
            return Err(classify(&refusal, kept.free, request.web_search));
        }
        let mut events = Events::new(response, self.http.limits);
        let mut round = Round::new(model.id());
        let mut text = Text::new(on_text);
        let mut complete = false;
        loop {
            let event = match events.next(cancellation).await {
                Ok(Some(event)) => event,
                Ok(None) => break,
                // Only sources and counts can still come after the last word.
                Err(Problem::Unreachable) if complete => break,
                Err(problem) => return Err(problem),
            };
            let event: Value = serde_json::from_str(&event).map_err(|_| {
                log("Gemini sent an event that is not JSON", &[]);
                Problem::Failed
            })?;
            // Gemini can put an error into a list.
            if event.get(0).unwrap_or(&event).get("error").is_some() {
                let refusal = Refusal::from_body(&event);
                refusal.log(&format!("an answer of {}", model.id()), &[&kept.key]);
                return Err(classify(&refusal, kept.free, request.web_search));
            }
            complete |= accept(&event, &mut round, &mut text)?;
        }
        if !complete {
            log("the answer of Gemini broke off", &[]);
            return Err(Problem::Unreachable);
        }
        round.text = text.finished();
        round.finished()
    }
}

/// Web search and the app's tools work together in one request, if Gemini may show its searches in the answer and
/// gets them back unchanged with the next request.
fn body(request: &Request<'_>) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    let mut results: Vec<Value> = Vec::new();
    for message in request.messages {
        let content = match message {
            Message::ToolResult(result) => {
                results.push(tool_result(result));
                continue;
            }
            Message::Model(round) => {
                let parts = round.items_for(request.choice.model, foreign_text, foreign_call);
                json!({ "role": "model", "parts": parts })
            }
            Message::Teacher(said) => {
                let texts = said.texts().into_iter().map(|text| json!({ "text": text }));
                let parts: Vec<Value> = texts.chain(said.pictures.iter().map(picture)).collect();
                json!({ "role": "user", "parts": parts })
            }
            Message::App(note) => {
                let text = format!("{FROM_APP}{note}");
                json!({ "role": "user", "parts": [{ "text": text }] })
            }
        };
        // Gemini wants the results of all calls of a round together.
        if !results.is_empty() {
            contents.push(json!({ "role": "user", "parts": std::mem::take(&mut results) }));
        }
        contents.push(content);
    }
    if !results.is_empty() {
        contents.push(json!({ "role": "user", "parts": results }));
    }
    let mut tools = Vec::new();
    if request.web_search {
        tools.push(json!({ "googleSearch": {} }));
    }
    if !request.tools.is_empty() {
        let functions: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "parametersJsonSchema": tool.parameters,
                })
            })
            .collect();
        tools.push(json!({ "functionDeclarations": functions }));
    }
    let mut body = json!({
        "systemInstruction": { "parts": [{ "text": request.instructions }] },
        "contents": contents,
        "generationConfig": { "thinkingConfig": { "thinkingLevel": request.choice.effort.level() } },
    });
    if !tools.is_empty() {
        body["tools"] = tools.into();
    }
    if request.web_search {
        body["toolConfig"] = json!({ "includeServerSideToolInvocations": true });
    }
    body
}

/// An answer of another model.
fn foreign_text(text: &str) -> Value {
    json!({ "text": text })
}

/// A call of another model. Gemini asks for a signature at the first one of each round.
fn foreign_call((position, call): (usize, &ToolCall)) -> Value {
    // What is no object was refused by the tool, and its result says why.
    let arguments = serde_json::from_str(&call.arguments).ok();
    let arguments = arguments.filter(Value::is_object).unwrap_or(json!({}));
    let mut part =
        json!({ "functionCall": { "id": call.id, "name": call.name, "args": arguments } });
    if position == 0 {
        part["thoughtSignature"] = FOREIGN_CALL.into();
    }
    part
}

fn picture(picture: &Picture) -> Value {
    let kind = picture.format.media_type();
    json!({ "inlineData": { "mimeType": kind, "data": picture.base64 } })
}

fn tool_result(result: &ToolResult) -> Value {
    let mut response = json!({
        "id": result.call,
        "name": result.tool,
        "response": { "output": result.text },
    });
    if !result.pictures.is_empty() {
        response["parts"] = result.pictures.iter().map(picture).collect();
    }
    json!({ "functionResponse": response })
}

/// Takes one event. Returns whether the model has finished.
fn accept(event: &Value, round: &mut Round, text: &mut Text<'_, '_>) -> Result<bool, Problem> {
    if let Some(reason) = event["promptFeedback"]["blockReason"].as_str() {
        log(&format!("Gemini refused the question: {reason}"), &[]);
        return Err(Problem::Blocked);
    }
    let usage = &event["usageMetadata"];
    round.usage.input = usage["promptTokenCount"].as_u64().or(round.usage.input);
    round.usage.output = usage["candidatesTokenCount"]
        .as_u64()
        .or(round.usage.output);
    let candidate = &event["candidates"][0];
    for part in candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        keep_part(part, round, text)?;
    }
    let grounding = &candidate["groundingMetadata"];
    for chunk in grounding["groundingChunks"]
        .as_array()
        .into_iter()
        .flatten()
    {
        round.add_source(chunk["web"].get("title"), chunk["web"].get("uri"));
    }
    if let Some(html) = grounding["searchEntryPoint"]["renderedContent"].as_str() {
        round.search_suggestions = Some(html.to_owned());
    }
    let Some(reason) = candidate["finishReason"].as_str() else {
        return Ok(false);
    };
    if reason == "STOP" {
        return Ok(true);
    }
    log(&format!("Gemini stopped early: {reason}"), &[]);
    Err(match reason {
        "MAX_TOKENS" | "CONTINUATION" => Problem::CutOff,
        "SAFETY"
        | "RECITATION"
        | "LANGUAGE"
        | "BLOCKLIST"
        | "PROHIBITED_CONTENT"
        | "SPII"
        | "ESCALATION"
        | "PUP_LIMITED_DISABLED" => Problem::Blocked,
        _ => Problem::Failed,
    })
}

/// Keeps a part as it came, because its signature belongs to it. Only plain pieces of text are joined.
fn keep_part(part: &Value, round: &mut Round, text: &mut Text<'_, '_>) -> Result<(), Problem> {
    if let Some(call) = part.get("functionCall") {
        let arguments = call.get("args").map_or("{}".into(), Value::to_string);
        round.add_call(&call["id"], &call["name"], arguments)?;
    }
    let search = &part["toolResponse"]["response"]["search_suggestions"];
    if let Some(html) = search.as_str() {
        round.search_suggestions = Some(html.to_owned());
    }
    let words = part["text"].as_str();
    match words {
        Some(words) if part["thought"] != true => text.add(words),
        Some(_) => {}
        None => text.interrupted(),
    }
    let has_one_field = |part: &Value| part.as_object().is_some_and(|part| part.len() == 1);
    if let Some(words) = words.filter(|_| has_one_field(part)) {
        if let Some(last) = round.items.last_mut().filter(|last| has_one_field(last))
            && let Some(Value::String(before)) = last.get_mut("text")
        {
            before.push_str(words);
            return Ok(());
        }
        if words.is_empty() {
            return Ok(());
        }
    }
    round.items.push(part.clone());
    Ok(())
}

/// `free_plan`: the request went to the model of the free plan, where reaching a limit is normal.
fn classify(refusal: &Refusal, free_plan: bool, web_search: bool) -> Problem {
    let says = |words: &[&str]| words.iter().any(|word| refusal.all.contains(word));
    // Within an answer that had begun there is no status, only the word for it.
    let status = match (refusal.status, refusal.code.as_str()) {
        (0, "INVALID_ARGUMENT" | "FAILED_PRECONDITION") => 400,
        (0, "PERMISSION_DENIED") => 403,
        (0, "RESOURCE_EXHAUSTED") => 429,
        (0, "INTERNAL" | "UNAVAILABLE" | "DEADLINE_EXCEEDED") => 503,
        (status, _) => status,
    };
    let free = says(&["free_tier", "freetier", "free tier"]);
    let about_search = web_search && says(&["search"]);
    match status {
        // A key without billing has a limit of zero for a model that is not in the free plan.
        429 if free && (!free_plan || says(&["limit: 0"])) => Problem::BillingNeeded,
        400 | 403 | 429 if about_search => Problem::SearchUnavailable,
        400 if says(&["thinking level", "thinking_level", "thinkinglevel"]) => {
            Problem::EffortUnavailable
        }
        429 if says(&["per_day", "perday", "per day", "daily"]) => Problem::LimitReached,
        429 => Problem::RateLimited,
        402 => Problem::CreditsUsedUp,
        413 => Problem::TooLong,
        400 if says(&["token count"]) && says(&["exceeds"]) => Problem::TooLong,
        400 if says(&["api_key_invalid", "api key"]) => Problem::KeyRejected,
        400 | 403 if free || says(&["billing"]) => Problem::BillingNeeded,
        401 | 403 => Problem::KeyRejected,
        404 => Problem::ModelUnavailable,
        408 | 500.. => Problem::Overloaded,
        _ => Problem::Failed,
    }
}
