//! Messages of the teacher to Felix. The server of Korrigio takes them without an account. The address, the version of the app and
//! the system are added here; nothing else goes along than what stands in the panel.
//!
//! Based on `src-tauri/src/feedback.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on 2026-12-26:
//! Korrigio's address and fields, the key comes from the content, pictures are prepared here and lose the notes of a camera.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;
use tauri::WebviewWindow;
use uuid::{Builder, Uuid};

use crate::agent::{Chosen, address};
use crate::files::{Problem, Unread, read_chosen};
use crate::pages::ending_of;
use crate::photo::{self, Photo, Unusable};
use crate::snapshot;
use crate::web;

const ADDRESS: &str = "https://api.korrigio.de/api/v1/feedback/agent";
/// Characters. The window names both limits too.
const MIN_MESSAGE: usize = 10;
pub(crate) const MAX_MESSAGE: usize = 5000;
const MAX_EMAIL: usize = 254;
const MAX_SYSTEM: usize = 64;
/// A photo with more bytes is not even read.
const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// The server takes no more.
const MAX_PICTURE_BYTES: usize = 5 * 1024 * 1024;
const CONNECTING: Duration = Duration::from_secs(10);
/// A picture needs its time in the network of a school.
const PATIENCE: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackKind {
    Bug,
    Suggestion,
    Praise,
    Other,
}

/// What stands in the panel. Without `Debug`, so that nobody writes it into a log by accident.
#[derive(Clone, Deserialize, Type)]
pub struct Feedback {
    kind: FeedbackKind,
    message: String,
    /// Empty if the teacher wants no answer.
    email: String,
    /// The address with the picture in it, as `picture` or `screenshot` has made it.
    picture: Option<String>,
}

impl Feedback {
    /// What the agent has suggested. The teacher has read the message, and there is nothing else to send.
    pub fn suggested(kind: FeedbackKind, message: String) -> Self {
        Self {
            kind,
            message,
            email: String::new(),
            picture: None,
        }
    }
}

/// Why nothing was sent or no picture was added. The window has a text for each.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FeedbackProblem {
    TooShort,
    TooLong,
    EmailInvalid,
    /// The server was not reached, or its answer was lost.
    Offline,
    TooMany,
    /// The server does not take it as it is.
    Refused,
    Unavailable,
    PictureTooLarge,
    /// Or a damaged one.
    NotAPicture,
    /// The system does not give the file.
    Unreadable,
    NoClipboard,
    NoScreenshot,
    Failed,
}

impl From<Problem> for FeedbackProblem {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::NoClipboard => Self::NoClipboard,
            _ => Self::Failed,
        }
    }
}

impl From<Unread> for FeedbackProblem {
    fn from(problem: Unread) -> Self {
        match problem {
            Unread::Folder => Self::NotAPicture,
            Unread::TooLarge => Self::PictureTooLarge,
            Unread::Failed(cause) => {
                log(format!("a picture cannot be read: {}", cause.kind()));
                Self::Unreadable
            }
        }
    }
}

impl From<Unusable> for FeedbackProblem {
    fn from(problem: Unusable) -> Self {
        match problem {
            Unusable::TooLarge => Self::PictureTooLarge,
            Unusable::Damaged => Self::NotAPicture,
        }
    }
}

/// Never gets anything that the teacher has written, nor an error that could contain it.
fn log(what: String) {
    eprintln!("feedback: {what}");
    #[cfg(test)]
    tests::LOGGED.lock().unwrap().push(what);
}

#[derive(Serialize)]
struct Body<'a> {
    feedback_type: FeedbackKind,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact_email: Option<&'a str>,
    app_version: &'a str,
    platform: &'a str,
    os_version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_base64: Option<&'a str>,
}

/// The way to the server.
pub struct Sender {
    address: String,
    /// Nothing if the system allows no connection at all.
    client: Option<Client>,
    /// Goes into the keys of the messages. It changes when one has arrived, so that the same words can be sent once more later.
    round: Mutex<Uuid>,
}

impl Default for Sender {
    fn default() -> Self {
        Self::at(ADDRESS)
    }
}

impl Sender {
    pub fn at(address: &str) -> Self {
        Self::to(address.into(), PATIENCE)
    }

    fn to(address: String, patience: Duration) -> Self {
        // Whom the app contacts is named in `src/AboutApp.tsx`.
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(web::NAME)
            .connect_timeout(CONNECTING)
            .timeout(patience)
            .build()
            .inspect_err(|_| log("no connection is possible".into()))
            .ok();
        Self {
            address,
            client,
            round: Mutex::new(Uuid::new_v4()),
        }
    }

