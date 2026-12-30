//! What the teacher has to do besides preparing lessons: one line each, for a class, an area or neither.
//!
//! As for dates, every change gives a to-do a new number, and an old one is refused. A to-do can belong to a lesson. Then its day is
//! always the one that the lesson has now. When the lesson is cancelled or not there any more, the to-do stays with the last day that
//! was known: only the teacher knows whether it is still needed.

use std::collections::HashMap;

use rusqlite::types::Type as Column;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::prepared::Part;
use super::timetable::{self, Lesson, LessonState};
use super::{Calendar, Day, FederalState};
use crate::files::Problem;
use crate::one_line;

/// What a store of format 6 does not have.
pub(super) const TABLES: &str = "
BEGIN;
-- \"due\" is the day until when, and \"done\" the one on which it was ticked. \"kind\", \"number\" and \"day\" name the lesson to which it
-- belongs, as in \"prepared\". \"place\" orders those with the same day.
CREATE TABLE todos (
    id INTEGER PRIMARY KEY AUTOINCREMENT, class INTEGER, text TEXT NOT NULL, due TEXT, kind TEXT, number INTEGER, day TEXT,
    done TEXT, place INTEGER NOT NULL
);
-- What the agent did with one call in a chat, as long as it can be taken back: lists of whole to-dos with their numbers.
CREATE TABLE todo_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, chat TEXT NOT NULL, call TEXT NOT NULL, class INTEGER, before TEXT NOT NULL,
    after TEXT NOT NULL, UNIQUE (chat, call)
);
PRAGMA user_version = 7;
COMMIT;
";

/// Characters. The window knows it too, see `src/TodoForm.tsx`.
const MAX_TEXT: usize = 200;
/// Days after which one that is done is not shown any more.
const DONE_SHOWN: i64 = 30;

/// Until when something has to be done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Due {
    /// A day like 2027-01-18. With a lesson it is the last one that is known of it.
    pub day: String,
    /// The lesson with which it moves.
    pub lesson: Option<Part>,
}

/// What the teacher or the agent says about a to-do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TodoDetails {
    pub class: Option<u32>,
    pub text: String,
    pub due: Option<Due>,
    /// The day on which it was ticked.
    pub done: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    pub id: u32,
    pub details: TodoDetails,
    /// Its place among those with the same day.
    pub place: u32,
}

/// What has become of the lesson of a to-do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LessonOfTodo {
    TakesPlace,
    Cancelled,
    /// It is not in the timetable any more, or on a day without lessons.
    Gone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ListedTodo {
    #[serde(flatten)]
    pub todo: Todo,
    /// Nothing if it belongs to no lesson.
    pub lesson: Option<LessonOfTodo>,
}

/// Everything that is open, and what was done a short time ago.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Todos {
    pub today: String,
    /// In the order of their days. Those without one come last.
    pub all: Vec<ListedTodo>,
}

/// One thing that the agent wants to do with the to-dos of its chat.
#[derive(Clone, Debug)]
pub enum TodoWish {
    /// Enters one, or puts it in place of another one.
    Write {
        replaces: Option<u32>,
        text: String,
        day: Option<String>,
        /// It belongs to the first lesson of the class on this day, or to none. If the agent does not say it, one that is changed
        /// keeps its lesson as long as its day stays.
        with_lesson: Option<bool>,
    },
    Tick {
        id: u32,
        is_done: bool,
    },
    Delete {
        id: u32,
    },
}

/// What the agent has changed with one call.
#[derive(Clone, Debug, PartialEq)]
pub struct TodoChange {
    pub id: u32,
    pub before: Vec<Todo>,
    pub after: Vec<Todo>,
}

/// Why the agent has changed nothing at all.
#[derive(Debug, PartialEq)]
pub enum TodosNotChanged {
    Wrong(String),
    /// The chat has none with this number, or not any more.
    Gone(u32),
    /// It is there like this already.
    Known(Box<Todo>),
    /// The class has no lesson that takes place on this day.
    NoLesson(String),
}

