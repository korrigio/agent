//! One sign-in with ChatGPT in the browser: the address that is opened, the page on this computer to which the browser
//! comes back, and who signed in.
//!
//! Based on `src-tauri/src/oauth_pkce.rs` and `src-tauri/src/coach/chatgpt.rs` of ChessRiddle Studio,
//! Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-23: one service, one attempt at a time, German pages.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::Problem;
use super::http::log;

/// The only path that OpenAI accepts here. The port may be a different one each time.
const PATH: &str = "/auth/callback";

/// What the browser brings back after the teacher agreed.
pub(super) struct Grant {
    pub(super) code: String,
    /// Only after the first sign-in, when OpenAI registers this app on this computer.
    pub(super) client_id: Option<String>,
}

type Waiting = Mutex<Option<oneshot::Sender<Result<Grant, Problem>>>>;

pub(super) struct Attempt {
    pub(super) redirect: String,
    pub(super) state: String,
    pub(super) nonce: String,
    /// Proves at the end that the sign-in was started here.
    pub(super) verifier: String,
    came_back: oneshot::Receiver<Result<Grant, Problem>>,
    shutdown: CancellationToken,
    server: JoinHandle<()>,
}

impl Attempt {
    /// Waits for the browser at the first of these ports that is free. 0 is any port.
    pub(super) async fn start(ports: &[u16]) -> Result<Self, Problem> {
        let mut listener = None;
        for &port in ports {
            match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(bound) => {
                    listener = Some(bound);
                    break;
                }
                Err(error) => log(&format!("port {port} is not free: {error}"), &[]),
            }
        }
        let listener = listener.ok_or(Problem::SignInFailed)?;
        let address = listener.local_addr().map_err(|_| Problem::SignInFailed)?;
        let (sender, came_back) = oneshot::channel();
        let state = random();
        let waiting: Arc<Waiting> = Arc::new(Mutex::new(Some(sender)));
        let router = Router::new()
            .route(PATH, get(answer_browser))
            .with_state((state.clone(), waiting));
        let shutdown = CancellationToken::new();
        let stopped = shutdown.clone().cancelled_owned();
        let server = tokio::spawn(async move {
            let served = axum::serve(listener, router).with_graceful_shutdown(stopped);
            if let Err(error) = served.await {
                log(&format!("the page for the sign-in failed: {error}"), &[]);
            }
        });
        Ok(Self {
            redirect: format!("http://{address}{PATH}"),
            state,
            nonce: random(),
            verifier: random(),
            came_back,
            shutdown,
            server,
        })
    }

    pub(super) fn challenge(&self) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier))
    }

    /// Waits until the browser comes back.
    pub(super) async fn grant(
        &mut self,
        time: Duration,
        cancellation: &CancellationToken,
    ) -> Result<Grant, Problem> {
        let grant = tokio::select! {
            biased;
            () = cancellation.cancelled() => Err(Problem::Cancelled),
            came_back = tokio::time::timeout(time, &mut self.came_back) => match came_back {
                Ok(Ok(grant)) => grant,
                _ => {
                    log("nobody finished the sign-in in the browser", &[]);
                    Err(Problem::SignInFailed)
                }
            },
        };
        // The browser still gets its page.
        self.shutdown.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(1), &mut self.server).await;
        grant
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// 64 characters with 244 random bits.
fn random() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

async fn answer_browser(
    State((state, waiting)): State<(String, Arc<Waiting>)>,
    Query(mut query): Query<HashMap<String, String>>,
) -> (StatusCode, Html<String>) {
    let page = |text: &str| {
        Html(format!(
            "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\"><title>Korrigio Agent</title>\
             <body style=\"font: 1.25rem/1.5 sans-serif; margin: 4rem\"><p>{text}</p></body></html>"
        ))
    };
    // Any program and any web page can call this address. Only the browser of this attempt knows its state.
    let sender = if query.get("state") == Some(&state) {
        let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.take()
    } else {
        None
    };
    let Some(sender) = sender else {
        let text =
            "Diese Anmeldung ist nicht mehr gültig. Starte sie in Korrigio Agent noch einmal.";
        return (StatusCode::BAD_REQUEST, page(text));
    };
    let (grant, text) = match (query.remove("code"), query.get("error")) {
        (Some(code), None) => {
            let client_id = query.remove("client_id");
            let text = "Im Browser ist alles erledigt. Wechsle zurück zu Korrigio Agent.";
            (Ok(Grant { code, client_id }), text)
        }
        (_, error) => {
            let error = error.map_or("no code", String::as_str);
            log(&format!("the browser came back with: {error}"), &[&state]);
            let text = "Du hast dich nicht angemeldet. Wechsle zurück zu Korrigio Agent.";
            (Err(Problem::SignInFailed), text)
        }
    };
    let _ = sender.send(grant);
    (StatusCode::OK, page(text))
}

pub(super) struct Identity {
    pub(super) subject: String,
    pub(super) email: Option<String>,
}

/// Who signed in. `nonce`: what the address of the sign-in contained, if the service gives it back. The ID token came directly from the service over an encrypted connection a moment ago, so its signature
/// is not checked (OpenID Connect Core 3.1.3.7), nor is its expiry, because the computer's clock can be wrong.
/// The error names the check that failed, never a content.
pub(super) fn identity(
    id_token: &str,
    issuer: &str,
    client_id: &str,
    nonce: Option<&str>,
) -> Result<Identity, &'static str> {
    let claims = id_token.split('.').nth(1);
    let claims =
        claims.and_then(|claims| URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok());
    let claims: Value = claims
        .and_then(|claims| serde_json::from_slice(&claims).ok())
        .ok_or("readable")?;
    let text = |name: &str| claims.get(name).and_then(Value::as_str);
    let for_this_app = match &claims["aud"] {
        Value::Array(audiences) => audiences.iter().any(|audience| audience == client_id),
        audience => audience == client_id,
    };
    if text("iss") != Some(issuer) {
        Err("issuer")
    } else if !for_this_app {
        Err("audience")
    } else if nonce.is_some() && text("nonce") != nonce {
        Err("nonce")
    } else {
        Ok(Identity {
            subject: text("sub").ok_or("subject")?.to_owned(),
            email: text("email").map(str::to_owned),
        })
    }
}
