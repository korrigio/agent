//! What the agent did with one call to dates, to-dos or the plan of a school year, as long as the teacher can take it back.
//!
//! Each of the three has a table of its own with the same columns and counts its changes for itself, because the chats name a change
//! only by its number. `before` and `after` are lists of the whole things as they were and as they are.

use rusqlite::types::Type as Column;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::year::RecordedPlan;
use super::{AgentCall, CalendarEvent, Todo};
use crate::files::Problem;

/// From format 7 to format 8. Before it, a change of the dates had one date or nothing on each side, and of the plans the app only knew
/// that a call was done. The tables are changed where they are, so that no number is given a second time.
pub(super) const TABLES: &str = "
BEGIN;
ALTER TABLE changes DROP COLUMN class;
UPDATE changes SET before = CASE WHEN before IS NULL THEN '[]' ELSE json_array(json(before)) END,
                   after = CASE WHEN after IS NULL THEN '[]' ELSE json_array(json(after)) END;
ALTER TABLE todo_changes DROP COLUMN class;
DROP TABLE plan_calls;
CREATE TABLE plan_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, chat TEXT NOT NULL, call TEXT NOT NULL, before TEXT NOT NULL, after TEXT NOT NULL,
    UNIQUE (chat, call)
);
PRAGMA user_version = 8;
COMMIT;
";

const ALL: [&str; 3] = [
    CalendarEvent::TABLE,
    Todo::TABLE,
    <RecordedPlan as Recorded>::TABLE,
];

/// What the agent has changed with one call. What is only in `after` is new, and what is only in `before` is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Change<T> {
    pub id: u32,
    pub before: Vec<T>,
    pub after: Vec<T>,
}

/// What a change can be about.
pub(super) trait Recorded: Serialize + DeserializeOwned {
    const TABLE: &'static str;

    /// Whether the app itself could have stored this change. The store can come from a file.
    fn is_right(change: &Change<Self>) -> bool;
}

/// Something with a number of its own, which every change of it replaces.
pub(super) trait Numbered: Recorded {
    fn number(&self) -> u32;

    /// Whether both stand for the same thing.
    fn is_double(&self, other: &Self) -> bool;
}

/// What this call has done, if it was done already.
pub(super) fn done<T: Recorded>(
    store: &Connection,
    by: &AgentCall,
) -> Result<Option<Change<T>>, Problem> {
    let query = format!(
        "SELECT id, before, after FROM {} WHERE chat = ? AND call = ?",
        T::TABLE
    );
    let change = store.query_row(&query, [by.chat, by.call], read);
    Ok(change.optional()?)
}

pub(super) fn note<T: Recorded>(
    store: &Connection,
    by: &AgentCall,
    before: Vec<T>,
    after: Vec<T>,
) -> Result<Change<T>, Problem> {
    let query = format!(
        "INSERT INTO {} (chat, call, before, after) VALUES (?, ?, ?, ?) RETURNING id",
        T::TABLE
    );
    let to_json =
        |list: &Vec<T>| serde_json::to_string(list).expect("a change can always be written");
    let values = params![by.chat, by.call, to_json(&before), to_json(&after)];
    let id = store.query_row(&query, values, |row| row.get(0))?;
    Ok(Change { id, before, after })
}

pub(super) fn find<T: Recorded>(store: &Connection, id: u32) -> Result<Option<Change<T>>, Problem> {
    let query = format!("SELECT id, before, after FROM {} WHERE id = ?", T::TABLE);
    Ok(store.query_row(&query, [id], read).optional()?)
}

/// It was taken back.
pub(super) fn remove<T: Recorded>(store: &Connection, id: u32) -> Result<(), Problem> {
    store.execute(&format!("DELETE FROM {} WHERE id = ?", T::TABLE), [id])?;
    Ok(())
}

