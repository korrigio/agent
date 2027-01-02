//! A sign-in with the plan of the teacher while the app runs, for every service that has one: its tokens, and what the key store
//! keeps of it.
//!
//! Based on `src-tauri/src/coach/accounts.rs` and `src-tauri/src/infra/token_session.rs` of ChessRiddle Studio, Copyright (C) 2026
//! Felix Beck, GPL-3.0. Changed on 2026-12-23: one account, a lock instead of a worker. Changed on 2027-01-02: out of
//! `chatgpt.rs`, for two services.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::RequestBuilder;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::http::{Http, Refusal, log, read_short, send_short, unreachable};
use super::sign_in::identity;
use super::{Account, Problem};
use crate::key_store::Keys;

/// An access token with less time left is replaced first.
const MARGIN: Duration = Duration::from_secs(60);
const REVOKING: Duration = Duration::from_secs(10);
/// A longer life of an access token is not believed.
const LONGEST_ACCESS: Duration = Duration::from_secs(24 * 60 * 60);

/// In what the services differ.
pub(super) struct Provider {
    /// For the log.
    pub(super) name: &'static str,
    /// The entry in the key store.
    pub(super) entry: &'static str,
    /// Who writes the ID tokens.
    pub(super) issuer: &'static str,
    /// Where tokens are exchanged, and where a sign-in is ended.
    pub(super) token: String,
    pub(super) revoke: String,
    /// For what the tokens are, if the service wants to know it.
    pub(super) resource: Option<&'static str>,
    /// Whether only a new sign-in helps after this refusal of a refresh.
    pub(super) has_ended: fn(&Refusal) -> bool,
    /// What any other refusal of a refresh means.
    pub(super) problem: fn(&Refusal) -> Problem,
}

/// What is kept in the key store.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Kept {
    pub(super) client_id: String,
    subject: String,
    email: Option<String>,
    /// Missing when the service ended the sign-in.
    refresh_token: Option<String>,
}

struct SignedIn {
    kept: Kept,
    /// The key store does not have the newest state yet.
    unsaved: bool,
    access: Option<(String, Instant)>,
}

#[derive(Default)]
struct State {
    signed_in: Option<SignedIn>,
    /// Counts the access tokens, so that a refused one is replaced only once.
    generation: u64,
}

/// A token for the requests.
pub(super) struct Access {
    pub(super) token: String,
    pub(super) generation: u64,
}

/// What the token endpoint answers.
#[derive(Deserialize)]
pub(super) struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    id_token: Option<String>,
    pub(super) scope: Option<String>,
}

impl Tokens {
    fn access(&self) -> (String, Instant) {
        let time = Duration::from_secs(self.expires_in).min(LONGEST_ACCESS);
        (self.access_token.clone(), Instant::now() + time)
    }
}

/// Why there are no new tokens. Who asked for them logs a refusal: it can be a normal answer.
pub(super) enum TokenProblem {
    Refused(Box<Refusal>),
    Other(Problem),
}

#[derive(Clone)]
pub(super) struct Session(Arc<Inner>);

struct Inner {
    http: Arc<Http>,
    provider: Provider,
    keys: Keys,
    /// Held while tokens are exchanged or stored: a refresh token works only once.
    state: Mutex<State>,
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

impl Session {
    pub(super) fn new(http: Arc<Http>, provider: Provider, keys: Keys) -> Self {
        Self(Arc::new(Inner {
            http,
            provider,
            keys,
            state: Mutex::default(),
        }))
    }

