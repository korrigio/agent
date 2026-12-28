//! The timetable from the program of the school: behind a link that is read again and again, or from a file.
//!
//! Every single lesson is stored with a number that it keeps, also when the program gives it another one of its own.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::ics::{self, Answer, Found, Unread};
use super::kinds::{classes_in, suggest};
use super::link::Link;
use super::timetable::{Lesson, LessonState, Origin};
use super::{Calendar, Day};
use crate::files::{self, Class, Problem};
use crate::key_store::Refused;

/// The entry in the key store.
const LINK: &str = "timetable";
/// The link is read again after so much time, by the clock of the computer, because a laptop sleeps in between.
const AFTER_SUCCESS: Duration = Duration::from_secs(4 * 60 * 60);
const AFTER_FAILURE: Duration = Duration::from_secs(30 * 60);
/// More are no timetable.
const MAX_KINDS: usize = 500;
/// Characters of the name of a file.
const MAX_NAME: usize = 100;

/// Why the timetable was not read. The lessons from before stay.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TimetableProblem {
    /// It does not begin with https:// or webcal://.
    NotALink,
    TooLong,
    Offline,
    /// The program does not know the link any more, or it leads to where it must not lead.
    Refused,
    /// The program has a problem that should pass.
    Unusable,
    NotACalendar,
    TooLarge,
    /// This computer does not know the link, for example after a backup was restored here.
    NoLink,
    KeyStore,
    /// The file cannot be opened.
    File,
    /// The calendar itself cannot be used.
    Calendar,
}

impl From<Problem> for TimetableProblem {
    fn from(_: Problem) -> Self {
        Self::Calendar
    }
}

impl From<Refused> for TimetableProblem {
    fn from(_: Refused) -> Self {
        Self::KeyStore
    }
}

impl From<Unread> for TimetableProblem {
    fn from(problem: Unread) -> Self {
        match problem {
            Unread::NotACalendar => Self::NotACalendar,
            Unread::TooLarge => Self::TooLarge,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Link,
    File,
}

/// Where the lessons come from, without the link itself.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TimetableSource {
    pub kind: SourceKind,
    /// The name of the computer behind the link, or of the file.
    pub name: String,
    /// When it was read, in seconds since 1970.
    pub read: u32,
    /// So many entries are no lessons and were left out, because they go over whole days or into the next day.
    pub others: u32,
    /// Those with a lesson from today on, and those for which the teacher has decided something.
    pub kinds: Vec<EntryKind>,
}

/// Entries that the timetable program calls the same.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EntryKind {
    pub name: String,
    pub goes_to: GoesTo,
    /// The class to which it seems to belong, as long as the teacher has not decided.
    pub suggested: Option<u32>,
    /// So many lessons from today on.
    pub coming: u32,
    pub next: Option<Example>,
}

/// The next lesson of a kind, by which the teacher recognises it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Example {
    pub day: String,
    pub begins: String,
    pub ends: String,
    pub room: String,
}

/// What the teacher has decided about a kind of entries.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "class")]
pub enum GoesTo {
    /// Nothing yet. They are shown without a class.
    Open,
    Class(u32),
    /// They are not shown.
    Nowhere,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct KindChoice {
    pub name: String,
    pub goes_to: GoesTo,
}

/// The source as it is stored.
struct Source {
    id: u32,
    kind: SourceKind,
}

/// What the key store had before something was changed.
enum Before {
    Untouched,
    Had(Option<Vec<u8>>),
}

/// The tries to read the link since the app was started.
#[derive(Default)]
pub(super) struct Tries {
    count: u32,
    /// How the last one ended, and when.
    last: Option<(SystemTime, Result<(), TimetableProblem>)>,
}

impl Calendar {
    /// Reads the link once and keeps it. It takes the place of what was there; what the teacher has decided about the kinds
    /// stays.
    pub async fn connect_timetable(&self, link: &str) -> Result<(), TimetableProblem> {
        let link = Link::parse(link)?;
        let bytes = self.links.load(&link).await?;
        let answer = self.understand(bytes).await?;
        let before = self.keys.read(LINK).await?;
        self.keys.write(LINK, link.to_bytes()).await?;
        let before = Before::Had(before);
        self.replace_source(SourceKind::Link, &link.host(), answer, before)
            .await
    }

