//! ChatGPT with the plan of the teacher ("Sign in with ChatGPT" for open-source apps): the sign-in, its tokens, and
//! the Responses API. Documentation: <https://developers.openai.com/siwc/token-sharing-open-source>.
//!
//! Based on `src-tauri/src/coach/chatgpt.rs`, `accounts.rs`, `responses.rs` and `src-tauri/src/infra/token_session.rs`
//! of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-23: one account. Changed on
//! 2027-01-02: what Grok needs as well is in `session.rs` and `responses.rs`.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use super::chat::{OnText, Request, Round};
use super::http::{Http, Refusal, log};
use super::responses::{self, Dialect, THOUGHTS};
use super::session::{Provider, Session, TokenProblem};
use super::sign_in::Attempt;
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

pub(super) struct ChatGpt {
    http: Arc<Http>,
    endpoints: Endpoints,
    keys: Keys,
    session: Session,
    dialect: Dialect,
}

impl ChatGpt {
    pub(super) fn new(http: Arc<Http>, endpoints: Endpoints, keys: Keys) -> Self {
        let provider = Provider {
            name: "ChatGPT",
            entry: ACCOUNT,
            issuer: ISSUER,
            token: endpoints.token.clone(),
            revoke: endpoints.revoke.clone(),
            resource: Some(RESOURCE),
            has_ended: |refusal| {
                is_refused(refusal) && SIGN_IN_ENDED.contains(&refusal.code.as_str())
            },
            problem: |refusal| refused_tokens(refusal, Problem::Failed),
        };
        let dialect = Dialect {
            name: "ChatGPT",
            address: endpoints.responses.clone(),
            namespace: Some(NAMESPACE),
            include: &[THOUGHTS],
            // Without these two OpenAI reads the whole chat anew each time (measured in ChessRiddle Studio).
            chat_headers: &["session-id", "thread-id"],
            is_about_token: |refusal| refusal.status == 401,
            classify,
        };
        Self {
            session: Session::new(http.clone(), provider, keys.clone()),
            http,
            endpoints,
            keys,
            dialect,
        }
    }

    pub(super) async fn account(&self) -> Account {
        self.session.account().await
    }

    /// Signs in with the browser. `show` gets the address to open.
    pub(super) async fn sign_in(
        &self,
        show: impl FnOnce(&str),
        cancellation: &CancellationToken,
    ) -> Result<(), Problem> {
        // After a sign-in has expired, the app stays the one that OpenAI registered.
        let known = self.session.known().await?;
        let host = self.host().await?;
        let mut attempt = Attempt::start(self.endpoints.ports).await?;
        let client_id = known.as_ref().map(|known| known.client_id.as_str());
        show(&address(&attempt, client_id, &host)?);
        let grant = attempt.grant(self.endpoints.patience, cancellation).await?;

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
        let tokens = match self.session.exchange(&form).await {
            Ok(tokens) => tokens,
            Err(TokenProblem::Other(problem)) => return Err(problem),
            Err(TokenProblem::Refused(refusal)) => {
                refusal.log("the exchange of ChatGPT tokens", &secrets);
                // This is how OpenAI refuses an account without a paid plan (seen in ChessRiddle Studio).
                if is_refused(&refusal) && refusal.code == "invalid_grant" {
                    return Err(Problem::NotEligible);
                }
                return Err(refused_tokens(&refusal, Problem::SignInFailed));
            }
        };
        let scopes = tokens.scope.as_deref().unwrap_or_default();
        if !scopes.split(' ').any(|scope| scope == USE_PLAN) {
            log("the sign-in does not allow to use the plan", &[]);
            return Err(Problem::NotEligible);
        }
        let nonce = Some(attempt.nonce.as_str());
        self.session.begin(known, &client_id, nonce, &tokens).await
    }

    /// Forgets the account. Returns whether OpenAI confirmed that the sign-in has ended there as well.
    pub(super) async fn disconnect(&self) -> Result<bool, Problem> {
        self.session.disconnect().await
    }

    pub(super) async fn round(
        &self,
        request: &Request<'_>,
        on_text: &mut OnText<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Round, Problem> {
        let (http, session, dialect) = (&self.http, &self.session, &self.dialect);
        responses::round(http, session, dialect, request, on_text, cancellation).await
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
}

fn address(attempt: &Attempt, client_id: Option<&str>, host: &str) -> Result<String, Problem> {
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

/// The token endpoint did not want what it got. Any other status is about the service.
fn is_refused(refusal: &Refusal) -> bool {
    matches!(refusal.status, 400 | 401 | 403)
}

/// Why there are no tokens. `otherwise` is for a code that says nothing.
fn refused_tokens(refusal: &Refusal, otherwise: Problem) -> Problem {
    if is_refused(refusal) {
        by_code(&refusal.code).unwrap_or(otherwise)
    } else {
        classify(refusal, false)
    }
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