    pub(super) async fn account(&self) -> Account {
        let mut state = self.0.state.lock().await;
        match self.0.signed_in(&mut state).await {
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

    /// Who has signed in before, also when that has expired.
    pub(super) async fn known(&self) -> Result<Option<Kept>, Problem> {
        let mut state = self.0.state.lock().await;
        match self.0.signed_in(&mut state).await {
            Ok(signed_in) => Ok(Some(signed_in.kept.clone())),
            Err(Problem::NotConnected) => Ok(None),
            Err(problem) => Err(problem),
        }
    }

    /// Stores a new sign-in with its first tokens, if they are for this app. `known`: who has signed in before. `nonce`: see
    /// `identity`.
    pub(super) async fn begin(
        &self,
        known: Option<Kept>,
        client_id: &str,
        nonce: Option<&str>,
        tokens: &Tokens,
    ) -> Result<(), Problem> {
        let Provider { name, issuer, .. } = self.0.provider;
        let (Some(id_token), Some(refresh_token)) = (&tokens.id_token, &tokens.refresh_token)
        else {
            log(
                &format!("the sign-in with {name} came without all tokens"),
                &[],
            );
            return Err(Problem::SignInFailed);
        };
        let who = identity(id_token, issuer, client_id, nonce).map_err(|check| {
            log(
                &format!("the ID token of {name} failed the check: {check}"),
                &[],
            );
            Problem::SignInFailed
        })?;
        if known.is_some_and(|known| known.subject != who.subject) {
            log(
                &format!("somebody else signed in with {name} than before"),
                &[],
            );
            return Err(Problem::OtherAccount);
        }
        let signed_in = SignedIn {
            kept: Kept {
                client_id: client_id.to_owned(),
                subject: who.subject,
                email: who.email,
                refresh_token: Some(refresh_token.clone()),
            },
            unsaved: false,
            access: Some(tokens.access()),
        };
        let inner = self.0.clone();
        to_the_end(async move {
            let mut state = inner.state.lock().await;
            inner.keep(&signed_in.kept).await?;
            state.generation += 1;
            state.signed_in = Some(signed_in);
            Ok(())
        })
        .await
    }

    /// Forgets the account. Returns whether the service confirmed that the sign-in has ended there as well.
    pub(super) async fn disconnect(&self) -> Result<bool, Problem> {
        let inner = self.0.clone();
        to_the_end(async move {
            let mut state = inner.state.lock().await;
            let kept = inner.signed_in(&mut state).await;
            let kept = kept.map(|signed_in| signed_in.kept.clone());
            inner.keys.delete(inner.provider.entry).await?;
            state.signed_in = None;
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
    pub(super) async fn access(&self, refused: Option<u64>) -> Result<Access, Problem> {
        let inner = self.0.clone();
        to_the_end(async move {
            let mut state = inner.state.lock().await;
            inner.access(&mut state, refused).await
        })
        .await
    }

    pub(super) async fn exchange(&self, form: &[(&str, &str)]) -> Result<Tokens, TokenProblem> {
        self.0.exchange(form).await
    }
}

impl Inner {
    /// The sign-in, read from the key store at the first use.
    async fn signed_in<'a>(&self, state: &'a mut State) -> Result<&'a mut SignedIn, Problem> {
        if state.signed_in.is_none() {
            let kept = self.keys.read(self.provider.entry).await?;
            let kept = kept.ok_or(Problem::NotConnected)?;
            let kept = serde_json::from_slice(&kept).map_err(|_| {
                log("the stored sign-in cannot be understood", &[]);
                Problem::KeyStore
            })?;
            state.signed_in = Some(SignedIn {
                kept,
                unsaved: false,
                access: None,
            });
        }
        state.signed_in.as_mut().ok_or(Problem::NotConnected)
    }

    async fn keep(&self, kept: &Kept) -> Result<(), Problem> {
        let kept = serde_json::to_vec(kept).map_err(|_| Problem::Failed)?;
        Ok(self.keys.write(self.provider.entry, kept).await?)
    }

    async fn access(&self, state: &mut State, refused: Option<u64>) -> Result<Access, Problem> {
        let generation = state.generation;
        let signed_in = self.signed_in(state).await?;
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
        let mut form = vec![
            ("grant_type", "refresh_token"),
            ("client_id", &signed_in.kept.client_id),
            ("refresh_token", &refresh_token),
        ];
        form.extend(
            self.provider
                .resource
                .map(|resource| ("resource", resource)),
        );
        match self.exchange(&form).await {
            Ok(tokens) => {
                let (token, end) = tokens.access();
                signed_in.access = Some((token.clone(), end));
                if tokens.refresh_token.is_some() {
                    signed_in.kept.refresh_token = tokens.refresh_token;
                    signed_in.unsaved = true;
                }
                // Stored first: the old refresh token does not work any more.
                let saved = self.save(signed_in).await;
                state.generation += 1;
                saved?;
                Ok(Access {
                    token,
                    generation: state.generation,
                })
            }
            Err(TokenProblem::Refused(refusal)) => {
                let step = format!("a new token of {}", self.provider.name);
                refusal.log(&step, &[&refresh_token]);
                if !(self.provider.has_ended)(&refusal) {
                    return Err((self.provider.problem)(&refusal));
                }
                signed_in.kept.refresh_token = None;
                signed_in.unsaved = true;
                self.save(signed_in).await?;
                Err(Problem::SignInAgain)
            }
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

    async fn exchange(&self, form: &[(&str, &str)]) -> Result<Tokens, TokenProblem> {
        let post = self.http.post(&self.provider.token);
        let post = post.map_err(TokenProblem::Other)?.form(form);
        let response = send_short(post).await.map_err(TokenProblem::Other)?;
        if !response.status().is_success() {
            let refusal = Refusal::read(response).await;
            return Err(TokenProblem::Refused(Box::new(refusal)));
        }
        let body = read_short(response).await.map_err(TokenProblem::Other)?;
        let tokens = serde_json::from_slice::<Tokens>(&body).ok();
        tokens
            .filter(|tokens| !tokens.access_token.is_empty())
            .ok_or_else(|| {
                let name = self.provider.name;
                log(&format!("{name} answered without usable tokens"), &[]);
                TokenProblem::Other(Problem::Failed)
            })
    }

    async fn revoke(&self, client_id: &str, token: &str) -> bool {
        let form = [
            ("token", token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ];
        let Ok(post) = self.http.post(&self.provider.revoke) else {
            return false;
        };
        let post: RequestBuilder = post.form(&form).timeout(REVOKING);
        match post.send().await {
            Ok(response) if response.status().is_success() => true,
            Ok(response) => {
                let refusal = Refusal::read(response).await;
                let step = format!("ending the sign-in with {}", self.provider.name);
                refusal.log(&step, &[token]);
                false
            }
            Err(error) => {
                unreachable(&error);
                false
            }
        }
    }
}
