//! The dates and the lessons of the teacher, what else they have to do, and the holidays of their state. The calendar has a store of its own, so that the chats work
//! without it.
//!
//! Every change gives a date a new number. Whoever names an old one has not seen the change and is refused, so that neither
//! the teacher nor a chat overwrites something unnoticed.

mod changes;
mod day;
mod holidays;
mod ics;
mod import;
mod kinds;
mod link;
mod prepared;
mod timetable;
mod todos;
mod year;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::backup::{self, BackupProblem};
use crate::files::{Class, Problem};
use crate::key_store::{KeyStore, Keys};
use crate::one_line;
use crate::web::Web;

#[cfg(test)]
pub(crate) use changes::AS_FORMAT_7;
pub use changes::Change;
use changes::{Numbered, Recorded};
pub use day::Day;
pub use holidays::{FederalState, Holiday, Holidays, HolidaysProblem};
use import::Tries;
pub use import::{
    EntryKind, Example, GoesTo, KindChoice, SourceKind, TimetableProblem, TimetableSource,
};
use link::Links;
pub use prepared::{ChosenPath, Coming, Look, Now, Occasion, Over, Part, Planned, Remark};
pub use timetable::{
    ClassLessons, Lesson, LessonChange, LessonState, Letter, Origin, Week, WeeklyDetails,
    WeeklyLesson, Weeks,
};
pub use todos::{
    Due, LessonOfTodo, ListedTodo, Todo, TodoDetails, TodoWish, Todos, TodosNotChanged,
};
pub use year::{
    Balance, LessonOfSequence, NewSequence, NewYear, PlanOfClass, PlannedSequence, RecordedPlan,
    SequenceDetails, SequenceState, WholeYear, YearChange, YearPlan,
};

/// Characters. The window knows both too, see `src/EventForm.tsx`.
const MAX_TITLE: usize = 100;
const MAX_NOTE: usize = 500;
/// Days of one date.
const MAX_DAYS: i64 = 366;

/// What `open` makes.
pub(crate) const FORMAT: i32 = 8;

/// The tables are the same as in format 3. A version of the app that knows only that one would count the lessons on days without
/// lessons.
const NO_LESSONS: &str = "PRAGMA user_version = 4;";

/// What `changes` has became lists in format 8, see `changes.rs`.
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

/// What a store of format 1 does not have: the lessons.
const LESSONS: &str = "
BEGIN;
-- The normal week by hand. A lesson counts from \"first\" to \"last\", the days of a school year.
CREATE TABLE weekly (
    id INTEGER PRIMARY KEY AUTOINCREMENT, class INTEGER NOT NULL, weekday INTEGER NOT NULL, number INTEGER,
    begins TEXT NOT NULL, ends TEXT NOT NULL, room TEXT NOT NULL, weeks TEXT NOT NULL, first TEXT NOT NULL, last TEXT NOT NULL
);
-- The lesson that would be on \"day\" is cancelled or, with the other values, somewhere else.
CREATE TABLE singles (
    weekly INTEGER NOT NULL, day TEXT NOT NULL, moved TEXT, begins TEXT, ends TEXT, room TEXT, PRIMARY KEY (weekly, day)
);
-- From the week of this Monday on, week A or B.
CREATE TABLE letters (monday TEXT PRIMARY KEY, letter TEXT NOT NULL);
-- At most one: the timetable program. The link itself is only in the key store.
CREATE TABLE source (
    id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, name TEXT NOT NULL, read INTEGER NOT NULL, others INTEGER NOT NULL
);
-- What the teacher has decided about the entries with this name.
CREATE TABLE kinds (name TEXT PRIMARY KEY, used TEXT NOT NULL, class INTEGER);
CREATE TABLE lessons (
    id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, key TEXT NOT NULL, day TEXT NOT NULL, begins TEXT NOT NULL,
    ends TEXT NOT NULL, room TEXT NOT NULL, cancelled INTEGER NOT NULL
);
CREATE INDEX lessons_by_day ON lessons (day);
PRAGMA user_version = 2;
COMMIT;
";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    Exam,
    Other,
    /// The lessons by hand do not take place meanwhile: those of its class, or without one those of all classes.
    NoLessons,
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
    /// The only class or area that it reaches. Nothing if it reaches all of them and what belongs to none.
    pub class: Option<u32>,
}

impl AgentCall<'_> {
    fn reaches(&self, class: Option<u32>) -> bool {
        self.class.is_none() || self.class == class
    }
}

/// A date that the agent wants to enter. The details are checked already.
#[derive(Clone, Debug)]
pub struct DateWish {
    /// The number of the one in whose place it comes.
    pub replaces: Option<u32>,
    pub details: EventDetails,
}

