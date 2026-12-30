//! Searches in the texts of the teacher's files. The text of a document is taken out in the closed workspace, and only when the agent
//! searches and the app does not know the content yet. It stays in a store of its own, `texts.db`, by the hash of the content:
//! a file that was moved or copied is not read again.
//!
//! Everything in this store can be made again from the files. So it is in no backup, and a damaged one is just begun again.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt::Write;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime};

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use super::passages::{Hit, find};
use super::shared::PYTHON;
use super::store::Chat;
use super::tidy::some_of;
use super::tools::{Done, MAX_WORK_BYTES};
use super::{Agent, Found, Item, Pause, Progress, Waiting};
use crate::files::{Problem, SeenFile};
use crate::one_line;
use crate::pages::ending_of;
use crate::workspace::File;

/// A higher number when `read_text.py` reads something better or this store changes. Then every file is read again.
const READER: i32 = 1;

/// `path` is where a file is, and `stamp` its size and time when it was read. `key` is the hash of a content with the ending of
/// the file. Without a unit the text has no pages that anybody knows.
const TABLES: &str = "
BEGIN;
CREATE TABLE texts (
    key TEXT PRIMARY KEY, unit TEXT, without_text INTEGER NOT NULL, is_cut INTEGER NOT NULL, is_unreadable INTEGER NOT NULL
);
CREATE TABLE parts (
    key TEXT NOT NULL REFERENCES texts (key) ON DELETE CASCADE, number INTEGER NOT NULL, text TEXT NOT NULL,
    PRIMARY KEY (key, number)
);
CREATE TABLE files (path TEXT PRIMARY KEY, stamp TEXT NOT NULL, key TEXT NOT NULL REFERENCES texts (key));
CREATE INDEX files_by_key ON files (key);
";

/// Files whose text `read_text.py` can read and in which somebody would look for material.
const SEARCHED: &[&str] = &[
    "docx", "pptx", "ppsx", "pdf", "odt", "xlsx", "txt", "md", "csv", "tsv", "html", "htm", "tex",
];

/// For one program. More only keep the memory longer.
const MAX_AT_ONCE: usize = 40;
const MAX_BYTES_AT_ONCE: u64 = 40 * 1024 * 1024;
/// Characters of one file.
const MAX_TEXT: usize = 2_000_000;
/// After so many seconds a program begins with no other file.
const SECONDS: u32 = 10;

/// What the agent gets of one search.
const MAX_FILES: usize = 10;
const MAX_PARTS: usize = 3;

const NO_WORDS: &str = "Nothing was searched: give at least one word.";
const UNUSABLE: &str = "The app cannot search in the files just now. Try it once more. If that does not help, look for the names \
with list_files, and tell the teacher that the contents were not searched.";

#[derive(Deserialize)]
pub struct SearchFiles {
    words: String,
}

/// What all searches share.
#[derive(Default)]
pub struct Texts {
    /// Nothing until the first search. It can be busy for a second, so only a thread that may block waits for it.
    database: Mutex<Option<Connection>>,
    pace: Mutex<Pace>,
}

/// What the app has learned about reading since it was started.
struct Pace {
    /// So many files get into the next program. Fewer after one that has failed, to find the file that is the reason.
    at_once: usize,
    /// Contents that take too long or too much memory.
    given_up: HashSet<String>,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            at_once: MAX_AT_ONCE,
            given_up: HashSet::new(),
        }
    }
}

/// Why a search has no result.
enum Stopped {
    Pause(Pause),
    /// The store does not work. Why is in the log.
    Store,
}

impl<T: Into<Pause>> From<T> for Stopped {
    fn from(pause: T) -> Self {
        Self::Pause(pause.into())
    }
}

/// What `report_for_search` prints for each file.
#[derive(Clone, Debug, Default, Deserialize)]
struct ReadText {
    unit: Option<Unit>,
    parts: Vec<String>,
    /// So many parts have no text that could be read.
    without_text: u32,
    /// Only the beginning is there.
    is_cut: bool,
    is_unreadable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Unit {
    Page,
    Slide,
}

impl Unit {
    /// In the store, and for the model.
    fn name(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Slide => "slide",
        }
    }