    /// Reads a file once.
    pub async fn import_timetable(&self, file: PathBuf) -> Result<(), TimetableProblem> {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let name: String = name.chars().take(MAX_NAME).collect();
        let read = move || files::read_chosen(&file, ics::MAX_BYTES as u64);
        let bytes = tokio::task::spawn_blocking(read).await;
        let bytes = bytes.map_err(|_| TimetableProblem::File)?;
        let bytes = bytes.map_err(|problem| match problem {
            files::Unread::TooLarge => TimetableProblem::TooLarge,
            problem => {
                eprintln!("the file with the timetable cannot be read: {problem:?}");
                TimetableProblem::File
            }
        })?;
        let answer = self.understand(bytes).await?;
        let before = self.take_link().await?;
        self.replace_source(SourceKind::File, &name, answer, before)
            .await
    }

    /// Forgets the link or the file, with its lessons and what the teacher has decided about them.
    pub async fn remove_timetable(&self) -> Result<(), TimetableProblem> {
        let before = self.take_link().await?;
        let removed = self.with(|store| {
            let change = store.transaction()?;
            change.execute_batch("DELETE FROM source; DELETE FROM lessons; DELETE FROM kinds")?;
            Ok(change.commit()?)
        });
        self.finish(removed, before).await
    }

    /// Reads the link again if it is time for that, or in any case if the teacher wants it. Otherwise it says how the last try
    /// ended.
    pub async fn renew_timetable(&self, is_wanted: bool) -> Result<(), TimetableProblem> {
        let before = self.tries().count;
        // Who comes while it is read waits and gets the same answer.
        let _alone = self.reading.lock().await;
        let source = self.with(|store| current(store))?;
        let Some(source) = source.filter(|source| source.kind == SourceKind::Link) else {
            return Ok(());
        };
        let (is_new, last) = {
            let tries = self.tries();
            (tries.count != before, tries.last)
        };
        if let Some((tried, ended)) = last
            && (is_new || (!is_wanted && is_fresh(tried, ended, SystemTime::now())))
        {
            return ended;
        }
        let ended = self.read_link(source.id).await;
        // If the teacher has replaced the link meanwhile, this says nothing about the new one.
        if self
            .with(|store| current(store))?
            .is_some_and(|present| present.id == source.id)
        {
            self.tried(ended);
            return ended;
        }
        Ok(())
    }

    async fn read_link(&self, source: u32) -> Result<(), TimetableProblem> {
        let link = self.keys.read(LINK).await?;
        let link = link.as_deref().and_then(Link::from_bytes);
        let link = link.ok_or(TimetableProblem::NoLink)?;
        let bytes = self.links.load(&link).await?;
        let answer = self.understand(bytes).await?;
        self.with(|store| {
            let change = store.transaction()?;
            if current(&change)?.is_some_and(|present| present.id == source) {
                store_answer(&change, answer)?;
            }
            Ok(change.commit()?)
        })?;
        Ok(())
    }

    /// Reading a large calendar takes a moment, and a mistake in the package must not end anything else.
    async fn understand(&self, bytes: Vec<u8>) -> Result<Answer, TimetableProblem> {
        let period = self.today()?.school_years();
        let read = tokio::task::spawn_blocking(move || ics::read(&bytes, period));
        let answer = read.await.map_err(|_| TimetableProblem::NotACalendar)??;
        let kinds: HashSet<&str> = answer.lessons.iter().map(|one| one.kind.as_str()).collect();
        match kinds.len() > MAX_KINDS {
            true => Err(TimetableProblem::TooLarge),
            false => Ok(answer),
        }
    }

