//! Everything that the app knows in one file, and the way back from it, also on another computer.
//!
//! A backup has the classes and the history of the files, the chats with their working folders and the memory, the dates and
//! the settings. It has nothing else, above all no access to the AI accounts: what is not named here is not in it. The
//! teacher's own files are not in it either and are never changed by a restore.
//!
//! A restore makes the new state ready beside the present one. The two change places when the app starts, see `exchange.rs`.

mod archive;
mod exchange;
mod prepare;
#[cfg(test)]
mod tests;

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;
use serde::Serialize;
use specta::Type;
use tokio::sync::Mutex;

use crate::agent::Agent;
use crate::files::{Class, FileService, Files, Problem, disk, now};
use crate::settings::SettingsFile;
pub use exchange::Start;
pub(crate) use exchange::is_marked;

const HISTORY: &str = "history.db";
const VERSIONS: &str = "versions";
const CHATS: &str = "chats.db";
const WORK: &str = "work";
const CALENDAR: &str = "calendar.db";
const SETTINGS: &str = "settings.json";
/// All parts of the state of the app, in its own folder.
const PLACES: [&str; 6] = [HISTORY, VERSIONS, CHATS, WORK, CALENDAR, SETTINGS];

/// In the app's own folder, as long as a backup is made: the copies.
const COPY: &str = "backup";
/// In the app's own folder, until a restore is finished or given up.
const RESTORE: &str = "restore";
/// In it, the state that will take the place of the present one.
const NEW: &str = "new";
/// In it, the databases as they were in the file.
const GIVEN: &str = "given";

/// The ending of a backup. It is a ZIP, but nobody shall unpack it with a click.
pub const ENDING: &str = "korrigio";
/// Behind the name of a file that is not complete and checked yet.
const UNFINISHED: &str = "unfertig";

/// Why there is no backup, or why it cannot be restored. The present state is then as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "detail")]
pub enum BackupProblem {
    /// The drive is full, or it does not take a file of this size.
    NoSpace,
    /// The chosen place is in a folder of this class, where the agent and others can read it. Without a class it is in the
    /// app's own folder.
    BadPlace(Option<String>),
    /// This file is no backup of this app.
    Foreign,
    /// It is a backup, but not a complete and unchanged one.
    Damaged,
    /// A newer version of the app has made it.
    Newer,
    App(Problem),
}

impl From<Problem> for BackupProblem {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::NoSpace => Self::NoSpace,
            problem => Self::App(problem),
        }
    }
}

impl From<io::Error> for BackupProblem {
    fn from(error: io::Error) -> Self {
        Problem::from(error).into()
    }
}

impl From<rusqlite::Error> for BackupProblem {
    fn from(error: rusqlite::Error) -> Self {
        Problem::from(error).into()
    }
}

/// In megabytes, because the window has no larger whole numbers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupSize {
    whole: u32,
    without_versions: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SavedBackup {
    /// Where it is.
    pub location: String,
    pub megabytes: u32,
    /// So many contents were missing or damaged before, and are not in it.
    pub left_out: u32,
}

/// How much there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Type)]
pub struct Amount {
    pub classes: u32,
    pub chats: u32,
    pub events: u32,
}

impl Amount {
    fn new(classes: usize, chats: usize, events: usize) -> Self {
        let [classes, chats, events] =
            [classes, chats, events].map(|count| count.try_into().unwrap_or(u32::MAX));
        Self {
            classes,
            chats,
            events,
        }
    }
}

/// A checked backup that waits for the teacher to agree.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FoundBackup {
    /// Seconds since 1970.
    pub made: u32,
    pub holds: Amount,
    pub folders: Vec<FoundFolder>,
    /// What the app has now and will not have any more. Nothing if it cannot be read.
    pub replaces: Option<Amount>,
}

/// A folder to which the agent will have access.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FoundFolder {
    pub class_name: String,
    pub location: String,
    /// It is on this computer. Otherwise the teacher chooses it afterwards.
    pub is_there: bool,
}

/// How a restore ended at this start of the app.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "made")]
pub enum RestoreEnd {
    /// With the state of a backup from this time, in seconds since 1970.
    Restored(u32),
    AsBefore,
}

/// Copies a store completely, without anything that was deleted in it. Nobody else may use it meanwhile.
pub(crate) fn copy_database(database: &Connection, to: &Path) -> Result<(), BackupProblem> {
    disk::room()?;
    let to = to.to_str().ok_or(Problem::Failed)?;
    database.execute("VACUUM INTO ?", [to])?;
    Ok(())
}

