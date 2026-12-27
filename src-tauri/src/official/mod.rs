//! The curricula on the sites of the states. After a click of the teacher the app reads the list of their state and shows which
//! documents fit; after another one it loads the document that they chose. It never chooses between an old and a new one itself.
//! What is loaded comes only from the computers in `lists.rs`, and a list that is not as the app knows it is refused as a whole.
//! The teacher can always add the file by hand instead.

mod fits;
mod lists;
mod read;
mod robots;
mod site;
mod text;

use std::collections::HashSet;
use std::time::Duration;

use reqwest::Client;
use rustls::crypto::aws_lc_rs;
use rustls::{ClientConfig, NamedGroup};
use rustls_platform_verifier::BuilderVerifierExt;
use serde::Serialize;
use specta::Type;
use tokio::sync::Mutex;
use url::Url;

use self::fits::{fits, names_subject};
use self::lists::{Form, List, all_hosts, is_known, list};
use self::read::{
    Entry, MAX_ADDRESS, Plan, read, read_answer, read_answer_subjects, read_branch, read_bw,
    read_pdf_link, read_subject, read_subjects, read_year, tell_apart,
};
use self::site::{ANSWER, PAGE, PLAN, SITEMAP, Site};
pub use self::text::Text;
use self::text::put_together;
use crate::agent::Level;
use crate::calendar::FederalState;
use crate::web::NAME;

/// Every site gets this rest between two requests, also if it asks for none.
const PAUSE: Duration = Duration::from_secs(1);
const CONNECTING: Duration = Duration::from_secs(15);
/// Without a new byte.
const SILENCE: Duration = Duration::from_secs(30);
/// For all pages of a plan. The largest one needs less than two minutes at the pace that its site wants.
const PLAN_PATIENCE: Duration = Duration::from_secs(300);

/// The settings of reqwest but for one thing: the app does not offer the key that is safe from quantum computers. It makes the first
/// message so large that the server of HH breaks off some of the connections: 14 of 53 with it and none of 25 without it, measured
/// on 2026-12-26. Everything that is asked here is public.
fn protection() -> Result<ClientConfig, rustls::Error> {
    let mut provider = aws_lc_rs::default_provider();
    provider
        .kx_groups
        .retain(|group| group.name() != NamedGroup::X25519MLKEM768);
    let config = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?;
    Ok(config.with_no_client_auth())
}

/// Why there is no list or no document. Nothing was stored then.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OfficialProblem {
    /// The app does not read the list for this state or this type of school.
    ByHand,
    /// The type of the school or the subject is missing.
    Incomplete,
    /// Another search or document is being loaded.
    Busy,
    Offline,
    /// The site does not want programs there.
    Refused,
    /// The list or the document is not where or how the app knows it.
    Changed,
    /// The state has a page for each subject, but none for this one.
    NoSubject,
    /// There was another search since, or the class is another one now.
    Outdated,
    /// Something else came instead of the document.
    NoPdf,
}

/// Whether the app can look for a curriculum itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Search {
    Possible,
    /// First the teacher has to say the type of the school and the subject.
    Incomplete,
    ByHand,
}

/// For which class the app looks for a curriculum.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub class: u32,
    pub level: Level,
    pub state: FederalState,
    pub school: String,
    pub year: Option<u8>,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OfficialDocument {
    /// As the state writes it.
    pub title: String,
    /// What the state says beside it, for example from when it counts.
    pub about: Vec<String>,
    pub fits: bool,
}

/// What a search has found. The addresses stay in the app.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OfficialList {
    /// The number of the search, which belongs to every choice from it.
    pub number: u32,
    /// The computer that the list is from.
    pub host: String,
    /// In the order of the state.
    pub documents: Vec<OfficialDocument>,
    /// The titles of those that fit but that the app cannot load.
    pub out_of_reach: Vec<String>,
}

/// A loaded curriculum.
#[derive(Debug)]
pub struct Loaded {
    pub title: String,
    pub address: String,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Pdf(Vec<u8>),
    /// From web pages.
    Text(Text),
}

/// Why a document was not loaded.
#[derive(Debug, PartialEq)]
pub enum NotLoaded {
    TooLarge,
    Other(OfficialProblem),
}

impl From<OfficialProblem> for NotLoaded {
    fn from(problem: OfficialProblem) -> Self {
        Self::Other(problem)
    }
}

/// The last search.
#[derive(Default)]
struct Last {
    number: u32,
    found: Option<Found>,
}

struct Found {
    wanted: Wanted,
    list: List,
    /// Only those that the app can load.
    entries: Vec<Entry>,
}

/// The way to the sites of the states.
pub struct Official {
    /// Nothing if the system allows no connection at all.
    client: Option<Client>,
    /// For tests: all computers are at this address.
    simulated: Option<String>,
    pause: Duration,
    plan_patience: Duration,
    /// Held during a search and a download: there is only one at a time.
    last: Mutex<Last>,
}

