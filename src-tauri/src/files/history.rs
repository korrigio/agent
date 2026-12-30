//! What the app remembers: the classes, the contents of all versions, what happened to each document,
//! and the answers of the agent, whether they are saved or still wait.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use super::classes::{self, Class};
use super::{Problem, disk, pdfs};

/// Format 1. `classes::convert`, `pdfs::TABLE`, `classes::convert_to_colours` and `classes::KINDS` make the current one from it, also for a new database.
const TABLES: &str = "
BEGIN;
CREATE TABLE folder (path TEXT NOT NULL);
-- `version` is what the app last saw; it is empty after the app itself took the file away.
-- `size` and `modified` belong to it and are empty when the file has to be read to be sure.
CREATE TABLE documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL,
    version TEXT, size INTEGER, modified INTEGER
);
CREATE TABLE answers (
    id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT NOT NULL, folder TEXT NOT NULL,
    kind TEXT NOT NULL, description TEXT NOT NULL, state TEXT NOT NULL,
    plan TEXT NOT NULL, undoes INTEGER, undone INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT, document INTEGER NOT NULL REFERENCES documents (id),
    answer INTEGER REFERENCES answers (id), kind TEXT NOT NULL, version TEXT, at INTEGER NOT NULL
);
CREATE INDEX entries_of_document ON entries (document);
CREATE INDEX entries_of_answer ON entries (answer);
PRAGMA user_version = 1;
COMMIT;
";

/// How long a version can be restored after another one replaced it: one school year, so that it is still there when
/// the class comes to the topic again.
const KEPT_SECONDS: u32 = 400 * 24 * 60 * 60;

/// What `History::open` makes and converts to.
pub const FORMAT: i32 = 5;

pub struct History {
    pub(super) database: Connection,
    pub(super) versions: PathBuf,
}

/// The SHA-256 of a content.
pub type Version = String;

/// A document as the app last saw it.
#[derive(Clone, Debug)]
pub struct Document {
    pub id: u32,
    pub path: PathBuf,
    pub version: Option<Version>,
    pub seen: Option<Seen>,
}

/// Size and time of a file. As long as both stay the same, it does not have to be read again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    size: i64,
    modified: i64,
}

impl Seen {
    pub fn of(file: &fs::Metadata) -> Option<Self> {
        let modified = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            size: file.len().try_into().ok()?,
            modified: modified.as_nanos().try_into().ok()?,
        })
    }
}

/// For the window, which only compares it.
impl fmt::Display for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.size, self.modified)
    }
}

/// Gives an enum without contents the same names in the database as in the window.
macro_rules! stored_as_text {
    ($type:ty) => {
        impl rusqlite::ToSql for $type {
            fn to_sql(&self, target: rusqlite::types::Assign) -> rusqlite::Result<()> {
                match serde_json::to_value(self) {
                    Ok(serde_json::Value::String(name)) => name.to_sql(target),
                    other => unreachable!("not a plain name: {other:?}"),
                }
            }
        }
        impl rusqlite::types::FromSql for $type {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                serde_json::from_value(value.as_str()?.into())
                    .map_err(|error| rusqlite::types::FromSqlError::Other(error.into()))
            }
        }
    };
}
pub(super) use stored_as_text;

/// What happened to a document.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    /// The teacher's file before the first change by the app.
    Original,
    Created,
    Edited,
    Moved,
    /// The app took a surplus copy away. The same content is still in the folder.
    Removed,
    /// Changed by the teacher, or by somebody else in a shared folder.
    Outside,
    /// Also from outside, but the app took it aside, and it never replaced the version in the folder.
    Kept,
    Restored,
    Undone,
    /// The app made this PDF from the document beside it.
    Converted,
}
stored_as_text!(Event);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnswerKind {
    Agent,
    Restore,
    Undo,
    /// PDFs of documents, wanted by the teacher or made by the agent.
    Pdf,
}
stored_as_text!(AnswerKind);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnswerState {
    /// Finished, but not in the folder.
    Waiting,
    /// Some files may be in the folder. After a crash all of them are taken back.
    Saving,
    /// Recorded. Only the replaced files still lie beside the new ones.
    Tidying,
    Saved,
    /// Saved so long ago that it can no longer be undone: the versions from before it may be gone.
    Expired,
}
stored_as_text!(AnswerState);