impl TodoDetails {
    /// The same without needless spaces, or what is wrong with it as the model reads it.
    pub fn checked(self) -> Result<Self, String> {
        let text = one_line(&self.text);
        let length = text.chars().count();
        if length == 0 || length > MAX_TEXT {
            return Err(format!(
                "A to-do has 1 to {MAX_TEXT} characters, this one has {length}."
            ));
        }
        let day = |text: &str| match Day::parse(text.trim()) {
            Some(day) => Ok(day.to_string()),
            None => Err(format!("\"{text}\" is no day. Write days like 2027-01-18.")),
        };
        let due = match self.due {
            Some(Due {
                lesson: Some(Part::Date { .. }),
                ..
            }) => return Err("A to-do can only belong to a lesson.".into()),
            Some(Due {
                lesson: Some(_), ..
            }) if self.class.is_none() => return Err("Only a class has lessons.".into()),
            Some(due) => Some(Due {
                day: day(&due.day)?,
                ..due
            }),
            None => None,
        };
        let done = self.done.as_deref().map(day).transpose()?;
        Ok(Self {
            text,
            due,
            done,
            ..self
        })
    }

    pub fn day(&self) -> Option<&str> {
        self.due.as_ref().map(|due| due.day.as_str())
    }

    /// Whether both are open and mean the same.
    fn is_double(&self, other: &Self) -> bool {
        self.done.is_none()
            && other.done.is_none()
            && self.class == other.class
            && self.day() == other.day()
            && self.text.to_lowercase() == other.text.to_lowercase()
    }
}

impl Calendar {
    /// The to-dos of all classes and those without one, with the lessons as they are with the holidays of this state.
    pub fn todos(&self, state: Option<FederalState>) -> Result<Todos, Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            let today = Day::today(&change)?;
            let mut all = follow(&change, state, today)?;
            change.commit()?;
            let since = today.plus(-DONE_SHOWN).to_string();
            all.retain(|one| (one.todo.details.done.as_ref()).is_none_or(|done| *done >= since));
            Ok(Todos {
                today: today.to_string(),
                all,
            })
        })
    }

    /// Stores what the teacher wrote, as a new to-do or in place of this one.
    pub fn write_todo(&self, replaces: Option<u32>, details: TodoDetails) -> Result<(), Problem> {
        let details = details.checked().map_err(|reason| {
            eprintln!("a to-do was refused: {reason}");
            Problem::TodoInvalid
        })?;
        self.with(|store| {
            let change = store.transaction()?;
            let known = match replaces {
                Some(id) => Some(todo(&change, id)?.ok_or(Problem::TodoChanged)?),
                None => None,
            };
            if known.as_ref().is_some_and(|known| known.details == details) {
                return Ok(());
            }
            put(&change, known.as_ref(), details)?;
            Ok(change.commit()?)
        })
    }

    /// The teacher deletes a to-do.
    pub fn delete_todo(&self, id: u32) -> Result<(), Problem> {
        self.with(|store| match remove(store, id)? {
            true => Ok(()),
            false => Err(Problem::TodoChanged),
        })
    }

    /// Does everything that the agent wants with one call, or nothing. It reaches only the to-dos of the class of its chat, and in a
    /// chat without a class those that have none. Done again after a crash, it changes nothing more.
    pub fn change_todos(
        &self,
        (chat, call): (&str, &str),
        class: Option<u32>,
        state: Option<FederalState>,
        wishes: &[TodoWish],
    ) -> Result<Result<TodoChange, TodosNotChanged>, Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            let known = "SELECT id, before, after FROM todo_changes WHERE chat = ? AND call = ?";
            let known = change.query_row(known, [chat, call], recorded);
            if let Some(known) = known.optional()? {
                return Ok(Ok(known));
            }
            let (mut before, mut after) = (Vec::new(), Vec::new());
            for wish in wishes {
                match fulfil(&change, class, state, wish)? {
                    Ok((old, new)) => {
                        before.extend(old);
                        after.extend(new);
                    }
                    // Without a commit nothing of the others stays.
                    Err(reason) => return Ok(Err(reason)),
                }
            }
            let query = "INSERT INTO todo_changes (chat, call, class, before, after) VALUES (?, ?, ?, ?, ?) RETURNING id";
            let values = params![chat, call, class, to_json(&before), to_json(&after)];
            let id = change.query_row(query, values, |row| row.get(0))?;
            change.commit()?;
            Ok(Ok(TodoChange { id, before, after }))
        })
    }

    /// Whether the to-dos are still as the agent left them with this change.
    pub fn can_undo_todos(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| Ok(undoable(store, id)?.is_some()))
    }

    /// Takes back everything that the agent did with one call. Returns false if that is not possible any more.
    pub fn undo_todos(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| {
            let change = store.transaction()?;
            let Some(undone) = undoable(&change, id)? else {
                return Ok(false);
            };
            for after in &undone.after {
                remove(&change, after.id)?;
            }
            for before in undone.before {
                insert(&change, before.details, before.place)?;
            }
            change.execute("DELETE FROM todo_changes WHERE id = ?", [id])?;
            change.commit()?;
            Ok(true)
        })
    }
}

