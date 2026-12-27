//! Reads something small from a public service on the internet, whose address the app builds itself.
//!
//! The page "Über die App" promises the teacher to name everybody whom the app contacts, here or with a client of its own. Whoever
//! adds somebody names them in `CONTACTS` in `src/AboutApp.tsx`.

use std::time::Duration;

use reqwest::header::LOCATION;
use reqwest::{Client, Response, StatusCode};
use url::Url;

const PATIENCE: Duration = Duration::from_secs(30);
/// Such services ask programs to say who they are.
pub const NAME: &str = concat!(
    "KorrigioAgent/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/korrigio/agent)"
);

/// Nothing if the system allows no connection at all.
pub struct Web(Option<Client>);

/// Why there is no answer.
#[derive(Debug, PartialEq)]
pub enum Unanswered {
    Unreachable,
    /// The service refused, or sent the app somewhere else.
    Refused(StatusCode),
    TooLarge,
}

impl Default for Web {
    fn default() -> Self {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(NAME)
            .timeout(PATIENCE)
            .build()
            .inspect_err(|error| eprintln!("no connection is possible: {error:?}"))
            .ok();
        Self(client)
    }
}

impl Web {
    /// The whole answer, which may have so many bytes.
    pub async fn get(&self, address: &str, limit: usize) -> Result<Vec<u8>, Unanswered> {
        let client = self.0.as_ref().ok_or(Unanswered::Unreachable)?;
        let lost = |error: reqwest::Error| {
            eprintln!("a service cannot be reached: {error:?}");
            Unanswered::Unreachable
        };
        let response = client.get(address).send().await.map_err(lost)?;
        if !response.status().is_success() {
            return Err(Unanswered::Refused(response.status()));
        }
        read_limited(response, limit)
            .await
            .map_err(|unfinished| match unfinished {
                Unfinished::Lost(error) => lost(error),
                Unfinished::TooLarge => Unanswered::TooLarge,
            })
    }
}

/// Why there is no whole answer. The error can contain the address.
pub enum Unfinished {
    Lost(reqwest::Error),
    TooLarge,
}

/// The whole answer, which may have so many bytes.
pub async fn read_limited(mut response: Response, limit: usize) -> Result<Vec<u8>, Unfinished> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(Unfinished::Lost)? {
        if bytes.len() + chunk.len() > limit {
            return Err(Unfinished::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// More of them lead nowhere.
pub const MAX_REDIRECTS: usize = 3;

/// Where an answer sends the app.
pub enum Redirect {
    /// It is no redirect.
    Not,
    To(Url),
    /// It names no address, or one without protection.
    Nowhere,
}

/// Reads where an answer to a request for this address leads. Nobody has asked there yet.
pub fn redirect(response: &Response, address: &Url) -> Redirect {
    if !response.status().is_redirection() {
        return Redirect::Not;
    }
    let next = response.headers().get(LOCATION);
    let next = next.and_then(|it| address.join(it.to_str().ok()?).ok());
    match next.filter(|next| next.scheme() == "https") {
        Some(next) => Redirect::To(next),
        None => Redirect::Nowhere,
    }
}