/// Changes that are saved and undone together.
#[derive(Clone, Debug)]
pub struct Answer {
    pub id: u32,
    /// Part of the names of its helper files.
    pub key: String,
    /// The linked folders that it touches.
    pub folders: Vec<PathBuf>,
    pub kind: AnswerKind,
    pub state: AnswerState,
    pub plan: Vec<Transition>,
    /// The answer that this one undoes.
    pub undoes: Option<u32>,
}

/// One document from its state before the answer to its state after it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub event: Event,
    /// Empty if the document at the old or the new name is meant, or if there is none yet.
    pub document: Option<u32>,
    pub from: Option<Place>,
    pub to: Option<Place>,
    /// Another file that has to stay as it is: the one with the same content when this one is removed as a copy, or the
    /// document from which this PDF was made.
    #[serde(default)]
    pub same: Option<Place>,
    /// It goes from one linked folder to another. They can be on two drives, where a file cannot simply be renamed.
    #[serde(default)]
    pub copied: bool,
    /// Folders that are made for the new name, the upper ones first.
    pub made_folders: Vec<PathBuf>,
    /// Folders that go with the file if nothing else is in them, the upper ones first.
    pub left_folders: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub path: PathBuf,
    pub version: Version,
}

/// One line in the history of a document.
#[derive(Debug, Serialize, Type)]
pub struct Entry {
    pub id: u32,
    pub event: Event,
    /// Seconds since 1970.
    pub at: u32,
    /// What the agent wrote about its answer, or which PDFs were made.
    pub description: Option<String>,
    /// The file was taken away, so there is nothing to restore.
    pub removed: bool,
    /// This is the version in the folder.
    pub current: bool,
    /// The app has the content. It does not keep that of a file that it only moved.
    pub restorable: bool,
    #[serde(skip)]
    pub version: Option<Version>,
}

/// The newest answer of the agent, or the newest PDFs, that can be undone.
#[derive(Debug, Serialize, Type)]
pub struct LastChange {
    pub answer: u32,
    pub description: String,
    pub at: u32,
}

/// The newest change of the agent to the content of a file that is not undone.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub answer: u32,
    pub description: String,
    pub at: u32,
    /// The path that the file had before, if the agent gave it another one as well.
    pub renamed_from: Option<String>,
    /// The file has got another content after it.
    pub is_outdated: bool,
}

/// What an answer did to one document.
#[derive(Debug)]
pub struct Edit {
    pub answer: u32,
    pub description: String,
    pub at: u32,
    pub from: Place,
    pub to: Place,
}

pub fn version_of(bytes: &[u8]) -> Version {
    written(&Sha256::digest(bytes))
}

/// The version of a file of any size, which is never completely in the memory.
pub fn version_of_file(path: &Path) -> io::Result<Version> {
    let mut content = Sha256::new();
    let mut file = File::open(path)?;
    let mut piece = vec![0; 1024 * 1024];
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(written(&content.finalize())),
            length => content.update(&piece[..length]),
        }
    }
}