/// What was there before, and what is there now.
type Fulfilled = (Option<Todo>, Option<Todo>);

fn fulfil(
    store: &Connection,
    class: Option<u32>,
    state: Option<FederalState>,
    wish: &TodoWish,
) -> Result<Result<Fulfilled, TodosNotChanged>, Problem> {
    let own = |id: u32| {
        let known = todo(store, id)?.filter(|known| known.details.class == class);
        Ok::<_, Problem>(known.ok_or(TodosNotChanged::Gone(id)))
    };
    let (known, details) = match wish {
        TodoWish::Delete { id } => {
            let known = match own(*id)? {
                Ok(known) => known,
                Err(gone) => return Ok(Err(gone)),
            };
            remove(store, *id)?;
            return Ok(Ok((Some(known), None)));
        }
        TodoWish::Tick { id, is_done } => {
            let known = match own(*id)? {
                Ok(known) => known,
                Err(gone) => return Ok(Err(gone)),
            };
            if known.details.done.is_some() == *is_done {
                return Ok(Err(TodosNotChanged::Known(Box::new(known))));
            }
            let done = match is_done {
                true => Some(Day::today(store)?.to_string()),
                false => None,
            };
            let details = TodoDetails {
                done,
                ..known.details.clone()
            };
            (Some(known), details)
        }
        TodoWish::Write {
            replaces,
            text,
            day,
            with_lesson,
        } => {
            let known = match replaces.map(own).transpose()? {
                Some(Err(gone)) => return Ok(Err(gone)),
                Some(Ok(known)) => Some(known),
                None => None,
            };
            let details = TodoDetails {
                class,
                text: text.clone(),
                due: day.clone().map(|day| Due { day, lesson: None }),
                done: known.as_ref().and_then(|known| known.details.done.clone()),
            };
            let mut details = match details.checked() {
                Ok(details) => details,
                Err(wrong) => return Ok(Err(TodosNotChanged::Wrong(wrong))),
            };
            let before = known.as_ref().and_then(|known| known.details.due.clone());
            if let (None, Some(due), Some(before)) = (with_lesson, &mut details.due, before)
                && due.day == before.day
            {
                due.lesson = before.lesson;
            }
            if *with_lesson == Some(true) {
                let Some(due) = &mut details.due else {
                    let wrong = "A to-do with a lesson needs the day of the lesson.";
                    return Ok(Err(TodosNotChanged::Wrong(wrong.into())));
                };
                due.lesson = lesson_on(store, class, state, &due.day)?;
                if due.lesson.is_none() {
                    return Ok(Err(TodosNotChanged::NoLesson(due.day.clone())));
                }
            }
            let is_there = |other: &Todo| match Some(other.id) == *replaces {
                true => other.details == details,
                false => other.details.is_double(&details),
            };
            if let Some(there) = todos(store)?.into_iter().find(is_there) {
                return Ok(Err(TodosNotChanged::Known(Box::new(there))));
            }
            (known, details)
        }
    };
    let new = put(store, known.as_ref(), details)?;
    Ok(Ok((known, Some(new))))
}

