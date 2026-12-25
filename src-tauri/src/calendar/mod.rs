//! The dates of the teacher, and the holidays of their state. The calendar has a store of its own, so that the chats work
//! without it.
//!
//! Every change gives a date a new number. Whoever names an old one has not seen the change and is refused, so that neither
//! the teacher nor a chat overwrites something unnoticed.

mod day;
mod holidays;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::backup::{self, BackupProblem};
use crate::files::{Class, Problem};
use crate::one_line;
use crate::web::Web;

pub use day::Day;
pub use holidays::{FederalState, Holiday, Holidays, HolidaysProblem};

/// Characters. The window knows both too, see `src/EventForm.tsx`.
const MAX_TITLE: usize = 100;
const MAX_NOTE: usize = 500;
/// Days of one date.
const MAX_DAYS: i64 = 366;

/// What `open` makes.
pub(crate) const FORMAT: i32 = 1;

/// `before` and `after` are whole dates with their numbers.
const TABLES: &str = "
BEGIN;
CREATE TABLE events (
    id INTEGER PRIMARY KEY AUTOINCREMENT, class INTEGER, kind TEXT NOT NULL, title TEXT NOT NULL, first TEXT NOT NULL,
    last TEXT NOT NULL, begins TEXT, ends TEXT, note TEXT NOT NULL
);
-- What the agent did in a chat, as long as it can be taken back.
CREATE TABLE changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, chat TEXT NOT NULL, call TEXT NOT NULL, class INTEGER NOT NULL, before TEXT,
    after TEXT, UNIQUE (chat, call)
);
-- `loaded` is the day on which the holidays from `first` to `last` were loaded.
CREATE TABLE states (state TEXT PRIMARY KEY, loaded TEXT NOT NULL, first TEXT NOT NULL, last TEXT NOT NULL);
CREATE TABLE holidays (
    state TEXT NOT NULL, name TEXT NOT NULL, only TEXT, first TEXT NOT NULL, last TEXT NOT NULL, school INTEGER NOT NULL
);
PRAGMA user_version = 1;
COMMIT;
";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    Exam,
    Other,
}

/// What the teacher or the agent says about a date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EventDetails {
    pub class: Option<u32>,
    pub kind: EventKind,
    pub title: String,
    /// Days like 2027-01-18. Both are the same if it is only one.
    pub first: String,
    pub last: String,
    /// What the clock says, like 08:00. It begins on the first day and ends on the last one.
    pub begins: Option<String>,
    pub ends: Option<String>,
    pub note: String,
}

/// A date in the calendar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: u32,
    pub details: EventDetails,
}

/// Everything that the calendar shows.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// In the order of their days and times.
    pub events: Vec<CalendarEvent>,
    /// Nothing as long as none were loaded for the state of the teacher.
    pub holidays: Option<Holidays>,
}

/// A call with which the agent changes the calendar. Done again after a crash, it changes nothing more.
pub struct AgentCall<'a> {
    pub chat: &'a str,
    pub call: &'a str,
    pub class: u32,
}

/// What the agent has changed: a date without `before` is new, and one without `after` is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct EventChange {
    pub id: u32,
    pub before: Option<CalendarEvent>,
    pub after: Option<CalendarEvent>,
}

/// Why the agent has changed nothing.
#[derive(Debug, PartialEq)]
pub enum NotChanged {
    /// The class has no date with this number, or not any more. These are the ones that it has.
    Gone(Vec<CalendarEvent>),
    /// The class has this date already.
    Known(Box<CalendarEvent>),
}

impl EventDetails {
    /// The same without needless spaces, or what is wrong with it as the model reads it.
    pub fn checked(self) -> Result<Self, String> {
        let title = one_line(&self.title);
        let length = title.chars().count();
        if length == 0 || length > MAX_TITLE {
            return Err(format!(
                "A title has 1 to {MAX_TITLE} characters, this one has {length}."
            ));
        }
        let note = self.note.trim().to_owned();
        let length = note.chars().count();
        if length > MAX_NOTE {
            return Err(format!(
                "A note has at most {MAX_NOTE} characters, this one has {length}."
            ));
        }
        let day = |text: &str| {
            let day = Day::parse(text.trim());
            day.ok_or_else(|| format!("\"{text}\" is no day. Write days like 2027-01-18."))
        };
        let (first, last) = (day(&self.first)?, day(&self.last)?);
        if !(0..MAX_DAYS).contains(&first.days_until(last)) {
            return Err(format!(
                "The last day must not be before the first one, and at most {MAX_DAYS} days belong to one date."
            ));
        }
        let (begins, ends) = (time(self.begins)?, time(self.ends)?);
        match (&begins, &ends) {
            (None, Some(_)) => return Err("A date with an end also needs its beginning.".into()),
            (Some(begins), Some(ends)) if first == last && ends <= begins => {
                return Err("On one day the end has to be after the beginning.".into());
            }
            _ => {}
        }
        Ok(Self {
            title,
            note,
            first: first.to_string(),
            last: last.to_string(),
            begins,
            ends,
            ..self
        })
    }

