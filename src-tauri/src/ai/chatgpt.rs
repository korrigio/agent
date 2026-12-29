//! ChatGPT with the plan of the teacher ("Sign in with ChatGPT" for open-source apps): the sign-in, its tokens, and
//! the Responses API. Documentation: <https://developers.openai.com/siwc/token-sharing-open-source>.
//!
//! Based on `src-tauri/src/coach/chatgpt.rs`, `accounts.rs`, `responses.rs` and `src-tauri/src/infra/token_session.rs`
//! of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-23: one account, a lock
//! instead of a worker, pictures from tools, web search, long programs.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use super::chat::{FROM_APP, Message, OnText, Picture, Request, Round, Text, ToolCall, ToolResult};
use super::http::{
    Http, Refusal, log, log_usage, read_short, send, send_short, unless_cancelled, unreachable,
};
use super::sign_in::{Attempt, identity};
use super::sse::Events;
use super::{Account, Problem};
use crate::key_store::Keys;

/// Where the app's tools are. The plan accepts them only in a namespace.
const NAMESPACE: &str = "app";

/// The entries in the key store.
const ACCOUNT: &str = "chatgpt";
/// This computer's id for OpenAI. It is no secret and stays when the account is disconnected.
const HOST: &str = "host";

/// The client id with which this app registers itself at the first sign-in. OpenAI answers with its own.
const REGISTRATION: &str = "dynamic_agent_client";
const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const RESOURCE: &str = "https://api.openai.com/v1";
/// Without this permission the plan cannot be used from the app.
const USE_PLAN: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

/// Refusals of a refresh after which only a new sign-in helps.
const SIGN_IN_ENDED: &[&str] = &[
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

/// An access token with less time left is replaced first.
const MARGIN: Duration = Duration::from_secs(60);
const REVOKING: Duration = Duration::from_secs(10);
/// A longer life of an access token is not believed.
const LONGEST_ACCESS: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone)]
pub(super) struct Endpoints {
    pub(super) token: String,
    pub(super) revoke: String,
    pub(super) responses: String,
    pub(super) ports: &'static [u16],
    /// How long the teacher has for the sign-in in the browser.
    pub(super) patience: Duration,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            token: "https://auth.openai.com/api/accounts/oauth/token".into(),
            revoke: "https://auth.openai.com/api/accounts/oauth/revoke".into(),
            responses: format!("{RESOURCE}/responses"),
            ports: &[1455, 1457, 0],
            patience: Duration::from_secs(300),
        }
    }
}

impl Endpoints {
    pub(super) fn at(origin: &str) -> Self {
        Self {
            token: format!("{origin}/token"),
            revoke: format!("{origin}/revoke"),
            responses: format!("{origin}/responses"),
            ports: &[0],
            ..Self::default()
        }
    }
}

/// What is kept in the key store.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    client_id: String,
    subject: String,
    email: Option<String>,
    /// Missing when OpenAI ended the sign-in.
    refresh_token: Option<String>,
}

/// The sign-in while the app runs.
struct SignedIn {
    kept: Kept,
    /// The key store does not have the newest state yet.
    unsaved: bool,
    access: Option<(String, Instant)>,
}

#[derive(Default)]
struct Session {
    signed_in: Option<SignedIn>,
    /// Counts the access tokens, so that a refused one is replaced only once.
    generation: u64,
}

/// A token for the requests.
struct Access {
    token: String,
    generation: u64,
}

/// What the token endpoint answers.
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    id_token: Option<String>,
    scope: Option<String>,
}

impl Tokens {
    fn access(&self) -> (String, Instant) {
        let time = Duration::from_secs(self.expires_in).min(LONGEST_ACCESS);
        (self.access_token.clone(), Instant::now() + time)
    }
}

enum TokenProblem {
    Refused(String),
    Other(Problem),
}

#[derive(Clone)]
pub(super) struct ChatGpt(Arc<Inner>);

struct Inner {
    http: Arc<Http>,
    endpoints: Endpoints,
    keys: Keys,
    /// Held while tokens are exchanged or stored: a refresh token works only once.
    session: Mutex<Session>,
}

