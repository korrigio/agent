//! The connections to the AI services: the teacher's accounts, and one round of a chat with any of them.
//!
//! Secrets are only in the key store of the system. They are never shown in the window and never logged.

mod chat;
mod chatgpt;
mod gemini;
mod grok;
mod http;
mod marks;
mod own;
mod responses;
mod session;
mod sign_in;
mod sse;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;

pub use chat::{
    Message, OnText, Picture, PictureFormat, Request, Round, Source, Tool, ToolCall, ToolResult,
    Usage,
};
use chatgpt::ChatGpt;
use gemini::Gemini;
use grok::Grok;
pub use grok::SignInCode;
use http::{Http, Limits};
pub(crate) use marks::without_marks;
use own::Own;
pub use own::{OwnModel, OwnServer};

use crate::key_store::{self, KeyStore, Keys};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Service {
    ChatGpt,
    Gemini,
    /// Experimental.
    Grok,
    /// The one model that the teacher has connected with its address.
    Own,
}

/// The models that the teacher can choose. `src/models.ts` has their names and says what speaks for each of them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Model {
    Astra,
    Sol,
    Helium,
    /// Only with billing.
    Neon,
    Grok46,
    Grok47,
    /// Which one it is says the connection.
    Own,
}

impl Model {
    pub fn service(self) -> Service {
        match self {
            Self::Astra | Self::Sol => Service::ChatGpt,
            Self::Helium | Self::Neon => Service::Gemini,
            Self::Grok46 | Self::Grok47 => Service::Grok,
            Self::Own => Service::Own,
        }
    }

    /// The name that the service knows. That of an own model is stored with its connection.
    fn id(self) -> &'static str {
        match self {
            Self::Astra => "gpt-6.3-astra",
            Self::Sol => "gpt-6.2-sol",
            Self::Helium => "gemini-helium",
            Self::Neon => "gemini-4-neon",
            Self::Grok46 => "grok-4.6",
            Self::Grok47 => "grok-4.7",
            Self::Own => "own",
        }
    }
}

/// How thoroughly the model thinks before it answers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    Fast,
    Balanced,
    Thorough,
}

impl Effort {
    /// The same words for ChatGPT, Gemini and Grok. An own model is not told.
    fn level(self) -> &'static str {
        match self {
            Self::Fast => "low",
            Self::Balanced => "medium",
            Self::Thorough => "high",
        }
    }
}

/// What a chat works with. Only the teacher changes it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Choice {
    pub model: Model,
    pub effort: Effort,
}

impl Choice {
    /// For a message to Felix, in the words of the service.
    pub fn for_felix(self) -> String {
        match self.model {
            // Its name can say something about the teacher or their school.
            Model::Own => "own model".into(),
            model => format!("{} ({})", model.id(), self.effort.level()),
        }
    }

    /// What Felix recommends for a service, also for chats from before there was a choice.
    pub fn recommended(service: Service) -> Self {
        Self {
            model: match service {
                Service::ChatGpt => Model::Astra,
                Service::Gemini => Model::Helium,
                Service::Grok => Model::Grok46,
                Service::Own => Model::Own,
            },
            effort: Effort::Balanced,
        }
    }
}

impl From<key_store::Refused> for Problem {
    fn from(_: key_store::Refused) -> Self {
        Self::KeyStore
    }
}

/// Why something with an AI service did not work.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename = "AiProblem", rename_all = "camelCase")]
pub enum Problem {
    /// The key store of the system does not open, or an entry in it cannot be understood.
    KeyStore,
    /// There is no connection, it was lost, or the service stayed silent for too long.
    Unreachable,
    /// The service has a problem that should pass.
    Overloaded,
    /// Too many requests in a short time.
    RateLimited,
    /// What the plan allows is used up for some time.
    LimitReached,
    CreditsUsedUp,
    KeyRejected,
    /// The key belongs to an account without billing. The free plan does not have the model, or does not work with the key
    /// at all.
    BillingNeeded,
    /// This account may not be used from other apps.
    NotEligible,
    SignInAgain,
    SignInFailed,
    /// Somebody else signed in than the one whose sign-in expired.
    OtherAccount,
    NotConnected,
    NoBrowser,
    ModelUnavailable,
    /// The plan does not allow this thoroughness with the model.
    EffortUnavailable,
    /// The service refuses to search the web. Without the search the request can work.
    SearchUnavailable,
    /// The same, because Google's free plan has no search.
    SearchNotInPlan,
    /// There is no such server as the teacher has entered, or it has another interface.
    AddressInvalid,
    /// The own model cannot use the tools of the app.
    NoToolCalls,
    /// The own model reads less than the agent needs.
    ContextTooSmall,
    /// The answer was longer than the model can write at once.
    CutOff,
    /// The chat is longer than the model can read.
    TooLong,
    /// The service refuses this content.
    Blocked,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Account {
    NotConnected,
    Connected {
        email: Option<String>,
        /// Google's free plan: one model with a daily limit and without web search.
        free: bool,
    },
    /// The service ended the sign-in. The teacher has to sign in again.
    Expired {
        email: Option<String>,
    },
    /// The key store does not say whether there is an account.
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Accounts {
    chat_gpt: Account,
    gemini: Account,
    grok: Account,
    own: Account,
    /// Which model that is, when it is connected.
    own_model: Option<OwnModel>,
}

pub struct Ai {
    chatgpt: ChatGpt,
    gemini: Gemini,
    grok: Grok,
    own: Own,
    /// Ends the sign-in that is waiting for the browser, or the trial of an own model.
    signing_in: Mutex<CancellationToken>,
}

/// Where the services are.
#[derive(Clone)]
struct Endpoints {
    chatgpt: chatgpt::Endpoints,
    gemini: String,
    grok: grok::Endpoints,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            chatgpt: chatgpt::Endpoints::default(),
            gemini: "https://generativelanguage.googleapis.com/v1beta".into(),
            grok: grok::Endpoints::default(),
        }
    }
}