/// The first lesson of the class on this day that takes place.
fn lesson_on(
    store: &Connection,
    class: Option<u32>,
    state: Option<FederalState>,
    day: &str,
) -> Result<Option<Part>, Problem> {
    let (Some(_), Some(day)) = (class, Day::parse(day)) else {
        return Ok(None);
    };
    let lessons = timetable::lessons(store, state, day, day)?;
    let is_meant =
        |lesson: &&Lesson| lesson.class == class && lesson.state != LessonState::Cancelled;
    Ok((lessons.iter().find(is_meant)).map(|lesson| Part::from(&lesson.origin)))
}

/// All to-dos, those with a lesson on the day that it has now. That is no change of a to-do, so it keeps its number.
fn follow(
    store: &Connection,
    state: Option<FederalState>,
    today: Day,
) -> Result<Vec<ListedTodo>, Problem> {
    let mut all = todos(store)?;
    let lesson_of = |todo: &Todo| todo.details.due.as_ref().and_then(|due| due.lesson.clone());
    let lessons = match all.iter().any(|todo| lesson_of(todo).is_some()) {
        true => {
            let (first, last) = today.school_years();
            timetable::lessons(store, state, first, last)?
        }
        false => Vec::new(),
    };
    let lessons: HashMap<(Part, Option<u32>), &Lesson> = (lessons.iter())
        .map(|lesson| ((Part::from(&lesson.origin), lesson.class), lesson))
        .collect();
    let mut states = HashMap::new();
    for todo in &mut all {
        let class = todo.details.class;
        let Some(due) = &mut todo.details.due else {
            continue;
        };
        let Some(part) = &due.lesson else {
            continue;
        };
        let lesson = lessons.get(&(part.clone(), class));
        if let Some(lesson) = lesson
            && lesson.day != due.day
        {
            due.day.clone_from(&lesson.day);
            let query = "UPDATE todos SET due = ? WHERE id = ?";
            store.execute(query, params![due.day, todo.id])?;
        }
        let state = match lesson.map(|lesson| lesson.state) {
            Some(LessonState::Cancelled) => LessonOfTodo::Cancelled,
            Some(LessonState::Held | LessonState::Moved) => LessonOfTodo::TakesPlace,
            None => LessonOfTodo::Gone,
        };
        states.insert(todo.id, state);
    }
    all.sort_by_key(|todo| {
        let day = todo.details.day().map(str::to_owned);
        (day.is_none(), day, todo.place, todo.id)
    });
    let listed = |todo: Todo| ListedTodo {
        lesson: states.get(&todo.id).copied(),
        todo,
    };
    Ok(all.into_iter().map(listed).collect())
}

const TODOS: &str = "SELECT id, class, text, due, kind, number, day, done, place FROM todos";

fn read_todo(row: &Row) -> rusqlite::Result<Todo> {
    let due: Option<String> = row.get(3)?;
    let kind: Option<String> = row.get(4)?;
    let lesson = match kind {
        Some(kind) => Part::read(&kind, row.get(5)?, row.get(6)?),
        None => None,
    };
    Ok(Todo {
        id: row.get(0)?,
        details: TodoDetails {
            class: row.get(1)?,
            text: row.get(2)?,
            due: due.map(|day| Due { day, lesson }),
            done: row.get(7)?,
        },
        place: row.get(8)?,
    })
}

fn todos(store: &Connection) -> Result<Vec<Todo>, Problem> {
    let mut query = store.prepare_cached(TODOS)?;
    let todos = query.query_map([], read_todo)?;
    Ok(todos.collect::<Result<_, _>>()?)
}

fn todo(store: &Connection, id: u32) -> Result<Option<Todo>, Problem> {
    let todo = store.query_row(&format!("{TODOS} WHERE id = ?"), [id], read_todo);
    Ok(todo.optional()?)
}

