//! Makes the state of a backup ready beside the present one, which is not touched. The file is not trusted: the rows of its
//! databases are copied into new ones that the app has made itself, so that nothing but rows can come from it, and every path
//! is checked.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;

use rusqlite::{Connection, OpenFlags, params};

use super::archive::{Archive, Kind, kind};
use super::exchange::prepared;
use super::{
    Amount, BackupProblem, CALENDAR, CHATS, GIVEN, HISTORY, RESTORE, SETTINGS, VERSIONS, WORK,
    empty,
};
use crate::files::{self, Class, Files, Lock, Problem, disk};
use crate::settings::Settings;
use crate::{agent, calendar};

/// What the prepared state has.
pub(super) struct Prepared {
    pub made: u32,
    pub classes: Vec<Class>,
    pub holds: Amount,
}

/// Leaves nothing behind when it fails.
pub(super) fn prepare(
    data: &Path,
    file: &Path,
    tell: &mut dyn FnMut(u64, u64),
) -> Result<Prepared, BackupProblem> {
    let folder = data.join(RESTORE);
    empty(&folder)?;
    let done = make(data, file, tell);
    if done.is_err()
        && let Err(error) = empty(&folder)
    {
        // It only takes up space until the next start.
        eprintln!("what was prepared is still there: {error}");
    }
    done
}

fn make(
    data: &Path,
    file: &Path,
    tell: &mut dyn FnMut(u64, u64),
) -> Result<Prepared, BackupProblem> {
    let (new, given) = (prepared(data), data.join(RESTORE).join(GIVEN));
    for folder in [&new.join(VERSIONS), &new.join(WORK), &given] {
        fs::create_dir_all(folder)?;
    }
    let mut archive = Archive::open(file)?;
    let made = archive.list.made;
    let entries = std::mem::take(&mut archive.list.entries);
    // Only for the teacher to look at. A list with wrong sizes is refused later.
    let all = entries
        .iter()
        .fold(0_u64, |all, entry| all.saturating_add(entry.size));
    let mut read = 0;
    let mut extract = |kind_of: Kind, to: &Path| {
        for entry in entries
            .iter()
            .filter(|it| kind(&it.name).as_ref() == Some(&kind_of))
        {
            let place = to.join(&entry.name);
            fs::create_dir_all(place.parent().unwrap_or(to))?;
            let mut place = File::create(place)?;
            archive.read(entry, &mut place, &mut |piece| {
                read += piece;
                tell(read, all);
            })?;
            disk::sync(&place)?;
        }
        Ok::<_, BackupProblem>(())
    };
    extract(Kind::Store, &given)?;

    check_given(&given.join(HISTORY), files::HISTORY_FORMAT)?;
    check_given(&given.join(CHATS), agent::CHATS_FORMAT)?;
    check_given(&given.join(CALENDAR), calendar::FORMAT)?;
    // The app's own code converts what an older version has written, and makes empty stores.
    let classes = files::convert(&given).map_err(damaged)?;
    files::convert(&new)?;
    take_rows(&given.join(HISTORY), &new.join(HISTORY))?;
    let history = Connection::open(new.join(HISTORY))?;
    files::check(&history).map_err(|problem| match problem {
        BackupProblem::App(problem) => damaged(problem),
        problem => problem,
    })?;
    files::settle(&history)?;
    drop(history);
    agent::try_open_chats(&given, &classes).map_err(damaged)?;
    agent::try_open_chats(&new, &[])?;
    take_rows(&given.join(CHATS), &new.join(CHATS))?;
    calendar::try_open(&given, &classes).map_err(damaged)?;
    calendar::try_open(&new, &[])?;
    take_rows(&given.join(CALENDAR), &new.join(CALENDAR))?;
    let settings: Settings = serde_json::from_slice(&fs::read(given.join(SETTINGS))?)
        .map_err(|_| BackupProblem::Damaged)?;
    let settings = serde_json::to_vec_pretty(&settings).map_err(io::Error::from)?;
    files::write_whole(&new.join(SETTINGS), &settings)?;

    extract(Kind::Content, &new)?;
    let (classes, holds) = open(&new, Arc::new(files::lock(&new)?)).map_err(damaged)?;
    for name in [HISTORY, CHATS, CALENDAR] {
        // Otherwise it would come to lie beside the present database.
        if new.join(format!("{name}-journal")).exists() {
            return Err(Problem::Failed.into());
        }
    }
    Ok(Prepared {
        made,
        classes,
        holds,
    })
}