/// The change, if everything that came from it is unchanged and nobody has entered again what would come back. `all` is what is there
/// now.
pub(super) fn undoable<T: Numbered>(
    store: &Connection,
    id: u32,
    all: Vec<T>,
) -> Result<Option<Change<T>>, Problem> {
    let Some(change) = find::<T>(store, id)? else {
        return Ok(None);
    };
    let is_after = |one: &T| (change.after.iter()).any(|after| after.number() == one.number());
    let (left, others): (Vec<T>, Vec<T>) = all.into_iter().partition(is_after);
    let is_there_again = |before: &T| others.iter().any(|other| other.is_double(before));
    let is_possible = left.len() == change.after.len() && !change.before.iter().any(is_there_again);
    Ok(is_possible.then_some(change))
}

/// The classes and areas of which recorded changes speak.
pub(super) fn classes(store: &Connection) -> Result<Vec<u32>, Problem> {
    let mut classes = Vec::new();
    for table in ALL {
        for column in ["before", "after"] {
            // What belongs to no class has null there.
            let query = format!(
                "SELECT DISTINCT one.value FROM {table}, json_tree({table}.{column}) AS one
                 WHERE one.key = 'class' AND one.type = 'integer'"
            );
            let mut query = store.prepare(&query)?;
            let found = query.query_map([], |row| row.get(0))?;
            classes.extend(found.collect::<Result<Vec<u32>, _>>()?);
        }
    }
    Ok(classes)
}

/// The class does not exist any more, so nothing of it may come back. A change that was also about others goes as a whole.
pub(super) fn forget_class(store: &Connection, class: u32) -> Result<(), Problem> {
    for table in ALL {
        let names = |column: &str| {
            format!(
                "EXISTS (SELECT 1 FROM json_tree({table}.{column}) AS one
                         WHERE one.key = 'class' AND one.type = 'integer' AND one.value = ?1)"
            )
        };
        let query = format!(
            "DELETE FROM {table} WHERE {} OR {}",
            names("before"),
            names("after")
        );
        store.execute(&query, [class])?;
    }
    Ok(())
}

pub(super) fn forget_chat(store: &Connection, chat: &str) -> Result<(), Problem> {
    for table in ALL {
        store.execute(&format!("DELETE FROM {table} WHERE chat = ?"), [chat])?;
    }
    Ok(())
}

/// Fails if there is a change that the app would not have stored like this: taking it back would write what stands there.
pub(super) fn check(store: &Connection) -> Result<(), Problem> {
    fn is_right<T: Recorded>(store: &Connection) -> Result<bool, Problem> {
        let query = format!("SELECT id, before, after FROM {}", T::TABLE);
        let mut query = store.prepare(&query)?;
        let changes = query.query_map([], read)?;
        let changes: Vec<Change<T>> = changes.collect::<Result<_, _>>()?;
        Ok(changes.iter().all(T::is_right))
    }
    match is_right::<CalendarEvent>(store)?
        && is_right::<Todo>(store)?
        && is_right::<RecordedPlan>(store)?
    {
        true => Ok(()),
        false => {
            eprintln!("a change of the agent in the calendar is damaged");
            Err(Problem::CalendarUnavailable)
        }
    }
}

fn read<T: Recorded>(row: &Row) -> rusqlite::Result<Change<T>> {
    let list = |column: usize| -> rusqlite::Result<Vec<T>> {
        let text: String = row.get(column)?;
        serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Column::Text, Box::new(error))
        })
    };
    Ok(Change {
        id: row.get(0)?,
        before: list(1)?,
        after: list(2)?,
    })
}

/// Makes a new store into one of format 7, before its own statements lead further back.
#[cfg(test)]
pub(crate) const AS_FORMAT_7: &str = "
DROP TABLE plan_changes;
CREATE TABLE plan_calls (chat TEXT NOT NULL, call TEXT NOT NULL, PRIMARY KEY (chat, call));
ALTER TABLE changes ADD COLUMN class INTEGER NOT NULL DEFAULT 1;
ALTER TABLE todo_changes ADD COLUMN class INTEGER;
PRAGMA user_version = 7;
";

#[cfg(test)]
mod tests;
