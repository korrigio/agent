//! The file service: the only part of the app that touches the teacher's folders. Every operation names the class it is
//! for and reaches nothing but the folders of that class. The service lists and opens files,
//! saves all files of an answer together, and keeps the versions for a school year, so that everything can be undone.
//!
//! Whatever lists, opens or changes files first settles what was left unfinished, for example by a crash.

mod classes;
mod copied;
pub(crate) mod disk;
mod history;
mod listing;
mod moved;
mod names;
mod pdfs;
mod save;
mod service;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde::Serialize;
use specta::Type;

use crate::workspace;
use classes::paths;
pub use classes::{Class, ClassKind, Colour, LinkedFolder, SharedWith, teaches};
pub(crate) use copied::{check, convert, is_version, settle};
pub(crate) use disk::{Unread, read_chosen, write_whole};
pub(crate) use history::FORMAT as HISTORY_FORMAT;
use history::{
    Answer, AnswerKind, AnswerState, Document, Edit, Event, History, Place, Seen, Transition,
};
pub use history::{Entry, FileChange, LastChange, Version};
pub(crate) use history::{now, version_of, version_of_file};
pub use listing::{Found, ListedFile};
pub use moved::{MissingFolder, find_missing};
pub(crate) use names::{ADDED, comparable, numbered, portable};
pub use pdfs::{ForeignPdf, NewPdf, SavedPdfs};
use save::{check_folders, missing_folders, problem_with};
pub use service::FileService;

/// Larger files are neither opened, because they would not fit into the closed workspace, nor stored. They can be moved.
/// The unit tests use smaller ones, which do not take long.
pub(crate) const MAX_FILE_BYTES: u64 = if cfg!(test) { 1 } else { 256 } * 1024 * 1024;
/// Files and folders looked at before the list is cut off, for example when somebody chooses a whole drive.
const MAX_LISTED: usize = 5000;
const MAX_SEARCHED: usize = 100_000;

pub struct Files {
    history: History,
    data: PathBuf,
    _lock: Arc<Lock>,
}

/// Held as long as the app runs. A second app would take back what the first is just saving.
pub(crate) struct Lock(File);

/// Locks the app's own folder, which is made if needed.
pub(crate) fn lock(data: &Path) -> Result<Lock, Problem> {
    fs::create_dir_all(data).map_err(|cause| unavailable(data, cause))?;
    let lock = File::create(data.join("lock")).map_err(|cause| unavailable(data, cause))?;
    lock.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => Problem::AlreadyRunning,
        TryLockError::Error(cause) => unavailable(data, cause),
    })?;
    Ok(Lock(lock))
}

fn unavailable(data: &Path, cause: io::Error) -> Problem {
    eprintln!("{} cannot be used:", data.display());
    match Problem::from(cause) {
        Problem::NoSpace => Problem::NoSpace,
        _ => Problem::HistoryUnavailable,
    }
}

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
    /// These files are not in their folder.
    Missing(Vec<String>),
    /// These are not paths of visible files in a folder of the class.
    NotAllowed(Vec<String>),
    TooLarge(Vec<String>),
    /// The drive is full, or it does not take a file of this size.
    NoSpace,
    /// The system refused.
    Failed,
    /// An answer is only partly in the folder and could not be taken back yet. It is tried again.
    Unfinished,
    /// This class, answer, document or version does not exist, or the answer does not wait any more.
    Unknown,
    /// These folders cannot be reached, for example because their drive is not connected.
    FolderUnreadable(Vec<String>),
    /// The class has these folders already, and the new one lies inside them or contains them.
    FolderOverlaps(Vec<String>),
    /// None of the files that the app knows from these folders is in the chosen one.
    OtherFolder(Vec<String>),
    /// The system does not allow a new folder beside these.
    NoFolderBeside(Vec<String>),
    /// The system does not allow the app to make a folder for a class.
    NoNewFolder,
    /// The agent works in this chat, or in one of this class.
    AgentWorks,
    /// The agent can remember no more lines here.
    NotesFull,
    /// The working folder of this chat has no room for what the teacher adds.
    ChatFull,
    /// More files or marked places than one message can have.
    MessageFull,
    /// The dates cannot be read or stored. The chats work without them.
    CalendarUnavailable,
    /// This date was changed or deleted since the window has read it.
    EventChanged,
    /// A date with these days and times cannot exist, or its texts are too long.
    EventInvalid,
    /// This to-do was changed or deleted since the window has read it.
    TodoChanged,
    /// A to-do cannot be like this.
    TodoInvalid,
    /// This lesson was changed or deleted since the window has read it.
    LessonGone,
    /// A lesson with these times cannot exist, or there are too many.
    LessonInvalid,
    /// This plan of a school year was changed or deleted since the window has read it.
    PlanChanged,
    /// A plan of a school year cannot be like this.
    PlanInvalid,
    /// The clipboard of the system cannot be read.
    NoClipboard,
    AlreadyRunning,
    HistoryUnavailable,
    NoProgram,
}

