//! What belongs to a lesson or an exam: the chats that prepare it, the files that the teacher has chosen for it, whether the
//! teacher has finished it, and how a lesson went.
//!
//! What is stored about a preparation only counts as long as its lesson or exam is there and belongs to the same class. The rest
//! needs no cleaning, because the calendar never gives a number twice. How a lesson went stays as the teacher wrote it, whatever
//! happens to the timetable later.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::timetable::{self, Lesson, LessonState, Origin};
use super::{Calendar, CalendarEvent, Day, EventKind, FederalState, events};
use crate::files::Problem;
use crate::one_line;

/// What a store of format 2 does not have.
pub(super) const TABLES: &str = "
BEGIN;
-- A lesson of the normal week has \"day\", the one on which it would be. For all others it is empty.
-- \"chat\" is the key of a chat that prepares it. If that is empty, the teacher says that it is finished.
CREATE TABLE prepared (
    kind TEXT NOT NULL, number INTEGER NOT NULL, day TEXT NOT NULL, class INTEGER NOT NULL, chat TEXT NOT NULL,
    PRIMARY KEY (kind, number, day, chat)
);
-- How a lesson went. \"held\" is the day on which it was.
CREATE TABLE remarks (
    kind TEXT NOT NULL, number INTEGER NOT NULL, day TEXT NOT NULL, class INTEGER NOT NULL, held TEXT NOT NULL,
    begins TEXT NOT NULL, text TEXT NOT NULL, PRIMARY KEY (kind, number, day)
);
PRAGMA user_version = 3;
COMMIT;
";

/// What a store of format 4 does not have.
pub(super) const CHOSEN: &str = "
BEGIN;
-- The files that the teacher has chosen for a lesson or an exam, which is named as in \"prepared\". \"since\" is the newest entry in
-- the history of the files at that time: whatever the app has moved after it is followed from there.
CREATE TABLE chosen (
    kind TEXT NOT NULL, number INTEGER NOT NULL, day TEXT NOT NULL, class INTEGER NOT NULL, path TEXT NOT NULL,
    since INTEGER NOT NULL, PRIMARY KEY (kind, number, day, path, since)
);
PRAGMA user_version = 5;
COMMIT;
";

/// In the place of a chat: the teacher says that it is finished.
const FINISHED: &str = "";
/// The tables whose rows go along with their lesson or exam. A to-do can only belong to a lesson, and those without one stay as they are.
const PREPARATIONS: [&str; 3] = ["prepared", "chosen", "todos"];
/// Characters. The window knows it too, see `src/Remarks.tsx`.
const MAX_REMARK: usize = 300;
/// Minutes between two lessons that are one double lesson.
const MAX_BREAK: u32 = 30;
/// Days before and after today in which lessons are looked for. The longest holidays are shorter.
const AROUND: i64 = 60;
/// Days after today in which the start page shows exams and other dates.
const DATES_AHEAD: i64 = 14;

/// Something in the calendar that can be prepared.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum Part {
    /// A lesson of the normal week, and the day on which it would be.
    Weekly { id: u32, day: String },
    /// A lesson of the timetable program.
    Program { id: u32 },
    /// An exam.
    Date { id: u32 },
}

/// A lesson, several that belong together, or an exam.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Occasion {
    /// The single lessons, or the one exam.
    pub parts: Vec<Part>,
    /// Only an exam can be without one.
    pub class: Option<u32>,
    /// Only an exam has one.
    pub title: Option<String>,
    /// Days like 2027-01-18. Both are the same if it is only one.
    pub first: String,
    pub last: String,
    pub begins: Option<String>,
    pub ends: Option<String>,
    pub room: String,
    pub state: LessonState,
    /// The teacher says so.
    pub is_finished: bool,
}

/// An occasion with the keys of the chats that prepare it, and the files that the teacher has chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub occasion: Occasion,
    pub chats: Vec<String>,
    pub files: Vec<ChosenPath>,
}

/// Where a file was when the teacher chose it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChosenPath {
    pub path: String,
    /// The newest entry in the history of the files at that time.
    pub since: u32,
}

/// One lesson or exam with what is around it.
#[derive(Debug, PartialEq)]
pub struct Look {
    pub planned: Planned,
    pub is_over: bool,
    pub remark: Option<Remark>,
    /// The lesson of the same class before this lesson that takes place.
    pub before: Option<(Planned, Option<Remark>)>,
}

