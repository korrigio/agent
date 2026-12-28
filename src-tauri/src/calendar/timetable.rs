//! The lessons: those of a normal week that the teacher has entered by hand, with what is different for a single one, and
//! together with them the ones from their timetable program, see `import.rs`.
//!
//! A lesson by hand is stored once with its weekday. Its days are calculated each time, so that new holidays and dates without lessons
//! count at once.

use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::holidays::{FederalState, Holidays};
use super::{Calendar, Day, EventDetails, EventKind, events, holidays, import, prepared, time};
use crate::files::Problem;
use crate::one_line;

/// Characters. The window knows it too, see `src/WeeklyForm.tsx`.
pub(super) const MAX_ROOM: usize = 40;
/// No school has more lessons on one day.
const MAX_NUMBER: u8 = 15;
/// More cannot be a week, and each of them costs a little time for every message.
const MAX_WEEKLY: u32 = 300;

/// In which weeks a lesson takes place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Weeks {
    #[default]
    Every,
    A,
    B,
}

/// Which of the two alternating weeks it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Letter {
    A,
    B,
}

/// What the teacher enters about a lesson of the normal week.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyDetails {
    pub class: u32,
    /// From 1 for Monday to 7.
    pub weekday: u8,
    /// Which lesson of the day it is, if the teacher says it.
    pub number: Option<u8>,
    pub begins: String,
    pub ends: String,
    /// Can be empty.
    pub room: String,
    pub weeks: Weeks,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyLesson {
    pub id: u32,
    pub details: WeeklyDetails,
}

/// What is different for one lesson.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum LessonChange {
    Cancelled,
    Moved {
        day: String,
        begins: String,
        ends: String,
        room: String,
    },
}

/// Where a lesson comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum Origin {
    /// The lesson of the normal week, and the day on which it would be.
    Weekly { id: u32, day: String },
    /// The timetable program of the school. The number stays the same as long as it is the same lesson.
    Program { id: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LessonState {
    Held,
    /// The teacher has moved it to where it is now.
    Moved,
    Cancelled,
}

/// One lesson on one day.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub origin: Origin,
    /// Nothing if the teacher has not said yet to which class it belongs.
    pub class: Option<u32>,
    /// How the timetable program calls it.
    pub title: Option<String>,
    pub number: Option<u8>,
    pub day: String,
    pub begins: String,
    pub ends: String,
    pub room: String,
    pub state: LessonState,
}

/// Everything about the lessons of a week.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Week {
    /// In the order of their times.
    pub lessons: Vec<Lesson>,
    /// Nothing if the weeks do not alternate.
    pub letter: Option<Letter>,
    /// The normal week, for the forms.
    pub weekly: Vec<WeeklyLesson>,
}

/// What is known about the lessons of one class.
pub struct ClassLessons {
    /// In the order of their times.
    pub lessons: Vec<Lesson>,
    /// Earlier than on this day there were others that nobody knows. Nothing if there is no timetable of this class.
    pub known_from: Option<String>,
    /// Later than on this day there can be others that nobody knows yet. Nothing if there is no timetable of this class.
    pub known_until: Option<String>,
    /// Some were entered by hand, for which the holidays count.
    pub has_weekly: bool,
}

/// A lesson of the normal week with the days of its school year.
struct YearLesson {
    lesson: WeeklyLesson,
    first: Day,
    last: Day,
}

/// A single lesson that is different.
struct Single {
    weekly: u32,
    day: String,
    change: LessonChange,
}

impl WeeklyDetails {
    /// The same without needless spaces and with times like 08:00, or nothing if it cannot be right.
    fn checked(self) -> Option<Self> {
        let (begins, ends) = times(&self.begins, &self.ends)?;
        let room = room(&self.room)?;
        let is_right = (1..=7).contains(&self.weekday)
            && self
                .number
                .is_none_or(|number| (1..=MAX_NUMBER).contains(&number));
        is_right.then_some(Self {
            begins,
            ends,
            room,
            ..self
        })
    }
}

impl LessonChange {
    fn checked(self) -> Option<Self> {
        Some(match self {
            Self::Cancelled => Self::Cancelled,
            Self::Moved {
                day,
                begins,
                ends,
                room: place,
            } => {
                let (begins, ends) = times(&begins, &ends)?;
                Self::Moved {
                    day: Day::parse(&day)?.to_string(),
                    begins,
                    ends,
                    room: room(&place)?,
                }
            }
        })
    }
}