impl From<io::Error> for Problem {
    fn from(cause: io::Error) -> Self {
        eprintln!("a file operation failed: {cause}");
        match cause.kind() {
            // USB sticks often take no file above 4 GB.
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::FileTooLarge => {
                Self::NoSpace
            }
            _ => Self::Failed,
        }
    }
}

impl From<rusqlite::Error> for Problem {
    fn from(cause: rusqlite::Error) -> Self {
        eprintln!("the history failed: {cause}");
        match cause.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DiskFull) => Self::NoSpace,
            _ => Self::HistoryUnavailable,
        }
    }
}

/// The files of a class as the window shows them.
#[derive(Debug, Serialize, Type)]
pub struct Listing {
    #[serde(flatten)]
    class: Class,
    #[serde(flatten)]
    found: Found,
    /// Documents with a history that are not in their folder any more.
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
    /// Takes a copy away. `same_as` has the same content and stays.
    Remove {
        path: String,
        based_on: Version,
        same_as: String,
    },
}

/// What a waiting answer that only moves and removes files does to one of them.
#[derive(Debug)]
pub struct Tidied {
    pub from: String,
    /// Nothing if it is removed as a copy of `same_as`.
    pub to: Option<String>,
    pub same_as: Option<String>,
    /// Folders that do not exist yet, the upper ones first.
    pub new_folders: Vec<String>,
}

/// The files of a class as the system describes them.
#[derive(Debug, Default)]
pub struct Look {
    pub files: Vec<SeenFile>,
    /// Folders of the class of which every file is there. Only in these a file that is not there is gone.
    pub complete: Vec<PathBuf>,
    /// These are the same as in `Found`.
    pub missing: Vec<String>,
    pub truncated: bool,
    pub unreadable: bool,
}

#[derive(Clone, Debug)]
pub struct SeenFile {
    /// As the agent uses it.
    pub path: String,
    /// Where it is, with all links resolved.
    pub place: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// As long as it stays the same, the content does too.
    pub stamp: String,
}

/// Whether a file is where the app expects it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Whereabouts {
    There,
    Missing,
    /// Its folder cannot be reached or does not belong to the class any more, or the system refused.
    Unreachable,
}

impl Files {
    /// `data` is the app's own folder. Takes back what a crash left half saved, and removes versions that are
    /// too old.
    pub fn open(data: &Path) -> Result<Self, Problem> {
        Self::open_locked(data, lock(data)?.into())
    }

    /// For whoever has locked the app's own folder already.
    pub(crate) fn open_locked(data: &Path, lock: Arc<Lock>) -> Result<Self, Problem> {
        let history = History::open(data)?;
        let mut files = Self {
            history,
            data: fs::canonicalize(data).map_err(|cause| unavailable(data, cause))?,
            _lock: lock,
        };
        files.settle()?;
        if let Err(problem) = files.history.forget_old() {
            // It only takes up space until the next start.
            eprintln!("old versions could not be removed: {problem:?}");
        }
        Ok(files)
    }

