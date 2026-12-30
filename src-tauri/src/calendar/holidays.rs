//! School holidays and public holidays from OpenHolidays (https://www.openholidaysapi.org), an open data project. The app
//! loads them for the state of the teacher and keeps them. The service learns nothing but the state.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;
use url::Url;

use super::{Calendar, Day, short};
use crate::files::Problem;
use crate::web::Unanswered;

pub const SERVICE: &str = "https://openholidaysapi.org";
/// Three years of one state have about 50 entries with 300 bytes each.
pub(super) const MAX_ANSWER: usize = 1024 * 1024;
/// Characters of a name or a remark in an answer.
const MAX_NAME: usize = 80;
/// After so many days they are loaded again: a state can move its holidays.
const KEEP_DAYS: i64 = 30;

/// The states of Germany with their official signs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
pub enum FederalState {
    BB,
    BE,
    BW,
    BY,
    HB,
    HE,
    HH,
    MV,
    NI,
    NW,
    RP,
    SH,
    SL,
    SN,
    ST,
    TH,
}

impl FederalState {
    /// For example DE-BY.
    pub fn code(self) -> String {
        format!("DE-{self:?}")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Holiday {
    pub name: String,
    /// For which part of the state it is, if not for all of it.
    pub only: Option<String>,
    pub first: String,
    pub last: String,
    /// Free only for schools, for example the holidays in summer.
    pub is_school: bool,
}

/// What is known about the holidays of a state.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Holidays {
    /// The day on which they were loaded.
    pub loaded: String,
    /// They are known from this day to that one.
    pub first: String,
    pub last: String,
    /// In the order of their days.
    pub days: Vec<Holiday>,
}

impl Holidays {
    /// Those that count for the lessons. What is only for a part of the state counts if it is for the schools of general education,
    /// which most teachers with this app work at.
    pub(super) fn general(&self) -> impl Iterator<Item = &Holiday> {
        self.days.iter().filter(|one| {
            let only = one.only.as_deref();
            only.is_none_or(|only| only == GENERAL_SCHOOLS)
        })
    }

    /// Those that count for the lessons and have a day from the first one to the last one.
    pub(super) fn general_between(&self, first: &str, last: &str) -> Vec<Holiday> {
        let all = self.general();
        all.filter(|one| one.last.as_str() >= first && one.first.as_str() <= last)
            .cloned()
            .collect()
    }

    /// Whether holidays of the schools have begun by the first day and still go on at the last one. Around the end of July those are
    /// the ones in summer.
    pub(super) fn is_summer(&self, begun: &str, still: &str) -> bool {
        let mut all = self.general();
        all.any(|one| one.is_school && one.first.as_str() <= begun && one.last.as_str() >= still)
    }

    /// Whether there are no lessons on this day.
    pub(super) fn is_free(&self, day: &str) -> bool {
        self.general()
            .any(|one| one.first.as_str() <= day && one.last.as_str() >= day)
    }
}

/// Why no holidays were loaded. Those from before stay.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HolidaysProblem {
    Offline,
    /// The service refused, or its answer cannot be understood.
    Unusable,
    /// The service knows no holidays of this state.
    NoData,
    /// The calendar itself cannot be used.
    Calendar,
}

impl From<Problem> for HolidaysProblem {
    fn from(_: Problem) -> Self {
        Self::Calendar
    }
}

impl From<Unanswered> for HolidaysProblem {
    fn from(problem: Unanswered) -> Self {
        eprintln!("OpenHolidays gave no holidays: {problem:?}");
        match problem {
            Unanswered::Unreachable => Self::Offline,
            Unanswered::Refused(_) | Unanswered::TooLarge => Self::Unusable,
        }
    }
}

/// An entry as the service writes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    start_date: String,
    end_date: String,
    name: Vec<Text>,
    nationwide: bool,
    /// The states, or single towns, for which it is.
    #[serde(default)]
    subdivisions: Vec<Named>,
    /// Kinds of schools with holidays of their own.
    #[serde(default)]
    groups: Vec<Named>,
    /// For example the islands for which it is.
    #[serde(default)]
    comment: Vec<Text>,
}

/// The app asks for German texts.
#[derive(Deserialize)]
struct Text {
    text: String,
}

#[derive(Deserialize)]
struct Named {
    code: String,
}

const GENERAL_SCHOOLS: &str = "allgemeinbildende Schulen";

/// The only kinds of schools for which there are different holidays: those in Mecklenburg-Vorpommern.
const KINDS_OF_SCHOOLS: [(&str, &str); 2] = [
    ("DE-MV-ABS", GENERAL_SCHOOLS),
    ("DE-MV-BBS", "berufliche Schulen"),
];

impl Entry {
    /// It is for the whole state or a part of it that is named, and not only for a town.
    fn is_for(&self, state: &str) -> bool {
        self.nationwide || self.subdivisions.iter().any(|one| one.code == state)
    }

    fn only(&self) -> Option<String> {
        let has = |code: &str| self.groups.iter().any(|group| group.code == code);
        let schools: Vec<&str> = (KINDS_OF_SCHOOLS.iter())
            .filter(|(code, _)| has(code))
            .map(|(_, name)| *name)
            .collect();
        let places = first_text(&self.comment);
        match schools[..] {
            [only] => Some(only.into()),
            _ => places,
        }
    }