/// Does the work to its end, also when nobody waits for it any more. Otherwise a new refresh token could get lost.
async fn to_the_end<T: Send + 'static>(
    work: impl Future<Output = Result<T, Problem>> + Send + 'static,
) -> Result<T, Problem> {
    tokio::spawn(work).await.unwrap_or_else(|error| {
        log(
            &format!("work on the sign-in was interrupted: {error}"),
            &[],
        );
        Err(Problem::Failed)
    })
}

impl ChatGpt {
    pub(super) fn new(http: Arc<Http>, endpoints: Endpoints, keys: Keys) -> Self {
        Self(Arc::new(Inner {
            http,
            endpoints,
            keys,
            session: Mutex::default(),
        }))
    }

    pub(super) async fn account(&self) -> Account {
        let mut session = self.0.session.lock().await;
        match self.0.signed_in(&mut session).await {
            Ok(signed_in) => {
                let email = signed_in.kept.email.clone();
                match signed_in.kept.refresh_token {
                    Some(_) => Account::Connected { email, free: false },
                    None => Account::Expired { email },
                }
            }
            Err(Problem::NotConnected) => Account::NotConnected,
            Err(_) => Account::Unreadable,
        }
    }

    /// Signs in with the browser. `show` gets the address to open.
    pub(super) async fn sign_in(
        &self,
        show: impl FnOnce(&str),
        cancellation: &CancellationToken,
    ) -> Result<(), Problem> {
        let inner = &self.0;
        // After a sign-in has expired, the app stays the one that OpenAI registered.
        let known = {
            let mut session = inner.session.lock().await;
            match inner.signed_in(&mut session).await {
                Ok(signed_in) => Some(signed_in.kept.clone()),
                Err(Problem::NotConnected) => None,
                Err(problem) => return Err(problem),
            }
        };
        let host = inner.host().await?;
        let mut attempt = Attempt::start(inner.endpoints.ports).await?;
        let client_id = known.as_ref().map(|known| known.client_id.as_str());
        show(&inner.address(&attempt, client_id, &host)?);
        let grant = attempt
            .grant(inner.endpoints.patience, cancellation)
            .await?;

        let client_id = match (client_id, grant.client_id) {
            (Some(known), None) => known.to_owned(),
            (Some(known), Some(issued)) if known == issued => issued,
            (None, Some(issued)) if issued != REGISTRATION => issued,
            _ => {
                log(
                    "the sign-in did not come back with the right client id",
                    &[],
                );
                return Err(Problem::SignInFailed);
            }
        };
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", &client_id),
            ("code", &grant.code),
            ("code_verifier", &attempt.verifier),
            ("redirect_uri", &attempt.redirect),
            ("resource", RESOURCE),
        ];
        let secrets = [grant.code.as_str(), attempt.verifier.as_str()];
        let tokens = match inner.exchange(&form, &secrets).await {
            Ok(tokens) => tokens,
            Err(TokenProblem::Other(problem)) => return Err(problem),
            // This is how OpenAI refuses an account without a paid plan (seen in ChessRiddle Studio).
            Err(TokenProblem::Refused(code)) if code == "invalid_grant" => {
                return Err(Problem::NotEligible);
            }
            Err(TokenProblem::Refused(code)) => {
                return Err(by_code(&code).unwrap_or(Problem::SignInFailed));
            }
        };
        let scopes = tokens.scope.as_deref().unwrap_or_default();
        if !scopes.split(' ').any(|scope| scope == USE_PLAN) {
            log("the sign-in does not allow to use the plan", &[]);
            return Err(Problem::NotEligible);
        }
        let (Some(id_token), Some(refresh_token)) = (&tokens.id_token, &tokens.refresh_token)
        else {
            log("the sign-in came without all tokens", &[]);
            return Err(Problem::SignInFailed);
        };
        let who = identity(id_token, ISSUER, &client_id, &attempt.nonce).map_err(|check| {
            log(&format!("the ID token failed the check: {check}"), &[]);
            Problem::SignInFailed
        })?;
        if known.is_some_and(|known| known.subject != who.subject) {
            log("somebody else signed in than before", &[]);
            return Err(Problem::OtherAccount);
        }
        let signed_in = SignedIn {
            access: Some(tokens.access()),
            kept: Kept {
                client_id,
                subject: who.subject,
                email: who.email,
                refresh_token: Some(refresh_token.clone()),
            },
            unsaved: false,
        };
        let inner = inner.clone();
        to_the_end(async move {
            let mut session = inner.session.lock().await;
            inner.keep(&signed_in.kept).await?;
            session.generation += 1;
            session.signed_in = Some(signed_in);
            Ok(())
        })
        .await
    }

    /// Forgets the account. Returns whether OpenAI confirmed that the sign-in has ended there as well.
    pub(super) async fn disconnect(&self) -> Result<bool, Problem> {
        let inner = self.0.clone();
        to_the_end(async move {
            let mut session = inner.session.lock().await;
            let kept = inner.signed_in(&mut session).await;
            let kept = kept.map(|signed_in| signed_in.kept.clone());
            inner.keys.delete(ACCOUNT).await?;
            session.signed_in = None;
            match kept {
                Ok(Kept {
                    client_id,
                    refresh_token: Some(token),
                    ..
                }) => Ok(inner.revoke(&client_id, &token).await),
                Ok(_) | Err(Problem::NotConnected) => Ok(true),
                // The entry could not be read, only deleted.
                Err(_) => Ok(false),
            }
        })
        .await
    }

    /// An access token that works. `refused` is the generation of one that did not.
    async fn access(&self, refused: Option<u64>) -> Result<Access, Problem> {
        let inner = self.0.clone();
        to_the_end(async move {
            let mut session = inner.session.lock().await;
            inner.access(&mut session, refused).await
        })
        .await
    }

    pub(super) async fn round(
        &self,
        request: &Request<'_>,
        on_text: &mut OnText<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Round, Problem> {
        let body = body(request);
        let (response, token) = self.ask(&body, request, cancellation).await?;
        let mut events = Events::new(response, self.0.http.limits);
        let mut round = Round::new(request.choice.model.id());
        let mut text = Text::new(on_text);
        while let Some(event) = events.next(cancellation).await? {
            let event: Value = serde_json::from_str(&event).map_err(|_| {
                log("ChatGPT sent an event that is not JSON", &[]);
                Problem::Failed
            })?;
            if accept(&event, &mut round, &mut text, request.web_search, &token)? {
                round.text = text.finished();
                return round.finished();
            }
        }
        log("the answer of ChatGPT broke off", &[]);
        Err(Problem::Unreachable)
    }

    /// Sends a request. If its token is refused, it is sent once more with a new one.
    async fn ask(
        &self,
        body: &Value,
        request: &Request<'_>,
        cancellation: &CancellationToken,
    ) -> Result<(Response, String), Problem> {
        let mut access = unless_cancelled(cancellation, self.access(None)).await??;
        let mut repeated = false;
        loop {
            let post = self.0.http.post(&self.0.endpoints.responses)?;
            // Without these two headers OpenAI reads the whole chat anew each time (measured in ChessRiddle Studio).
            let post = post
                .header("session-id", request.chat.to_string())
                .header("thread-id", request.chat.to_string())
                .bearer_auth(&access.token)
                .json(body);
            let response = send(post, cancellation).await?;
            log_usage("ChatGPT", response.headers(), &[&access.token]);
            if response.status().is_success() {
                return Ok((response, access.token));
            }
            let refusal = unless_cancelled(cancellation, Refusal::read(response)).await?;
            refusal.log("a request to ChatGPT", &[&access.token]);
            if refusal.status != 401 || repeated {
                return Err(classify(&refusal, request.web_search));
            }
            repeated = true;
            let refused = Some(access.generation);
            access = unless_cancelled(cancellation, self.access(refused)).await??;
        }
    }
}