    fn stored(name: &str) -> Option<Self> {
        [Self::Page, Self::Slide]
            .into_iter()
            .find(|unit| unit.name() == name)
    }
}

/// A file whose text the next program reads.
struct Next {
    seen: SeenFile,
    key: String,
    bytes: Vec<u8>,
}

/// Which files can be searched by now, and what has become of the others.
#[derive(Default)]
struct Gathered {
    /// The paths of the files by their content.
    known: BTreeMap<String, Vec<String>>,
    /// So many files wait for the next call.
    unread: usize,
    closed: Vec<String>,
    given_up: Vec<String>,
}

impl Gathered {
    fn add(&mut self, key: String, path: &str) {
        self.known.entry(key).or_default().push(path.into());
    }
}

/// A content in which some of the words are.
struct FoundFile {
    /// All files with this content.
    paths: Vec<String>,
    unit: Option<Unit>,
    /// The best parts.
    hits: Vec<Hit>,
    /// Of all parts with at least one of the words.
    total: usize,
    /// How many of the words are nowhere in it, and how well its best part fits. The smallest is the best.
    rank: (usize, Reverse<(usize, usize)>),
}

#[derive(Default)]
struct Searched {
    /// The best ones first.
    found: Vec<FoundFile>,
    /// So many files were searched.
    files: usize,
    nowhere: Vec<String>,
    without_text: Vec<String>,
    partly_without_text: Vec<String>,
    cut: Vec<String>,
    unreadable: Vec<String>,
}

fn remove(file: &Path) {
    let mut journal = file.as_os_str().to_owned();
    journal.push("-journal");
    for file in [file, Path::new(&journal)] {
        if let Err(cause) = std::fs::remove_file(file)
            && cause.kind() != ErrorKind::NotFound
        {
            eprintln!("{} could not be deleted: {cause}", file.display());
        }
    }
}

fn open(file: &Path) -> rusqlite::Result<Connection> {
    let reader = |database: &Connection| -> rusqlite::Result<i32> {
        database.pragma_query_value(None, "user_version", |row| row.get(0))
    };
    let mut database = Connection::open(file)?;
    if reader(&database)? != READER {
        drop(database);
        remove(file);
        database = Connection::open(file)?;
        database.execute_batch(&format!("{TABLES} PRAGMA user_version = {READER}; COMMIT;"))?;
    }
    database.pragma_update(None, "foreign_keys", true)?;
    Ok(database)
}

impl Texts {
    /// Works with the store in this file, which is opened first if needed. A damaged one is deleted, and the next search begins
    /// it again.
    fn with<T>(
        &self,
        file: &Path,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
    ) -> Result<T, Stopped> {
        let mut database = self.database.lock().unwrap_or_else(PoisonError::into_inner);
        let opened = match &mut *database {
            Some(database) => Ok(database),
            closed => open(file).map(|opened| closed.insert(opened)),
        };
        opened.and_then(work).map_err(|error| {
            eprintln!("the texts of the files cannot be used: {error}");
            match error.sqlite_error_code() {
                Some(ErrorCode::DiskFull) => return Problem::NoSpace.into(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                    *database = None;
                    remove(file);
                }
                _ => {}
            }
            Stopped::Store
        })
    }