    pub fn list(&mut self, class: u32) -> Result<Listing, Problem> {
        self.list_up_to(class, MAX_LISTED)
    }

    fn list_up_to(&mut self, class: u32, max_entries: usize) -> Result<Listing, Problem> {
        let class = self.class(class)?;
        let unfinished = self.settle()?;
        let mut found = in_all_folders(&class, |folder| listing::list(folder, max_entries));
        let mut gone = Vec::new();
        for mut document in self.history.documents()? {
            let Some(path) = class.relative(&document.path) else {
                continue;
            };
            // The file is not gone, only its folder cannot be reached.
            let folder = class.folder_of(&document.path);
            if folder.is_some_and(|folder| found.missing.contains(&folder.name)) {
                continue;
            }
            let compared = match unfinished.contains(&document.path) {
                true => false,
                false => match self.observe(&class, &mut document, Care::Quick) {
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
                // A file that was only moved and that the teacher deleted has nothing to bring back.
                let entries = self.history.entries(document.id)?;
                if entries.iter().any(|entry| entry.restorable) {
                    gone.push(listed);
                }
            } else if document.version.is_some()
                && let Some(file) = found
                    .files
                    .iter_mut()
                    .find(|file| file.has_same_path(&listed))
            {
                *file = listed;
            }
        }
        Ok(Listing {
            last_change: self.history.last_change(&class)?,
            class,
            found,
            gone,
        })
    }

    /// Files whose path below a linked folder contains all words.
    pub fn search(&self, class: u32, words: &str) -> Result<Found, Problem> {
        let search = |folder: &Path| listing::search(folder, words, MAX_SEARCHED);
        Ok(in_all_folders(&self.class(class)?, search))
    }

    /// All visible files of the class with what the system says about them, without opening one.
    pub fn look(&self, class: u32) -> Result<Look, Problem> {
        let class = self.class(class)?;
        let mut look = Look::default();
        for folder in &class.folders {
            let list = |()| listing::list(&folder.path, MAX_SEARCHED);
            let Some(found) = folder.check().ok().and_then(list) else {
                look.missing.push(folder.name.clone());
                continue;
            };
            let mut unreadable = found.unreadable;
            for file in found.files {
                let path = file.below(&folder.name).path();
                let place = self.existing(&class, &path).ok();
                let seen = place.and_then(|place| Some((fs::metadata(&place).ok()?, place)));
                match seen {
                    Some((seen, place)) => look.files.push(SeenFile {
                        path,
                        place,
                        size: seen.len(),
                        modified: seen.modified().ok(),
                        stamp: stamp_of(&seen),
                    }),
                    None => unreadable = true,
                }
            }
            if !found.truncated && !unreadable {
                look.complete.push(folder.path.clone());
            }
            look.truncated |= found.truncated;
            look.unreadable |= unreadable;
        }
        Ok(look)
    }

    /// The version of a file of any size, without a copy of it for the workspace.
    pub fn version(&self, class: u32, path: &str) -> Result<Version, Problem> {
        let class = self.class(class)?;
        let file = self.existing(&class, path)?;
        version_of_file(&file).map_err(|cause| problem_with(&class, &file, cause))
    }

    /// Reads a file for the workspace.
    pub fn open_file(&mut self, class: u32, path: &str) -> Result<Opened, Problem> {
        let class = self.class(class)?;
        let unfinished = self.settle()?;
        let file = self.existing(&class, path)?;
        let refuse = |cause| problem_with(&class, &file, cause);
        if fs::metadata(&file).map_err(refuse)?.len() > MAX_FILE_BYTES {
            return Err(Problem::TooLarge(vec![path.into()]));
        }
        let bytes = fs::read(&file).map_err(refuse)?;
        if !unfinished.contains(&file)
            && let Some(mut document) = self.history.document_at(&file)?
            && let Err(problem) = self.observe(&class, &mut document, Care::Quick)
        {
            // The next listing or saving records it.
            eprintln!("{path} could not be compared: {problem:?}");
        }
        let path = class.relative(&file).ok_or(Problem::Failed)?;
        Ok(Opened {
            version: history::version_of(&bytes),
            file: workspace::File {
                name: path.rsplit('/').next().unwrap_or(&path).into(),
                bytes,
            },
            path,
        })
    }

    /// Size and time of a file, and of the PDF beside a document. As long as they stay the same, the contents do too.
    pub fn stamp(&self, class: u32, path: &str) -> Result<String, Problem> {
        let class = self.class(class)?;
        let file = self.existing(&class, path)?;
        let found = fs::metadata(&file).map_err(|cause| problem_with(&class, &file, cause))?;
        let mut stamp = stamp_of(&found);
        // Without one, or when it cannot be looked at, the document is there all the same.
        if let Some(pdf) = pdfs::beside(&file).and_then(|pdf| fs::metadata(pdf).ok()) {
            stamp = format!("{stamp}, {}", stamp_of(&pdf));
        }
        Ok(stamp)
    }

    /// Where a file is, to open it in its program.
    pub fn locate(&self, class: u32, path: &str) -> Result<PathBuf, Problem> {
        self.existing(&self.class(class)?, path)
    }

    /// The path of a file as the app writes it, and with which entry of the history `follow` has to begin later.
    pub fn follow_from_now(&self, class: u32, path: &str) -> Result<(String, u32), Problem> {
        let class = self.class(class)?;
        let file = self.existing(&class, path)?;
        let path = class.relative(&file).ok_or(Problem::Failed)?;
        Ok((path, self.history.newest_entry()?))
    }

    /// Where a file is now that was at this path when this entry was the newest one. The app follows what it has done itself: the
    /// file was moved, that was undone, or it was removed as a copy of another one, which then takes its place.
    pub fn follow(
        &self,
        class: u32,
        path: &str,
        since: u32,
    ) -> Result<(String, Whereabouts), Problem> {
        let class = self.class(class)?;
        let mut path = path.to_owned();
        if let Some((folder, parts)) = class.split(&path) {
            let mut file = folder.path.clone();
            file.extend(parts);
            for Transition {
                event,
                from,
                to,
                same,
                ..
            } in self.history.changes_since(since)?
            {
                if from.is_none_or(|from| from.path != file) {
                    continue;
                }
                if let Some(next) = to.or(same.filter(|_| event == Event::Removed)) {
                    file = next.path;
                }
            }
            path = class.relative(&file).unwrap_or(path);
        }
        let found = match self.existing(&class, &path) {
            Ok(_) => Whereabouts::There,
            Err(Problem::Missing(_)) => Whereabouts::Missing,
            Err(_) => Whereabouts::Unreachable,
        };
        Ok((path, found))
    }

    /// The history of a document, the newest entry first.
    pub fn entries(&self, class: u32, document: u32) -> Result<Vec<Entry>, Problem> {
        let document = self.document(&self.class(class)?, document)?;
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

    /// The newest change of the agent to the content of a file. `version` is what the file contains now: the history can have
    /// seen it earlier for the last time.
    pub fn change_of(
        &self,
        class: u32,
        path: &str,
        version: &str,
    ) -> Result<Option<FileChange>, Problem> {
        let class = self.class(class)?;
        let edits = self.edits(&class, path)?;
        Ok(edits.into_iter().next().map(|edit| FileChange {
            answer: edit.answer,
            description: edit.description,
            at: edit.at,
            renamed_from: match edit.from.path == edit.to.path {
                true => None,
                false => class.relative(&edit.from.path),
            },
            is_outdated: edit.to.version != version,
        }))
    }

    /// The contents of a file before and after a change of the agent, with the names that it had.
    pub fn compared(
        &self,
        class: u32,
        path: &str,
        answer: u32,
    ) -> Result<[workspace::File; 2], Problem> {
        let edits = self.edits(&self.class(class)?, path)?;
        let edit = edits.into_iter().find(|edit| edit.answer == answer);
        let Edit { from, to, .. } = edit.ok_or(Problem::Unknown)?;
        let content = |place: Place| {
            let name = place.path.file_name().unwrap_or_default();
            Ok::<_, Problem>(workspace::File {
                name: name.to_string_lossy().into(),
                bytes: self.history.content(&place.version)?,
            })
        };
        Ok([content(from)?, content(to)?])
    }

    fn edits(&self, class: &Class, path: &str) -> Result<Vec<Edit>, Problem> {
        let file = self.existing(class, path)?;
        match self.history.document_at(&file)? {
            Some(document) => self.history.edits(document.id),
            None => Ok(Vec::new()),
        }
    }

    /// Checks a finished answer and stores it. Nothing in the folders changes until it is saved.
    pub fn prepare(
        &mut self,
        class: u32,
        description: &str,
        changes: Vec<Change>,
    ) -> Result<u32, Problem> {
        let class = self.class(class)?;
        let mut plan = Vec::new();
        let (mut from_paths, mut to_paths) = (HashSet::new(), HashSet::new());
        for change in changes {
            let (event, from, to, bytes) = match change {
                Change::Remove {
                    path,
                    based_on,
                    same_as,
                } => {
                    let removed = self.removal(&class, &path, based_on, &same_as)?;
                    let from = removed.from.iter().map(|from| from.path.clone());
                    if !from.into_iter().all(|from| from_paths.insert(from)) {
                        return Err(Problem::NotAllowed(vec![path]));
                    }
                    plan.push(removed);
                    continue;
                }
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
                    path: self.existing(&class, &path)?,
                    version,
                }),
                None => None,
            };
            let target = match (&from, event) {
                (Some(from), Event::Edited) => from.path.clone(),
                _ => self.free(&class, &to)?,
            };
            let old = from.as_ref().map(|from| from.path.as_path());
            if event != Event::Edited && disk::is_taken(&target, old)? {
                return Err(Problem::NameTaken(vec![to]));
            }
            if let (Some(from), None) = (&from, &bytes)
                && class.folder_of(&from.path) != class.folder_of(&target)
            {
                self.check_size(&class, &from.path)?;
            }
            // Two files that exist are never the same one. New names have to differ everywhere.
            let name = target.to_string_lossy();
            let name = match event {
                Event::Edited => name.into_owned(),
                _ => names::comparable(&name),
            };
            let first_use = to_paths.insert(name)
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
                plan.push(Transition {
                    left_folders: folders_above(&class, from.as_ref()),
                    ..Transition::new(event, None, from, to)
                });
            }
        }
        for transition in &plan {
            // A new file can have the name of a folder that another one needs, and the last copy has to stay.
            let above = transition.new_path().into_iter().flat_map(Path::ancestors);
            let mut folders = above.skip(1);
            let is_folder = folders
                .any(|folder| to_paths.contains(&names::comparable(&folder.to_string_lossy())));
            let stays = |same: &Place| {
                let mut removed = plan.iter().filter(|one| one.to.is_none());
                !removed.any(|one| one.from.as_ref() == Some(same))
            };
            if is_folder || !transition.same.iter().all(stays) {
                let paths = paths(std::slice::from_ref(transition));
                let paths = paths.filter_map(|path| class.relative(path)).collect();
                return Err(Problem::NotAllowed(paths));
            }
        }
        self.add_answer(&class, AnswerKind::Agent, description, plan, None)
    }

    fn removal(
        &self,
        class: &Class,
        path: &str,
        version: Version,
        same_as: &str,
    ) -> Result<Transition, Problem> {
        let place = |path: &str| {
            Ok::<_, Problem>(Place {
                path: self.existing(class, path)?,
                version: version.clone(),
            })
        };
        let (from, same) = (place(path)?, place(same_as)?);
        self.check_size(class, &from.path)?;
        Ok(Transition {
            left_folders: folders_above(class, Some(&from)),
            same: Some(same),
            ..Transition::new(Event::Removed, None, Some(from), None)
        })
    }

    /// Refuses a file whose content would have to be stored and is too large for it.
    fn check_size(&self, class: &Class, file: &Path) -> Result<(), Problem> {
        let found = fs::metadata(file).map_err(|cause| problem_with(class, file, cause))?;
        match found.len() > MAX_FILE_BYTES {
            true => Err(Problem::TooLarge(
                class.relative(file).into_iter().collect(),
            )),
            false => Ok(()),
        }
    }

    /// What a waiting answer will do that moves and removes files.
    pub fn waiting_changes(&self, class: u32, answer: u32) -> Result<Vec<Tidied>, Problem> {
        let class = self.class(class)?;
        let path = |place: &Place| class.relative(&place.path);
        let mut changes = Vec::new();
        for one in self.waiting(&class, answer)?.plan {
            let new_folders = missing_folders(one.new_path())?;
            changes.push(Tidied {
                from: one.from.as_ref().and_then(path).ok_or(Problem::Failed)?,
                to: one.to.as_ref().and_then(path),
                same_as: one.same.as_ref().and_then(path),
                new_folders: (new_folders.iter())
                    .filter_map(|folder| class.relative(folder))
                    .collect(),
            });
        }
        Ok(changes)
    }

    /// Saves a waiting answer. That it is saved already is no problem, unless the teacher has taken it back since.
    pub fn save_once(&mut self, class: u32, answer: u32) -> Result<(), Problem> {
        match self.save(class, answer) {
            Err(Problem::Unknown) if self.history.can_be_undone(answer)? => Ok(()),
            saved => saved,
        }
    }

    /// Puts a waiting answer into the folders: all of its files or none. After a refusal it still waits.
    pub fn save(&mut self, class: u32, answer: u32) -> Result<(), Problem> {
        let class = self.class(class)?;
        self.settle_class(&class)?;
        let answer = self.waiting(&class, answer)?;
        self.apply(&class, answer)
    }

    /// Gives up a waiting answer.
    pub fn discard(&mut self, class: u32, answer: u32) -> Result<(), Problem> {
        let answer = self.waiting(&self.class(class)?, answer)?;
        self.history.drop_answer(answer.id)
    }

    /// Takes a saved answer back, also if the teacher or the agent has changed its files since then.
    pub fn undo(&mut self, class: u32, answer: u32) -> Result<(), Problem> {
        let class = self.class(class)?;
        self.settle_class(&class)?;
        let undone = self.history.answer(answer)?.ok_or(Problem::Unknown)?;
        if !class.contains(&undone.plan) || !self.history.can_be_undone(answer)? {
            return Err(Problem::Unknown);
        }
        check_folders(&class, paths(&undone.plan))?;
        let documents = self.history.documents_of(answer)?;
        let mut plan = Vec::new();
        let mut missing = Vec::new();
        // Files that were only moved, and that the teacher has deleted or renamed since then. There is nothing to take back,
        // and they must not be in the way of all others.
        let mut left_out = Vec::new();
        for (before, document) in undone.plan.into_iter().zip(documents) {
            let document = self.document(&class, document)?;
            let was_moved = before.only_moves();
            // A removed file is not compared: what has its name now is another one.
            let from = match before.to {
                Some(_) => self.record_current(&class, &document)?,
                None => None,
            };
            let to = match (&from, before.from) {
                // What the teacher changed after the move goes back with it.
                (Some(now), Some(old)) if was_moved => Some(Place {
                    version: now.version.clone(),
                    ..old
                }),
                (_, old) => old,
            };
            if from.is_none() && to.is_some() && before.to.is_some() {
                let list = if was_moved {
                    &mut left_out
                } else {
                    &mut missing
                };
                list.extend(class.relative(&document.path));
            } else if from != to {
                plan.push(Transition {
                    left_folders: before.made_folders,
                    ..Transition::new(Event::Undone, Some(document.id), from, to)
                });
            }
        }
        if plan.is_empty() {
            missing.append(&mut left_out);
        }
        if !missing.is_empty() {
            return Err(Problem::Missing(missing));
        }
        self.apply_new(&class, AnswerKind::Undo, plan, Some(answer))
    }

    /// Brings a version back under the current name of its document.
    pub fn restore(&mut self, class: u32, entry: u32) -> Result<(), Problem> {
        let class = self.class(class)?;
        self.settle_class(&class)?;
        let (document, version) = self.history.entry(entry)?.ok_or(Problem::Unknown)?;
        let document = self.document(&class, document)?;
        let version = version.ok_or(Problem::Unknown)?;
        let to = Place {
            path: document.path.clone(),
            version,
        };
        let from = self.record_current(&class, &document)?;
        if from.as_ref() == Some(&to) {
            return Ok(());
        }
        if !self.history.has_content(&to.version)? {
            return Err(Problem::Unknown);
        }
        let restored = Transition::new(Event::Restored, Some(document.id), from, Some(to));
        self.apply_new(&class, AnswerKind::Restore, vec![restored], None)
    }

    fn apply_new(
        &mut self,
        class: &Class,
        kind: AnswerKind,
        plan: Vec<Transition>,
        undoes: Option<u32>,
    ) -> Result<(), Problem> {
        let answer = self.add_answer(class, kind, "", plan, undoes)?;
        let answer = self.waiting(class, answer)?;
        self.apply(class, answer)
    }

    fn add_answer(
        &self,
        class: &Class,
        kind: AnswerKind,
        description: &str,
        mut plan: Vec<Transition>,
        undoes: Option<u32>,
    ) -> Result<u32, Problem> {
        for Transition {
            from, to, copied, ..
        } in &mut plan
        {
            if let (Some(from), Some(to)) = (from, to) {
                *copied = class.folder_of(&from.path) != class.folder_of(&to.path);
            }
        }
        let folders = class.touched(paths(&plan)).into_iter();
        let folders: Vec<_> = folders.map(|folder| folder.path.as_path()).collect();
        self.history
            .add_answer(&folders, kind, description, &plan, undoes)
    }

    fn waiting(&self, class: &Class, answer: u32) -> Result<Answer, Problem> {
        let mut answer = self.history.answer(answer)?.ok_or(Problem::Unknown)?;
        if answer.state != AnswerState::Waiting || !class.contains(&answer.plan) {
            return Err(Problem::Unknown);
        }
        for one in &mut answer.plan {
            // Only the folders of the class are ever tidied up, whatever else is stored.
            one.left_folders
                .retain(|folder| class.contains_folder(folder));
        }
        Ok(answer)
    }

    /// A document in a folder of the class.
    fn document(&self, class: &Class, id: u32) -> Result<Document, Problem> {
        let mut documents = self.history.documents()?.into_iter();
        let document = documents.find(|document| document.id == id);
        document
            .filter(|document| class.relative(&document.path).is_some())
            .ok_or(Problem::Unknown)
    }

    /// Records changes from outside, and returns where the document is now and what it contains. Nothing if it
    /// is gone.
    fn record_current(
        &mut self,
        class: &Class,
        document: &Document,
    ) -> Result<Option<Place>, Problem> {
        check_folders(class, [document.path.as_path()].into_iter())?;
        let mut document = document.clone();
        self.observe(class, &mut document, Care::Exact)?;
        let present = disk::exists(&document.path)?;
        Ok(document.version.filter(|_| present).map(|version| Place {
            path: document.path,
            version,
        }))
    }

    /// Compares a document with its file and records a change from outside.
    fn observe(
        &mut self,
        class: &Class,
        document: &mut Document,
        care: Care,
    ) -> Result<(), Problem> {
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
        let failed = |cause| problem_with(class, &document.path, cause);
        let mut version = version_of_file(&document.path).map_err(failed)?;
        if document.version.as_ref() == Some(&version) {
            self.history.saw(document.id, seen)?;
        } else {
            // A larger one can only have been moved before, and its old content is not stored either.
            if metadata.len() <= MAX_FILE_BYTES {
                let bytes = fs::read(&document.path).map_err(failed)?;
                version = self.history.store(&bytes)?;
            }
            self.history.changed_outside(document.id, &version, seen)?;
        }
        document.version = Some(version);
        document.seen = seen;
        Ok(())
    }

    /// The file with this path. Links are resolved first, and must not lead out of the folders.
    fn existing(&self, class: &Class, path: &str) -> Result<PathBuf, Problem> {
        let not_allowed = || Problem::NotAllowed(vec![path.into()]);
        let (folder, parts) = class.split(path).ok_or_else(not_allowed)?;
        folder.check()?;
        let mut file = folder.path.clone();
        file.extend(parts);
        let file = fs::canonicalize(file).map_err(|cause| match cause.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Problem::Missing(vec![path.into()]),
            _ => cause.into(),
        })?;
        if !self.is_visible(class, &file) || !file.is_file() {
            return Err(not_allowed());
        }
        Ok(file)
    }

    /// The path for a new file. Its folders do not have to exist yet, except the linked one.
    fn free(&self, class: &Class, path: &str) -> Result<PathBuf, Problem> {
        let not_allowed = || Problem::NotAllowed(vec![path.into()]);
        let (folder, mut parts) = class.split(path).ok_or_else(not_allowed)?;
        folder.check()?;
        let mut folder = folder.path.clone();
        while parts.len() > 1 && disk::exists(&folder.join(parts[0]))? {
            folder = fs::canonicalize(folder.join(parts.remove(0)))?;
        }
        let allowed = self.is_visible(class, &folder) && folder.is_dir();
        if !allowed || !parts.iter().all(|part| names::is_portable(part)) {
            return Err(not_allowed());
        }
        folder.extend(parts);
        Ok(folder)
    }

    /// Whether the agent may see this path, in which all links are resolved.
    fn is_visible(&self, class: &Class, path: &Path) -> bool {
        let inside = class.relative(path);
        inside.is_some_and(|inside| names::parts(&inside).is_some())
            && !path.starts_with(&self.data)
    }
}