/// What the agent has entered, and what it wanted to enter but is in the calendar like this already.
#[derive(Clone, Debug, PartialEq)]
pub struct Entered {
    /// The dates that take the place of others come first, so each one in `before` belongs to the one at the same place in `after`.
    pub change: Change<CalendarEvent>,
    pub known: Vec<CalendarEvent>,
}

/// Why the agent has changed nothing at all.
#[derive(Debug, PartialEq)]
pub enum NotChanged {
    /// It reaches no date with this number, or not any more. These are the ones that it reaches.
    Gone(u32, Vec<CalendarEvent>),
    /// All of it is there already.
    Known(Vec<CalendarEvent>),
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

    /// Whether something of this class overlaps with it, also only in part. Without a beginning it counts from the start of its first
    /// day, and without an end to the end of its last one.
    fn overlaps(&self, class: u32, day: &str, begins: &str, ends: &str) -> bool {
        let first = (
            self.first.as_str(),
            self.begins.as_deref().unwrap_or("00:00"),
        );
        let last = (self.last.as_str(), self.ends.as_deref().unwrap_or("24:00"));
        self.class.is_none_or(|own| own == class) && (day, ends) > first && (day, begins) < last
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
    /// Where the link to the timetable is.
    keys: Keys,
    links: Links,
    /// Held while the link is read again.
    reading: tokio::sync::Mutex<()>,
    tries: Mutex<Tries>,
}

/// A text from outside on one line, with at most so many characters.
fn short(text: &str, limit: usize) -> String {
    let signs = one_line(text);
    signs
        .chars()
        .filter(|sign| !sign.is_control())
        .take(limit)
        .collect()
}

impl Calendar {
    /// `data` is the app's own folder.
    pub fn new(data: PathBuf, keys: Arc<dyn KeyStore>) -> Self {
        Self::at(data, keys, holidays::SERVICE, None)
    }

    /// For tests: the holidays come from `service`, and all links lead to `links`.
    pub fn at(data: PathBuf, keys: Arc<dyn KeyStore>, service: &str, links: Option<&str>) -> Self {
        Self {
            data,
            web: Web::default(),
            service: service.into(),
            store: Mutex::default(),
            keys: Keys(keys),
            links: Links::at(links),
            reading: tokio::sync::Mutex::default(),
            tries: Mutex::default(),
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
            let new = insert(&change, &details)?;
            if let Some(id) = replaces {
                prepared::renumber(&change, id, new)?;
            }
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

    /// Enters all dates that the agent wants, as new ones or in place of others, or none. What is there already is left out.
    pub fn enter(
        &self,
        by: &AgentCall,
        wishes: Vec<DateWish>,
    ) -> Result<Result<Entered, NotChanged>, Problem> {
        self.with(|store| {
            let store = store.transaction()?;
            if let Some(change) = changes::done(&store, by)? {
                let known = Vec::new();
                return Ok(Ok(Entered { change, known }));
            }
            let mut all = events(&store)?;
            let (mut before, mut after, mut known) = (Vec::new(), Vec::new(), Vec::new());
            let (replacing, new): (Vec<_>, Vec<_>) =
                (wishes.into_iter()).partition(|wish| wish.replaces.is_some());
            for DateWish { replaces, details } in replacing.into_iter().chain(new) {
                if let Some(id) = replaces
                    && !(all.iter()).any(|one| one.id == id && by.reaches(one.details.class))
                {
                    all.retain(|one| by.reaches(one.details.class));
                    return Ok(Err(NotChanged::Gone(id, all)));
                }
                let is_known = |event: &&CalendarEvent| match Some(event.id) == replaces {
                    true => event.details == details,
                    false => event.details.is_double(&details),
                };
                if let Some(there) = all.iter().find(is_known) {
                    if !known.contains(there) {
                        known.push(there.clone());
                    }
                    continue;
                }
                let id = insert(&store, &details)?;
                if let Some(old) = replaces {
                    remove(&store, old)?;
                    prepared::renumber(&store, old, id)?;
                    before.extend(all.extract_if(.., |one| one.id == old));
                }
                let event = CalendarEvent { id, details };
                all.push(event.clone());
                after.push(event);
            }
            if after.is_empty() {
                // Without a commit nothing was changed.
                return Ok(Err(NotChanged::Known(known)));
            }
            let change = changes::note(&store, by, before, after)?;
            store.commit()?;
            Ok(Ok(Entered { change, known }))
        })
    }

    /// Deletes all dates that the agent wants to delete, or none.
    pub fn delete_all(
        &self,
        by: &AgentCall,
        dates: &BTreeSet<u32>,
    ) -> Result<Result<Change<CalendarEvent>, NotChanged>, Problem> {
        self.with(|store| {
            let store = store.transaction()?;
            if let Some(change) = changes::done(&store, by)? {
                return Ok(Ok(change));
            }
            let mut all = events(&store)?;
            all.retain(|one| by.reaches(one.details.class));
            if let Some(gone) = (dates.iter()).find(|id| !all.iter().any(|one| one.id == **id)) {
                return Ok(Err(NotChanged::Gone(*gone, all)));
            }
            all.retain(|one| dates.contains(&one.id));
            for one in &all {
                remove(&store, one.id)?;
            }
            let change = changes::note(&store, by, all, Vec::new())?;
            store.commit()?;
            Ok(Ok(change))
        })
    }

    /// Whether the calendar is still as the agent left it with this change.
    pub fn can_undo(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| Ok(undoable(store, id)?.is_some()))
    }

    /// Takes back one change of the agent, and nothing that anybody did later. Returns false if that is not possible any more.
    pub fn undo(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| {
            let store = store.transaction()?;
            let Some(undone) = undoable(&store, id)? else {
                return Ok(false);
            };
            for after in &undone.after {
                remove(&store, after.id)?;
            }
            for (place, before) in undone.before.iter().enumerate() {
                let new = insert(&store, &before.details)?;
                let last = undone.after.get(place).unwrap_or(before).id;
                prepared::renumber(&store, last, new)?;
            }
            changes::remove::<CalendarEvent>(&store, id)?;
            store.commit()?;
            Ok(true)
        })
    }

