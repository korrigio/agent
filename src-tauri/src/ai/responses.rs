//! One round of a chat through the interface "Responses", which ChatGPT and Grok have in common.
//!
//! Based on `src-tauri/src/coach/responses.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on
//! 2026-12-23: pictures from tools, web search, long programs. Changed on 2027-01-02: out of `chatgpt.rs`, for two services.

use reqwest::Response;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Problem;
use super::chat::{FROM_APP, Message, OnText, Picture, Request, Round, Text, ToolCall, ToolResult};
use super::http::{Http, Refusal, log, log_usage, send, unless_cancelled};
use super::session::Session;
use super::sse::Events;

/// What a service wants to have back of its thoughts.
pub(super) const THOUGHTS: &str = "reasoning.encrypted_content";

/// In what the services differ.
pub(super) struct Dialect {
    /// For the log.
    pub(super) name: &'static str,
    pub(super) address: String,
    /// Where the app's tools are, if they cannot stand beside the search.
    pub(super) namespace: Option<&'static str>,
    pub(super) include: &'static [&'static str],
    /// Headers that get the id of the chat.
    pub(super) chat_headers: &'static [&'static str],
    /// Whether a new token can help.
    pub(super) is_about_token: fn(&Refusal) -> bool,
    /// What a refusal means, and whether the search was asked for.
    pub(super) classify: fn(&Refusal, bool) -> Problem,
}

pub(super) async fn round(
    http: &Http,
    session: &Session,
    dialect: &Dialect,
    request: &Request<'_>,
    on_text: &mut OnText<'_>,
    cancellation: &CancellationToken,
) -> Result<Round, Problem> {
    let body = body(request, dialect);
    let (response, token) = ask(http, session, dialect, &body, request, cancellation).await?;
    let mut events = Events::new(response, http.limits);
    let mut round = Round::new(request.choice.model.id());
    let mut text = Text::new(on_text);
    while let Some(event) = events.next(cancellation).await? {
        let event: Value = serde_json::from_str(&event).map_err(|_| {
            log(
                &format!("{} sent an event that is not JSON", dialect.name),
                &[],
            );
            Problem::Failed
        })?;
        let search = request.web_search;
        if accept(&event, &mut round, &mut text, search, dialect, &token)? {
            round.text = text.finished();
            return round.finished();
        }
    }
    log(&format!("the answer of {} broke off", dialect.name), &[]);
    Err(Problem::Unreachable)
}

/// Sends a request. If its token is refused, it is sent once more with a new one.
async fn ask(
    http: &Http,
    session: &Session,
    dialect: &Dialect,
    body: &Value,
    request: &Request<'_>,
    cancellation: &CancellationToken,
) -> Result<(Response, String), Problem> {
    let mut access = unless_cancelled(cancellation, session.access(None)).await??;
    let mut repeated = false;
    loop {
        let mut post = http.post(&dialect.address)?;
        for name in dialect.chat_headers {
            post = post.header(*name, request.chat.to_string());
        }
        let response = send(post.bearer_auth(&access.token).json(body), cancellation).await?;
        log_usage(dialect.name, response.headers(), &[&access.token]);
        if response.status().is_success() {
            return Ok((response, access.token));
        }
        let refusal = unless_cancelled(cancellation, Refusal::read(response)).await?;
        refusal.log(&format!("a request to {}", dialect.name), &[&access.token]);
        if repeated || !(dialect.is_about_token)(&refusal) {
            return Err((dialect.classify)(&refusal, request.web_search));
        }
        repeated = true;
        let refused = Some(access.generation);
        access = unless_cancelled(cancellation, session.access(refused)).await??;
    }
}

/// The request in the shape for which the services remember the beginning of a chat: the instructions as the first message
/// and the chat as key.
fn body(request: &Request<'_>, dialect: &Dialect) -> Value {
    let mut input = vec![json!({ "role": "developer", "content": request.instructions })];
    for message in request.messages {
        match message {
            Message::Teacher(said) => input
                .push(json!({ "role": "user", "content": content(&said.texts(), &said.pictures) })),
            Message::App(note) => {
                input.push(json!({ "role": "user", "content": format!("{FROM_APP}{note}") }));
            }
            Message::Model(round) => {
                let call = |step: (usize, &ToolCall)| foreign_call(step.1, dialect.namespace);
                input.extend(round.items_for(request.choice.model, foreign_text, call));
            }
            Message::ToolResult(result) => input.push(tool_result(result)),
        }
    }
    let mut tools = Vec::new();
    // It stays first: a refusal names it as `tools[0]`.
    if request.web_search {
        tools.push(json!({ "type": "web_search" }));
    }
    if !request.tools.is_empty() {
        let functions = request.tools.iter().map(|tool| {
            json!({
                "type": "function",
                "name": tool.name,
                "description": tool.description,
                "parameters": tool.parameters,
                // Strict schemas cannot have optional arguments.
                "strict": false,
            })
        });
        match dialect.namespace {
            Some(name) => tools.push(json!({
                "type": "namespace",
                "name": name,
                "description": "Work with the teacher's files.",
                "tools": functions.collect::<Vec<_>>(),
            })),
            None => tools.extend(functions),
        }
    }
    let mut body = json!({
        "model": request.choice.model.id(),
        "reasoning": { "effort": request.choice.effort.level() },
        "input": input,
        "store": false,
        "stream": true,
        "include": dialect.include,
        "prompt_cache_key": request.chat,
    });
    if !tools.is_empty() {
        body["tools"] = tools.into();
    }
    body
}

