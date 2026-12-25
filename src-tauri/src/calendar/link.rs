//! Loads the calendar behind the teacher's link. The link is like a password: it is only in the key store, and nothing here can
//! write it into a log, because only fixed words go there.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use reqwest::header::LOCATION;
use reqwest::{Client, Response};
use tokio::time::timeout;
use url::{Host, Url};

use super::ics::MAX_BYTES;
use super::import::TimetableProblem;
use crate::web::{NAME, Unfinished, read_limited};

/// Bytes. The key store of Windows takes no more, and a link has to work on every computer.
const MAX_LINK: usize = 2560;
const PATIENCE: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 3;

const WEBCAL: &str = "webcal://";

/// Without `Debug`, so that nobody prints it by accident.
#[derive(Clone)]
pub(super) struct Link(Url);

/// The way to the calendars behind links.
pub(super) struct Links {
    /// For tests: all links lead to this address on this computer.
    simulated: Option<String>,
    /// For tests: where these names lead. All others lead into the internet then.
    pub(super) names: Vec<(&'static str, Vec<IpAddr>)>,
    /// For everything together.
    pub(super) patience: Duration,
}

/// Only fixed words, so that no address gets here.
fn log(what: &'static str) {
    eprintln!("the timetable could not be loaded: {what}");
}

impl Link {
    /// What the teacher has pasted.
    pub fn parse(text: &str) -> Result<Self, TimetableProblem> {
        let text = text.trim();
        // Programs for calendars know it as webcal://, which only says that it is a calendar.
        let https = match text.split_at_checked(WEBCAL.len()) {
            Some((begin, rest)) if begin.eq_ignore_ascii_case(WEBCAL) => {
                format!("https://{rest}")
            }
            _ => text.to_owned(),
        };
        let link = Url::parse(&https)
            .ok()
            .filter(|link| link.scheme() == "https");
        let link = link.ok_or(TimetableProblem::NotALink)?;
        match link.as_str().len() > MAX_LINK {
            true => Err(TimetableProblem::TooLong),
            false => Ok(Self(link)),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        Self::parse(std::str::from_utf8(bytes).ok()?).ok()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.as_str().as_bytes().to_vec()
    }

    /// Only the name of the computer, which the teacher sees.
    pub fn host(&self) -> String {
        self.0.host_str().unwrap_or_default().to_owned()
    }
}

impl Links {
    pub fn at(origin: Option<&str>) -> Self {
        Self {
            simulated: origin.map(str::to_owned),
            names: Vec::new(),
            patience: PATIENCE,
        }
    }

    pub async fn load(&self, link: &Link) -> Result<Vec<u8>, TimetableProblem> {
        let loaded = timeout(self.patience, self.follow(link.0.clone())).await;
        loaded.unwrap_or_else(|_| {
            log("it takes too long");
            Err(TimetableProblem::Offline)
        })
    }

    async fn follow(&self, mut address: Url) -> Result<Vec<u8>, TimetableProblem> {
        // A school can have the calendar in its own network. Then the teacher has entered such an address themselves.
        let mut may_be_near = true;
        for step in 0..=MAX_REDIRECTS {
            let places = self.find(&address).await;
            let is_near = places.iter().any(|place| is_near(place.ip()));
            if step == 0 {
                may_be_near = is_near;
            } else if places.is_empty() {
                log("nobody knows where a redirect leads");
                return Err(TimetableProblem::Offline);
            } else if is_near && !may_be_near {
                log("a redirect leads into the own network");
                return Err(TimetableProblem::Refused);
            }
            let response = self.ask(&address, &places).await?;
            let status = response.status();
            if status.is_success() {
                return read_limited(response, MAX_BYTES).await.map_err(
                    |unfinished| match unfinished {
                        Unfinished::Lost(_) => {
                            log("the connection was lost");
                            TimetableProblem::Offline
                        }
                        Unfinished::TooLarge => TimetableProblem::TooLarge,
                    },
                );
            }
            if !status.is_redirection() {
                eprintln!(
                    "the timetable could not be loaded: HTTP {}",
                    status.as_u16()
                );
                // Too many requests, or the service has a problem of its own.
                let will_pass = status.is_server_error() || matches!(status.as_u16(), 408 | 429);
                return Err(match will_pass {
                    true => TimetableProblem::Unusable,
                    false => TimetableProblem::Refused,
                });
            }
            let next = response
                .headers()
                .get(LOCATION)
                .and_then(|it| it.to_str().ok());
            let next = next.and_then(|next| address.join(next).ok());
            address = match next.filter(|next| next.scheme() == "https") {
                Some(next) => next,
                None => {
                    log("a redirect leads to no protected address");
                    return Err(TimetableProblem::Refused);
                }
            };
        }
        log("there are too many redirects");
        Err(TimetableProblem::Unusable)
    }

    /// The addresses of the computer. Nothing if it is unknown, for example because only a proxy of the school knows it.
    async fn find(&self, address: &Url) -> Vec<SocketAddr> {
        let port = address.port_or_known_default().unwrap_or(443);
        let name = match address.host() {
            Some(Host::Ipv4(ip)) => return vec![(ip, port).into()],
            Some(Host::Ipv6(ip)) => return vec![(ip, port).into()],
            Some(Host::Domain(name)) => name,
            None => return Vec::new(),
        };
        if self.simulated.is_some() {
            let known = self.names.iter().find(|(known, _)| *known == name);
            let places = known.map(|(_, places)| places.clone());
            let places = places.unwrap_or_else(|| vec![[93, 184, 215, 14].into()]);
            return places.into_iter().map(|ip| (ip, port).into()).collect();
        }
        let found = tokio::net::lookup_host((name, port)).await;
        found.map(Iterator::collect).unwrap_or_default()
    }

    /// Asks exactly the computer that was looked at before.
    async fn ask(
        &self,
        address: &Url,
        places: &[SocketAddr],
    ) -> Result<Response, TimetableProblem> {
        let mut client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(NAME);
        if let Some(Host::Domain(name)) = address.host()
            && !places.is_empty()
        {
            client = client.resolve_to_addrs(name, places);
        }
        let client = client.build().map_err(|_| {
            log("no connection is possible");
            TimetableProblem::Offline
        })?;
        let request = match &self.simulated {
            None => client.get(address.clone()),
            Some(origin) => {
                let query = address.query().map(|query| format!("?{query}"));
                let query = query.unwrap_or_default();
                client.get(format!("{origin}{}{query}", address.path()))
            }
        };
        request.send().await.map_err(|_| {
            log("it cannot be reached");
            TimetableProblem::Offline
        })
    }
}

/// On this computer or in the network around it.
fn is_near(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_broadcast()
                || first == 0
                // Between a provider and its customers.
                || (first == 100 && (64..128).contains(&second))
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => is_near(ip.into()),
            None => {
                ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local()
            }
        },
    }
}