impl Default for Official {
    fn default() -> Self {
        Self::with(NAME, None, PAUSE)
    }
}

impl Official {
    /// For tests: every site is at this address, below its name.
    pub fn at(origin: &str) -> Self {
        Self::with(NAME, Some(origin.into()), Duration::ZERO)
    }

    fn with(name: &str, simulated: Option<String>, pause: Duration) -> Self {
        let none = |error: &dyn std::fmt::Debug| {
            eprintln!("no connection to the sites of the states is possible: {error:?}");
        };
        let protection = protection().inspect_err(|error| none(error)).ok();
        let client = protection.and_then(|protection| {
            // Whom the app contacts is named in `src/AboutApp.tsx`.
            let client = Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .user_agent(name)
                .connect_timeout(CONNECTING)
                .read_timeout(SILENCE)
                .tls_backend_preconfigured(protection)
                .build();
            client.inspect_err(|error| none(error)).ok()
        });
        Self {
            client,
            simulated,
            pause,
            plan_patience: PLAN_PATIENCE,
            last: Mutex::default(),
        }
    }

    fn site(&self, list: &List) -> Result<Site<'_>, OfficialProblem> {
        let client = self.client.as_ref().ok_or(OfficialProblem::Offline)?;
        let simulated = self.simulated.as_deref();
        Ok(Site::new(client, simulated, list.hosts, self.pause))
    }

    /// Reads the list of the state. Only its result can be loaded afterwards; one that failed changes nothing.
    pub async fn search(&self, wanted: Wanted) -> Result<OfficialList, OfficialProblem> {
        let mut last = self.last.try_lock().map_err(|_| OfficialProblem::Busy)?;
        let list = list(wanted.state, &wanted.school, wanted.level);
        let list = list.ok_or(OfficialProblem::ByHand)?;
        let entries = self.find(&list, &wanted).await.inspect_err(|problem| {
            eprintln!("{} gave no list: {problem:?}", list.hosts[0]);
        })?;
        let (out_of_reach, entries): (Vec<_>, Vec<_>) =
            (entries.into_iter()).partition(|entry| entry.is_out_of_reach);
        let out_of_reach = out_of_reach.iter().filter(|entry| fits(entry, &wanted));
        let documents = entries.iter().map(|entry| OfficialDocument {
            title: entry.title.clone(),
            about: entry.about.clone(),
            fits: fits(entry, &wanted),
        });
        let number = last.number + 1;
        let found = OfficialList {
            number,
            host: list.hosts[0].into(),
            documents: documents.collect(),
            out_of_reach: out_of_reach.map(|entry| entry.title.clone()).collect(),
        };
        *last = Last {
            number,
            found: Some(Found {
                wanted,
                list,
                entries,
            }),
        };
        Ok(found)
    }

    /// All documents of all pages of the list.
    async fn find(&self, list: &List, wanted: &Wanted) -> Result<Vec<Entry>, OfficialProblem> {
        let mut site = self.site(list)?;
        let mut entries = Vec::new();
        let kind = match list.form {
            Form::Answers => &ANSWER,
            Form::Sitemap => &SITEMAP,
            _ => &PAGE,
        };
        for page in list.pages {
            let address = Url::parse(page.address).expect("the addresses of the lists are fixed");
            let text = site.text(&address, kind).await?;
            let subjects = match list.form {
                Form::SubjectsWithTables | Form::SubjectsWithLinks => {
                    read_subjects(page, &address, &text)?
                }
                Form::Answers => read_answer_subjects(page, &address, &text)?,
                _ => {
                    entries.extend(read(list, page, &address, &text)?);
                    continue;
                }
            };
            let subjects = subjects.into_iter();
            for (_, address) in subjects.filter(|(name, _)| names_subject(name, &wanted.subject)) {
                let text = site.text(&address, kind).await?;
                entries.extend(match list.form {
                    Form::Answers => read_answer(list, page, &address, &text)?,
                    _ => read_subject(list, &address, &text)?,
                });
            }
        }
        // Every other list has its least number of entries.
        if entries.is_empty() {
            return Err(OfficialProblem::NoSubject);
        }
        // Several pages can have the same document. Those out of reach can share a page and are different ones.
        let mut seen = HashSet::new();
        entries.retain(|entry| {
            let title = entry.is_out_of_reach.then(|| entry.title.clone());
            seen.insert((entry.address.clone(), title))
        });
        tell_apart(&mut entries);
        Ok(entries)
    }

    /// Loads a document from the last search, if that was for the same class as it is now.
    pub async fn load(
        &self,
        wanted: &Wanted,
        number: u32,
        document: u32,
    ) -> Result<Loaded, NotLoaded> {
        let last = self.last.try_lock().map_err(|_| OfficialProblem::Busy)?;
        let found = (last.found.as_ref())
            .filter(|found| last.number == number && found.wanted == *wanted)
            .ok_or(OfficialProblem::Outdated)?;
        let entry = found.entries.get(document as usize);
        let entry = entry.ok_or(OfficialProblem::Outdated)?;
        let loaded = self.content(&found.list, entry).await;
        let (title, content) = loaded.inspect_err(|problem| {
            eprintln!("{} gave no plan: {problem:?}", found.list.hosts[0]);
        })?;
        let title = title.unwrap_or_else(|| entry.title.clone());
        let name = found.list.name;
        // "Physik" alone does not say what it is.
        let is_named = [
            "plan",
            "curriculum",
            "kcgo",
            "fachanforderungen",
            "orientierung",
            "vorgaben",
            "richtlinien",
        ]
        .iter()
        .any(|word| title.to_lowercase().contains(word));
        Ok(Loaded {
            title: match is_named {
                true => title,
                false => format!("{name} {title}"),
            },
            address: entry.address.to_string(),
            content,
        })
    }

    /// What a document has in it, and its title if that is better on its page than in the list.
    async fn content(
        &self,
        list: &List,
        entry: &Entry,
    ) -> Result<(Option<String>, Content), NotLoaded> {
        let mut site = self.site(list)?;
        let limit = crate::agent::MAX_CURRICULUM_BYTES;
        Ok(match list.form {
            Form::Answers => {
                let page = site.text(&entry.address, &PAGE).await?;
                let pdf = read_pdf_link(&entry.address, &page)?;
                (None, Content::Pdf(site.document(&pdf, limit).await?))
            }
            Form::Sitemap => {
                let page = site.text(&entry.address, &PLAN).await?;
                let (title, text) = apart(move || read_year(&page)).await?;
                (Some(title), Content::Text(text))
            }
            Form::Plans => {
                let text = load_plan(&mut site, entry);
                let text = tokio::time::timeout(self.plan_patience, text).await;
                let text = text.map_err(|_| {
                    eprintln!("a plan took too long");
                    OfficialProblem::Offline
                })??;
                (None, Content::Text(text))
            }
            _ => (
                None,
                Content::Pdf(site.document(&entry.address, limit).await?),
            ),
        })
    }
}

