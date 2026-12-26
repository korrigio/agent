//! Asks the sites of one state: only computers on its list, one request after the other, and only what the site allows programs.

use std::collections::HashMap;
use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use tokio::time::{Instant, sleep_until};
use url::Url;

use super::robots::Rules;
use super::{NotLoaded, OfficialProblem, is_own};
use crate::web::{MAX_REDIRECTS, Redirect, Unfinished, read_limited, redirect};

const MAX_RULES: usize = 500 * 1024;
/// For one request with its whole answer.
const PAGE_PATIENCE: Duration = Duration::from_secs(30);
/// The largest document has 17 MB, and the internet of a school can be slow.
const DOCUMENT_PATIENCE: Duration = Duration::from_secs(300);

/// A kind of text that a site gives.
pub(super) struct Kind {
    /// Without this in it, it is not complete.
    end: &'static str,
    /// Bytes.
    most: usize,
    patience: Duration,
}

/// The largest list has 0.7 MB.
pub(super) const PAGE: Kind = Kind {
    end: "</html>",
    most: 4 * 1024 * 1024,
    patience: PAGE_PATIENCE,
};
/// The largest plan that is one page has 10 MB.
pub(super) const PLAN: Kind = Kind {
    end: "</html>",
    most: 20 * 1024 * 1024,
    patience: DOCUMENT_PATIENCE,
};
/// It has 2.2 MB.
pub(super) const SITEMAP: Kind = Kind {
    end: "</urlset>",
    ..PLAN
};
/// What a script gets. Who reads it looks for its end.
pub(super) const ANSWER: Kind = Kind { end: "", ..PAGE };
/// Nobody waits longer than this in front of the window. A site that wants more is not asked.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// For one click of the teacher.
pub(super) struct Site<'a> {
    client: &'a Client,
    /// For tests: every computer is at this address, with its name as the first part of the path.
    simulated: Option<&'a str>,
    hosts: &'static [&'static str],
    /// At least so long the app waits between two requests to the same computer.
    pause: Duration,
    rules: HashMap<String, Rules>,
    /// When each computer was asked last.
    asked: HashMap<String, Instant>,
}

/// Only the name of the computer, a code and fixed words get into the log.
fn log(address: &Url, what: &str) {
    let host = address.host_str().unwrap_or_default();
    eprintln!("{host} gave no curriculum: {what}");
}

fn refusal(address: &Url, status: StatusCode) -> OfficialProblem {
    log(address, &format!("HTTP {}", status.as_u16()));
    match status.as_u16() {
        401 | 403 | 429 => OfficialProblem::Refused,
        408 | 500.. => OfficialProblem::Offline,
        _ => OfficialProblem::Changed,
    }
}