    /// Whether both stand for the same thing. Only their notes or kinds can be different.
    fn is_double(&self, other: &Self) -> bool {
        let when = |it: &Self| {
            (
                it.first.clone(),
                it.last.clone(),
                it.begins.clone(),
                it.ends.clone(),
            )
        };
        self.class == other.class
            && self.title.to_lowercase() == other.title.to_lowercase()
            && when(self) == when(other)
    }
}

/// A time like 08:00. The hour may have one digit, and an empty text is none.
fn time(text: Option<String>) -> Result<Option<String>, String> {
    let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
        return Ok(None);
    };
    let number = |part: &str, below: u8| {
        let is_number = (1..=2).contains(&part.len()) && part.bytes().all(|it| it.is_ascii_digit());
        let number = part.parse().ok().filter(|number: &u8| *number < below);
        number.filter(|_| is_number)
    };
    let parts = text.trim().split_once(':');
    let parts = parts.filter(|(_, minutes)| minutes.len() == 2);
    let parts = parts.and_then(|(hour, minutes)| Some((number(hour, 24)?, number(minutes, 60)?)));
    match parts {
        Some((hour, minutes)) => Ok(Some(format!("{hour:02}:{minutes:02}"))),
        None => Err(format!("\"{text}\" is no time. Write times like 08:00.")),
    }
}

pub struct Calendar {
    data: PathBuf,
    web: Web,
    /// Where the holidays come from.
    service: String,
    store: Mutex<Option<Connection>>,
}

impl Calendar {
    /// `data` is the app's own folder.
    pub fn new(data: PathBuf) -> Self {
        Self::at(data, holidays::SERVICE)
    }

    pub fn at(data: PathBuf, service: &str) -> Self {
        Self {
            data,
            web: Web::default(),
            service: service.into(),
            store: Mutex::default(),
        }
    }