    fn pace(&self) -> MutexGuard<'_, Pace> {
        self.pace.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Forgets files that are gone, and says which contents the others have that did not change. A file is gone when it is not in a
/// folder that was listed completely, or when no class has its folder any more.
fn compare(
    database: &mut Connection,
    files: &[SeenFile],
    complete: &[PathBuf],
    folders: &[PathBuf],
) -> rusqlite::Result<HashMap<PathBuf, String>> {
    let now: HashMap<&Path, &str> = (files.iter())
        .map(|file| (file.place.as_path(), file.stamp.as_str()))
        .collect();
    let is_in = |path: &Path, folders: &[PathBuf]| folders.iter().any(|one| path.starts_with(one));
    let change = database.transaction()?;
    let mut known = HashMap::new();
    {
        let mut query = change.prepare("SELECT path, stamp, key FROM files")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let path = PathBuf::from(row.get::<_, String>(0)?);
            match now.get(path.as_path()) {
                Some(stamp) if *stamp == row.get_ref(1)?.as_str()? => {
                    known.insert(path, row.get(2)?);
                }
                // Its row is written again when it is read.
                Some(_) => {}
                None if is_in(&path, complete) || !is_in(&path, folders) => {
                    change.execute("DELETE FROM files WHERE path = ?", [row.get_ref(0)?])?;
                }
                None => {}
            }
        }
    }
    change.commit()?;
    Ok(known)
}

fn link(database: &Connection, file: &SeenFile, key: &str) -> rusqlite::Result<()> {
    let query = "INSERT OR REPLACE INTO files (path, stamp, key) VALUES (?, ?, ?)";
    let place = file.place.to_string_lossy();
    database.execute(query, params![place, file.stamp, key])?;
    Ok(())
}

/// Notes that a file has this content, if its text is there.
fn link_known(database: &Connection, file: &SeenFile, key: &str) -> rusqlite::Result<bool> {
    let query = "SELECT EXISTS (SELECT 1 FROM texts WHERE key = ?)";
    let is_known = database.query_row(query, [key], |row| row.get(0))?;
    if is_known {
        link(database, file, key)?;
    }
    Ok(is_known)
}

fn store(database: &mut Connection, read: &[(SeenFile, String, ReadText)]) -> rusqlite::Result<()> {
    let change = database.transaction()?;
    for (file, key, text) in read {
        let query = "INSERT OR IGNORE INTO texts (key, unit, without_text, is_cut, is_unreadable) VALUES (?, ?, ?, ?, ?)";
        let is_new = change.execute(
            query,
            params![
                key,
                text.unit.map(Unit::name),
                text.without_text,
                text.is_cut,
                text.is_unreadable
            ],
        )? > 0;
        if is_new {
            let query = "INSERT INTO parts (key, number, text) VALUES (?, ?, ?)";
            let mut insert = change.prepare_cached(query)?;
            for (number, part) in (1u32..).zip(&text.parts) {
                insert.execute(params![key, number, part])?;
            }
        }
        link(&change, file, key)?;
    }
    change.commit()
}

/// Deletes the texts of contents that no file has any more.
fn forget_unused(database: &mut Connection) -> rusqlite::Result<()> {
    database.execute(
        "DELETE FROM texts WHERE key NOT IN (SELECT key FROM files)",
        [],
    )?;
    Ok(())
}

fn text_of(database: &Connection, key: &str) -> rusqlite::Result<Option<ReadText>> {
    let query = "SELECT unit, without_text, is_cut, is_unreadable FROM texts WHERE key = ?";
    let mut query = database.prepare_cached(query)?;
    let text = query.query_row([key], |row| {
        let unit: Option<String> = row.get(0)?;
        Ok(ReadText {
            unit: unit.as_deref().and_then(Unit::stored),
            parts: Vec::new(),
            without_text: row.get(1)?,
            is_cut: row.get(2)?,
            is_unreadable: row.get(3)?,
        })
    });
    let Some(mut text) = text.optional()? else {
        return Ok(None);
    };
    let query = "SELECT text FROM parts WHERE key = ? ORDER BY number";
    let mut query = database.prepare_cached(query)?;
    let parts = query.query_map([key], |row| row.get(0))?;
    text.parts = parts.collect::<rusqlite::Result<_>>()?;
    Ok(Some(text))
}