/// When a lesson begins and ends.
fn times(begins: &str, ends: &str) -> Option<(String, String)> {
    let read = |text: &str| time(Some(text.into())).ok().flatten();
    let times = (read(begins)?, read(ends)?);
    (times.0 < times.1).then_some(times)
}

fn room(text: &str) -> Option<String> {
    let room = one_line(text);
    (room.chars().count() <= MAX_ROOM).then_some(room)
}

impl Calendar {
    /// The lessons from Monday to Sunday in the week of this day.
    pub fn week(&self, state: Option<FederalState>, day: Day) -> Result<Week, Problem> {
        self.with(|store| {
            let monday = day.monday();
            Ok(Week {
                lessons: lessons(store, state, monday, monday.plus(6))?,
                letter: letter_of(&letters(store)?, monday),
                weekly: weekly(store)?.into_iter().map(|row| row.lesson).collect(),
            })
        })
    }

    /// Whether lessons can be expected: a timetable program is connected, or a lesson by hand belongs to a school year that is not over.
    pub fn has_timetable(&self) -> Result<bool, Problem> {
        self.with(|store| {
            let today = Day::today(store)?;
            let query = "SELECT count(*) FROM source";
            let sources: u32 = store.query_row(query, [], |row| row.get(0))?;
            Ok(sources > 0 || weekly(store)?.iter().any(|row| row.last >= today))
        })
    }

    /// The lessons of one class from the first day to the last one.
    pub fn lessons_of(
        &self,
        class: u32,
        state: Option<FederalState>,
        first: Day,
        last: Day,
    ) -> Result<ClassLessons, Problem> {
        self.with(|store| of_class(store, class, state, first, last))
    }

    /// Stores a lesson of the normal week, as a new one or in place of this one. It counts for the present school year.
    pub fn write_weekly(
        &self,
        replaces: Option<u32>,
        details: WeeklyDetails,
    ) -> Result<(), Problem> {
        let details = details.checked().ok_or(Problem::LessonInvalid)?;
        self.with(|store| {
            let change = store.transaction()?;
            let today = Day::today(&change)?;
            match replaces {
                Some(id) => {
                    let known = weekly(&change)?.into_iter().find(|row| row.lesson.id == id);
                    let known = known.ok_or(Problem::LessonGone)?.lesson.details;
                    if (known.weekday, known.weeks) != (details.weekday, details.weeks) {
                        // The days on which something was different are not its days any more.
                        change.execute("DELETE FROM singles WHERE weekly = ?", [id])?;
                    }
                    if known.weekday != details.weekday {
                        let days = details.weekday.cast_signed() - known.weekday.cast_signed();
                        prepared::shift(&change, id, days)?;
                    }
                    let query = "UPDATE weekly SET class = ?, weekday = ?, number = ?, begins = ?, ends = ?, room = ?, weeks = ?
                                 WHERE id = ?";
                    let WeeklyDetails {
                        class,
                        weekday,
                        number,
                        begins,
                        ends,
                        room,
                        weeks,
                    } = &details;
                    let weeks = to_text(*weeks);
                    let values = params![class, weekday, number, begins, ends, room, weeks, id];
                    change.execute(query, values)?;
                }
                None => {
                    let query = "SELECT count(*) FROM weekly";
                    let count: u32 = change.query_row(query, [], |row| row.get(0))?;
                    if count >= MAX_WEEKLY {
                        return Err(Problem::LessonInvalid);
                    }
                    insert(&change, &details, today.timetable_year())?;
                }
            }
            if details.weeks != Weeks::Every && letters(&change)?.is_empty() {
                set_letter(&change, today.monday(), Letter::A)?;
            }
            Ok(change.commit()?)
        })
    }