    /// Opens the store if it is not open yet. The file service, from which the classes come, has made the app's folder and
    /// locked it for this app. Nothing stays of a class that was removed just before the app ended.
    pub fn open(&self, classes: &[Class]) -> Result<(), Problem> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        if store.is_none() {
            let opened = open(&self.data.join("calendar.db"), classes);
            *store = Some(opened.map_err(of_calendar)?);
        }
        Ok(())
    }

    /// Everything goes through here, so that no problem of the calendar looks like one of the chats. The steps are short, so
    /// they may block.
    fn with<T>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let store = store.as_mut().ok_or(Problem::CalendarUnavailable)?;
        work(store).map_err(of_calendar)
    }

    /// Copies the calendar as it is now into this new file.
    pub(crate) fn copy_to(&self, file: &Path) -> Result<(), BackupProblem> {
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let store = store.as_ref().ok_or(Problem::CalendarUnavailable)?;
        backup::copy_database(store, file)
    }

    pub fn today(&self) -> Result<Day, Problem> {
        self.with(|store| Day::today(store))
    }

    /// All dates, and the holidays of this state.
    pub fn overview(&self, state: Option<FederalState>) -> Result<Overview, Problem> {
        self.with(|store| {
            Ok(Overview {
                events: events(store)?,
                holidays: match state {
                    Some(state) => holidays::stored(store, state)?,
                    None => None,
                },
            })
        })
    }

    /// Stores what the teacher wrote, as a new date or in place of this one.
    pub fn write(&self, replaces: Option<u32>, details: EventDetails) -> Result<(), Problem> {
        let details = details.checked().map_err(|reason| {
            eprintln!("a date was refused: {reason}");
            Problem::EventInvalid
        })?;
        self.with(|store| {
            let change = store.transaction()?;
            if let Some(id) = replaces {
                let known = event(&change, id)?.ok_or(Problem::EventChanged)?;
                if known.details == details {
                    return Ok(());
                }
                remove(&change, id)?;
            }
            insert(&change, &details)?;
            Ok(change.commit()?)
        })
    }

    /// The teacher deletes a date.
    pub fn delete(&self, id: u32) -> Result<(), Problem> {
        self.with(|store| match remove(store, id)? {
            true => Ok(()),
            false => Err(Problem::EventChanged),
        })
    }

    /// Does what the agent wants in the class of its chat: enters a date, puts it in place of another one, or only deletes
    /// that. The details are checked already.
    pub fn change(
        &self,
        by: &AgentCall,
        replaces: Option<u32>,
        details: Option<EventDetails>,
    ) -> Result<Result<EventChange, NotChanged>, Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            let known = "SELECT id, before, after FROM changes WHERE chat = ? AND call = ?";
            let known = change.query_row(known, [by.chat, by.call], recorded);
            if let Some(known) = known.optional()? {
                return Ok(Ok(known));
            }
            let own = events_of(&change, by.class)?;
            let before = match replaces {
                Some(id) => match own.iter().find(|event| event.id == id) {
                    Some(event) => Some(event.clone()),
                    None => return Ok(Err(NotChanged::Gone(own))),
                },
                None => None,
            };
            if let Some(details) = &details {
                let is_known = |event: &&CalendarEvent| match Some(event.id) == replaces {
                    true => event.details == *details,
                    false => event.details.is_double(details),
                };
                if let Some(known) = own.iter().find(is_known) {
                    return Ok(Err(NotChanged::Known(Box::new(known.clone()))));
                }
            }
            if let Some(before) = &before {
                remove(&change, before.id)?;
            }
            let after = details.map(|details| {
                let id = insert(&change, &details)?;
                Ok::<_, Problem>(CalendarEvent { id, details })
            });
            let after = after.transpose()?;
            let query =
                "INSERT INTO changes (chat, call, class, before, after) VALUES (?, ?, ?, ?, ?)
                         RETURNING id";
            let values = params![
                by.chat,
                by.call,
                by.class,
                before.as_ref().map(to_json),
                after.as_ref().map(to_json)
            ];
            let id = change.query_row(query, values, |row| row.get(0))?;
            change.commit()?;
            Ok(Ok(EventChange { id, before, after }))
        })
    }

    /// Whether the calendar is still as the agent left it with this change.
    pub fn can_undo(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| Ok(undoable(store, id)?.is_some()))
    }

    /// Takes back one change of the agent, and nothing that anybody did later. Returns false if that is not possible any more.
    pub fn undo(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            let Some(undone) = undoable(&change, id)? else {
                return Ok(false);
            };
            if let Some(after) = undone.after {
                remove(&change, after.id)?;
            }
            if let Some(before) = undone.before {
                insert(&change, &before.details)?;
            }
            change.execute("DELETE FROM changes WHERE id = ?", [id])?;
            change.commit()?;
            Ok(true)
        })
    }

    /// The class does not exist any more, and its dates go with it.
    pub fn forget_class(&self, class: u32) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            forget(&change, class)?;
            Ok(change.commit()?)
        })
    }

    /// The chat was deleted, so nobody can take back its changes any more. The dates stay.
    pub fn forget_chat(&self, chat: &str) -> Result<(), Problem> {
        self.with(|store| {
            store.execute("DELETE FROM changes WHERE chat = ?", [chat])?;
            Ok(())
        })
    }
}

/// What SQLite reports belongs to the calendar here.
fn of_calendar(problem: Problem) -> Problem {
    match problem {
        Problem::HistoryUnavailable => Problem::CalendarUnavailable,
        problem => problem,
    }
}

/// Opens the calendar in this folder once, which makes or converts it, and says how many dates it has.
pub(crate) fn try_open(data: &Path, classes: &[Class]) -> Result<usize, Problem> {
    let store = open(&data.join("calendar.db"), classes)?;
    Ok(events(&store)?.len())
}