    /// Takes the link out of the key store. Without a link the key store is not asked, which could want a password.
    async fn take_link(&self) -> Result<Before, TimetableProblem> {
        let source = self.with(|store| current(store))?;
        if source.is_none_or(|source| source.kind == SourceKind::File) {
            return Ok(Before::Untouched);
        }
        let before = self.keys.read(LINK).await?;
        self.keys.delete(LINK).await?;
        Ok(Before::Had(before))
    }

    async fn replace_source(
        &self,
        kind: SourceKind,
        name: &str,
        answer: Answer,
        before: Before,
    ) -> Result<(), TimetableProblem> {
        let stored = self.with(|store| {
            let change = store.transaction()?;
            change.execute("DELETE FROM source", [])?;
            let kind = match kind {
                SourceKind::Link => "link",
                SourceKind::File => "file",
            };
            let query = "INSERT INTO source (kind, name, read, others) VALUES (?, ?, 0, 0)";
            change.execute(query, params![kind, name])?;
            store_answer(&change, answer)?;
            Ok(change.commit()?)
        });
        self.finish(stored, before).await
    }

    /// If the calendar was not changed, the key store gets back what it had, as well as that is possible. A link that stays there
    /// wrongly is the one that the teacher wanted.
    async fn finish(
        &self,
        stored: Result<(), Problem>,
        before: Before,
    ) -> Result<(), TimetableProblem> {
        if let Err(problem) = stored {
            let put_back = match before {
                Before::Untouched => Ok(()),
                Before::Had(Some(link)) => self.keys.write(LINK, link).await,
                Before::Had(None) => self.keys.delete(LINK).await,
            };
            if put_back.is_err() {
                eprintln!("the key store did not take back what it had");
            }
            return Err(problem.into());
        }
        self.tried(Ok(()));
        Ok(())
    }

    /// Everything about the source for the window, or nothing if there is none.
    pub fn timetable_source(&self, classes: &[Class]) -> Result<Option<TimetableSource>, Problem> {
        self.with(|store| {
            let query = "SELECT kind, name, read, others FROM source";
            let source = store.query_row(query, [], |row| {
                Ok(TimetableSource {
                    kind: source_kind(&row.get::<_, String>(0)?),
                    name: row.get(1)?,
                    read: row.get(2)?,
                    others: row.get(3)?,
                    kinds: Vec::new(),
                })
            });
            let Some(mut source) = source.optional()? else {
                return Ok(None);
            };
            source.kinds = kinds(store, classes)?;
            Ok(Some(source))
        })
    }

    /// Stores what the teacher has decided. The classes exist.
    pub fn assign_kinds(&self, choices: &[KindChoice]) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            for KindChoice { name, goes_to } in choices {
                let (used, class) = match goes_to {
                    GoesTo::Open => ("open", None),
                    GoesTo::Class(class) => ("class", Some(*class)),
                    GoesTo::Nowhere => ("nowhere", None),
                };
                let query = "UPDATE kinds SET used = ?, class = ? WHERE name = ?";
                change.execute(query, params![used, class, name])?;
            }
            Ok(change.commit()?)
        })
    }

    fn tries(&self) -> MutexGuard<'_, Tries> {
        self.tries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tried(&self, ended: Result<(), TimetableProblem>) {
        let mut tries = self.tries();
        tries.count = tries.count.wrapping_add(1);
        tries.last = Some((SystemTime::now(), ended));
    }
}

/// Whether the last try is new enough. A clock that was set back does not count.
fn is_fresh(tried: SystemTime, ended: Result<(), TimetableProblem>, now: SystemTime) -> bool {
    let wait = match ended {
        Ok(()) => AFTER_SUCCESS,
        Err(_) => AFTER_FAILURE,
    };
    now.duration_since(tried).is_ok_and(|age| age < wait)
}

fn source_kind(text: &str) -> SourceKind {
    match text {
        "file" => SourceKind::File,
        _ => SourceKind::Link,
    }
}

fn current(store: &Connection) -> Result<Option<Source>, Problem> {
    let source = store.query_row("SELECT id, kind FROM source", [], |row| {
        Ok(Source {
            id: row.get(0)?,
            kind: source_kind(&row.get::<_, String>(1)?),
        })
    });
    Ok(source.optional()?)
}