/// How a lesson went, in the words of the teacher.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Remark {
    /// The lesson, or the first one of a double lesson.
    pub lesson: Part,
    pub class: u32,
    /// When it was.
    pub day: String,
    pub begins: String,
    pub text: String,
}

/// What comes next and what is just over.
#[derive(Debug, PartialEq)]
pub struct Coming {
    /// Those of today, and then those of the next day on which a lesson takes place.
    pub lessons: Vec<Planned>,
    pub exams: Vec<Planned>,
    /// The other dates that are near.
    pub dates: Vec<CalendarEvent>,
    /// The last lesson of each class, if it is over and the next one has not begun. The newest comes first.
    pub over: Vec<Over>,
}

/// A lesson that is over, and how it went if the teacher has said it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Over {
    pub occasion: Occasion,
    pub remark: Option<Remark>,
}

/// The day where the teacher is, and what the clock says there, like 08:00.
#[derive(Clone, Debug)]
pub struct Now {
    pub day: Day,
    pub clock: String,
}

impl From<&Origin> for Part {
    fn from(origin: &Origin) -> Self {
        match origin.clone() {
            Origin::Weekly { id, day } => Self::Weekly { id, day },
            Origin::Program { id } => Self::Program { id },
        }
    }
}

impl Part {
    /// How it is stored: its kind, number and day.
    pub(super) fn key(&self) -> (&'static str, u32, &str) {
        match self {
            Self::Weekly { id, day } => ("weekly", *id, day),
            Self::Program { id } => ("program", *id, ""),
            Self::Date { id } => ("date", *id, ""),
        }
    }

    pub(super) fn read(kind: &str, id: u32, day: String) -> Option<Self> {
        match kind {
            "weekly" => Some(Self::Weekly { id, day }),
            "program" => Some(Self::Program { id }),
            "date" => Some(Self::Date { id }),
            _ => None,
        }
    }
}

impl Occasion {
    fn of_lesson(lesson: &Lesson) -> Self {
        Self {
            parts: vec![Part::from(&lesson.origin)],
            class: lesson.class,
            title: None,
            first: lesson.day.clone(),
            last: lesson.day.clone(),
            begins: Some(lesson.begins.clone()),
            ends: Some(lesson.ends.clone()),
            room: lesson.room.clone(),
            state: lesson.state,
            is_finished: false,
        }
    }

    fn of_exam(CalendarEvent { id, details }: CalendarEvent) -> Self {
        Self {
            parts: vec![Part::Date { id }],
            class: details.class,
            title: Some(details.title),
            first: details.first,
            last: details.last,
            begins: details.begins,
            ends: details.ends,
            room: String::new(),
            state: LessonState::Held,
            is_finished: false,
        }
    }

    pub fn takes_place(&self) -> bool {
        self.state != LessonState::Cancelled
    }

    fn has_begun(&self, now: &Now) -> bool {
        let begins = self.begins.as_deref().unwrap_or_default();
        (self.first.as_str(), begins) <= (now.day.to_string().as_str(), &now.clock)
    }

    /// Without a time it is over when its day is.
    pub fn is_over(&self, now: &Now) -> bool {
        let today = now.day.to_string();
        match &self.ends {
            Some(ends) => (&self.last, ends) <= (&today, &now.clock),
            None => self.last < today,
        }
    }

    /// Whether this lesson, which begins later, goes on with the same class after at most a break.
    fn goes_on_with(&self, lesson: &Lesson) -> bool {
        let is_same = self.class == lesson.class && self.first == lesson.day;
        let is_alike = self.takes_place() == (lesson.state != LessonState::Cancelled);
        let ends = self.ends.as_deref().and_then(minutes);
        let is_near = ends
            .zip(minutes(&lesson.begins))
            .is_some_and(|(ends, begins)| begins <= ends + MAX_BREAK);
        is_same && is_alike && is_near
    }

    fn add(&mut self, lesson: &Lesson) {
        self.parts.push(Part::from(&lesson.origin));
        self.ends = self.ends.take().max(Some(lesson.ends.clone()));
        let is_new = !self.room.split(", ").any(|room| room == lesson.room);
        if is_new && !lesson.room.is_empty() {
            if !self.room.is_empty() {
                self.room += ", ";
            }
            self.room += &lesson.room;
        }
        if lesson.state == LessonState::Moved {
            self.state = LessonState::Moved;
        }
    }
}