fn open(file: &Path, classes: &[Class]) -> Result<Connection, Problem> {
    let mut database = Connection::open(file)?;
    database.pragma_update(None, "synchronous", "FULL")?;
    let format: i32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
    match format {
        0 => database.execute_batch(TABLES)?,
        FORMAT => {}
        _ => {
            eprintln!("the calendar has the unknown format {format}");
            return Err(Problem::CalendarUnavailable);
        }
    }
    let change = database.transaction()?;
    let query = "SELECT class FROM events WHERE class IS NOT NULL UNION SELECT class FROM changes";
    let named: Vec<u32> = (change.prepare(query)?)
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for class in named {
        if !classes.iter().any(|known| known.id == class) {
            forget(&change, class)?;
        }
    }
    change.commit()?;
    Ok(database)
}

fn forget(change: &Connection, class: u32) -> Result<(), Problem> {
    change.execute("DELETE FROM events WHERE class = ?", [class])?;
    change.execute("DELETE FROM changes WHERE class = ?", [class])?;
    Ok(())
}

const EVENTS: &str = "SELECT id, class, kind, title, first, last, begins, ends, note FROM events";

fn read_event(row: &Row) -> rusqlite::Result<CalendarEvent> {
    let kind: String = row.get(2)?;
    Ok(CalendarEvent {
        id: row.get(0)?,
        details: EventDetails {
            class: row.get(1)?,
            kind: match kind.as_str() {
                "exam" => EventKind::Exam,
                _ => EventKind::Other,
            },
            title: row.get(3)?,
            first: row.get(4)?,
            last: row.get(5)?,
            begins: row.get(6)?,
            ends: row.get(7)?,
            note: row.get(8)?,
        },
    })
}

/// All dates in the order of their days and times. Those without a time come first.
fn events(store: &Connection) -> Result<Vec<CalendarEvent>, Problem> {
    let query = format!("{EVENTS} ORDER BY first, begins, last, id");
    let mut query = store.prepare_cached(&query)?;
    let events = query.query_map([], read_event)?;
    Ok(events.collect::<Result<_, _>>()?)
}

fn events_of(store: &Connection, class: u32) -> Result<Vec<CalendarEvent>, Problem> {
    let mut events = events(store)?;
    events.retain(|event| event.details.class == Some(class));
    Ok(events)
}

fn event(store: &Connection, id: u32) -> Result<Option<CalendarEvent>, Problem> {
    let event = store.query_row(&format!("{EVENTS} WHERE id = ?"), [id], read_event);
    Ok(event.optional()?)
}

fn insert(store: &Connection, details: &EventDetails) -> Result<u32, Problem> {
    let EventDetails {
        class,
        kind,
        title,
        first,
        last,
        begins,
        ends,
        note,
    } = details;
    let kind = match kind {
        EventKind::Exam => "exam",
        EventKind::Other => "other",
    };
    let query = "INSERT INTO events (class, kind, title, first, last, begins, ends, note)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id";
    let values = params![class, kind, title, first, last, begins, ends, note];
    Ok(store.query_row(query, values, |row| row.get(0))?)
}

/// Whether it was there.
fn remove(store: &Connection, id: u32) -> Result<bool, Problem> {
    Ok(store.execute("DELETE FROM events WHERE id = ?", [id])? > 0)
}

fn to_json(event: &CalendarEvent) -> String {
    serde_json::to_string(event).expect("a date can always be written")
}

fn recorded(row: &Row) -> rusqlite::Result<EventChange> {
    let event = |column| -> rusqlite::Result<Option<CalendarEvent>> {
        let text: Option<String> = row.get(column)?;
        let event = text.map(|text| serde_json::from_str(&text)).transpose();
        event.map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                column,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    };
    Ok(EventChange {
        id: row.get(0)?,
        before: event(1)?,
        after: event(2)?,
    })
}

/// The change, if the calendar is still as the agent left it with it: what came from it is unchanged, and nobody has entered
/// again what would come back.
fn undoable(store: &Connection, id: u32) -> Result<Option<EventChange>, Problem> {
    let query = "SELECT id, before, after FROM changes WHERE id = ?";
    let change = store.query_row(query, [id], recorded).optional()?;
    let Some(change) = change else {
        return Ok(None);
    };
    let after = change.after.as_ref().map(|after| after.id);
    if let Some(after) = after
        && event(store, after)?.is_none()
    {
        return Ok(None);
    }
    if let Some(before) = &change.before {
        let is_double = |event: &CalendarEvent| {
            Some(event.id) != after && event.details.is_double(&before.details)
        };
        if events(store)?.iter().any(is_double) {
            return Ok(None);
        }
    }
    Ok(Some(change))
}

#[cfg(test)]
mod tests;