    /// Takes a lesson out of the normal week, and with it all its days.
    pub fn delete_weekly(&self, id: u32) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            change.execute("DELETE FROM singles WHERE weekly = ?", [id])?;
            if change.execute("DELETE FROM weekly WHERE id = ?", [id])? == 0 {
                return Err(Problem::LessonGone);
            }
            Ok(change.commit()?)
        })
    }

    /// Cancels or moves the lesson that would be on this day, or lets it take place as always.
    pub fn change_lesson(
        &self,
        id: u32,
        day: &str,
        different: Option<LessonChange>,
    ) -> Result<(), Problem> {
        let different = match different {
            Some(change) => Some(change.checked().ok_or(Problem::LessonInvalid)?),
            None => None,
        };
        self.with(|store| {
            let change = store.transaction()?;
            let known = weekly(&change)?.into_iter().find(|row| row.lesson.id == id);
            let known = known.ok_or(Problem::LessonGone)?;
            let letters = letters(&change)?;
            if !known.days(&letters).any(|one| one.to_string() == day) {
                return Err(Problem::LessonGone);
            }
            let query = "DELETE FROM singles WHERE weekly = ? AND day = ?";
            change.execute(query, params![id, day])?;
            if let Some(different) = different {
                let query = "INSERT INTO singles (weekly, day, moved, begins, ends, room) VALUES (?, ?, ?, ?, ?, ?)";
                match different {
                    LessonChange::Cancelled => {
                        let none: Option<String> = None;
                        change.execute(query, params![id, day, none, none, none, none])?
                    }
                    LessonChange::Moved {
                        day: to,
                        begins,
                        ends,
                        room,
                    } => change.execute(query, params![id, day, to, begins, ends, room])?,
                };
            }
            Ok(change.commit()?)
        })
    }

    /// From the week of this day on the weeks alternate again, beginning with this letter. The weeks before stay as they were.
    pub fn set_letter(&self, day: Day, letter: Letter) -> Result<(), Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            set_letter(&change, day.monday(), letter)?;
            Ok(change.commit()?)
        })
    }
}

pub(super) fn of_class(
    store: &Connection,
    class: u32,
    state: Option<FederalState>,
    first: Day,
    last: Day,
) -> Result<ClassLessons, Problem> {
    let mut lessons = lessons(store, state, first, last)?;
    lessons.retain(|lesson| lesson.class == Some(class));
    let by_hand = weekly(store)?.into_iter();
    let by_hand = by_hand.filter(|row| row.lesson.details.class == class);
    let by_hand: Vec<_> = by_hand
        .map(|row| (row.first.to_string(), row.last.to_string()))
        .collect();
    let has_weekly = !by_hand.is_empty();
    let mut sources = [by_hand, import::known(store, class)?];
    // Another school year does not say how far this one is known. If there is nothing else, it says how far something was known.
    let (from, to) = (first.to_string(), last.to_string());
    let is_here = |days: &(String, String)| days.0 <= to && days.1 >= from;
    if sources.iter().flatten().any(is_here) {
        sources.iter_mut().for_each(|days| days.retain(is_here));
    } else {
        let all = sources.concat();
        let before = all.iter().filter(|days| days.1 < from);
        let nearest = before.max_by_key(|days| &days.1).or(all.iter().min());
        sources = [nearest.into_iter().cloned().collect(), Vec::new()];
    }
    let days = sources.iter();
    let known_from = days.clone().flatten().map(|days| &days.0).min();
    // Each source as far as it goes, and all of them only as far as the shortest one.
    let known_until = days.filter_map(|days| days.iter().map(|days| &days.1).max());
    Ok(ClassLessons {
        lessons,
        has_weekly,
        known_from: known_from.cloned(),
        known_until: known_until.min().cloned(),
    })
}

/// When lessons by hand do not take place.
pub(super) struct Free {
    pub(super) holidays: Option<Holidays>,
    /// Those of the kind `NoLessons`.
    dates: Vec<EventDetails>,
}

impl Free {
    pub(super) fn read(store: &Connection, state: Option<FederalState>) -> Result<Self, Problem> {
        let dates = events(store)?.into_iter().map(|event| event.details);
        Ok(Self {
            holidays: match state {
                Some(state) => holidays::stored(store, state)?,
                None => None,
            },
            dates: dates
                .filter(|date| date.kind == EventKind::NoLessons)
                .collect(),
        })
    }

    /// Whether a class has no lessons on the whole day.
    pub(super) fn is_free_day(&self, day: &str, class: u32) -> bool {
        let is_all_day = |date: &EventDetails| {
            date.overlaps(class, day, "00:00", "00:01")
                && date.overlaps(class, day, "23:59", "24:00")
        };
        (self.holidays.as_ref()).is_some_and(|holidays| holidays.is_free(day))
            || self.dates.iter().any(is_all_day)
    }