    /// The class does not exist any more. Its dates, lessons, plans and to-dos go with it, and what the teacher has written about them.
    pub fn forget_class(&self, class: u32) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            forget(&change, class)?;
            Ok(change.commit()?)
        })
    }

    /// The chat was deleted, so it prepares nothing, and nobody can take back its changes any more. The dates stay.
    pub fn forget_chat(&self, chat: &str) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            changes::forget_chat(&change, chat)?;
            prepared::forget_chat(&change, chat)?;
            Ok(change.commit()?)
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
    year::check(&store)?;
    todos::check(&store)?;
    changes::check(&store)?;
    Ok(events(&store)?.len())
}

fn open(file: &Path, classes: &[Class]) -> Result<Connection, Problem> {
    let mut database = Connection::open(file)?;
    database.pragma_update(None, "synchronous", "FULL")?;
    let format: i32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(0..=FORMAT).contains(&format) {
        eprintln!("the calendar has the unknown format {format}");
        return Err(Problem::CalendarUnavailable);
    }
    if format < 1 {
        database.execute_batch(TABLES)?;
    }
    if format < 2 {
        database.execute_batch(LESSONS)?;
    }
    if format < 3 {
        database.execute_batch(prepared::TABLES)?;
    }
    if format < 4 {
        database.execute_batch(NO_LESSONS)?;
    }
    if format < 5 {
        database.execute_batch(prepared::CHOSEN)?;
    }
    if format < 6 {
        database.execute_batch(year::TABLES)?;
    }
    if format < 7 {
        database.execute_batch(todos::TABLES)?;
    }
    if format < 8 {
        database.execute_batch(changes::TABLES)?;
    }
    let change = database.transaction()?;
    let query = "SELECT class FROM events WHERE class IS NOT NULL
                 UNION SELECT class FROM weekly UNION SELECT class FROM kinds WHERE class IS NOT NULL
                 UNION SELECT class FROM prepared UNION SELECT class FROM chosen
                 UNION SELECT class FROM remarks UNION SELECT class FROM plans
                 UNION SELECT class FROM todos WHERE class IS NOT NULL";
    let mut named: Vec<u32> = (change.prepare(query)?)
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    named.extend(changes::classes(&change)?);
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
    changes::forget_class(change, class)?;
    timetable::forget(change, class)?;
    prepared::forget(change, class)?;
    year::forget(change, class)?;
    import::forget(change, class)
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
                "noLessons" => EventKind::NoLessons,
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
        EventKind::NoLessons => "noLessons",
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

/// The change, if the calendar is still as the agent left it with it.
fn undoable(store: &Connection, id: u32) -> Result<Option<Change<CalendarEvent>>, Problem> {
    changes::undoable(store, id, events(store)?)
}

impl Recorded for CalendarEvent {
    const TABLE: &'static str = "changes";

    fn is_right(change: &Change<Self>) -> bool {
        let Change { before, after, .. } = change;
        let is_checked = |one: &Self| one.details.clone().checked().as_ref() == Ok(&one.details);
        (after.is_empty() || before.len() <= after.len())
            && before.iter().chain(after).all(is_checked)
    }
}

impl Numbered for CalendarEvent {
    fn number(&self) -> u32 {
        self.id
    }

    fn is_double(&self, other: &Self) -> bool {
        self.details.is_double(&other.details)
    }
}

#[cfg(test)]
mod tests;
