//! The connection to the services, and what is read and logged of their answers.
//!
//! Based on `src-tauri/src/coach/http.rs` and `src-tauri/src/infra/net.rs` of ChessRiddle Studio,
//! Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-23: only the two fixed services, and one shape for
//! every refusal.

use std::future::Future;
use std::time::Duration;

use reqwest::header::HeaderMap;
use reqwest::{Client, RequestBuilder, Response};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::Problem;

/// For every request that is not an answer of the model.
const SHORT_REQUEST: Duration = Duration::from_secs(30);
const CONNECTING: Duration = Duration::from_secs(10);
const MAX_SHORT_ANSWER: usize = 64 * 1024;
pub(super) const MAX_LOGGED_CHARS: usize = 512;

/// What is accepted of an answer. A program that the model writes arrives as one event.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub(super) event: usize,
    pub(super) stream: usize,
    /// A model that thinks can be silent for minutes.
    pub(super) silence: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            event: 32 * 1024 * 1024,
            stream: 256 * 1024 * 1024,
            silence: Duration::from_secs(600),
        }
    }
}

pub(super) struct Http {
    client: Option<Client>,
    pub(super) limits: Limits,
}

impl Http {
    pub(super) fn new(limits: Limits) -> Self {
        // A request that carries a secret is never sent on to another address.
        // Whom the app contacts is named in `src/AboutApp.tsx`.
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("KorrigioAgent/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECTING)
            .read_timeout(limits.silence)
            .build()
            .inspect_err(|error| log(&format!("no connection is possible: {error:?}"), &[]))
            .ok();
        Self { client, limits }
    }

    pub(super) fn post(&self, address: &str) -> Result<RequestBuilder, Problem> {
        let client = self.client.as_ref().ok_or(Problem::Unreachable)?;
        Ok(client.post(address))
    }

    pub(super) fn get(&self, address: &str) -> Result<RequestBuilder, Problem> {
        let client = self.client.as_ref().ok_or(Problem::Unreachable)?;
        Ok(client.get(address))
    }
}

/// Does the work unless it is cancelled before or during it.
pub(super) async fn unless_cancelled<T>(
    cancellation: &CancellationToken,
    work: impl Future<Output = T>,
) -> Result<T, Problem> {
    tokio::select! {
        biased;
        () = cancellation.cancelled() => Err(Problem::Cancelled),
        done = work => Ok(done),
    }
}

/// Sends a request whose answer is streamed.
pub(super) async fn send(
    request: RequestBuilder,
    cancellation: &CancellationToken,
) -> Result<Response, Problem> {
    let response = unless_cancelled(cancellation, request.send()).await?;
    response.map_err(|error| unreachable(&error))
}

/// Sends a request with a short answer.
pub(super) async fn send_short(request: RequestBuilder) -> Result<Response, Problem> {
    let request = request.timeout(SHORT_REQUEST);
    request.send().await.map_err(|error| unreachable(&error))
}

/// The whole of a short answer.
pub(super) async fn read_short(mut response: Response) -> Result<Vec<u8>, Problem> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| unreachable(&error))?
    {
        if body.len() + chunk.len() > MAX_SHORT_ANSWER {
            log("a short answer was longer than allowed", &[]);
            return Err(Problem::Failed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The service could not be reached, or the connection was lost.
pub(super) fn unreachable(error: &reqwest::Error) -> Problem {
    log(&format!("the connection failed: {error:?}"), &[]);
    Problem::Unreachable
}

/// Why a service did not do what was asked. The services put this into different shapes.
#[derive(Debug, Default)]
pub(super) struct Refusal {
    /// 0 if the refusal came within an answer that had begun.
    pub(super) status: u16,
    pub(super) code: String,
    /// The part of the request that was refused.
    pub(super) param: String,
    pub(super) message: String,
    /// Everything the service said, in lower case.
    pub(super) all: String,
    request_id: String,
}

impl Refusal {
    /// Reads the refusal. If its text gets lost, the status is still known.
    pub(super) async fn read(response: Response) -> Self {
        let status = response.status().as_u16();
        let request_id = request_id(response.headers());
        let body = read_short(response).await.unwrap_or_default();
        let body = serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
        Self {
            status,
            request_id,
            ..Self::from_body(&body)
        }
    }

    pub(super) fn from_body(body: &Value) -> Self {
        // Gemini can put an error into a list.
        let body = body.get(0).unwrap_or(body);
        let error = body.get("error").unwrap_or(body);
        let text = |value: &Value, names: &[&str]| {
            let found = names
                .iter()
                .find_map(|name| value.get(name).and_then(Value::as_str));
            found.unwrap_or_default().to_owned()
        };
        let beside = text(body, &["code"]);
        let has_code = !beside.is_empty();
        Self {
            // Gemini has a number as code and the word as status, the sign-in has the word as error. Grok has the code beside the
            // text of the error.
            code: match error {
                Value::String(_) if !beside.is_empty() => beside,
                Value::String(code) if body.is_object() => code.clone(),
                error => text(error, &["code", "status", "type"]),
            },
            param: text(error, &["param"]),
            message: match error {
                Value::String(_) if body.is_object() && !has_code => {
                    text(body, &["error_description"])
                }
                Value::String(message) => message.clone(),
                error => text(error, &["message", "detail"]),
            },
            all: body.to_string().to_lowercase(),
            ..Self::default()
        }
    }

    /// Logs what the service said, without the secrets of the request.
    pub(super) fn log(&self, step: &str, secrets: &[&str]) {
        let Self {
            status,
            code,
            param,
            message,
            request_id,
            ..
        } = self;
        log(
            &format!(
                "{step} was refused: HTTP {status}, code {code}, field {param}, request {request_id}: {message}"
            ),
            secrets,
        );
    }
}

fn request_id(headers: &HeaderMap) -> String {
    let id = headers.get("x-request-id").and_then(|id| id.to_str().ok());
    id.unwrap_or("without id").to_owned()
}

/// Words in the names of headers that could say how much of a plan is left. "used" is for names like `used-percent`.
const ABOUT_USAGE: [&str; 4] = ["limit", "usage", "used", "reset"];

/// Logs such headers of an answer. OpenAI does not document any; this shows whether it sends them.
pub(super) fn log_usage(service: &str, headers: &HeaderMap, secrets: &[&str]) {
    for (name, value) in headers {
        let is_usage = ABOUT_USAGE.iter().any(|word| name.as_str().contains(word));
        if is_usage {
            let value = String::from_utf8_lossy(value.as_bytes());
            log(&format!("{service} answered with {name}: {value}"), secrets);
        }
    }
}

/// Writes one line of limited length to the log. The secrets are removed before it is cut.
pub(super) fn log(text: &str, secrets: &[&str]) {
    let mut text = text.to_owned();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        text = text.replace(secret, "[secret]");
    }
    let line: String = text
        .chars()
        .map(|char| if char.is_control() { ' ' } else { char })
        .take(MAX_LOGGED_CHARS)
        .collect();
    eprintln!("AI: {line}");
    #[cfg(test)]
    LOGGED.lock().unwrap().push(line);
}

#[cfg(test)]
pub(super) static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
