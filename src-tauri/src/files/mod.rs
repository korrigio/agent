//! The file service: the only part of the app that touches the teacher's folder. It lists and opens files,
//! saves all files of an answer together, and keeps the versions for a school year, so that everything can be undone.
//!
//! Whatever lists, opens or changes files first settles what was left unfinished, for example by a crash.

mod disk;
mod history;
mod listing;
mod names;
mod save;
mod service;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use crate::workspace;
pub(crate) use history::version_of;
use history::{Answer, AnswerKind, AnswerState, Document, Event, History, Place, Seen, Transition};
pub use history::{Entry, LastChange, Version};
pub use listing::{Found, ListedFile};
pub use service::FileService;

/// Larger files are not opened: they would not fit into the closed workspace.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Files and folders looked at before the list is cut off, for example when somebody chooses a whole drive.
const MAX_LISTED: usize = 5000;
const MAX_SEARCHED: usize = 100_000;

pub struct Files {
    history: History,
    data: PathBuf,
    folder: Option<PathBuf>,
    _lock: Lock,
}

/// Held as long as the app runs. A second app would take back what the first is just saving.
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing the file is not enough: a program that is just being started has a copy of it for a moment.
        if let Err(cause) = self.0.unlock() {
            eprintln!("the lock could not be released: {cause}");
        }
    }
}

/// Why something was not done. The teacher's files are then as they were, except after `Unfinished`.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "files")]
pub enum Problem {
    /// A program has these files open.
    Open(Vec<String>),
    /// These files are no longer in the version the change is based on.
    Changed(Vec<String>),
    /// Something with these names exists already.
    NameTaken(Vec<String>),
    /// These files are not in the folder.
    Missing(Vec<String>),
    /// These are not names of visible files in the folder.
    NotAllowed(Vec<String>),
    TooLarge(Vec<String>),
    /// The system refused, for example because the disk is full.
    Failed,
    /// An answer is only partly in the folder and could not be taken back yet. It is tried again.
    Unfinished,
    /// This answer, document or version does not exist, or the answer does not wait any more.
    Unknown,
    NoFolder,
    FolderUnreadable,
    AlreadyRunning,
    HistoryUnavailable,
    NoProgram,
}

impl From<io::Error> for Problem {
    fn from(cause: io::Error) -> Self {
        eprintln!("a file operation failed: {cause}");
        Self::Failed
    }
}

impl From<rusqlite::Error> for Problem {
    fn from(cause: rusqlite::Error) -> Self {
        eprintln!("the history failed: {cause}");
        Self::HistoryUnavailable
    }
}

/// The chosen folder as the window shows it.
#[derive(Debug, Serialize, Type)]
pub struct Folder {
    name: String,
    #[serde(flatten)]
    found: Found,
    /// Documents with a history that are not in the folder any more.
    gone: Vec<ListedFile>,
    last_change: Option<LastChange>,
}

/// A copy of a file for the workspace, and what the app needs to save a change of it.
#[derive(Debug)]
pub struct Opened {
    pub path: String,
    pub version: Version,
    pub file: workspace::File,
}

/// One change of an answer. Paths and contents come from the agent and are not trusted.
#[derive(Debug)]
pub enum Change {
    Create {
        path: String,
        bytes: Vec<u8>,
    },
    /// `based_on` is the version that was opened.
    Edit {
        path: String,
        based_on: Version,
        bytes: Vec<u8>,
    },
    /// Renames or moves a file, with a new content if there is one.
    Move {
        from: String,
        to: String,
        based_on: Version,
        bytes: Option<Vec<u8>>,
    },
}