/// The lessons of all classes, those that belong together as one. They come and stay in the order of their times.
fn together(lessons: &[Lesson]) -> Vec<Occasion> {
    // The teacher has another lesson between these two.
    let is_interrupted = |before: &Occasion, lesson: &Lesson| {
        lessons.iter().any(|other| {
            let is_between = other.day == lesson.day
                && Some(&other.begins) >= before.ends.as_ref()
                && other.begins < lesson.begins;
            is_between && other.class != lesson.class && other.state != LessonState::Cancelled
        })
    };
    let mut all: Vec<Occasion> = Vec::new();
    for lesson in lessons.iter().filter(|lesson| lesson.class.is_some()) {
        let mut before = all.iter_mut().rev();
        // Another class can have its lesson at the same time.
        match before.find(|one| one.goes_on_with(lesson) && !is_interrupted(one, lesson)) {
            Some(before) => before.add(lesson),
            None => all.push(Occasion::of_lesson(lesson)),
        }
    }
    all
}

/// Since midnight, for a time like 08:00.
fn minutes(time: &str) -> Option<u32> {
    let (hours, minutes) = time.split_once(':')?;
    Some(hours.parse::<u32>().ok()? * 60 + minutes.parse::<u32>().ok()?)
}

/// Everything that is stored about preparations.
struct Stored {
    /// For each part the classes and chats.
    chats: HashMap<Part, Vec<(u32, String)>>,
    /// For each part the classes and files.
    files: HashMap<Part, Vec<(u32, ChosenPath)>>,
}

impl Stored {
    fn read(store: &Connection) -> Result<Self, Problem> {
        let query = "SELECT kind, number, day, class, chat FROM prepared ORDER BY rowid";
        let mut query = store.prepare_cached(query)?;
        let mut rows = query.query([])?;
        let mut all: HashMap<_, Vec<_>> = HashMap::new();
        while let Some(row) = rows.next()? {
            if let Some(part) = Part::read(&row.get::<_, String>(0)?, row.get(1)?, row.get(2)?) {
                let stored = all.entry(part).or_default();
                stored.push((row.get(3)?, row.get(4)?));
            }
        }
        Ok(Self {
            chats: all,
            files: chosen(store)?,
        })
    }

    /// The chats and files of any of its lessons. It is finished when all of them are, so a lesson that is added later is not.
    fn plan(&self, mut occasion: Occasion) -> Planned {
        let of_part = |part: &Part| {
            let stored = self.chats.get(part).into_iter().flatten();
            let own = stored.filter(|(class, _)| Some(*class) == occasion.class);
            own.map(|(_, chat)| chat.as_str()).collect::<Vec<_>>()
        };
        let stored: Vec<Vec<&str>> = occasion.parts.iter().map(of_part).collect();
        let is_finished = stored.iter().all(|chats| chats.contains(&FINISHED));
        let mut seen = HashSet::new();
        let chats = stored.into_iter().flatten();
        let chats = chats.filter(|chat| *chat != FINISHED && seen.insert(*chat));
        let chats = chats.map(str::to_owned).collect();
        let mut files: Vec<ChosenPath> = Vec::new();
        for (class, file) in
            (occasion.parts.iter()).flat_map(|part| self.files.get(part).into_iter().flatten())
        {
            if Some(*class) == occasion.class && !files.contains(file) {
                files.push(file.clone());
            }
        }
        occasion.is_finished = is_finished;
        Planned {
            occasion,
            chats,
            files,
        }
    }
}

impl Calendar {
    pub fn now(&self) -> Result<Now, Problem> {
        // Both at once, so that midnight cannot come between them.
        let query = "SELECT date('now', 'localtime'), strftime('%H:%M', 'now', 'localtime')";
        self.with(|store| {
            let (day, clock): (String, String) =
                store.query_row(query, [], |row| Ok((row.get(0)?, row.get(1)?)))?;
            let day = Day::of_clock(&day)?;
            Ok(Now { day, clock })
        })
    }