    /// Nothing if it cannot be right.
    fn holiday(&self, is_school: bool) -> Option<Holiday> {
        let (first, last) = (Day::parse(&self.start_date)?, Day::parse(&self.end_date)?);
        (first <= last).then_some(Holiday {
            name: first_text(&self.name)?,
            only: self.only(),
            first: first.to_string(),
            last: last.to_string(),
            is_school,
        })
    }
}

/// The first text. It comes from outside and is shown to the teacher and the model.
fn first_text(texts: &[Text]) -> Option<String> {
    let text = short(&texts.first()?.text, MAX_NAME);
    (!text.is_empty()).then_some(text)
}

/// The holidays of a state in an answer. One entry that cannot be right makes all of it doubtful.
pub(super) fn read(
    answer: &[u8],
    state: &str,
    is_school: bool,
) -> Result<Vec<Holiday>, HolidaysProblem> {
    let entries: Vec<Entry> = serde_json::from_slice(answer).map_err(|error| {
        eprintln!("the answer of OpenHolidays cannot be read: {error}");
        HolidaysProblem::Unusable
    })?;
    let own = entries.iter().filter(|entry| entry.is_for(state));
    let days: Option<Vec<Holiday>> = own.map(|entry| entry.holiday(is_school)).collect();
    match days {
        Some(days) if days.is_empty() => Err(HolidaysProblem::NoData),
        Some(days) => Ok(days),
        None => {
            eprintln!("an answer of OpenHolidays has an impossible entry");
            Err(HolidaysProblem::Unusable)
        }
    }
}

impl Calendar {
    /// Loads the holidays of the state if there are none yet or if they are old. What is there stays until the new ones are
    /// complete. They are stored by state, so a slow answer for another state replaces nothing.
    pub async fn renew_holidays(&self, state: FederalState) -> Result<(), HolidaysProblem> {
        let (today, known) = self.with(|store| Ok((Day::today(store)?, stored(store, state)?)))?;
        if known.is_some_and(|known| is_current(&known, today)) {
            return Ok(());
        }
        let period = today.school_years();
        let (school, public) = tokio::try_join!(
            self.load("SchoolHolidays", state, period),
            self.load("PublicHolidays", state, period),
        )?;
        let days = [school, public].concat();
        Ok(self.with(|store| store_holidays(store, state, today, period, &days))?)
    }

    async fn load(
        &self,
        kind: &str,
        state: FederalState,
        (first, last): (Day, Day),
    ) -> Result<Vec<Holiday>, HolidaysProblem> {
        let query = [
            ("countryIsoCode", "DE".into()),
            ("languageIsoCode", "DE".into()),
            ("subdivisionCode", state.code()),
            ("validFrom", first.to_string()),
            ("validTo", last.to_string()),
        ];
        let address = Url::parse_with_params(&format!("{}/{kind}", self.service), query);
        let address =
            address.expect("the address is always the same but for the state and the days");
        let answer = self.web.get(address.as_str(), MAX_ANSWER).await?;
        read(&answer, &state.code(), kind == "SchoolHolidays")
    }
}

/// They are for the right school years and were loaded not long ago.
pub(super) fn is_current(known: &Holidays, today: Day) -> bool {
    let (first, last) = today.school_years();
    let age = Day::parse(&known.loaded).map(|loaded| loaded.days_until(today));
    known.first == first.to_string()
        && known.last == last.to_string()
        && age.is_some_and(|age| (0..KEEP_DAYS).contains(&age))
}

pub(super) fn stored(store: &Connection, state: FederalState) -> Result<Option<Holidays>, Problem> {
    let code = state.code();
    let query = "SELECT loaded, first, last FROM states WHERE state = ?";
    let known = store.query_row(query, [&code], |row| {
        Ok(Holidays {
            loaded: row.get(0)?,
            first: row.get(1)?,
            last: row.get(2)?,
            days: Vec::new(),
        })
    });
    let Some(mut known) = known.optional()? else {
        return Ok(None);
    };
    let query = "SELECT name, only, first, last, school FROM holidays WHERE state = ?
                 ORDER BY first, last, rowid";
    let mut query = store.prepare_cached(query)?;
    let days = query.query_map([&code], |row| {
        Ok(Holiday {
            name: row.get(0)?,
            only: row.get(1)?,
            first: row.get(2)?,
            last: row.get(3)?,
            is_school: row.get(4)?,
        })
    })?;
    known.days = days.collect::<Result<_, _>>()?;
    Ok(Some(known))
}

fn store_holidays(
    store: &mut Connection,
    state: FederalState,
    today: Day,
    (first, last): (Day, Day),
    days: &[Holiday],
) -> Result<(), Problem> {
    let code = state.code();
    let change = store.transaction()?;
    change.execute("DELETE FROM holidays WHERE state = ?", [&code])?;
    for day in days {
        let query = "INSERT INTO holidays (state, name, only, first, last, school) VALUES (?, ?, ?, ?, ?, ?)";
        let values = params![code, day.name, day.only, day.first, day.last, day.is_school];
        change.execute(query, values)?;
    }
    let query = "INSERT OR REPLACE INTO states (state, loaded, first, last) VALUES (?, ?, ?, ?)";
    let period = [today, first, last].map(|day| day.to_string());
    change.execute(query, params![code, period[0], period[1], period[2]])?;
    Ok(change.commit()?)
}