/// Opens all stores in this folder once, as the app does.
pub(super) fn open(data: &Path, lock: Arc<Lock>) -> Result<(Vec<Class>, Amount), Problem> {
    let classes = Files::open_locked(data, lock)?.classes()?;
    let chats = agent::try_open_chats(data, &classes)?;
    let events = calendar::try_open(data, &classes)?;
    let holds = Amount::new(classes.len(), chats, events);
    Ok((classes, holds))
}

/// What the stores cannot use is the fault of the file they come from.
pub(super) fn damaged(problem: Problem) -> BackupProblem {
    match problem {
        Problem::HistoryUnavailable | Problem::CalendarUnavailable => BackupProblem::Damaged,
        problem => problem.into(),
    }
}

/// Refuses a database that cannot come from the app, before any code of the app opens it.
fn check_given(file: &Path, newest: i32) -> Result<(), BackupProblem> {
    let check = || {
        let given = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        given.pragma_update(None, "trusted_schema", false)?;
        let format: i32 = given.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if format > newest {
            return Ok(Some(BackupProblem::Newer));
        }
        let query = "SELECT count(*) FROM sqlite_schema WHERE type NOT IN ('table', 'index')";
        let others: u32 = given.query_row(query, [], |row| row.get(0))?;
        let state: String = given.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
        let is_right = format > 0 && others == 0 && state == "ok";
        Ok((!is_right).then_some(BackupProblem::Damaged))
    };
    let checked: rusqlite::Result<Option<BackupProblem>> = check();
    match checked.map_err(from_given)? {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

pub(super) fn from_given(error: rusqlite::Error) -> BackupProblem {
    eprintln!("a database of the backup cannot be used: {error}");
    match BackupProblem::from(error) {
        BackupProblem::NoSpace => BackupProblem::NoSpace,
        _ => BackupProblem::Damaged,
    }
}

/// Copies all rows into the tables of a store that the app has just made.
fn take_rows(given: &Path, new: &Path) -> Result<(), BackupProblem> {
    let mut new = Connection::open(new)?;
    new.pragma_update(None, "trusted_schema", false)?;
    // The tables come in any order. What belongs together is checked at the end.
    new.pragma_update(None, "foreign_keys", false)?;
    new.execute(
        "ATTACH DATABASE ? AS given",
        [given.to_str().ok_or(Problem::Failed)?],
    )?;
    let change = new.transaction()?;
    let tables =
        "SELECT name FROM main.sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'";
    let names = |query: &str, of: &[&str]| {
        let mut query = change.prepare(query)?;
        let names = query.query_map(rusqlite::params_from_iter(of), |row| row.get(0))?;
        names.collect::<rusqlite::Result<Vec<String>>>()
    };
    for table in names(tables, &[])? {
        let columns = names("SELECT name FROM pragma_table_info(?, 'main')", &[&table])?;
        let columns: Vec<_> = columns.iter().map(|name| format!("\"{name}\"")).collect();
        let columns = columns.join(", ");
        let query = format!(
            "INSERT INTO main.\"{table}\" ({columns}) SELECT {columns} FROM given.\"{table}\""
        );
        change.execute(&query, []).map_err(from_given)?;
    }
    // A number that was given once never stands for anything else, also when it is not in any table now.
    change.execute("DELETE FROM main.sqlite_sequence", [])?;
    let query =
        "INSERT INTO main.sqlite_sequence (name, seq) SELECT name, seq FROM given.sqlite_sequence";
    change.execute(query, []).map_err(from_given)?;
    let query = "SELECT count(*) FROM pragma_foreign_key_check";
    let lost: u32 = change.query_row(query, params![], |row| row.get(0))?;
    if lost > 0 {
        return Err(BackupProblem::Damaged);
    }
    Ok(change.commit()?)
}