    /// The lessons of today and of the next day with one, the exams that are near, and the last lesson of each class.
    pub fn coming(&self, state: Option<FederalState>, now: &Now) -> Result<Coming, Problem> {
        self.with(|store| {
            let (first, last) = (now.day.plus(-AROUND), now.day.plus(AROUND));
            let all = together(&timetable::lessons(store, state, first, last)?);
            let today = now.day.to_string();
            let mut later = all.iter().filter(|one| one.first > today);
            let next = later.find(|one| one.takes_place());
            let next = next.map(|one| one.first.clone());

            let mut classes = HashSet::new();
            let begun = all.iter().rev();
            let begun = begun.filter(|one| one.takes_place() && one.has_begun(now));
            let newest = begun.filter(|one| classes.insert(one.class));
            let over: Vec<Occasion> = newest.filter(|one| one.is_over(now)).cloned().collect();
            let remarks = remarks(store)?;
            let over = over.into_iter().map(|occasion| {
                let remark = remark_about(&remarks, &occasion);
                Over { occasion, remark }
            });

            let until = now.day.plus(DATES_AHEAD).to_string();
            let mut near = events(store)?;
            near.retain(|CalendarEvent { details, .. }| {
                details.last >= today && details.first <= until
            });
            let (exams, dates): (Vec<_>, Vec<_>) =
                (near.into_iter()).partition(|one| one.details.kind == EventKind::Exam);

            let stored = Stored::read(store)?;
            let lessons = all.into_iter();
            let lessons =
                lessons.filter(|one| one.first == today || Some(&one.first) == next.as_ref());
            Ok(Coming {
                over: over.collect(),
                lessons: lessons.map(|one| stored.plan(one)).collect(),
                exams: (exams.into_iter())
                    .map(|one| stored.plan(Occasion::of_exam(one)))
                    .collect(),
                dates,
            })
        })
    }

    /// The lessons in the week of this day that belong to a class.
    pub fn planned_week(
        &self,
        state: Option<FederalState>,
        day: Day,
    ) -> Result<Vec<Planned>, Problem> {
        self.with(|store| {
            let monday = day.monday();
            let all = together(&timetable::lessons(store, state, monday, monday.plus(6))?);
            let stored = Stored::read(store)?;
            Ok(all.into_iter().map(|one| stored.plan(one)).collect())
        })
    }

    pub fn planned_exams(&self) -> Result<Vec<Planned>, Problem> {
        self.with(|store| {
            let stored = Stored::read(store)?;
            let all = exams(store)?.into_iter();
            Ok(all.map(|one| stored.plan(one)).collect())
        })
    }

    /// The exam, or the lesson that is on this day, with what is around it.
    pub fn look(
        &self,
        part: &Part,
        day: Day,
        state: Option<FederalState>,
        now: &Now,
    ) -> Result<Look, Problem> {
        self.with(|store| {
            let is_exam = matches!(part, Part::Date { .. });
            let mut all = match is_exam {
                true => exams(store)?,
                false => together(&timetable::lessons(store, state, day.plus(-AROUND), day)?),
            };
            let is_meant = |one: &Occasion| one.class.is_some() && one.parts.contains(part);
            let place = all.iter().position(is_meant).ok_or(match is_exam {
                true => Problem::EventChanged,
                false => Problem::LessonGone,
            })?;
            let occasion = all.swap_remove(place);
            all.truncate(place);
            let is_before = |one: &Occasion| one.class == occasion.class && one.takes_place();
            let before = all.into_iter().rfind(is_before).filter(|_| !is_exam);
            let (stored, remarks) = (Stored::read(store)?, remarks(store)?);
            Ok(Look {
                is_over: occasion.is_over(now),
                remark: remark_about(&remarks, &occasion),
                before: before.map(|one| {
                    let remark = remark_about(&remarks, &one);
                    (stored.plan(one), remark)
                }),
                planned: stored.plan(occasion),
            })
        })
    }