/// Searches in these contents and in nothing else.
fn search(
    database: &Connection,
    contents: BTreeMap<String, Vec<String>>,
    words: &str,
) -> rusqlite::Result<Searched> {
    let mut searched = Searched {
        // Without a page every word is nowhere.
        nowhere: find(&[], words).nowhere,
        ..Searched::default()
    };
    for (key, mut paths) in contents {
        let Some(text) = text_of(database, &key)? else {
            continue;
        };
        paths.sort();
        if text.is_unreadable {
            searched.unreadable.append(&mut paths);
            continue;
        }
        // Also the few words above a scan can be found.
        if text.parts.iter().any(|part| !part.is_empty()) {
            searched.files += paths.len();
        }
        if text.without_text as usize == text.parts.len() {
            searched.without_text.extend(paths.iter().cloned());
        } else if text.without_text > 0 {
            searched.partly_without_text.extend(paths.iter().cloned());
        }
        if text.is_cut {
            searched.cut.extend(paths.iter().cloned());
        }
        let parts: Vec<(u32, String)> = (1..).zip(text.parts).collect();
        let found = find(&parts, words);
        searched.nowhere.retain(|word| found.nowhere.contains(word));
        let Some(best) = found.hits.first() else {
            continue;
        };
        searched.found.push(FoundFile {
            paths,
            unit: text.unit,
            rank: (found.nowhere.len(), Reverse(best.fit)),
            hits: found.hits.into_iter().take(MAX_PARTS).collect(),
            total: found.total,
        });
    }
    searched
        .found
        .sort_by(|a, b| (a.rank, &a.paths).cmp(&(b.rank, &b.paths)));
    Ok(searched)
}

fn files(count: usize) -> String {
    match count {
        1 => "1 file".into(),
        count => format!("{count} files"),
    }
}

/// `unread` files wait for the next call.
fn describe(words: &str, searched: &Searched, unread: usize) -> String {
    let with_hit: usize = searched.found.iter().map(|one| one.paths.len()).sum();
    let mut text = String::new();
    if unread > 0 {
        let _ = writeln!(
            text,
            "This search is not finished: the app has not read {} yet. It reads each one only once: search again with the same \
             words to go on, before you say what there is.",
            files(unread)
        );
    }
    text += &match with_hit {
        0 if unread > 0 => format!(
            "So far \"{words}\" is in none of the {} that were searched.\n",
            files(searched.files)
        ),
        0 => format!(
            "\"{words}\" is in none of the {} that were searched. Try other words that would stand in the material.\n",
            files(searched.files)
        ),
        count => format!(
            "At least one word of \"{words}\" is in {} of {} that were searched. The best ones first:\n",
            count,
            files(searched.files)
        ),
    };
    for one in searched.found.iter().take(MAX_FILES) {
        let _ = write!(text, "\n{}", one.paths[0]);
        if one.paths.len() > 1 {
            let _ = write!(text, " (the same content: {})", some_of(&one.paths[1..]));
        }
        if let Some(unit) = one.unit {
            let ending = if one.total == 1 { "" } else { "s" };
            let _ = write!(text, ", on {} {}{ending}", one.total, unit.name());
        }
        text.push('\n');
        for hit in &one.hits {
            for (number, passage) in hit.passages.iter().enumerate() {
                match one.unit {
                    Some(unit) if number == 0 => {
                        let _ = writeln!(text, "- {} {}: {passage}", unit.name(), hit.page);
                    }
                    Some(_) => {
                        let _ = writeln!(text, "  {passage}");
                    }
                    None => {
                        let _ = writeln!(text, "- {passage}");
                    }
                }
            }
        }
    }
    if searched.found.len() > MAX_FILES {
        text += "\nMore words would show which of the others fit.\n";
    }
    if with_hit > 0 && !searched.nowhere.is_empty() {
        let _ = writeln!(text, "\nNowhere: {}", searched.nowhere.join(", "));
    }
    text
}

impl Agent {
    /// Uses the store on a thread that may block.
    async fn with_texts<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, Stopped> {
        let texts = self.state.texts.clone();
        let file = self.data.join("texts.db");
        let work = move || texts.with(&file, work);
        tokio::task::spawn_blocking(work).await.map_err(|error| {
            eprintln!("work with the texts of the files was interrupted: {error}");
            Stopped::Store
        })?
    }