impl Inner {
    /// The sign-in, read from the key store at the first use.
    async fn signed_in<'a>(&self, session: &'a mut Session) -> Result<&'a mut SignedIn, Problem> {
        if session.signed_in.is_none() {
            let kept = self.keys.read(ACCOUNT).await?;
            let kept = kept.ok_or(Problem::NotConnected)?;
            let kept = serde_json::from_slice(&kept).map_err(|_| {
                log("the stored sign-in cannot be understood", &[]);
                Problem::KeyStore
            })?;
            session.signed_in = Some(SignedIn {
                kept,
                unsaved: false,
                access: None,
            });
        }
        session.signed_in.as_mut().ok_or(Problem::NotConnected)
    }

    async fn keep(&self, kept: &Kept) -> Result<(), Problem> {
        let kept = serde_json::to_vec(kept).map_err(|_| Problem::Failed)?;
        Ok(self.keys.write(ACCOUNT, kept).await?)
    }

    async fn access(&self, session: &mut Session, refused: Option<u64>) -> Result<Access, Problem> {
        let generation = session.generation;
        let signed_in = self.signed_in(session).await?;
        // Several requests can have been refused with the same token.
        if refused == Some(generation) {
            signed_in.access = None;
        }
        self.save(signed_in).await?;
        let refresh_token = signed_in.kept.refresh_token.clone();
        let refresh_token = refresh_token.ok_or(Problem::SignInAgain)?;
        if let Some((token, end)) = &signed_in.access
            && *end > Instant::now() + MARGIN
        {
            return Ok(Access {
                token: token.clone(),
                generation,
            });
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", &signed_in.kept.client_id),
            ("refresh_token", &refresh_token),
            ("resource", RESOURCE),
        ];
        match self.exchange(&form, &[&refresh_token]).await {
            Ok(tokens) => {
                let (token, end) = tokens.access();
                signed_in.access = Some((token.clone(), end));
                if tokens.refresh_token.is_some() {
                    signed_in.kept.refresh_token = tokens.refresh_token;
                    signed_in.unsaved = true;
                }
                // Stored first: the old refresh token does not work any more.
                let saved = self.save(signed_in).await;
                session.generation += 1;
                saved?;
                Ok(Access {
                    token,
                    generation: session.generation,
                })
            }
            Err(TokenProblem::Refused(code)) if SIGN_IN_ENDED.contains(&code.as_str()) => {
                signed_in.kept.refresh_token = None;
                signed_in.unsaved = true;
                self.save(signed_in).await?;
                Err(Problem::SignInAgain)
            }
            Err(TokenProblem::Refused(code)) => Err(by_code(&code).unwrap_or(Problem::Failed)),
            Err(TokenProblem::Other(problem)) => Err(problem),
        }
    }

    async fn save(&self, signed_in: &mut SignedIn) -> Result<(), Problem> {
        if signed_in.unsaved {
            self.keep(&signed_in.kept).await?;
            signed_in.unsaved = false;
        }
        Ok(())
    }

    async fn host(&self) -> Result<String, Problem> {
        let kept = self.keys.read(HOST).await?;
        if let Some(host) = kept.and_then(|host| Uuid::try_parse_ascii(&host).ok()) {
            return Ok(host.urn().to_string());
        }
        let host = Uuid::new_v4();
        self.keys.write(HOST, host.to_string().into_bytes()).await?;
        Ok(host.urn().to_string())
    }

    fn address(
        &self,
        attempt: &Attempt,
        client_id: Option<&str>,
        host: &str,
    ) -> Result<String, Problem> {
        let mut address = Url::parse(AUTHORIZE).map_err(|_| Problem::SignInFailed)?;
        let mut query = address.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", client_id.unwrap_or(REGISTRATION))
            .append_pair("redirect_uri", &attempt.redirect)
            .append_pair("scope", SCOPES)
            .append_pair("resource", RESOURCE)
            .append_pair("state", &attempt.state)
            .append_pair("nonce", &attempt.nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &attempt.challenge())
            .append_pair("ext_agent_host_id", host);
        if client_id.is_none() {
            query.append_pair("agent_name_hint", "Korrigio Agent");
        }
        drop(query);
        Ok(address.into())
    }

    async fn exchange(
        &self,
        form: &[(&str, &str)],
        secrets: &[&str],
    ) -> Result<Tokens, TokenProblem> {
        let post = self.http.post(&self.endpoints.token);
        let post = post.map_err(TokenProblem::Other)?.form(form);
        let response = send_short(post).await.map_err(TokenProblem::Other)?;
        if !response.status().is_success() {
            let refusal = Refusal::read(response).await;
            refusal.log("the exchange of ChatGPT tokens", secrets);
            return Err(match refusal.status {
                400 | 401 | 403 => TokenProblem::Refused(refusal.code),
                _ => TokenProblem::Other(classify(&refusal, false)),
            });
        }
        let body = read_short(response).await.map_err(TokenProblem::Other)?;
        let tokens = serde_json::from_slice::<Tokens>(&body).ok();
        tokens
            .filter(|tokens| !tokens.access_token.is_empty())
            .ok_or_else(|| {
                log("OpenAI answered without usable tokens", &[]);
                TokenProblem::Other(Problem::Failed)
            })
    }

    async fn revoke(&self, client_id: &str, token: &str) -> bool {
        let form = [
            ("token", token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ];
        let Ok(post) = self.http.post(&self.endpoints.revoke) else {
            return false;
        };
        let post: RequestBuilder = post.form(&form).timeout(REVOKING);
        match post.send().await {
            Ok(response) if response.status().is_success() => true,
            Ok(response) => {
                let refusal = Refusal::read(response).await;
                refusal.log("ending the sign-in at OpenAI", &[token]);
                false
            }
            Err(error) => {
                unreachable(&error);
                false
            }
        }
    }
}