impl Files {
    /// `data` is the app's own folder. Takes back what a crash left half saved, and removes versions that are
    /// too old.
    pub fn open(data: &Path) -> Result<Self, Problem> {
        let unavailable = |cause: io::Error| {
            eprintln!("{} cannot be used: {cause}", data.display());
            Problem::HistoryUnavailable
        };
        fs::create_dir_all(data).map_err(unavailable)?;
        let lock = File::create(data.join("lock")).map_err(unavailable)?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => Problem::AlreadyRunning,
            TryLockError::Error(cause) => unavailable(cause),
        })?;
        let lock = Lock(lock);
        let history = History::open(data)?;
        let mut files = Self {
            folder: history.folder()?,
            history,
            data: fs::canonicalize(data).map_err(unavailable)?,
            _lock: lock,
        };
        files.settle()?;
        if let Err(problem) = files.history.forget_old() {
            // It only takes up space until the next start.
            eprintln!("old versions could not be removed: {problem:?}");
        }
        Ok(files)
    }

    /// Makes this the folder in which the agent works, now and at the next start.
    pub fn choose(&mut self, folder: &Path) -> Result<(), Problem> {
        let unreadable = |cause| {
            eprintln!("{} cannot be read: {cause}", folder.display());
            Problem::FolderUnreadable
        };
        let folder = fs::canonicalize(folder).map_err(unreadable)?;
        fs::read_dir(&folder).map_err(unreadable)?;
        self.history.set_folder(&folder)?;
        self.folder = Some(folder);
        Ok(())
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The files of the chosen folder, or nothing if none was chosen yet.
    pub fn list(&mut self) -> Result<Option<Folder>, Problem> {
        if self.folder.is_none() {
            return Ok(None);
        }
        self.list_up_to(MAX_LISTED).map(Some)
    }

    fn list_up_to(&mut self, max_entries: usize) -> Result<Folder, Problem> {
        let root = self.root()?;
        let unfinished = self.settle()?;
        let mut found = listing::list(&root, max_entries)?;
        let mut gone = Vec::new();
        for mut document in self.history.documents()? {
            let Some(path) = self.relative(&document.path) else {
                continue;
            };
            let compared = match unfinished.contains(&document.path) {
                true => false,
                false => match self.observe(&mut document, Care::Quick) {
                    Ok(()) => true,
                    Err(problem) => {
                        eprintln!("{path} could not be compared: {problem:?}");
                        found.unreadable = true;
                        false
                    }
                },
            };
            let listed = ListedFile::new(&path, Some(document.id));
            // A folder that cannot be read does not mean that the file is gone.
            let present = disk::exists(&document.path).unwrap_or(true);
            // Another document can have the name of one that is gone.
            let replaced = compared && document.version.is_none();
            if !present || replaced {
                gone.push(listed);
            } else if document.version.is_some()
                && let Some(file) = found
                    .files
                    .iter_mut()
                    .find(|file| file.has_same_path(&listed))
            {
                *file = listed;
            }
        }
        Ok(Folder {
            name: root
                .file_name()
                .unwrap_or(root.as_os_str())
                .display()
                .to_string(),
            found,
            gone,
            last_change: self.history.last_change(&root)?,
        })
    }

    /// Files whose path contains all words, wherever they are in the folder.
    pub fn search(&self, words: &str) -> Result<Found, Problem> {
        listing::search(&self.root()?, words, MAX_SEARCHED)
    }

    /// Reads a file for the workspace.
    pub fn open_file(&mut self, path: &str) -> Result<Opened, Problem> {
        let unfinished = self.settle()?;
        let file = self.existing(path)?;
        let refuse = |cause| self.problem_with(&file, cause);
        if fs::metadata(&file).map_err(refuse)?.len() > MAX_FILE_BYTES {
            return Err(Problem::TooLarge(vec![path.into()]));
        }
        let bytes = fs::read(&file).map_err(refuse)?;
        if !unfinished.contains(&file)
            && let Some(mut document) = self.history.document_at(&file)?
            && let Err(problem) = self.observe(&mut document, Care::Quick)
        {
            // The next listing or saving records it.
            eprintln!("{path} could not be compared: {problem:?}");
        }
        let path = self.relative(&file).ok_or(Problem::NoFolder)?;
        Ok(Opened {
            version: history::version_of(&bytes),
            file: workspace::File {
                name: path.rsplit('/').next().unwrap_or(&path).into(),
                bytes,
            },
            path,
        })
    }

    /// Where a file of the folder is, to open it in its program.
    pub fn locate(&self, path: &str) -> Result<PathBuf, Problem> {
        self.existing(path)
    }

    /// The history of a document, the newest entry first.
    pub fn entries(&self, document: u32) -> Result<Vec<Entry>, Problem> {
        let document = self.document(document)?;
        let mut entries = self.history.entries(document.id)?;
        if document.version.is_some() && disk::exists(&document.path)? {
            // A content that was only kept can be newer than the one in the folder.
            let mut newest = entries.iter_mut();
            let current = newest.find(|entry| entry.version == document.version);
            if let Some(current) = current {
                current.current = true;
            }
        }
        Ok(entries)
    }

    /// Checks a finished answer and stores it. Nothing in the folder changes until it is saved.
    pub fn prepare(&mut self, description: &str, changes: Vec<Change>) -> Result<u32, Problem> {
        let mut plan = Vec::new();
        let (mut from_paths, mut to_paths) = (HashSet::new(), HashSet::new());
        for change in changes {
            let (event, from, to, bytes) = match change {
                Change::Create { path, bytes } => (Event::Created, None, path, Some(bytes)),
                Change::Edit {
                    path,
                    based_on,
                    bytes,
                } => {
                    let from = Some((path.clone(), based_on));
                    (Event::Edited, from, path, Some(bytes))
                }
                Change::Move {
                    from,
                    to,
                    based_on,
                    bytes,
                } => (Event::Moved, Some((from, based_on)), to, bytes),
            };
            let from = match from {
                Some((path, version)) => Some(Place {
                    path: self.existing(&path)?,
                    version,
                }),
                None => None,
            };
            let target = match (&from, event) {
                (Some(from), Event::Edited) => from.path.clone(),
                _ => self.free(&to)?,
            };
            let first_use = to_paths.insert(target.clone())
                && from.iter().all(|from| from_paths.insert(from.path.clone()));
            if !first_use {
                return Err(Problem::NotAllowed(vec![to]));
            }
            let version = match (&from, bytes) {
                (_, Some(bytes)) => self.history.store(&bytes)?,
                (Some(from), None) => from.version.clone(),
                (None, None) => unreachable!("only a move comes without a content"),
            };
            let to = Some(Place {
                path: target,
                version,
            });
            if from != to {
                plan.push(Transition::new(event, None, from, to));
            }
        }
        let root = self.root()?;
        self.history
            .add_answer(&root, AnswerKind::Agent, description, &plan, None)
    }

    /// Puts a waiting answer into the folder: all of its files or none. After a refusal it still waits.
    pub fn save(&mut self, answer: u32) -> Result<(), Problem> {
        self.settle_all()?;
        let answer = self.waiting(answer)?;
        self.apply(answer)
    }

    /// Gives up a waiting answer.
    pub fn discard(&mut self, answer: u32) -> Result<(), Problem> {
        let answer = self.waiting(answer)?;
        self.history.drop_answer(answer.id)
    }

    /// Takes a saved answer back, also if the teacher or the agent has changed its files since then.
    pub fn undo(&mut self, answer: u32) -> Result<(), Problem> {
        self.settle_all()?;
        let root = self.root()?;
        let undone = self.history.answer(answer)?.ok_or(Problem::Unknown)?;
        if undone.folder != root || !self.history.can_be_undone(answer)? {
            return Err(Problem::Unknown);
        }
        let documents = self.history.documents_of(answer)?;
        let mut plan = Vec::new();
        let mut missing = Vec::new();
        for (before, document) in undone.plan.into_iter().zip(documents) {
            let document = self.document(document)?;
            let from = self.record_current(&document)?;
            if from.is_none() && before.from.is_some() {
                missing.extend(self.relative(&document.path));
            } else if from != before.from {
                plan.push(Transition {
                    left_folders: before.made_folders,
                    ..Transition::new(Event::Undone, Some(document.id), from, before.from)
                });
            }
        }
        if !missing.is_empty() {
            return Err(Problem::Missing(missing));
        }
        self.apply_new(AnswerKind::Undo, &plan, Some(answer))
    }

    /// Brings a version back under the current name of its document.
    pub fn restore(&mut self, entry: u32) -> Result<(), Problem> {
        self.settle_all()?;
        let (document, version) = self.history.entry(entry)?.ok_or(Problem::Unknown)?;
        let document = self.document(document)?;
        let to = Place {
            path: document.path.clone(),
            version: version.ok_or(Problem::Unknown)?,
        };
        let from = self.record_current(&document)?;
        if from.as_ref() == Some(&to) {
            return Ok(());
        }
        let restored = Transition::new(Event::Restored, Some(document.id), from, Some(to));
        self.apply_new(AnswerKind::Restore, &[restored], None)
    }

    fn apply_new(
        &mut self,
        kind: AnswerKind,
        plan: &[Transition],
        undoes: Option<u32>,
    ) -> Result<(), Problem> {
        let root = self.root()?;
        let answer = self.history.add_answer(&root, kind, "", plan, undoes)?;
        let answer = self.waiting(answer)?;
        self.apply(answer)
    }

    fn waiting(&self, answer: u32) -> Result<Answer, Problem> {
        let answer = self.history.answer(answer)?.ok_or(Problem::Unknown)?;
        if answer.state != AnswerState::Waiting || answer.folder != self.root()? {
            return Err(Problem::Unknown);
        }
        Ok(answer)
    }

    /// A document of the chosen folder.
    fn document(&self, id: u32) -> Result<Document, Problem> {
        let mut documents = self.history.documents()?.into_iter();
        let document = documents.find(|document| document.id == id);
        document
            .filter(|document| self.relative(&document.path).is_some())
            .ok_or(Problem::Unknown)
    }

    /// Records changes from outside, and returns where the document is now and what it contains. Nothing if it
    /// is gone.
    fn record_current(&mut self, document: &Document) -> Result<Option<Place>, Problem> {
        let mut document = document.clone();
        self.observe(&mut document, Care::Exact)?;
        let present = disk::exists(&document.path)?;
        Ok(document.version.filter(|_| present).map(|version| Place {
            path: document.path,
            version,
        }))
    }

    /// Compares a document with its file and records a change from outside.
    fn observe(&mut self, document: &mut Document, care: Care) -> Result<(), Problem> {
        let metadata = match fs::symlink_metadata(&document.path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let seen = Seen::of(&metadata);
        if care == Care::Quick && document.version.is_some() {
            if seen.is_some() && seen == document.seen {
                return Ok(());
            }
            // The teacher is still working on it.
            if disk::is_open(&document.path)? {
                return Ok(());
            }
        }
        if document.version.is_none() {
            // The app took this document away. Another one can have its name by now.
            let holder = self.history.document_at(&document.path)?;
            if holder.is_some_and(|holder| holder.id != document.id) {
                return Ok(());
            }
        }
        let bytes =
            fs::read(&document.path).map_err(|cause| self.problem_with(&document.path, cause))?;
        let version = history::version_of(&bytes);
        if document.version.as_ref() == Some(&version) {
            self.history.saw(document.id, seen)?;
        } else {
            self.history.store(&bytes)?;
            self.history.changed_outside(document.id, &version, seen)?;
        }
        document.version = Some(version);
        document.seen = seen;
        Ok(())
    }

    fn root(&self) -> Result<PathBuf, Problem> {
        self.folder.clone().ok_or(Problem::NoFolder)
    }

    /// The path below the chosen folder with "/" between its parts, if the file is in it.
    fn relative(&self, path: &Path) -> Option<String> {
        let below = path.strip_prefix(self.folder.as_ref()?).ok()?;
        let parts: Option<Vec<_>> = below.iter().map(|part| part.to_str()).collect();
        parts.map(|parts| parts.join("/"))
    }

    /// The file with this path. Links are resolved first, and must not lead out of the folder.
    fn existing(&self, path: &str) -> Result<PathBuf, Problem> {
        let not_allowed = || Problem::NotAllowed(vec![path.into()]);
        let parts = names::parts(path).ok_or_else(not_allowed)?;
        let mut file = self.root()?;
        file.extend(parts);
        let file = fs::canonicalize(file).map_err(|cause| match cause.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Problem::Missing(vec![path.into()]),
            _ => cause.into(),
        })?;
        let inside = self.relative(&file);
        let visible = inside.is_some_and(|inside| names::parts(&inside).is_some());
        if !visible || file.starts_with(&self.data) || !file.is_file() {
            return Err(not_allowed());
        }
        Ok(file)
    }

    /// The path for a new file. Its folders do not have to exist yet.
    fn free(&self, path: &str) -> Result<PathBuf, Problem> {
        let not_allowed = || Problem::NotAllowed(vec![path.into()]);
        let mut parts = names::parts(path).ok_or_else(not_allowed)?;
        let root = self.root()?;
        let mut folder = root.clone();
        while parts.len() > 1 && disk::exists(&folder.join(parts[0]))? {
            folder = fs::canonicalize(folder.join(parts.remove(0)))?;
        }
        let visible = folder == root
            || (self.relative(&folder)).is_some_and(|inside| names::parts(&inside).is_some());
        let allowed = visible && !folder.starts_with(&self.data) && folder.is_dir();
        if !allowed || !parts.iter().all(|part| names::is_portable(part)) {
            return Err(not_allowed());
        }
        folder.extend(parts);
        Ok(folder)
    }
}

/// How sure the app has to be that a file is still the same.
#[derive(Clone, Copy, PartialEq)]
enum Care {
    /// Reads the file only if its size or time differ, and not while a program has it open.
    Quick,
    Exact,
}