    pub(super) async fn search_files(
        &self,
        chat: &Chat,
        arguments: SearchFiles,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let words = one_line(&arguments.words);
        if find(&[], &words).nowhere.is_empty() {
            return Ok(Done::only(NO_WORDS));
        }
        match self.search_texts(chat, &words, stop).await {
            Ok(text) => Ok(Done {
                item: Some(Item::SearchedFiles { words }),
                ..Done::only(text)
            }),
            Err(Stopped::Store) => Ok(Done::only(UNUSABLE)),
            Err(Stopped::Pause(pause)) => Err(pause),
        }
    }

    async fn search_texts(
        &self,
        chat: &Chat,
        words: &str,
        stop: &CancellationToken,
    ) -> Result<String, Stopped> {
        let (look, left_out) = self.look_at_files(chat).await?;
        let classes = self.files.with(|files| files.classes()).await?;
        let folders = classes.into_iter().flat_map(|class| class.folders);
        let folders: Vec<PathBuf> = folders.map(|folder| folder.path).collect();
        let mut other_kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut too_large = Vec::new();
        let mut to_search = Vec::new();
        for file in look.files {
            let ending = ending_of(&file.path);
            if !SEARCHED.contains(&ending.as_str()) {
                *other_kinds.entry(ending).or_default() += 1;
            } else if file.size > MAX_WORK_BYTES {
                too_large.push(file.path);
            } else {
                to_search.push(file);
            }
        }
        let gathered = self
            .gather(chat, to_search, look.complete, folders, stop)
            .await?;
        let Gathered {
            known,
            unread,
            closed,
            given_up,
        } = gathered;
        let wanted = words.to_owned();
        let searched = self
            .with_texts(move |database| search(database, known, &wanted))
            .await?;
        let mut text = describe(words, &searched, unread);
        let mut missing = String::new();
        for (reason, mut paths) in [
            (
                "without text that can be read, mostly scans and pictures",
                searched.without_text,
            ),
            (
                "some of their pages or slides have no text that can be read",
                searched.partly_without_text,
            ),
            ("damaged or protected", searched.unreadable),
            ("took too long or too much memory", given_up),
            ("too large", too_large),
            ("only their beginning was searched", searched.cut),
            ("cannot be opened just now", closed),
        ] {
            if !paths.is_empty() {
                paths.sort();
                let _ = writeln!(missing, "- {reason}: {}", some_of(&paths));
            }
        }
        if !other_kinds.is_empty() {
            let kinds = other_kinds.iter().map(|(ending, count)| match &**ending {
                "" => format!("{count} without an ending"),
                ending => format!("{count} .{ending}"),
            });
            let kinds: Vec<_> = kinds.collect();
            let _ = writeln!(
                missing,
                "- other kinds of files: {}. list_files knows their names.",
                some_of(&kinds)
            );
        }
        for one in left_out {
            let _ = writeln!(missing, "- {one}");
        }
        if !missing.is_empty() {
            let _ = write!(text, "\nNot searched, or not completely:\n{missing}");
        }
        Ok(text)
    }

    /// Finds out which content each file has, and reads the text of those that are not known yet.
    async fn gather(
        &self,
        chat: &Chat,
        files: Vec<SeenFile>,
        complete: Vec<PathBuf>,
        folders: Vec<PathBuf>,
        stop: &CancellationToken,
    ) -> Result<Gathered, Stopped> {
        let compared = self.with_texts(move |database| {
            let known = compare(database, &files, &complete, &folders)?;
            Ok((files, known))
        });
        let (files, mut known) = compared.await?;
        let mut gathered = Gathered::default();
        let mut waiting = Vec::new();
        for file in files {
            match known.remove(&file.place) {
                Some(key) => gathered.add(key, &file.path),
                None => waiting.push(file),
            }
        }
        // What the teacher has worked on last matters the most.
        waiting.sort_by_key(|file| Reverse(file.modified.unwrap_or(SystemTime::UNIX_EPOCH)));
        let mut waiting = VecDeque::from(waiting);
        let begun = Instant::now();
        let mut done = Ok(());
        while done.is_ok() && !waiting.is_empty() {
            done = self
                .read_some(chat, &mut waiting, &mut gathered, stop)
                .await;
            if begun.elapsed() >= self.limits.reading {
                break;
            }
        }
        // Also when the store has failed: the agent goes on without the search.
        self.tell(chat.id, Progress::Waiting(None));
        done?;
        gathered.unread = waiting.len();
        if gathered.unread == 0 {
            // Not before: a file that was moved still needs its text.
            self.with_texts(forget_unused).await?;
        }
        Ok(gathered)
    }