/// Reads a large page beside everything else.
async fn apart<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, OfficialProblem> + Send + 'static,
) -> Result<T, OfficialProblem> {
    let read = tokio::task::spawn_blocking(read).await;
    read.unwrap_or_else(|error| {
        eprintln!("a page could not be read: {error}");
        Err(OfficialProblem::Changed)
    })
}

/// The text of a plan of BW, from one page or from all pages that its own page links. Without one of them there is no plan.
async fn load_plan(site: &mut Site<'_>, entry: &Entry) -> Result<Text, OfficialProblem> {
    let page = site.text(&entry.address, &PLAN).await?;
    let (address, title) = (entry.address.clone(), entry.title.clone());
    let branches = match apart(move || read_bw(&address, &title, &page)).await? {
        Plan::Whole(text) => return Ok(text),
        Plan::Tree(branches) => branches,
    };
    let mut sections = Vec::new();
    for address in branches {
        let page = site.text(&address, &PAGE).await?;
        sections.push(apart(move || read_branch(&page)).await?);
    }
    put_together(&sections)
}

/// How far the app can look for the curriculum of such a class itself.
pub fn possible_search(
    state: Option<FederalState>,
    school: &str,
    subject: &str,
    level: Level,
) -> Search {
    let Some(state) = state.filter(|state| is_known(*state)) else {
        return Search::ByHand;
    };
    if school.is_empty() {
        return Search::Incomplete;
    }
    match list(state, school, level) {
        None => Search::ByHand,
        Some(_) if subject.is_empty() => Search::Incomplete,
        Some(_) => Search::Possible,
    }
}

/// Whether the app may ask for this address at one of these computers.
fn is_own(address: &Url, hosts: &[&str]) -> bool {
    let host = address.host_str().unwrap_or_default();
    address.scheme() == "https"
        && address.port().is_none()
        && address.username().is_empty()
        && address.password().is_none()
        && hosts.contains(&host)
}

/// An address as it can be stored.
fn is_address(address: &Url) -> bool {
    address.scheme() == "https"
        && address.host_str().is_some()
        && address.as_str().len() <= MAX_ADDRESS
}

/// Whether the app could have stored this as the address of a curriculum.
pub fn is_stored_address(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| is_address(&url) && url.as_str() == address)
}

/// Whether an address from the store leads to a site of a state. The store can come from a file.
pub fn is_official(address: &str) -> bool {
    let hosts: Vec<_> = all_hosts().collect();
    Url::parse(address).is_ok_and(|url| is_own(&url, &hosts))
}

#[cfg(test)]
mod tests;