    pub async fn send(&self, feedback: &Feedback) -> Result<(), FeedbackProblem> {
        let message = feedback.message.trim();
        match message.chars().count() {
            ..MIN_MESSAGE => return Err(FeedbackProblem::TooShort),
            MIN_MESSAGE..=MAX_MESSAGE => {}
            _ => return Err(FeedbackProblem::TooLong),
        }
        let email = Some(feedback.email.trim()).filter(|email| !email.is_empty());
        if email.is_some_and(|email| !is_email(email)) {
            return Err(FeedbackProblem::EmailInvalid);
        }
        let body = Body {
            feedback_type: feedback.kind,
            message,
            contact_email: email,
            app_version: env!("CARGO_PKG_VERSION"),
            platform: std::env::consts::OS,
            os_version: &system(),
            image_base64: feedback.picture.as_deref(),
        };
        let body = serde_json::to_vec(&body).map_err(|_| FeedbackProblem::Failed)?;
        let client = self.client.as_ref().ok_or(FeedbackProblem::Offline)?;
        let request = client
            .post(&self.address)
            .header("Idempotency-Key", self.key(&body).to_string())
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        let response = request.send().await.map_err(|error| {
            let what = if error.is_timeout() {
                "it takes too long"
            } else {
                "the server cannot be reached"
            };
            log(what.into());
            FeedbackProblem::Offline
        })?;
        let status = response.status();
        if status.is_success() {
            *self.round.lock().unwrap_or_else(PoisonError::into_inner) = Uuid::new_v4();
            return Ok(());
        }
        log(format!("the server answers HTTP {}", status.as_u16()));
        Err(match status {
            StatusCode::TOO_MANY_REQUESTS => FeedbackProblem::TooMany,
            StatusCode::PAYLOAD_TOO_LARGE => FeedbackProblem::PictureTooLarge,
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => FeedbackProblem::Refused,
            // Also a conflict: it can only mean that the first try is still being stored, because another content has another key.
            _ => FeedbackProblem::Unavailable,
        })
    }

    /// The same content gets the same key until it has arrived, so that a second try after a lost answer stores nothing twice.
    fn key(&self, body: &[u8]) -> Uuid {
        let round = *self.round.lock().unwrap_or_else(PoisonError::into_inner);
        let hash = Sha256::new()
            .chain_update(round.as_bytes())
            .chain_update(body)
            .finalize();
        let mut first = [0; 16];
        first.copy_from_slice(&hash[..16]);
        Builder::from_random_bytes(first).into_uuid()
    }
}

/// Finds slips. Whether the address exists, only an answer to it can show.
fn is_email(email: &str) -> bool {
    let is_plain = email.chars().all(|char| char.is_ascii_graphic());
    let is_whole = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.ends_with('.');
    let parts = email.split_once('@');
    is_plain
        && email.len() <= MAX_EMAIL
        && parts.is_some_and(|(name, computer)| {
            is_whole(name)
                && is_whole(computer)
                && computer.contains('.')
                && !computer.contains('@')
        })
}

/// For example "Linux (Ubuntu 26.04)".
fn system() -> String {
    let name = sysinfo::System::long_os_version().unwrap_or_default();
    let name: String = name.chars().filter(|char| !char.is_control()).collect();
    match name.is_empty() {
        true => "unknown".into(),
        false => name.chars().take(MAX_SYSTEM).collect(),
    }
}

/// Reads and prepares a picture that the teacher has chosen, dropped or pasted. Returns the address with it in it.
pub async fn picture(chosen: Chosen) -> Result<String, FeedbackProblem> {
    prepared(move || match chosen {
        Chosen::Pixels {
            width,
            height,
            pixels,
        } => Ok(photo::from_pixels(width, height, pixels)?),
        Chosen::File(path) => {
            let name = path.to_string_lossy();
            photo_of(&read_chosen(&path, MAX_FILE_BYTES)?, &ending_of(&name))
        }
        Chosen::Copy { name, bytes } => photo_of(&bytes, &ending_of(&name)),
    })
    .await
}

/// A picture of the window. Returns the address with it in it.
pub async fn screenshot(window: &WebviewWindow) -> Result<String, FeedbackProblem> {
    let png = snapshot::take(window).await.map_err(|reason| {
        log(format!("there is no picture of the window: {reason}"));
        FeedbackProblem::NoScreenshot
    })?;
    let picture = prepared(move || photo_of(&png, "png")).await;
    picture.map_err(|problem| {
        log(format!(
            "the picture of the window is of no use: {problem:?}"
        ));
        FeedbackProblem::NoScreenshot
    })
}

fn photo_of(bytes: &[u8], ending: &str) -> Result<Photo, FeedbackProblem> {
    let format = photo::format_of(bytes, ending)?.ok_or(FeedbackProblem::NotAPicture)?;
    Ok(photo::without_notes(bytes, format)?)
}

async fn prepared(
    prepare: impl FnOnce() -> Result<Photo, FeedbackProblem> + Send + 'static,
) -> Result<String, FeedbackProblem> {
    let photo = tauri::async_runtime::spawn_blocking(prepare).await;
    let photo = photo.map_err(|_| {
        log("a picture could not be prepared".into());
        FeedbackProblem::Failed
    })??;
    if photo.bytes.len() > MAX_PICTURE_BYTES {
        return Err(FeedbackProblem::PictureTooLarge);
    }
    Ok(address(photo.format.media_type(), &photo.bytes))
}

#[cfg(test)]
mod tests;