/// An answer of another model.
fn foreign_text(text: &str) -> Value {
    json!({ "role": "assistant", "content": text })
}

/// A call of another model. It has no `id`: with one, the service asks for the thoughts that belong to it.
fn foreign_call(call: &ToolCall, namespace: Option<&str>) -> Value {
    let mut item = json!({
        "type": "function_call", "call_id": call.id, "name": call.name, "arguments": call.arguments,
    });
    if let Some(namespace) = namespace {
        item["namespace"] = namespace.into();
    }
    item
}

/// Texts and the pictures that belong to them.
fn content(texts: &[String], pictures: &[Picture]) -> Value {
    if let ([text], []) = (texts, pictures) {
        return json!(text);
    }
    let texts = texts
        .iter()
        .map(|text| json!({ "type": "input_text", "text": text }));
    let pictures = pictures.iter().map(|picture| {
        let kind = picture.format.media_type();
        let address = format!("data:{kind};base64,{}", picture.base64);
        json!({ "type": "input_image", "image_url": address })
    });
    texts.chain(pictures).collect()
}

fn tool_result(result: &ToolResult) -> Value {
    let output = content(std::slice::from_ref(&result.text), &result.pictures);
    json!({ "type": "function_call_output", "call_id": result.call, "output": output })
}

/// Takes one event. Returns whether the answer is complete.
fn accept(
    event: &Value,
    round: &mut Round,
    text: &mut Text<'_, '_>,
    web_search: bool,
    dialect: &Dialect,
    token: &str,
) -> Result<bool, Problem> {
    let refused = |error: &Value| {
        let refusal = Refusal::from_body(error);
        refusal.log(&format!("an answer of {}", dialect.name), &[token]);
        (dialect.classify)(&refusal, web_search)
    };
    match event["type"].as_str().unwrap_or_default() {
        "response.output_text.delta" | "response.refusal.delta" => {
            text.add(event["delta"].as_str().unwrap_or_default());
        }
        "response.output_item.added" => text.interrupted(),
        "response.output_item.done" => keep_item(&event["item"], round)?,
        "response.completed" => {
            let usage = &event["response"]["usage"];
            round.usage.input = usage["input_tokens"].as_u64();
            round.usage.output = usage["output_tokens"].as_u64();
            return Ok(true);
        }
        "response.failed" => return Err(refused(&event["response"])),
        "error" => return Err(refused(event)),
        "response.incomplete" => {
            let reason = &event["response"]["incomplete_details"]["reason"];
            log(
                &format!("{} stopped early: {reason}", dialect.name),
                &[token],
            );
            return Err(match reason.as_str() {
                Some("max_output_tokens") => Problem::CutOff,
                Some("content_filter") => Problem::Blocked,
                _ => Problem::Failed,
            });
        }
        // The other events repeat what these say.
        _ => {}
    }
    Ok(false)
}

fn keep_item(item: &Value, round: &mut Round) -> Result<(), Problem> {
    match item["type"].as_str() {
        Some("function_call") => {
            let arguments = item["arguments"].as_str();
            let arguments = arguments.filter(|text| !text.is_empty()).unwrap_or("{}");
            round.add_call(&item["call_id"], &item["name"], arguments.to_owned())?;
        }
        Some("message") => {
            let parts = item["content"].as_array().into_iter().flatten();
            let notes = parts.filter_map(|part| part["annotations"].as_array());
            for note in notes.flatten() {
                round.add_source(note.get("title"), note.get("url"));
            }
        }
        _ => {}
    }
    let mut item = item.clone();
    if let Some(item) = item.as_object_mut() {
        item.remove("status");
    }
    round.items.push(item);
    Ok(())
}
