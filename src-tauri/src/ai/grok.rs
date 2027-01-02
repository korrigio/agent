//! Grok with the plan of the teacher: the sign-in with a code, and what is different in its Responses API.
//!
//! The service has no sign-in of its own for other apps. This is the one of its command-line program, which it also recommends for
//! open-source apps (<https://grok.com/news/grok-hermes>). It did not name this one, so it can stop working, and the window calls it
//! experimental.
//!
//! Based on `src-tauri/src/coach/grok.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2027-01-02: fixed
//! addresses, one account, pictures from tools, web search.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::chat::{OnText, Request, Round};
use super::http::{Http, Refusal, log, read_short, send_short, unless_cancelled};
use super::responses::{self, Dialect, THOUGHTS};
use super::session::{Provider, Session, TokenProblem, Tokens};
use super::{Account, Problem};
use crate::key_store::Keys;

/// The entry in the key store.
const ACCOUNT: &str = "grok";

/// The public client of the command-line program. It has no secret.
const CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
const ISSUER: &str = "https://auth.x.ai";
const SCOPES: &str = "openid profile email offline_access grok-cli:access api:access";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// Seconds between two questions whether the teacher has agreed.
const USUAL_PACE: u64 = 5;
const SLOWEST_PACE: u64 = 30;
/// What is added when the service wants it, has too much to do or cannot be reached.
const SLOWER: u64 = 5;
/// The teacher does not get more seconds than this, however long the code is valid.
const LONGEST_WAIT: u64 = 15 * 60;
const MAX_CODE: usize = 32;

#[derive(Clone)]
pub(super) struct Endpoints {
    pub(super) code: String,
    pub(super) token: String,
    pub(super) revoke: String,
    pub(super) responses: String,
    /// Tests have a shorter one.
    pub(super) second: Duration,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            code: format!("{ISSUER}/oauth2/device/code"),
            token: format!("{ISSUER}/oauth2/token"),
            revoke: format!("{ISSUER}/oauth2/revoke"),
            responses: "https://api.x.ai/v1/responses".into(),
            second: Duration::from_secs(1),
        }
    }
}

impl Endpoints {
    pub(super) fn at(origin: &str) -> Self {
        Self {
            code: format!("{origin}/grok/code"),
            token: format!("{origin}/grok/token"),
            revoke: format!("{origin}/grok/revoke"),
            responses: format!("{origin}/grok/responses"),
            second: Duration::from_millis(2),
        }
    }
}

/// What the teacher needs to agree in the browser.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SignInCode {
    /// The page shows it as well, so that the teacher can compare them.
    pub code: String,
    pub address: String,
}

/// A sign-in that waits for the teacher.
#[derive(Deserialize)]
struct Device {
    /// Who has it gets the tokens.
    device_code: String,
    user_code: String,
    verification_uri: String,
    verification_uri_complete: Option<String>,
    expires_in: u64,
    interval: Option<u64>,
}

impl Device {
    /// What is shown of it, if the teacher can agree to it at all. The service could name any page and any text.
    fn shown(&self) -> Option<SignInCode> {
        let code = &self.user_code;
        let is_code = (1..=MAX_CODE).contains(&code.len())
            && code
                .chars()
                .all(|sign| sign.is_ascii_alphanumeric() || sign == '-');
        let page = self.verification_uri_complete.as_ref();
        let address = Url::parse(page.unwrap_or(&self.verification_uri)).ok()?;
        let is_own = address.scheme() == "https"
            && address
                .host_str()
                .is_some_and(|host| host == "x.ai" || host.ends_with(".x.ai"));
        let is_open = !self.device_code.is_empty() && self.expires_in > 0;
        (is_code && is_own && is_open).then(|| SignInCode {
            code: code.clone(),
            address: address.into(),
        })
    }
}

pub(super) struct Grok {
    http: Arc<Http>,
    endpoints: Endpoints,
    session: Session,
    dialect: Dialect,
}

impl Grok {
    pub(super) fn new(http: Arc<Http>, endpoints: Endpoints, keys: Keys) -> Self {
        let provider = Provider {
            name: "Grok",
            entry: ACCOUNT,
            issuer: ISSUER,
            token: endpoints.token.clone(),
            revoke: endpoints.revoke.clone(),
            resource: None,
            // The codes are not documented. A refresh token works only once, so nothing else would help.
            has_ended: |refusal| matches!(refusal.status, 400 | 401),
            problem: |refusal| by_status(refusal.status).unwrap_or(Problem::Failed),
        };
        let dialect = Dialect {
            name: "Grok",
            address: endpoints.responses.clone(),
            namespace: None,
            // Otherwise links stand in the middle of the text. The sources come beside it in any case.
            include: &[THOUGHTS, "no_inline_citations"],
            chat_headers: &[],
            is_about_token,
            classify,
        };
        Self {
            session: Session::new(http.clone(), provider, keys),
            http,
            endpoints,
            dialect,
        }
    }