/// The folders above a file below its linked one, the upper ones first. They go with it when nothing else is in them.
fn folders_above(class: &Class, file: Option<&Place>) -> Vec<PathBuf> {
    let Some(file) = file else {
        return Vec::new();
    };
    let above = file.path.ancestors().skip(1);
    let above = above.take_while(|folder| class.contains_folder(folder));
    let mut above: Vec<PathBuf> = above.map(Path::to_owned).collect();
    above.reverse();
    above
}

/// Size and time of a file. Some drives have no usable times. Then only the size tells.
fn stamp_of(found: &fs::Metadata) -> String {
    let seen = Seen::of(found).map(|seen| seen.to_string());
    seen.unwrap_or_else(|| found.len().to_string())
}

/// What is found in the folders of a class. One that cannot be reached does not hide the others.
fn in_all_folders(class: &Class, find: impl Fn(&Path) -> Option<Found>) -> Found {
    let mut all = Found::default();
    for folder in &class.folders {
        let found = folder.check().ok().and_then(|()| find(&folder.path));
        let Some(found) = found else {
            all.missing.push(folder.name.clone());
            continue;
        };
        let files = found.files.into_iter();
        all.files.extend(files.map(|file| file.below(&folder.name)));
        all.truncated |= found.truncated;
        all.unreadable |= found.unreadable;
    }
    all
}

/// How sure the app has to be that a file is still the same.
#[derive(Clone, Copy, PartialEq)]
enum Care {
    /// Reads the file only if its size or time differ, and not while a program has it open.
    Quick,
    Exact,
}