    /// What a chat of this class can prepare: the next lessons and all exams that come. What it already belongs to is there in
    /// any case, however far away it is.
    pub fn occasions(
        &self,
        class: u32,
        chat: &str,
        state: Option<FederalState>,
        now: &Now,
    ) -> Result<Vec<Planned>, Problem> {
        self.with(|store| {
            let near = now.day.plus(AROUND);
            let (first, last) = now.day.school_years();
            let last = last.max(near);
            let mut all = together(&timetable::lessons(store, state, first, last)?);
            all.extend(exams(store)?);
            all.retain(|one| one.class == Some(class));
            all.sort_by_key(|one| (one.first.clone(), one.begins.clone()));
            let near = near.to_string();
            let stored = Stored::read(store)?;
            let all = all.into_iter().map(|one| stored.plan(one));
            let is_offered = |one: &Planned| {
                let is_own = one.chats.iter().any(|known| known == chat);
                let is_near = one.occasion.title.is_some() || one.occasion.first <= near;
                is_own || (is_near && one.occasion.takes_place() && !one.occasion.is_over(now))
            };
            Ok(all.filter(is_offered).collect())
        })
    }

    /// From now on this chat prepares these parts, or it does not any more. Like everything here, it can be done twice.
    pub fn prepare(
        &self,
        class: u32,
        parts: &[Part],
        chat: &str,
        is_wanted: bool,
    ) -> Result<(), Problem> {
        self.store_prepared(class, parts, chat, is_wanted)
    }

    /// The teacher says that these parts are finished, or that they are not.
    pub fn set_finished(
        &self,
        class: u32,
        parts: &[Part],
        is_finished: bool,
    ) -> Result<(), Problem> {
        self.store_prepared(class, parts, FINISHED, is_finished)
    }

    fn store_prepared(
        &self,
        class: u32,
        parts: &[Part],
        chat: &str,
        is_wanted: bool,
    ) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            for part in parts {
                let (kind, number, day) = part.key();
                // One of another class would not count, and the new one takes its place.
                let query = match is_wanted {
                    true => "INSERT OR REPLACE INTO prepared (kind, number, day, chat, class) VALUES (?, ?, ?, ?, ?)",
                    false => {
                        "DELETE FROM prepared WHERE kind = ? AND number = ? AND day = ? AND chat = ? AND class = ?"
                    }
                };
                change.execute(query, params![kind, number, day, chat, class])?;
            }
            Ok(change.commit()?)
        })
    }

    /// The files that the teacher has chosen for these parts.
    pub fn chosen(&self, class: u32, parts: &[Part]) -> Result<Vec<ChosenPath>, Problem> {
        let all = self.with(|store| chosen(store))?;
        let all = parts
            .iter()
            .flat_map(|part| all.get(part).into_iter().flatten());
        let own = all.filter(|(of, _)| *of == class);
        Ok(own.map(|(_, file)| file.clone()).collect())
    }

    /// The teacher chooses this file for these parts.
    pub fn choose(&self, class: u32, parts: &[Part], file: &ChosenPath) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            for part in parts {
                let (kind, number, day) = part.key();
                let query = "INSERT OR REPLACE INTO chosen (kind, number, day, class, path, since) VALUES (?, ?, ?, ?, ?, ?)";
                let values = params![kind, number, day, class, file.path, file.since];
                change.execute(query, values)?;
            }
            Ok(change.commit()?)
        })
    }

    /// These files do not belong to these parts any more.
    pub fn leave_out(
        &self,
        class: u32,
        parts: &[Part],
        files: &[ChosenPath],
    ) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            for part in parts {
                let (kind, number, day) = part.key();
                for file in files {
                    let query = "DELETE FROM chosen WHERE kind = ? AND number = ? AND day = ? AND class = ? AND path = ? AND since = ?";
                    let values = params![kind, number, day, class, file.path, file.since];
                    change.execute(query, values)?;
                }
            }
            Ok(change.commit()?)
        })
    }

    /// How the lessons of a class went, the newest first.
    pub fn remarks(&self, class: u32) -> Result<Vec<Remark>, Problem> {
        let mut all = self.with(|store| remarks(store))?;
        all.retain(|remark| remark.class == class);
        Ok(all)
    }

    /// Stores how a lesson went, in place of what was there about it. A longer text is cut off, and an empty one changes nothing.
    pub fn write_remark(&self, remark: &Remark) -> Result<(), Problem> {
        let text: String = one_line(&remark.text).chars().take(MAX_REMARK).collect();
        if text.is_empty() {
            return Ok(());
        }
        self.with(|store| {
            let (kind, number, origin_day) = remark.lesson.key();
            let query =
                "INSERT OR REPLACE INTO remarks (kind, number, day, class, held, begins, text)
                         VALUES (?, ?, ?, ?, ?, ?, ?)";
            let Remark {
                class, day, begins, ..
            } = remark;
            let values = params![kind, number, origin_day, class, day, begins, text];
            store.execute(query, values)?;
            Ok(())
        })
    }

    /// That it is gone already is no problem.
    pub fn delete_remark(&self, lesson: &Part) -> Result<(), Problem> {
        self.with(|store| {
            let (kind, number, day) = lesson.key();
            let query = "DELETE FROM remarks WHERE kind = ? AND number = ? AND day = ?";
            store.execute(query, params![kind, number, day])?;
            Ok(())
        })
    }
}