    fn takes_out(&self, lesson: &Lesson, class: u32) -> bool {
        let Lesson {
            day, begins, ends, ..
        } = lesson;
        (self.holidays.as_ref()).is_some_and(|holidays| holidays.is_free(day))
            || (self.dates.iter()).any(|date| date.overlaps(class, day, begins, ends))
    }
}

/// All lessons from the first day to the last one, those by hand without the holidays and the times without lessons, in the order
/// of their times.
pub(super) fn lessons(
    store: &Connection,
    state: Option<FederalState>,
    first: Day,
    last: Day,
) -> Result<Vec<Lesson>, Problem> {
    let free = Free::read(store, state)?;
    let (letters, singles) = (letters(store)?, singles(store)?);
    let (from, to) = (first.to_string(), last.to_string());
    let rows = weekly(store)?;
    let rows = rows.iter();
    let mut all: Vec<Lesson> = rows
        .flat_map(|row| row.lessons(&letters, &singles, &free))
        .filter(|lesson| lesson.day >= from && lesson.day <= to)
        .collect();
    all.extend(import::lessons(store, &from, &to)?);
    let place = |lesson: &Lesson| {
        (
            lesson.day.clone(),
            lesson.begins.clone(),
            lesson.ends.clone(),
        )
    };
    all.sort_by_key(place);
    Ok(all)
}

impl YearLesson {
    /// All days of the school year on which it would be, without looking at holidays and dates without lessons.
    fn days(&self, letters: &[(Day, Letter)]) -> impl Iterator<Item = Day> {
        let details = &self.lesson.details;
        let begin = self.first.monday().plus(i64::from(details.weekday) - 1);
        let days = (0..).map(move |week| begin.plus(7 * week));
        let days = days.take_while(|day| *day <= self.last);
        let days = days.filter(|day| *day >= self.first);
        days.filter(|day| match details.weeks {
            Weeks::Every => true,
            Weeks::A => letter_of(letters, *day) == Some(Letter::A),
            Weeks::B => letter_of(letters, *day) == Some(Letter::B),
        })
    }

    fn lessons(&self, letters: &[(Day, Letter)], singles: &[Single], free: &Free) -> Vec<Lesson> {
        let WeeklyLesson { id, details } = &self.lesson;
        let single = |day: &str| {
            let single = singles
                .iter()
                .find(|one| one.weekly == *id && one.day == day);
            single.map(|single| &single.change)
        };
        let days = self.days(letters).map(|day| day.to_string());
        let lessons = days.filter_map(|day| {
            let lesson = Lesson {
                origin: Origin::Weekly {
                    id: *id,
                    day: day.clone(),
                },
                class: Some(details.class),
                title: None,
                number: details.number,
                day,
                begins: details.begins.clone(),
                ends: details.ends.clone(),
                room: details.room.clone(),
                state: LessonState::Held,
            };
            match single(&lesson.day) {
                Some(LessonChange::Moved {
                    day,
                    begins,
                    ends,
                    room,
                }) => Some(Lesson {
                    day: day.clone(),
                    begins: begins.clone(),
                    ends: ends.clone(),
                    room: room.clone(),
                    number: None,
                    state: LessonState::Moved,
                    ..lesson
                }),
                _ if free.takes_out(&lesson, details.class) => None,
                Some(LessonChange::Cancelled) => Some(Lesson {
                    state: LessonState::Cancelled,
                    ..lesson
                }),
                None => Some(lesson),
            }
        });
        lessons.collect()
    }
}

/// The letter of the week of this day. Weeks alternate from the last entry before it, and before the first one backwards.
fn letter_of(letters: &[(Day, Letter)], day: Day) -> Option<Letter> {
    let monday = day.monday();
    let known = letters.iter().rev().find(|(from, _)| *from <= monday);
    let (from, letter) = known.or(letters.first())?;
    Some(match (from.days_until(monday) / 7 % 2 == 0, letter) {
        (true, letter) => *letter,
        (false, Letter::A) => Letter::B,
        (false, Letter::B) => Letter::A,
    })
}