    /// Reads the first files that wait, as many as one program takes. The others go on waiting.
    async fn read_some(
        &self,
        chat: &Chat,
        waiting: &mut VecDeque<SeenFile>,
        gathered: &mut Gathered,
        stop: &CancellationToken,
    ) -> Result<(), Stopped> {
        // Before the files are read, so that chats that wait do not hold them in the memory.
        let _memory = self.memory(chat.id, PYTHON, stop).await?;
        let mut next: Vec<Next> = Vec::new();
        let mut bytes = 0;
        let at_once = self.state.texts.pace().at_once;
        for _ in 0..at_once {
            // One that is larger is read alone.
            let fits = |file: &mut SeenFile| bytes + file.size <= MAX_BYTES_AT_ONCE;
            let Some(seen) = (match next.is_empty() {
                true => waiting.pop_front(),
                false => waiting.pop_front_if(fits),
            }) else {
                break;
            };
            if stop.is_cancelled() {
                return Err(Pause::Stopped.into());
            }
            let opened = match self.find(chat, &seen.path).await? {
                Found::File(opened) => opened,
                Found::Gone => continue,
                Found::Unreadable => {
                    gathered.closed.push(seen.path);
                    continue;
                }
            };
            let key = format!("{}.{}", opened.version, ending_of(&seen.path));
            if self.state.texts.pace().given_up.contains(&key) {
                gathered.given_up.push(seen.path);
                continue;
            }
            let (file, content) = (seen.clone(), key.clone());
            let linked = self.with_texts(move |database| link_known(database, &file, &content));
            match linked.await? {
                true => gathered.add(key, &seen.path),
                false => {
                    bytes += seen.size;
                    next.push(Next {
                        seen,
                        key,
                        bytes: opened.file.bytes,
                    });
                }
            }
        }
        if next.is_empty() {
            return Ok(());
        }
        let count = next.len();
        let mut files = Vec::new();
        for (number, one) in next.iter_mut().enumerate() {
            files.push(File {
                name: format!("{number}.{}", ending_of(&one.seen.path)),
                bytes: std::mem::take(&mut one.bytes),
            });
        }
        self.tell(chat.id, Progress::Waiting(Some(Waiting::Reading)));
        let arguments = format!("{MAX_TEXT}, {SECONDS}");
        let read = self.read_with::<ReadText>("report_for_search", &files, &arguments, stop);
        let read = read.await?.unwrap_or_default();
        if read.is_empty() || read.len() > count {
            if count > 1 {
                self.state.texts.pace().at_once = count / 2;
            } else {
                let mut pace = self.state.texts.pace();
                pace.at_once = MAX_AT_ONCE;
                pace.given_up.extend(next.iter().map(|one| one.key.clone()));
                let paths = next.drain(..).map(|one| one.seen.path);
                gathered.given_up.extend(paths);
            }
        } else {
            {
                let mut pace = self.state.texts.pace();
                pace.at_once = (pace.at_once * 2).min(MAX_AT_ONCE);
            }
            let done = next.drain(..read.len()).zip(read);
            let done: Vec<_> = done.map(|(one, text)| (one.seen, one.key, text)).collect();
            for (seen, key, _) in &done {
                gathered.add(key.clone(), &seen.path);
            }
            self.with_texts(move |database| store(database, &done))
                .await?;
        }
        // For these the time or the memory was not enough.
        for one in next.into_iter().rev() {
            waiting.push_front(one.seen);
        }
        Ok(())
    }
}