fn written(digest: &[u8]) -> Version {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl History {
    pub fn open(data: &Path) -> Result<Self, Problem> {
        let versions = data.join("versions");
        fs::create_dir_all(&versions).map_err(|cause| super::unavailable(&versions, cause))?;
        let mut database = Connection::open(data.join("history.db"))?;
        database.pragma_update(None, "synchronous", if disk::SYNC { "FULL" } else { "OFF" })?;
        database.pragma_update(None, "foreign_keys", true)?;
        let format: i32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=FORMAT).contains(&format) {
            eprintln!("the history has the unknown format {format}");
            return Err(Problem::HistoryUnavailable);
        }
        if format < 1 {
            database.execute_batch(TABLES)?;
        }
        if format < 2 {
            classes::convert(&mut database)?;
        }
        if format < 3 {
            database.execute_batch(pdfs::TABLE)?;
        }
        if format < 4 {
            classes::convert_to_colours(&mut database)?;
        }
        if format < 5 {
            database.execute_batch(classes::KINDS)?;
        }
        Ok(Self { database, versions })
    }

    /// Stores a content until nothing needs it any more. It is only there under its name once it is complete.
    pub fn store(&self, bytes: &[u8]) -> Result<Version, Problem> {
        let version = version_of(bytes);
        let stored = self.versions.join(&version);
        if !disk::exists(&stored)? {
            let part = self.versions.join(format!("{version}.part"));
            disk::write(&part, bytes, None)?;
            disk::place(&part, &stored)?;
        }
        Ok(version)
    }

    /// Whether this version is in the history of a document with this path.
    pub fn knows(&self, path: &Path, version: &str) -> Result<bool, Problem> {
        let query = "SELECT EXISTS (
                         SELECT 1 FROM entries JOIN documents ON documents.id = document
                         WHERE path = ? AND entries.version = ?
                     )";
        let found = self
            .database
            .query_row(query, [text(path)?, version], |row| row.get(0));
        Ok(found?)
    }

    pub fn has_content(&self, version: &str) -> Result<bool, Problem> {
        Ok(disk::exists(&self.versions.join(version))?)
    }

    pub fn content(&self, version: &str) -> Result<Vec<u8>, Problem> {
        let bytes = fs::read(self.versions.join(version))?;
        if version_of(&bytes) != version {
            eprintln!("the stored version {version} is damaged");
            return Err(Problem::Failed);
        }
        Ok(bytes)
    }

    /// Forgets the versions that were replaced longer ago than `KEPT_SECONDS`, and deletes every content that nothing
    /// needs any more. The version in the folder and the newest one of every document stay.
    pub fn forget_old(&mut self) -> Result<(), Problem> {
        let start = now().saturating_sub(KEPT_SECONDS);
        disk::point();
        let change = self.database.transaction()?;
        change.execute(
            "UPDATE answers SET state = ? WHERE state = ? AND NOT EXISTS (
                 SELECT 1 FROM entries WHERE answer = answers.id AND at >= ?
             )",
            params![AnswerState::Expired, AnswerState::Saved, start],
        )?;
        // What counts is when a version was replaced. The last one before a recent change is still needed to undo that,
        // however old it is. An answer that is not expired needs its entries for all of its documents.
        change.execute(
            "DELETE FROM entries WHERE EXISTS (
                 SELECT 1 FROM entries AS later
                 WHERE later.document = entries.document AND later.id > entries.id
                 AND later.kind <> ?1 AND later.at < ?2
             )
             AND at < ?2
             AND id NOT IN (
                 SELECT max(id) FROM entries WHERE version IS NOT NULL GROUP BY document
             )
             AND NOT EXISTS (SELECT 1 FROM answers WHERE id = answer AND state <> ?3)",
            params![Event::Kept, start, AnswerState::Expired],
        )?;
        change.commit()?;
        // Only now: a content must not be gone while an entry still offers it.
        let needed = self.needed_versions()?;
        for file in fs::read_dir(&self.versions)? {
            let file = file?;
            let needed = (file.file_name().to_str()).is_some_and(|name| needed.contains(name));
            if !needed && let Err(cause) = disk::remove(&file.path()) {
                eprintln!("{} could not be deleted: {cause}", file.path().display());
            }
        }
        Ok(())
    }

    /// The versions that can be restored, are in the folder or belong to an answer that can still be saved, taken back
    /// or undone.
    pub(super) fn needed_versions(&self) -> Result<HashSet<Version>, Problem> {
        let query = "SELECT version FROM entries WHERE version IS NOT NULL
                     UNION SELECT version FROM documents WHERE version IS NOT NULL";
        let mut query = self.database.prepare(query)?;
        let versions = query.query_map([], |row| row.get(0))?;
        let mut needed = versions.collect::<Result<HashSet<_>, _>>()?;
        let query = format!("{SELECT_ANSWER} WHERE state <> ?");
        let mut query = self.database.prepare(&query)?;
        for answer in query.query_map([AnswerState::Expired], answer)? {
            let places = (answer?.plan.into_iter()).flat_map(|one| [one.from, one.to]);
            needed.extend(places.flatten().map(|place| place.version));
        }
        Ok(needed)
    }

    /// What answers that are not in the folders yet still have to save. It is nowhere else.
    pub(super) fn waiting_versions(&self) -> Result<Vec<Version>, Problem> {
        let query = format!("{SELECT_ANSWER} WHERE state IN (?, ?)");
        let mut query = self.database.prepare(&query)?;
        let answers = query.query_map([AnswerState::Waiting, AnswerState::Saving], answer)?;
        let mut waiting = HashSet::new();
        for answer in answers {
            let new = answer?.plan.into_iter().filter_map(|one| one.to);
            waiting.extend(new.map(|to| to.version));
        }
        Ok(waiting.into_iter().collect())
    }

    /// The number of the newest entry.
    pub fn newest_entry(&self) -> Result<u32, Problem> {
        let query = "SELECT coalesce(max(id), 0) FROM entries";
        Ok(self.database.query_row(query, [], |row| row.get(0))?)
    }

    /// What was recorded after this entry, in the order in which it reached the folders.
    pub fn changes_since(&self, entry: u32) -> Result<Vec<Transition>, Problem> {
        let query = "SELECT plan FROM answers JOIN (
                         SELECT answer, min(id) AS first FROM entries WHERE id > ? AND answer IS NOT NULL GROUP BY answer
                     ) ON answer = answers.id ORDER BY first";
        let mut query = self.database.prepare(query)?;
        let plans = query.query_map([entry], |row| from_json::<Vec<Transition>>(row, 0))?;
        let plans = plans.collect::<Result<Vec<_>, _>>()?;
        Ok(plans.into_iter().flatten().collect())
    }

    pub fn documents(&self) -> Result<Vec<Document>, Problem> {
        let query = "SELECT id, path, version, size, modified FROM documents ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let documents = query.query_map([], |row| {
            let (size, modified) = (row.get(3)?, row.get(4)?);
            Ok(Document {
                id: row.get(0)?,
                path: path(row, 1)?,
                version: row.get(2)?,
                seen: Option::zip(size, modified).map(|(size, modified)| Seen { size, modified }),
            })
        })?;
        Ok(documents.collect::<Result<_, _>>()?)
    }

    /// The document at this path. One that is in the folder comes before one that was there earlier.
    pub fn document_at(&self, path: &Path) -> Result<Option<Document>, Problem> {
        let mut documents = self.documents()?;
        documents.retain(|document| document.path == path);
        let present = documents.iter().position(|found| found.version.is_some());
        Ok(match present {
            Some(present) => Some(documents.swap_remove(present)),
            None => documents.pop(),
        })
    }

    pub fn saw(&self, document: u32, seen: Option<Seen>) -> Result<(), Problem> {
        self.database.execute(
            "UPDATE documents SET size = ?, modified = ? WHERE id = ?",
            params![
                seen.map(|seen| seen.size),
                seen.map(|seen| seen.modified),
                document
            ],
        )?;
        Ok(())
    }

    /// Records that a document was changed outside the app and is now this version.
    pub fn changed_outside(
        &mut self,
        document: u32,
        version: &str,
        seen: Option<Seen>,
    ) -> Result<(), Problem> {
        disk::point();
        let change = self.database.transaction()?;
        add_entry(&change, document, None, Event::Outside, Some(version))?;
        change.execute(
            "UPDATE documents SET version = ?, size = ?, modified = ? WHERE id = ?",
            params![
                version,
                seen.map(|seen| seen.size),
                seen.map(|seen| seen.modified),
                document
            ],
        )?;
        Ok(change.commit()?)
    }

    /// Records a content that is no longer in the folder, so that it can be restored.
    pub fn keep(&mut self, path: &Path, version: &str) -> Result<(), Problem> {
        disk::point();
        let known = self.document_at(path)?;
        let change = self.database.transaction()?;
        let (document, event) = match known {
            Some(known) => (known.id, Event::Kept),
            None => (add_document(&change, path)?, Event::Original),
        };
        add_entry(&change, document, None, event, Some(version))?;
        Ok(change.commit()?)
    }

    pub fn add_answer(
        &self,
        folders: &[&Path],
        kind: AnswerKind,
        description: &str,
        plan: &[Transition],
        undoes: Option<u32>,
    ) -> Result<u32, Problem> {
        let key = uuid::Uuid::new_v4().simple().to_string();
        let query = "INSERT INTO answers (key, folders, kind, description, state, plan, undoes)
                     VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id";
        let state = AnswerState::Waiting;
        let (folders, plan) = (to_json(folders), to_json(plan));
        let values = params![key, folders, kind, description, state, plan, undoes];
        Ok(self.database.query_row(query, values, |row| row.get(0))?)
    }

    pub fn answer(&self, id: u32) -> Result<Option<Answer>, Problem> {
        let query = format!("{SELECT_ANSWER} WHERE id = ?");
        let answer = self.database.query_row(&query, [id], answer);
        Ok(answer.optional()?)
    }

    /// Answers whose saving was interrupted, the newest first.
    pub fn unsettled_answers(&self) -> Result<Vec<Answer>, Problem> {
        let query = format!("{SELECT_ANSWER} WHERE state IN (?, ?) ORDER BY id DESC");
        let mut query = self.database.prepare(&query)?;
        let answers = query.query_map([AnswerState::Saving, AnswerState::Tidying], answer)?;
        Ok(answers.collect::<Result<_, _>>()?)
    }

    pub fn start_saving(&self, id: u32, plan: &[Transition]) -> Result<(), Problem> {
        disk::point();
        self.database.execute(
            "UPDATE answers SET state = ?, plan = ? WHERE id = ?",
            params![AnswerState::Saving, to_json(plan), id],
        )?;
        Ok(())
    }

    pub fn set_state(&self, id: u32, state: AnswerState) -> Result<(), Problem> {
        disk::point();
        let query = "UPDATE answers SET state = ? WHERE id = ?";
        self.database.execute(query, params![state, id])?;
        Ok(())
    }

    /// Forgets an answer that is not in the folder.
    pub fn drop_answer(&self, id: u32) -> Result<(), Problem> {
        disk::point();
        self.database
            .execute("DELETE FROM answers WHERE id = ?", [id])?;
        Ok(())
    }

    /// Records everything that an answer changed. From here on it counts as saved.
    pub fn record(&mut self, answer: &Answer) -> Result<(), Problem> {
        disk::point();
        let mut known = Vec::new();
        for Transition {
            document, from, to, ..
        } in &answer.plan
        {
            known.push(match (document, from.as_ref().or(to.as_ref())) {
                (None, Some(place)) => self.document_at(&place.path)?.map(|known| known.id),
                (document, _) => *document,
            });
        }
        let change = self.database.transaction()?;
        for (transition, known) in answer.plan.iter().zip(known) {
            let Transition {
                event, from, to, ..
            } = transition;
            let Some(place) = to.as_ref().or(from.as_ref()) else {
                continue;
            };
            let document = match known {
                Some(known) => known,
                None => {
                    let document = add_document(&change, &place.path)?;
                    if let Some(from) = from {
                        let original = Some(from.version.as_str());
                        add_entry(&change, document, None, Event::Original, original)?;
                    }
                    document
                }
            };
            let version = to.as_ref().map(|to| to.version.as_str());
            add_entry(&change, document, Some(answer.id), *event, version)?;
            // Size and time stay open: the teacher can already have changed the file again.
            change.execute(
                "UPDATE documents SET path = ?, version = ?, size = NULL, modified = NULL
                 WHERE id = ?",
                params![text(&place.path)?, version, document],
            )?;
            // The name was free, so a document that was last seen there is gone.
            change.execute(
                "UPDATE documents SET version = NULL WHERE path = ? AND id <> ?",
                params![text(&place.path)?, document],
            )?;
        }
        change.execute(
            "UPDATE answers SET state = ? WHERE id = ?",
            params![AnswerState::Tidying, answer.id],
        )?;
        change.execute(
            "UPDATE answers SET undone = 1 WHERE id = ?",
            [answer.undoes],
        )?;
        Ok(change.commit()?)
    }

    /// The documents that a saved answer changed, in the order of its plan.
    pub fn documents_of(&self, answer: u32) -> Result<Vec<u32>, Problem> {
        let query = "SELECT document FROM entries WHERE answer = ? ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let documents = query.query_map([answer], |row| row.get(0))?;
        Ok(documents.collect::<Result<_, _>>()?)
    }

    pub fn can_be_undone(&self, answer: u32) -> Result<bool, Problem> {
        let query = "SELECT NOT undone AND state IN (?, ?) FROM answers WHERE id = ?";
        let values = params![AnswerState::Saved, AnswerState::Tidying, answer];
        let possible = self.database.query_row(query, values, |row| row.get(0));
        Ok(possible.optional()?.unwrap_or(false))
    }

    /// The newest answer that the class can undo. One that also touches folders which the class does not have is held back, and so is
    /// every older one that has a file in common with one that is held back: whoever takes that back would lose the newer change
    /// without having seen it.
    pub fn last_change(&self, class: &Class) -> Result<Option<LastChange>, Problem> {
        let query = "SELECT answers.id, description, max(entries.at), plan FROM answers
                     JOIN entries ON entries.answer = answers.id
                     WHERE answers.kind IN (?, ?) AND NOT undone AND state <> ?
                     GROUP BY answers.id ORDER BY max(entries.id) DESC";
        let mut query = self.database.prepare(query)?;
        let mut answers = query.query(params![
            AnswerKind::Agent,
            AnswerKind::Pdf,
            AnswerState::Expired
        ])?;
        let mut held_back: HashSet<PathBuf> = HashSet::new();
        while let Some(row) = answers.next()? {
            let plan = from_json::<Vec<Transition>>(row, 3)?;
            let mut paths = classes::paths(&plan);
            if !class.contains(&plan) || paths.any(|path| held_back.contains(path)) {
                held_back.extend(classes::paths(&plan).map(Path::to_owned));
            } else {
                return Ok(Some(LastChange {
                    answer: row.get(0)?,
                    description: row.get(1)?,
                    at: row.get(2)?,
                }));
            }
        }
        Ok(None)
    }

    /// The changes of the agent to the content of a document that can still be undone, the newest first.
    pub fn edits(&self, document: u32) -> Result<Vec<Edit>, Problem> {
        let query = "SELECT answers.id, description, at, plan FROM entries
                     JOIN answers ON answers.id = entries.answer
                     WHERE document = ? AND answers.kind = ? AND NOT undone AND state IN (?, ?)
                     ORDER BY entries.id DESC";
        let mut query = self.database.prepare(query)?;
        let values = params![
            document,
            AnswerKind::Agent,
            AnswerState::Saved,
            AnswerState::Tidying
        ];
        let mut rows = query.query(values)?;
        let mut edits = Vec::new();
        while let Some(row) = rows.next()? {
            let answer = row.get(0)?;
            let places = self.documents_of(answer)?;
            let plan = from_json::<Vec<Transition>>(row, 3)?;
            let mut own = plan
                .into_iter()
                .zip(places)
                .filter(|(_, id)| *id == document);
            if let Some((transition, _)) = own.next()
                && let (Some(from), Some(to)) = (transition.from, transition.to)
                && from.version != to.version
            {
                edits.push(Edit {
                    answer,
                    description: row.get(1)?,
                    at: row.get(2)?,
                    from,
                    to,
                });
            }
        }
        Ok(edits)
    }

    /// The newest entry first. None is marked as current yet.
    pub fn entries(&self, document: u32) -> Result<Vec<Entry>, Problem> {
        let query = "SELECT entries.id, entries.kind, at, description, version
                     FROM entries LEFT JOIN answers
                     ON answers.id = entries.answer AND answers.kind IN (?, ?)
                     WHERE document = ? ORDER BY entries.id DESC";
        let mut query = self.database.prepare(query)?;
        let kinds = (AnswerKind::Agent, AnswerKind::Pdf);
        let entries = query.query_map(params![kinds.0, kinds.1, document], |row| {
            let version: Option<Version> = row.get(4)?;
            Ok(Entry {
                id: row.get(0)?,
                event: row.get(1)?,
                at: row.get(2)?,
                description: row.get(3)?,
                removed: version.is_none(),
                current: false,
                restorable: false,
                version,
            })
        })?;
        let mut entries: Vec<Entry> = entries.collect::<Result<_, _>>()?;
        for entry in &mut entries {
            if let Some(version) = &entry.version {
                entry.restorable = self.has_content(version)?;
            }
        }
        Ok(entries)
    }

    /// The document and the version of an entry.
    pub fn entry(&self, id: u32) -> Result<Option<(u32, Option<Version>)>, Problem> {
        let query = "SELECT document, version FROM entries WHERE id = ?";
        let entry = self.database.query_row(query, [id], |row| {
            let (document, version) = (row.get(0)?, row.get(1)?);
            Ok((document, version))
        });
        Ok(entry.optional()?)
    }
}