/// Enters this in place of the known one, whose place it gets, or behind all others.
fn put(store: &Connection, known: Option<&Todo>, details: TodoDetails) -> Result<Todo, Problem> {
    let place = match known {
        Some(known) => {
            remove(store, known.id)?;
            known.place
        }
        None => {
            let last = "SELECT coalesce(max(place), 0) + 1 FROM todos";
            store.query_row(last, [], |row| row.get(0))?
        }
    };
    insert(store, details, place)
}

fn insert(store: &Connection, details: TodoDetails, place: u32) -> Result<Todo, Problem> {
    let query = "INSERT INTO todos (class, text, due, kind, number, day, done, place)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id";
    let lesson = details.due.as_ref().and_then(|due| due.lesson.as_ref());
    let lesson = lesson.map(Part::key);
    let values = params![
        details.class,
        details.text,
        details.day(),
        lesson.map(|(kind, ..)| kind),
        lesson.map(|(_, number, _)| number),
        lesson.map(|(.., day)| day),
        details.done,
        place
    ];
    let id = store.query_row(query, values, |row| row.get(0))?;
    Ok(Todo { id, details, place })
}

/// Whether it was there.
fn remove(store: &Connection, id: u32) -> Result<bool, Problem> {
    Ok(store.execute("DELETE FROM todos WHERE id = ?", [id])? > 0)
}

fn to_json(todos: &[Todo]) -> String {
    serde_json::to_string(todos).expect("a to-do can always be written")
}

fn recorded(row: &Row) -> rusqlite::Result<TodoChange> {
    fn list<T: DeserializeOwned>(row: &Row, column: usize) -> rusqlite::Result<T> {
        let text: String = row.get(column)?;
        serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Column::Text, Box::new(error))
        })
    }
    Ok(TodoChange {
        id: row.get(0)?,
        before: list(row, 1)?,
        after: list(row, 2)?,
    })
}

/// The change, if everything that came from it is unchanged and nobody has entered again what would come back.
fn undoable(store: &Connection, id: u32) -> Result<Option<TodoChange>, Problem> {
    let query = "SELECT id, before, after FROM todo_changes WHERE id = ?";
    let change = store.query_row(query, [id], recorded).optional()?;
    let Some(change) = change else {
        return Ok(None);
    };
    let all = todos(store)?;
    let is_after = |todo: &Todo| change.after.iter().any(|after| after.id == todo.id);
    let (left, others): (Vec<_>, Vec<_>) = all.into_iter().partition(is_after);
    let is_there_again =
        |before: &Todo| (others.iter()).any(|other| other.details.is_double(&before.details));
    let is_possible = left.len() == change.after.len() && !change.before.iter().any(is_there_again);
    Ok(is_possible.then_some(change))
}

/// What belongs to the class beside its to-dos, which go with its preparations, see `prepared::forget`.
pub(super) fn forget(store: &Connection, class: u32) -> Result<(), Problem> {
    store.execute("DELETE FROM todo_changes WHERE class = ?", [class])?;
    Ok(())
}

pub(super) fn forget_chat(store: &Connection, chat: &str) -> Result<(), Problem> {
    store.execute("DELETE FROM todo_changes WHERE chat = ?", [chat])?;
    Ok(())
}

/// Fails if there is something that the app would not have stored like this.
pub(super) fn check(store: &Connection) -> Result<(), Problem> {
    let is_right = |todo: &Todo| todo.details.clone().checked().as_ref() == Ok(&todo.details);
    // One whose lesson the app does not understand looks like one without a lesson.
    let unknown = "SELECT count(*) FROM todos WHERE kind NOT IN ('weekly', 'program')";
    let unknown: u32 = store.query_row(unknown, [], |row| row.get(0))?;
    let mut changes = store.prepare("SELECT id, before, after FROM todo_changes")?;
    let changes = changes.query_map([], recorded)?;
    let changes: Vec<TodoChange> = changes.collect::<Result<_, _>>()?;
    let recorded = (changes.iter()).flat_map(|change| change.before.iter().chain(&change.after));
    match unknown == 0 && todos(store)?.iter().chain(recorded).all(is_right) {
        true => Ok(()),
        false => Err(Problem::CalendarUnavailable),
    }
}

#[cfg(test)]
mod tests;