impl Endpoints {
    /// Simulated services on this computer.
    fn at(origin: &str) -> Self {
        Self {
            chatgpt: chatgpt::Endpoints::at(origin),
            gemini: origin.into(),
            grok: grok::Endpoints::at(origin),
        }
    }
}

impl Ai {
    pub fn new(keys: impl KeyStore) -> Self {
        Self::with(Arc::new(keys), Endpoints::default(), Limits::default())
    }

    /// For tests: all services are simulated at this address.
    pub fn simulated(keys: impl KeyStore, origin: &str) -> Self {
        Self::with(Arc::new(keys), Endpoints::at(origin), Limits::default())
    }

    fn with(keys: Arc<dyn KeyStore>, endpoints: Endpoints, limits: Limits) -> Self {
        let http = Arc::new(Http::new(limits));
        // The teacher's own computer can need long to read a chat before it says the first word.
        let patient = Limits {
            silence: limits.silence * 3,
            ..limits
        };
        let keys = Keys(keys);
        Self {
            chatgpt: ChatGpt::new(http.clone(), endpoints.chatgpt, keys.clone()),
            grok: Grok::new(http.clone(), endpoints.grok, keys.clone()),
            gemini: Gemini {
                http,
                api: endpoints.gemini,
                keys: keys.clone(),
            },
            own: Own {
                http: Http::new(patient),
                keys,
            },
            signing_in: Mutex::default(),
        }
    }

    pub async fn accounts(&self) -> Accounts {
        let (own, own_model) = self.own.account().await;
        Accounts {
            chat_gpt: self.chatgpt.account().await,
            gemini: self.gemini.account().await,
            grok: self.grok.account().await,
            own,
            own_model,
        }
    }

    /// Signs in with ChatGPT in the browser. `show` gets the address to open. Ends a sign-in that is still waiting.
    pub async fn sign_in(&self, show: impl FnOnce(&str)) -> Result<(), Problem> {
        let cancellation = CancellationToken::new();
        self.replace_sign_in(cancellation.clone());
        self.chatgpt.sign_in(show, &cancellation).await
    }

    /// Signs in with Grok. `show` gets the code and the page on which the teacher agrees. Ends a sign-in that is still waiting.
    pub async fn sign_in_grok(&self, show: impl FnOnce(SignInCode)) -> Result<(), Problem> {
        let cancellation = CancellationToken::new();
        self.replace_sign_in(cancellation.clone());
        self.grok.sign_in(show, &cancellation).await
    }

    pub fn cancel_connecting(&self) {
        self.replace_sign_in(CancellationToken::new());
    }

    fn replace_sign_in(&self, next: CancellationToken) {
        let mut current = self
            .signing_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *current, next).cancel();
    }

    /// Stores a Gemini key after it has worked once.
    pub async fn connect_gemini(&self, key: &str) -> Result<Account, Problem> {
        self.gemini.connect(key).await
    }

    /// The names of the models on a server of the teacher.
    pub async fn own_models(&self, server: &OwnServer) -> Result<Vec<String>, Problem> {
        self.own.models(server).await
    }

    /// Stores an own model after it has worked once. `cancel_connecting` ends this as well.
    pub async fn connect_own(
        &self,
        server: &OwnServer,
        model: &str,
        context: u32,
    ) -> Result<(), Problem> {
        let cancellation = CancellationToken::new();
        self.replace_sign_in(cancellation.clone());
        self.own
            .connect(server, model, context, &cancellation)
            .await
    }

    /// How many tokens this model can read, if the app does not know it by itself.
    pub async fn context(&self, model: Model) -> Result<Option<u32>, Problem> {
        match model.service() {
            Service::ChatGpt | Service::Gemini | Service::Grok => Ok(None),
            Service::Own => self.own.context().await.map(Some),
        }
    }

    /// Forgets an account. Returns false if the sign-in could not be ended at the service as well.
    pub async fn disconnect(&self, service: Service) -> Result<bool, Problem> {
        match service {
            Service::ChatGpt => self.chatgpt.disconnect().await,
            Service::Gemini => self.gemini.disconnect().await.map(|()| true),
            Service::Grok => self.grok.disconnect().await,
            Service::Own => self.own.disconnect().await.map(|()| true),
        }
    }

    /// Sends the chat and returns the complete answer. `on_text` gets the text while it is written; if there is a
    /// problem later, that text is not part of the chat.
    pub async fn round(
        &self,
        request: &Request<'_>,
        on_text: &mut OnText<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Round, Problem> {
        match request.choice.model.service() {
            Service::ChatGpt => self.chatgpt.round(request, on_text, cancellation).await,
            Service::Gemini => self.gemini.round(request, on_text, cancellation).await,
            Service::Grok => self.grok.round(request, on_text, cancellation).await,
            Service::Own => self.own.round(request, on_text, cancellation).await,
        }
    }
}