/// In the order of their weeks.
fn letters(store: &Connection) -> Result<Vec<(Day, Letter)>, Problem> {
    let mut query = store.prepare_cached("SELECT monday, letter FROM letters ORDER BY monday")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let rows: Vec<(String, String)> = rows.collect::<Result<_, _>>()?;
    let read = |(monday, letter): (String, String)| {
        let letter = match letter.as_str() {
            "b" => Letter::B,
            _ => Letter::A,
        };
        Some((Day::parse(&monday)?, letter))
    };
    Ok(rows.into_iter().filter_map(read).collect())
}

fn set_letter(store: &Connection, monday: Day, letter: Letter) -> Result<(), Problem> {
    store.execute(
        "DELETE FROM letters WHERE monday >= ?",
        [monday.to_string()],
    )?;
    let letter = match letter {
        Letter::A => "a",
        Letter::B => "b",
    };
    let query = "INSERT INTO letters (monday, letter) VALUES (?, ?)";
    store.execute(query, params![monday.to_string(), letter])?;
    Ok(())
}

fn to_text(weeks: Weeks) -> &'static str {
    match weeks {
        Weeks::Every => "every",
        Weeks::A => "a",
        Weeks::B => "b",
    }
}

fn insert(
    store: &Connection,
    details: &WeeklyDetails,
    (first, last): (Day, Day),
) -> Result<(), Problem> {
    let WeeklyDetails {
        class,
        weekday,
        number,
        begins,
        ends,
        room,
        weeks,
    } = details;
    let query =
        "INSERT INTO weekly (class, weekday, number, begins, ends, room, weeks, first, last)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)";
    let weeks = to_text(*weeks);
    let (first, last) = (first.to_string(), last.to_string());
    let values = params![
        class, weekday, number, begins, ends, room, weeks, first, last
    ];
    store.execute(query, values)?;
    Ok(())
}

fn weekly(store: &Connection) -> Result<Vec<YearLesson>, Problem> {
    let query =
        "SELECT id, class, weekday, number, begins, ends, room, weeks, first, last FROM weekly
                 ORDER BY weekday, begins, id";
    let mut query = store.prepare_cached(query)?;
    let read = |row: &Row| {
        let weeks: String = row.get(7)?;
        let lesson = WeeklyLesson {
            id: row.get(0)?,
            details: WeeklyDetails {
                class: row.get(1)?,
                weekday: row.get(2)?,
                number: row.get(3)?,
                begins: row.get(4)?,
                ends: row.get(5)?,
                room: row.get(6)?,
                weeks: match weeks.as_str() {
                    "a" => Weeks::A,
                    "b" => Weeks::B,
                    _ => Weeks::Every,
                },
            },
        };
        Ok((lesson, row.get::<_, String>(8)?, row.get::<_, String>(9)?))
    };
    let rows: Vec<_> = query.query_map([], read)?.collect::<Result<_, _>>()?;
    let rows = rows.into_iter().filter_map(|(lesson, first, last)| {
        Some(YearLesson {
            lesson,
            first: Day::parse(&first)?,
            last: Day::parse(&last)?,
        })
    });
    Ok(rows.collect())
}

fn singles(store: &Connection) -> Result<Vec<Single>, Problem> {
    let query = "SELECT weekly, day, moved, begins, ends, room FROM singles";
    let mut query = store.prepare_cached(query)?;
    let singles = query.query_map([], |row| {
        let moved: Option<String> = row.get(2)?;
        Ok(Single {
            weekly: row.get(0)?,
            day: row.get(1)?,
            change: match moved {
                None => LessonChange::Cancelled,
                Some(day) => LessonChange::Moved {
                    day,
                    begins: row.get(3)?,
                    ends: row.get(4)?,
                    room: row.get(5)?,
                },
            },
        })
    })?;
    Ok(singles.collect::<Result<_, _>>()?)
}

/// Everything by hand that belongs to a class.
pub(super) fn forget(store: &Connection, class: u32) -> Result<(), Problem> {
    let query = "DELETE FROM singles WHERE weekly IN (SELECT id FROM weekly WHERE class = ?)";
    store.execute(query, [class])?;
    store.execute("DELETE FROM weekly WHERE class = ?", [class])?;
    Ok(())
}

#[cfg(test)]
pub(super) mod tests;