const SELECT_ANSWER: &str = "SELECT id, key, folders, kind, state, plan, undoes FROM answers";

fn answer(row: &Row<'_>) -> rusqlite::Result<Answer> {
    Ok(Answer {
        id: row.get(0)?,
        key: row.get(1)?,
        folders: from_json(row, 2)?,
        kind: row.get(3)?,
        state: row.get(4)?,
        plan: from_json(row, 5)?,
        undoes: row.get(6)?,
    })
}

fn add_document(database: &Connection, path: &Path) -> Result<u32, Problem> {
    let query = "INSERT INTO documents (path) VALUES (?) RETURNING id";
    Ok(database.query_row(query, [text(path)?], |row| row.get(0))?)
}

fn add_entry(
    database: &Connection,
    document: u32,
    answer: Option<u32>,
    event: Event,
    version: Option<&str>,
) -> Result<(), Problem> {
    database.execute(
        "INSERT INTO entries (document, answer, kind, version, at) VALUES (?, ?, ?, ?, ?)",
        params![document, answer, event, version, now()],
    )?;
    Ok(())
}

/// Seconds since 1970.
pub fn now() -> u32 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    u32::try_from(now.unwrap_or_default().as_secs()).unwrap_or(u32::MAX)
}

pub(super) fn to_json(list: &[impl Serialize]) -> String {
    serde_json::to_string(list).expect("all paths were checked to be text")
}

pub(super) fn from_json<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(column)?).map_err(|error| {
        let text = rusqlite::types::Type::Text;
        rusqlite::Error::FromSqlConversionFailure(column, text, error.into())
    })
}

pub(super) fn path(row: &Row<'_>, column: usize) -> rusqlite::Result<PathBuf> {
    row.get::<_, String>(column).map(PathBuf::from)
}

pub(super) fn text(path: &Path) -> Result<&str, Problem> {
    path.to_str()
        .ok_or_else(|| Problem::FolderUnreadable(vec![path.display().to_string()]))
}