/// The request in the shape for which OpenAI remembers the beginning of a chat: the instructions as the first message
/// and the chat as key. The plan accepts the app's tools only in a namespace.
fn body(request: &Request<'_>) -> Value {
    let mut input = vec![json!({ "role": "developer", "content": request.instructions })];
    for message in request.messages {
        match message {
            Message::Teacher(said) => input
                .push(json!({ "role": "user", "content": content(&said.texts(), &said.pictures) })),
            Message::App(note) => {
                input.push(json!({ "role": "user", "content": format!("{FROM_APP}{note}") }));
            }
            Message::Model(round) => {
                input.extend(round.items_for(request.choice.model, foreign_text, foreign_call));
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
        let functions: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                    // Strict schemas cannot have optional arguments.
                    "strict": false,
                })
            })
            .collect();
        tools.push(json!({
            "type": "namespace",
            "name": NAMESPACE,
            "description": "Work with the teacher's files.",
            "tools": functions,
        }));
    }
    let mut body = json!({
        "model": request.choice.model.id(),
        "reasoning": { "effort": request.choice.effort.level() },
        "input": input,
        "store": false,
        "stream": true,
        "include": ["reasoning.encrypted_content"],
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

/// A call of another model. It has no `id`: with one, OpenAI asks for the thoughts that belong to it.
fn foreign_call((_, call): (usize, &ToolCall)) -> Value {
    json!({
        "type": "function_call", "call_id": call.id, "namespace": NAMESPACE, "name": call.name,
        "arguments": call.arguments,
    })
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
    token: &str,
) -> Result<bool, Problem> {
    let refused = |error: &Value| {
        let refusal = Refusal::from_body(error);
        refusal.log("an answer of ChatGPT", &[token]);
        classify(&refusal, web_search)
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
            log(&format!("ChatGPT stopped early: {reason}"), &[token]);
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

/// What a code of OpenAI means, where the code alone says it.
fn by_code(code: &str) -> Option<Problem> {
    Some(match code {
        "subscription_sharing_usage_limit_exceeded" | "insufficient_quota" => Problem::LimitReached,
        "subscription_sharing_user_not_eligible" => Problem::NotEligible,
        "subscription_sharing_usage_unavailable"
        | "subscription_sharing_user_unavailable"
        | "server_error"
        | "server_is_overloaded" => Problem::Overloaded,
        "rate_limit_exceeded" => Problem::RateLimited,
        "model_not_found" => Problem::ModelUnavailable,
        "context_length_exceeded" => Problem::TooLong,
        "content_policy_violation" => Problem::Blocked,
        _ => return None,
    })
}

fn classify(refusal: &Refusal, web_search: bool) -> Problem {
    let Refusal { status, param, .. } = refusal;
    let about_search = param.starts_with("tools[0]") || refusal.all.contains("web_search");
    if web_search && matches!(status, 0 | 400 | 403) && about_search {
        return Problem::SearchUnavailable;
    }
    if matches!(status, 0 | 400 | 403 | 404) {
        // The only thing that the app sets there is how thoroughly the model thinks.
        if param.starts_with("reasoning") {
            return Problem::EffortUnavailable;
        }
        if param == "model" {
            return Problem::ModelUnavailable;
        }
    }
    if let Some(problem) = by_code(&refusal.code) {
        return problem;
    }
    match status {
        // With a code it is about the request, without one about the plan, the country or the school's rules.
        403 if refusal.code.is_empty() => Problem::NotEligible,
        413 => Problem::TooLong,
        429 => Problem::RateLimited,
        408 | 500.. => Problem::Overloaded,
        _ => Problem::Failed,
    }
}