/// All files that were chosen, for each part with their classes, in the order in which the teacher chose them.
fn chosen(store: &Connection) -> Result<HashMap<Part, Vec<(u32, ChosenPath)>>, Problem> {
    let query = "SELECT kind, number, day, class, path, since FROM chosen ORDER BY rowid";
    let mut query = store.prepare_cached(query)?;
    let mut rows = query.query([])?;
    let mut all: HashMap<_, Vec<_>> = HashMap::new();
    while let Some(row) = rows.next()? {
        if let Some(part) = Part::read(&row.get::<_, String>(0)?, row.get(1)?, row.get(2)?) {
            let (path, since) = (row.get(4)?, row.get(5)?);
            let stored = all.entry(part).or_default();
            stored.push((row.get(3)?, ChosenPath { path, since }));
        }
    }
    Ok(all)
}

/// What the teacher has said about a lesson or about any part of a double lesson.
fn remark_about(remarks: &[Remark], occasion: &Occasion) -> Option<Remark> {
    let is_about = |remark: &&Remark| {
        let is_own = Some(remark.class) == occasion.class;
        is_own && occasion.parts.contains(&remark.lesson)
    };
    remarks.iter().find(is_about).cloned()
}

fn exams(store: &Connection) -> Result<Vec<Occasion>, Problem> {
    let events = events(store)?.into_iter();
    let exams = events.filter(|event| event.details.kind == EventKind::Exam);
    Ok(exams.map(Occasion::of_exam).collect())
}

/// All of them, the newest first.
fn remarks(store: &Connection) -> Result<Vec<Remark>, Problem> {
    let query = "SELECT kind, number, day, class, held, begins, text FROM remarks ORDER BY held DESC, begins DESC";
    let mut query = store.prepare_cached(query)?;
    let mut rows = query.query([])?;
    let mut all = Vec::new();
    while let Some(row) = rows.next()? {
        if let Some(lesson) = Part::read(&row.get::<_, String>(0)?, row.get(1)?, row.get(2)?) {
            all.push(Remark {
                lesson,
                class: row.get(3)?,
                day: row.get(4)?,
                begins: row.get(5)?,
                text: row.get(6)?,
            });
        }
    }
    Ok(all)
}

/// A date has got another number, because it was changed. What was prepared for it goes along.
pub(super) fn renumber(store: &Connection, old: u32, new: u32) -> Result<(), Problem> {
    for table in PREPARATIONS {
        let query = format!("UPDATE {table} SET number = ? WHERE kind = 'date' AND number = ?");
        store.execute(&query, [new, old])?;
    }
    Ok(())
}

/// A lesson of the normal week is so many days later in each week now. What was prepared for it goes along.
pub(super) fn shift(store: &Connection, weekly: u32, days: i8) -> Result<(), Problem> {
    for table in PREPARATIONS {
        let query =
            format!("UPDATE {table} SET day = date(day, ?) WHERE kind = 'weekly' AND number = ?");
        store.execute(&query, params![format!("{days:+} days"), weekly])?;
    }
    Ok(())
}

pub(super) fn forget(store: &Connection, class: u32) -> Result<(), Problem> {
    for table in PREPARATIONS {
        store.execute(&format!("DELETE FROM {table} WHERE class = ?"), [class])?;
    }
    store.execute("DELETE FROM remarks WHERE class = ?", [class])?;
    Ok(())
}

pub(super) fn forget_chat(store: &Connection, chat: &str) -> Result<(), Problem> {
    store.execute("DELETE FROM prepared WHERE chat = ?", [chat])?;
    Ok(())
}

#[cfg(test)]
mod tests;