    pub(super) async fn account(&self) -> Account {
        self.session.account().await
    }

    /// Signs in with a code. `show` gets it with the page on which the teacher agrees.
    pub(super) async fn sign_in(
        &self,
        show: impl FnOnce(SignInCode),
        cancellation: &CancellationToken,
    ) -> Result<(), Problem> {
        let known = self.session.known().await?;
        let device = unless_cancelled(cancellation, self.device()).await??;
        let shown = device.shown().ok_or_else(|| {
            log("Grok named a code or a page that cannot be used", &[]);
            Problem::SignInFailed
        })?;
        show(shown);
        let seconds = u32::try_from(device.expires_in.min(LONGEST_WAIT)).unwrap_or(u32::MAX);
        let time = self.endpoints.second * seconds;
        let agreed = tokio::time::timeout(time, self.agreed(&device));
        let tokens = unless_cancelled(cancellation, agreed).await?;
        let tokens = tokens.unwrap_or_else(|_| {
            log("nobody finished the sign-in with Grok", &[]);
            Err(Problem::SignInFailed)
        })?;
        self.session.begin(known, CLIENT_ID, None, &tokens).await
    }

    async fn device(&self) -> Result<Device, Problem> {
        let form = [("client_id", CLIENT_ID), ("scope", SCOPES)];
        let response = send_short(self.http.post(&self.endpoints.code)?.form(&form)).await?;
        if !response.status().is_success() {
            let refusal = Refusal::read(response).await;
            refusal.log("a code for the sign-in with Grok", &[]);
            return Err(by_status(refusal.status).unwrap_or(Problem::SignInFailed));
        }
        serde_json::from_slice(&read_short(response).await?).map_err(|_| {
            log("Grok answered without a usable code", &[]);
            Problem::SignInFailed
        })
    }

    /// Asks until the teacher has agreed or refused. A disturbance only means to ask again.
    async fn agreed(&self, device: &Device) -> Result<Tokens, Problem> {
        let form = [
            ("grant_type", DEVICE_GRANT),
            ("client_id", CLIENT_ID),
            ("device_code", &device.device_code),
        ];
        let mut pace = device.interval.unwrap_or(USUAL_PACE).clamp(1, SLOWEST_PACE);
        loop {
            tokio::time::sleep(self.endpoints.second * u32::try_from(pace).unwrap_or(1)).await;
            let refusal = match self.session.exchange(&form).await {
                Ok(tokens) => return Ok(tokens),
                Err(TokenProblem::Other(Problem::Unreachable)) => {
                    pace = (pace + SLOWER).min(SLOWEST_PACE);
                    continue;
                }
                Err(TokenProblem::Other(_)) => return Err(Problem::SignInFailed),
                Err(TokenProblem::Refused(refusal)) => refusal,
            };
            match (refusal.code.as_str(), refusal.status) {
                ("authorization_pending", _) => {}
                ("slow_down", _) | (_, 429) => pace = (pace + SLOWER).min(SLOWEST_PACE),
                (_, 408 | 500..) => {}
                _ => {
                    refusal.log("the sign-in with Grok", &[&device.device_code]);
                    return Err(Problem::SignInFailed);
                }
            }
        }
    }

    /// Forgets the account. Returns whether the service confirmed that the sign-in has ended there as well.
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
}

/// An old token is also refused with 403, with words of its own (seen in Hermes).
fn is_about_token(refusal: &Refusal) -> bool {
    let says = |words| refusal.all.contains(words);
    let is_old =
        says("[wke=unauthenticated:") || says("oauth2 access token could not be validated");
    refusal.status == 401 || (refusal.status == 403 && is_old)
}

/// What a status means on its own.
fn by_status(status: u16) -> Option<Problem> {
    Some(match status {
        // This plan may not be used from other apps.
        403 => Problem::NotEligible,
        413 => Problem::TooLong,
        429 => Problem::RateLimited,
        408 | 500.. => Problem::Overloaded,
        _ => return None,
    })
}

/// The codes are the same for very different things, so that often only the words say what was refused.
fn classify(refusal: &Refusal, web_search: bool) -> Problem {
    // It was refused again with a new token.
    if is_about_token(refusal) {
        return Problem::Failed;
    }
    let Refusal { status, code, .. } = refusal;
    let says = |words| refusal.all.contains(words);
    match status {
        0 | 400 | 413 | 422 if says("input_too_large") => Problem::TooLong,
        0 | 400 | 403 | 422 if web_search && says("web_search") => Problem::SearchUnavailable,
        0 | 400 | 422 if says("reasoning effort") => Problem::EffortUnavailable,
        // What the plan allows is used up (seen in ChessRiddle Studio).
        0 | 403 | 429 if says("credits") => Problem::LimitReached,
        0 | 404 if code == "not-found" => Problem::ModelUnavailable,
        &status => by_status(status).unwrap_or(Problem::Failed),
    }
}