fn read_use(used: &str, class: Option<u32>) -> GoesTo {
    match (used, class) {
        ("class", Some(class)) => GoesTo::Class(class),
        ("nowhere", _) => GoesTo::Nowhere,
        _ => GoesTo::Open,
    }
}

fn uses(store: &Connection) -> Result<HashMap<String, GoesTo>, Problem> {
    let mut query = store.prepare_cached("SELECT name, used, class FROM kinds")?;
    let uses = query.query_map([], |row| {
        let used: String = row.get(1)?;
        Ok((row.get(0)?, read_use(&used, row.get(2)?)))
    })?;
    Ok(uses.collect::<Result<_, _>>()?)
}

/// Those without a decision come first, and then in the order of their names.
fn kinds(store: &Connection, classes: &[Class]) -> Result<Vec<EntryKind>, Problem> {
    let today = Day::today(store)?.to_string();
    let query = "SELECT kind, day, begins, ends, room FROM lessons WHERE day >= ? AND NOT cancelled
                 ORDER BY day, begins";
    let mut query = store.prepare_cached(query)?;
    let mut coming: HashMap<String, (u32, Example)> = HashMap::new();
    let mut rows = query.query([today])?;
    while let Some(row) = rows.next()? {
        let example = Example {
            day: row.get(1)?,
            begins: row.get(2)?,
            ends: row.get(3)?,
            room: row.get(4)?,
        };
        coming.entry(row.get(0)?).or_insert((0, example)).0 += 1;
    }
    let mut kinds: Vec<EntryKind> = (uses(store)?.into_iter())
        .map(|(name, goes_to)| {
            let (coming, next) = coming.remove(&name).unzip();
            EntryKind {
                name,
                goes_to,
                suggested: None,
                coming: coming.unwrap_or_default(),
                next,
            }
        })
        .filter(|kind| kind.coming > 0 || kind.goes_to != GoesTo::Open)
        .collect();
    let names: Vec<&str> = kinds.iter().map(|kind| kind.name.as_str()).collect();
    let suggested = suggest(&names, classes);
    for (kind, suggested) in kinds.iter_mut().zip(suggested) {
        kind.suggested = suggested.filter(|_| kind.goes_to == GoesTo::Open);
    }
    kinds.sort_by_key(|kind| (kind.goes_to != GoesTo::Open, kind.name.to_lowercase()));
    Ok(kinds)
}

/// The lessons from the first day to the last one, without those that the teacher does not want to see.
pub(super) fn lessons(store: &Connection, from: &str, to: &str) -> Result<Vec<Lesson>, Problem> {
    let query = "SELECT lessons.id, kind, day, begins, ends, room, cancelled, class FROM lessons JOIN kinds ON name = kind
                 WHERE day BETWEEN ? AND ? AND used <> 'nowhere'";
    let mut query = store.prepare_cached(query)?;
    let lessons = query.query_map([from, to], |row| {
        Ok(Lesson {
            origin: Origin::Program { id: row.get(0)? },
            title: row.get(1)?,
            day: row.get(2)?,
            begins: row.get(3)?,
            ends: row.get(4)?,
            room: row.get(5)?,
            state: match row.get(6)? {
                true => LessonState::Cancelled,
                false => LessonState::Held,
            },
            class: row.get(7)?,
            number: None,
        })
    })?;
    Ok(lessons.collect::<Result<_, _>>()?)
}