impl<'a> Site<'a> {
    pub fn new(
        client: &'a Client,
        simulated: Option<&'a str>,
        hosts: &'static [&'static str],
        pause: Duration,
    ) -> Self {
        Self {
            client,
            simulated,
            hosts,
            pause,
            rules: HashMap::new(),
            asked: HashMap::new(),
        }
    }

    /// A whole text of this kind.
    pub async fn text(&mut self, address: &Url, kind: &Kind) -> Result<String, OfficialProblem> {
        let response = self.open(address, kind.patience).await?;
        let text = read_text(address, response, kind.most).await?;
        if !text.to_ascii_lowercase().contains(kind.end) {
            log(address, "the page has no end");
            return Err(OfficialProblem::Changed);
        }
        Ok(text)
    }

    /// A PDF, which may have so many bytes.
    pub async fn document(&mut self, address: &Url, limit: usize) -> Result<Vec<u8>, NotLoaded> {
        let response = self.open(address, DOCUMENT_PATIENCE).await?;
        let read = read_limited(response, limit).await;
        let bytes = read.map_err(|unfinished| match unfinished {
            Unfinished::Lost(_) => {
                log(address, "the connection was lost");
                OfficialProblem::Offline.into()
            }
            Unfinished::TooLarge => NotLoaded::TooLarge,
        })?;
        // Some programs write a few signs before it. The question whether somebody is a robot is a web page.
        let begin = &bytes[..bytes.len().min(1024)];
        match begin.windows(5).any(|signs| signs == b"%PDF-") {
            true => Ok(bytes),
            false => {
                log(address, "this is no PDF");
                Err(OfficialProblem::NoPdf.into())
            }
        }
    }

    /// Follows redirects as long as they stay on the computers of the state.
    async fn open(
        &mut self,
        address: &Url,
        patience: Duration,
    ) -> Result<Response, OfficialProblem> {
        let mut address = address.clone();
        for _ in 0..=MAX_REDIRECTS {
            if !is_own(&address, self.hosts) {
                log(&address, "it is not on the list");
                return Err(OfficialProblem::Changed);
            }
            self.check_rules(&address).await?;
            let response = self.ask(&address, patience).await?;
            if response.status().is_success() {
                return Ok(response);
            }
            address = match redirect(&response, &address) {
                Redirect::To(next) => next,
                Redirect::Nowhere => {
                    log(&address, "a redirect leads to no protected address");
                    return Err(OfficialProblem::Changed);
                }
                Redirect::Not => return Err(refusal(&address, response.status())),
            };
        }
        log(&address, "there are too many redirects");
        Err(OfficialProblem::Changed)
    }

    /// Whether the site allows programs to ask for this. Without an answer to that nothing else is asked.
    async fn check_rules(&mut self, address: &Url) -> Result<(), OfficialProblem> {
        let host = address.host_str().unwrap_or_default().to_owned();
        if !self.rules.contains_key(&host) {
            let rules = self.read_rules(address).await?;
            self.rules.insert(host.clone(), rules);
        }
        let rules = &self.rules[&host];
        let path = match address.query() {
            Some(query) => format!("{}?{query}", address.path()),
            None => address.path().into(),
        };
        if rules.allows(&path) && rules.wait <= LONGEST_WAIT {
            return Ok(());
        }
        log(address, "it does not want programs there");
        Err(OfficialProblem::Refused)
    }

    async fn read_rules(&mut self, address: &Url) -> Result<Rules, OfficialProblem> {
        let mut address = address
            .join("/robots.txt")
            .map_err(|_| OfficialProblem::Changed)?;
        for _ in 0..=MAX_REDIRECTS {
            if !is_own(&address, self.hosts) {
                log(&address, "its rules are not on the list");
                return Err(OfficialProblem::Changed);
            }
            let response = self.ask(&address, PAGE_PATIENCE).await?;
            let status = response.status();
            if status.is_success() {
                let text = read_text(&address, response, MAX_RULES).await?;
                return Ok(Rules::parse(&text));
            }
            address = match redirect(&response, &address) {
                Redirect::To(next) => next,
                // It has no rules.
                Redirect::Not if matches!(status.as_u16(), 404 | 410) => {
                    return Ok(Rules::default());
                }
                Redirect::Not => return Err(refusal(&address, status)),
                Redirect::Nowhere => {
                    log(&address, "its rules lead to no protected address");
                    return Err(OfficialProblem::Changed);
                }
            };
        }
        log(&address, "there are too many redirects to its rules");
        Err(OfficialProblem::Changed)
    }

    /// One request, when it is time for it.
    async fn ask(
        &mut self,
        address: &Url,
        patience: Duration,
    ) -> Result<Response, OfficialProblem> {
        let host = address.host_str().unwrap_or_default().to_owned();
        if let Some(asked) = self.asked.get(&host) {
            let wait = self.rules.get(&host).map_or(Duration::ZERO, |it| it.wait);
            sleep_until(*asked + wait.max(self.pause)).await;
        }
        self.asked.insert(host.clone(), Instant::now());
        let request = match self.simulated {
            None => self.client.get(address.clone()),
            Some(origin) => {
                let query = address.query().map(|query| format!("?{query}"));
                let query = query.unwrap_or_default();
                let path = address.path();
                self.client.get(format!("{origin}/{host}{path}{query}"))
            }
        };
        request.timeout(patience).send().await.map_err(|_| {
            log(address, "it cannot be reached");
            OfficialProblem::Offline
        })
    }
}

async fn read_text(
    address: &Url,
    response: Response,
    limit: usize,
) -> Result<String, OfficialProblem> {
    let read = read_limited(response, limit).await;
    let bytes = read.map_err(|unfinished| match unfinished {
        Unfinished::Lost(_) => {
            log(address, "the connection was lost");
            OfficialProblem::Offline
        }
        Unfinished::TooLarge => {
            log(address, "the page is too large");
            OfficialProblem::Changed
        }
    })?;
    String::from_utf8(bytes).map_err(|_| {
        log(address, "its signs cannot be read");
        OfficialProblem::Changed
    })
}