fn empty(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Has to run before anything in the app's folder is opened.
pub fn start(data: &Path, patience: std::time::Duration) -> Start {
    exchange::start(data, patience, |data, lock| {
        prepare::open(data, lock).map(drop)
    })
}

/// The copies for a backup, all from the same moment.
struct Copied {
    /// Each part with its name in the backup and its place now.
    parts: Vec<(String, PathBuf)>,
    size: u64,
}

/// Copies all stores. The caller has the file service, so nothing can change in the classes and folders. The chats and the
/// calendar are only held as long as they are copied, and go on afterwards.
fn copy(
    files: &mut Files,
    agent: &Agent,
    data: &Path,
    with_versions: bool,
) -> Result<Copied, BackupProblem> {
    let folder = data.join(COPY);
    empty(&folder)?;
    fs::create_dir_all(&folder)?;
    let versions = files.copy_to(&folder.join(HISTORY), with_versions)?;
    let contents = agent.copy_stores(&folder)?;
    let settings = SettingsFile::new(data).read()?;
    SettingsFile::new(&folder).write(&settings)?;
    let stores = [HISTORY, CHATS, CALENDAR, SETTINGS].map(String::from);
    let copies = stores.into_iter().chain(contents);
    let mut parts: Vec<_> = copies
        .map(|name| (name.clone(), folder.join(name)))
        .collect();
    // Nothing deletes one of these as long as the app runs.
    parts.extend(versions.into_iter().map(|version| {
        let name = format!("{VERSIONS}/{version}");
        (name.clone(), data.join(name))
    }));
    let sizes = parts
        .iter()
        .filter_map(|(_, place)| fs::metadata(place).ok());
    let size = sizes.map(|file| file.len()).sum();
    Ok(Copied { parts, size })
}

/// Writes the file beside its place and gives it its name only when everything in it was read again.
fn write(
    target: &Path,
    copied: &Copied,
    tell: &mut dyn FnMut(u32),
) -> Result<SavedBackup, BackupProblem> {
    let mut unfinished = target.as_os_str().to_owned();
    unfinished.push(format!(".{UNFINISHED}"));
    let unfinished = PathBuf::from(unfinished);
    let mut done = 0;
    let mut tell = |piece| {
        done += piece;
        tell(percent(done, 2 * copied.size));
    };
    let written =
        archive::write(&unfinished, &copied.parts, now(), &mut tell).and_then(|left_out| {
            disk::point();
            archive::Archive::open(&unfinished)?.check(&mut tell)?;
            let size = fs::metadata(&unfinished)?.len();
            disk::replace(&unfinished, target)?;
            Ok(SavedBackup {
                location: dunce::simplified(target).display().to_string(),
                megabytes: megabytes(size),
                left_out,
            })
        });
    if written.is_err()
        && let Err(error) = fs::remove_file(&unfinished)
        && error.kind() != ErrorKind::NotFound
    {
        // Its name says what it is.
        eprintln!("the unfinished backup could not be deleted: {error}");
    }
    written
}

fn percent(done: u64, all: u64) -> u32 {
    let percent = done.saturating_mul(100) / all.max(1);
    percent.min(100) as u32
}

/// As the systems and sellers of USB sticks count, rounded up so that a small file is not called empty.
fn megabytes(bytes: u64) -> u32 {
    bytes.div_ceil(1_000_000).try_into().unwrap_or(u32::MAX)
}

/// The place that the teacher has chosen, with the right ending. A file that they did not see in the dialog is not replaced.
fn place(chosen: &Path, classes: &[Class], data: &Path) -> Result<PathBuf, BackupProblem> {
    let name = chosen
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(Problem::Failed)?;
    let folder = fs::canonicalize(chosen.parent().ok_or(Problem::Failed)?)?;
    if folder.starts_with(fs::canonicalize(data)?) {
        return Err(BackupProblem::BadPlace(None));
    }
    let class = classes
        .iter()
        .find(|class| class.folder_of(&folder).is_some());
    if let Some(class) = class {
        return Err(BackupProblem::BadPlace(Some(class.name.clone())));
    }
    if name.to_lowercase().ends_with(&format!(".{ENDING}")) {
        return Ok(folder.join(name));
    }
    let numbered = (2..).map(|number| format!("{name} ({number}).{ENDING}"));
    let names = std::iter::once(format!("{name}.{ENDING}")).chain(numbered);
    let mut places = names.map(|name| folder.join(name));
    Ok(places
        .find(|place| !place.exists())
        .expect("there is always a next number"))
}

/// Backups for the window, one thing after the other.
pub struct Backups {
    data: PathBuf,
    files: Arc<FileService>,
    agent: Arc<Agent>,
    /// The time of the backup that is ready to be restored.
    prepared: Mutex<Option<u32>>,
    /// How the last restore ended, if it was at this start.
    pub end: Option<RestoreEnd>,
}

impl Backups {
    /// `data` is the app's own folder.
    pub fn new(data: PathBuf, files: Arc<FileService>, agent: Arc<Agent>, start: Start) -> Self {
        let end = match start {
            Start::Restored(made) => Some(RestoreEnd::Restored(made)),
            Start::AsBefore => Some(RestoreEnd::AsBefore),
            Start::Normal | Start::Stuck => None,
        };
        Self {
            data,
            files,
            agent,
            prepared: Mutex::default(),
            end,
        }
    }

    /// How large a backup would be at most.
    pub async fn size(&self) -> Result<BackupSize, BackupProblem> {
        let (all, needed) = self.files.with(|files| files.content_sizes()).await?;
        let data = self.data.clone();
        let rest = blocking(move || {
            let stores = [HISTORY, CHATS, CALENDAR, SETTINGS].map(|name| data.join(name));
            let stores = stores.iter().filter_map(|store| fs::metadata(store).ok());
            Ok(stores.map(|store| store.len()).sum::<u64>() + size_of_all(&data.join(WORK))?)
        });
        let rest = rest.await?;
        Ok(BackupSize {
            whole: megabytes(rest + all),
            without_versions: megabytes(rest + needed),
        })
    }

    /// Writes a backup and checks it. `tell` gets how much is done, in percent.
    pub async fn save(
        &self,
        chosen: PathBuf,
        with_versions: bool,
        tell: impl Fn(u32) + Send + 'static,
    ) -> Result<SavedBackup, BackupProblem> {
        let _alone = self.prepared.lock().await;
        // Opens the stores. One that cannot be opened is noticed when it is copied.
        let classes = self.agent.classes().await?;
        let data = self.data.clone();
        let target = blocking(move || place(&chosen, &classes, &data)).await?;
        let (agent, data) = (self.agent.clone(), self.data.clone());
        let copied = self
            .files
            .with(move |files| Ok(copy(files, &agent, &data, with_versions)));
        let copied = copied.await?;
        let saved = match copied {
            Ok(copied) => blocking(move || write(&target, &copied, &mut |done| tell(done))).await,
            Err(problem) => Err(problem),
        };
        let folder = self.data.join(COPY);
        if let Err(problem) = blocking(move || Ok(empty(&folder)?)).await {
            eprintln!("the copies for the backup are still there: {problem:?}");
        }
        saved
    }

    /// Checks a backup and makes its state ready. Nothing else changes until `restore`.
    pub async fn open(
        &self,
        file: PathBuf,
        tell: impl Fn(u32) + Send + 'static,
    ) -> Result<FoundBackup, BackupProblem> {
        let mut prepared = self.prepared.lock().await;
        *prepared = None;
        // Not while another window has the folder. Without a usable history a backup is of all the more help.
        let _ = self.has_history().await?;
        let replaces = self.amount().await;
        let data = self.data.clone();
        let found = blocking(move || {
            let mut tell = |read, all| tell(percent(read, all));
            let found = prepare::prepare(&data, &file, &mut tell)?;
            let folders = found.classes.iter().flat_map(|class| {
                let folders = class.folders.iter();
                folders.map(|folder| FoundFolder {
                    class_name: class.name.clone(),
                    location: folder.location(),
                    is_there: folder.check().is_ok(),
                })
            });
            let folders = folders.collect();
            Ok(FoundBackup {
                made: found.made,
                holds: found.holds,
                folders,
                replaces,
            })
        });
        let found = found.await?;
        *prepared = Some(found.made);
        Ok(found)
    }

    /// Whether the history can be used. A restore helps when it cannot, but not while another window has it.
    async fn has_history(&self) -> Result<bool, BackupProblem> {
        match self.files.with(|_| Ok(())).await {
            Ok(()) => Ok(true),
            Err(Problem::HistoryUnavailable) => Ok(false),
            Err(problem) => Err(problem.into()),
        }
    }

    async fn amount(&self) -> Option<Amount> {
        let classes = self.agent.classes().await.ok()?;
        let (chats, events) = self.agent.count().ok()?;
        Some(Amount::new(classes.len(), chats, events))
    }

    /// The teacher does not want the prepared state.
    pub async fn give_up(&self) -> Result<(), BackupProblem> {
        let mut prepared = self.prepared.lock().await;
        if prepared.take().is_none() {
            return Ok(());
        }
        let folder = self.data.join(RESTORE);
        blocking(move || Ok(empty(&folder)?)).await
    }

    /// The prepared state takes the place of the present one. `restart` ends the app, and until then nothing is saved any more.
    pub async fn restore(
        &self,
        restart: impl FnOnce() + Send + 'static,
    ) -> Result<(), BackupProblem> {
        let prepared = self.prepared.lock().await;
        let made = prepared.ok_or(Problem::Unknown)?;
        self.agent.check_all_idle()?;
        let (agent, data) = (self.agent.clone(), self.data.clone());
        let begin = move || {
            exchange::mark(&data, made)?;
            restart();
            Ok(())
        };
        if !self.has_history().await? {
            // Then nobody can save anything either.
            return blocking(begin).await;
        }
        let begun = self.files.with(move |files| {
            files.check_settled()?;
            // One can have begun while this waited for the files.
            agent.check_all_idle()?;
            Ok(begin())
        });
        begun.await?
    }
}

/// A folder that is not there is empty.
fn size_of_all(folder: &Path) -> Result<u64, BackupProblem> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        entries => entries?,
    };
    let mut size = 0;
    for entry in entries {
        let entry = entry?;
        size += match entry.metadata() {
            Ok(found) if found.is_dir() => size_of_all(&entry.path())?,
            Ok(found) => found.len(),
            // A chat has just deleted it.
            Err(error) if error.kind() == ErrorKind::NotFound => 0,
            Err(error) => return Err(error.into()),
        };
    }
    Ok(size)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, BackupProblem> + Send + 'static,
) -> Result<T, BackupProblem> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        eprintln!("a backup was interrupted: {error}");
        Problem::Failed
    })?
}