/// The first and the last day of the timetable in each school year in which it has lessons of this class.
pub(super) fn known(store: &Connection, class: u32) -> Result<Vec<(String, String)>, Problem> {
    let query = "SELECT min(day), max(day) FROM lessons
                 GROUP BY substr(day, 1, 4) - (substr(day, 6, 2) < '08')
                 HAVING max(kind IN (SELECT name FROM kinds WHERE class = ? AND used = 'class'))";
    let mut query = store.prepare_cached(query)?;
    let days = query.query_map([class], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(days.collect::<Result<_, _>>()?)
}

/// The class does not exist any more, so what belonged to it is not shown.
pub(super) fn forget(store: &Connection, class: u32) -> Result<(), Problem> {
    let query = "UPDATE kinds SET used = 'nowhere', class = NULL WHERE class = ?";
    store.execute(query, [class])?;
    Ok(())
}

/// A lesson that is stored already.
#[derive(Clone, Debug, PartialEq)]
struct Known {
    id: u32,
    kind: String,
    key: String,
    day: String,
    begins: String,
    ends: String,
    is_cancelled: bool,
}

/// What has to be changed so that the stored lessons are those of the answer.
#[derive(Debug, Default, PartialEq)]
struct Changes {
    /// These are the same lessons, with what is new about them.
    same: Vec<(u32, Found)>,
    new: Vec<Found>,
    /// They are missing in the answer, so they do not take place.
    cancelled: Vec<u32>,
}

/// Stores the answer of the present source.
fn store_answer(store: &Connection, answer: Answer) -> Result<(), Problem> {
    let (first, _) = Day::today(store)?.school_years();
    store.execute("DELETE FROM lessons WHERE day < ?", [first.to_string()])?;
    let query =
        "SELECT id, kind, key, day, begins, ends, cancelled FROM lessons ORDER BY day, begins, id";
    let mut query = store.prepare_cached(query)?;
    let known = query.query_map([], |row| {
        Ok(Known {
            id: row.get(0)?,
            kind: row.get(1)?,
            key: row.get(2)?,
            day: row.get(3)?,
            begins: row.get(4)?,
            ends: row.get(5)?,
            is_cancelled: row.get(6)?,
        })
    })?;
    let known: Vec<Known> = known.collect::<Result<_, _>>()?;
    let others = answer.others;
    let changes = compare(&known, answer, &uses(store)?);
    for (id, found) in &changes.same {
        let query = "UPDATE lessons SET kind = ?, key = ?, day = ?, begins = ?, ends = ?, room = ?, cancelled = ? WHERE id = ?";
        let Found {
            kind,
            key,
            day,
            begins,
            ends,
            room,
            is_cancelled,
        } = found;
        let values = params![kind, key, day, begins, ends, room, is_cancelled, id];
        store.prepare_cached(query)?.execute(values)?;
    }
    for found in &changes.new {
        let query = "INSERT INTO lessons (kind, key, day, begins, ends, room, cancelled) VALUES (?, ?, ?, ?, ?, ?, ?)";
        let Found {
            kind,
            key,
            day,
            begins,
            ends,
            room,
            is_cancelled,
        } = found;
        let values = params![kind, key, day, begins, ends, room, is_cancelled];
        store.prepare_cached(query)?.execute(values)?;
    }
    for id in &changes.cancelled {
        store.execute("UPDATE lessons SET cancelled = 1 WHERE id = ?", [id])?;
    }
    store.execute_batch(
        "INSERT OR IGNORE INTO kinds (name, used) SELECT DISTINCT kind, 'open' FROM lessons;
         DELETE FROM kinds WHERE used = 'open' AND name NOT IN (SELECT kind FROM lessons)",
    )?;
    let read = files::now();
    store.execute(
        "UPDATE source SET read = ?, others = ?",
        params![read, others],
    )?;
    Ok(())
}

/// Finds the stored lessons in the answer again.
fn compare(known: &[Known], answer: Answer, uses: &HashMap<String, GoesTo>) -> Changes {
    let found = answer.lessons;
    let days = found.iter().map(|one| one.day.clone());
    let covered = days.clone().min().zip(days.max());
    // Before and after its lessons the answer says nothing.
    let is_covered = |lesson: &Known| {
        let is_inside =
            |(first, last): &(String, String)| lesson.day >= *first && lesson.day <= *last;
        covered.as_ref().is_some_and(is_inside)
    };
    let mut left: Vec<&Known> = known.iter().collect();
    let mut is_free = vec![true; found.len()];
    let mut same: Vec<(u32, usize)> = Vec::new();
    // Each step looks only at what the ones before have left over.
    let mut step = |left: &mut Vec<&Known>, find: &dyn Fn(&Known, &[bool]) -> Option<usize>| {
        left.retain(|lesson| {
            let index = find(lesson, &is_free);
            if let Some(index) = index {
                is_free[index] = false;
                same.push((lesson.id, index));
            }
            index.is_none()
        });
    };

    // The same at the same time.
    let mut by_place = HashMap::new();
    for (index, one) in found.iter().enumerate() {
        by_place.insert((&one.kind, &one.day, &one.begins), index);
    }
    step(&mut left, &|lesson, is_free| {
        let index = by_place
            .get(&(&lesson.kind, &lesson.day, &lesson.begins))
            .copied();
        index.filter(|index| is_free[*index])
    });

    // The program says that it is the same one, so it was moved.
    let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, one) in found
        .iter()
        .enumerate()
        .filter(|(_, one)| !one.key.is_empty())
    {
        by_key.entry(&one.key).or_default().push(index);
    }
    let mut keys: HashMap<&str, u32> = HashMap::new();
    for lesson in known {
        *keys.entry(&lesson.key).or_default() += 1;
    }
    step(&mut left, &|lesson, is_free| {
        let [index] = by_key.get(lesson.key.as_str())?[..] else {
            return None;
        };
        let is_it = keys.get(lesson.key.as_str()) == Some(&1) && found[index].kind == lesson.kind;
        (is_it && is_free[index]).then_some(index)
    });

    // Another entry stands in its place.
    let takes_place = || {
        found
            .iter()
            .enumerate()
            .filter(|(_, one)| !one.is_cancelled)
    };
    let mut by_day: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, one) in takes_place() {
        by_day.entry(&one.day).or_default().push(index);
    }
    step(&mut left, &|lesson, is_free| {
        let is_it = |one: &Found| {
            one.begins < lesson.ends
                && lesson.begins < one.ends
                && is_instead(&one.kind, &lesson.kind, uses)
        };
        let mut there = by_day.get(lesson.day.as_str())?.iter().copied();
        there.find(|index| is_free[*index] && is_it(&found[*index]))
    });

    // A program that gives a moved lesson a new number.
    let week = |day: &str| Day::parse(day).map(|day| day.monday().to_string());
    let mut by_week: HashMap<(&str, Option<String>), Vec<usize>> = HashMap::new();
    for (index, one) in takes_place() {
        by_week
            .entry((&one.kind, week(&one.day)))
            .or_default()
            .push(index);
    }
    step(&mut left, &|lesson, is_free| {
        if lesson.is_cancelled || !is_covered(lesson) {
            return None;
        }
        let mut there = by_week
            .get(&(lesson.kind.as_str(), week(&lesson.day)))?
            .iter()
            .copied();
        there.find(|index| is_free[*index])
    });

    let is_missing =
        |lesson: &&&Known| !answer.is_incomplete && !lesson.is_cancelled && is_covered(lesson);
    let cancelled = left
        .iter()
        .filter(is_missing)
        .map(|lesson| lesson.id)
        .collect();
    let mut found: Vec<Option<Found>> = found.into_iter().map(Some).collect();
    Changes {
        same: (same.into_iter())
            .filter_map(|(id, index)| Some((id, found[index].take()?)))
            .collect(),
        new: found.into_iter().flatten().collect(),
        cancelled,
    }
}

/// Whether an entry of the new kind at the same time is this lesson, only called differently, for example "Geo 8b Vertretung".
/// An entry for another class is not: then this lesson does not take place.
fn is_instead(new: &str, known: &str, uses: &HashMap<String, GoesTo>) -> bool {
    let goes_to = |kind: &str| uses.get(kind).copied().unwrap_or(GoesTo::Open);
    if new == known {
        return true;
    }
    match (goes_to(new), goes_to(known)) {
        (GoesTo::Class(new), GoesTo::Class(known)) => new == known,
        (GoesTo::Open, _) => {
            let (new, known) = (classes_in(new), classes_in(known));
            new.is_empty() || known.is_empty() || !new.is_disjoint(&known)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
