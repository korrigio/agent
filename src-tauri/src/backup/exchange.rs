//! Puts a prepared state in the place of the present one, at the start of the app and before anything is open. Every step is
//! a renaming, and what has to be done next can always be seen on the disk. So the app can end at any point: the next start
//! goes on, forward or back, and never opens half of each.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{COPY, NEW, PLACES, RESTORE};
use crate::files::{self, Lock, Problem, disk};

/// What was there before, until the restored state has been opened.
const OLD: &str = "old";
/// Marks a prepared state that the teacher wants to have. It contains the time of the backup.
const FORWARD: &str = "ready";
/// The same file on the way back.
const BACK: &str = "back";

/// Files that SQLite can leave beside a database after a crash. Beside another database they would destroy it.
const BESIDE: [&str; 3] = ["-journal", "-wal", "-shm"];

/// Between two tries.
const PAUSE: Duration = Duration::from_millis(100);

/// How the app starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    Normal,
    /// With the state of a backup from this time.
    Restored(u32),
    /// The state of the backup could not be opened, and everything is as it was before.
    AsBefore,
    /// Neither the one state nor the other is complete at the moment. Nothing may be opened.
    Stuck,
}

/// The prepared state shall take the place of the present one at the next start.
pub(super) fn mark(data: &Path, made: u32) -> io::Result<()> {
    disk::point();
    files::write_whole(
        &data.join(RESTORE).join(FORWARD),
        made.to_string().as_bytes(),
    )
}

/// Whether the next start will exchange the states. Until then a second window must not open the present one.
pub(crate) fn is_marked(data: &Path) -> bool {
    [FORWARD, BACK]
        .iter()
        .any(|marker| data.join(RESTORE).join(marker).exists())
}

/// Has to run before anything in the app's folder is opened. `opens` tries whether all stores can be used, with this lock.
/// `patience` is for an earlier run of the app that is still ending, and for files that another program has open.
pub fn start(
    data: &Path,
    patience: Duration,
    opens: impl FnOnce(&Path, Arc<Lock>) -> Result<(), Problem>,
) -> Start {
    let folder = data.join(RESTORE);
    if !folder.exists() && !data.join(COPY).exists() {
        return Start::Normal;
    }
    let wait = if is_marked(data) {
        patience
    } else {
        Duration::ZERO
    };
    // As soon as the lock is free, the earlier run is gone. If it stays, the app is open in another window, which says so.
    let Ok(lock) = patiently(wait, || files::lock(data)) else {
        return Start::Normal;
    };
    let lock = Arc::new(lock);
    let exchange = Exchange {
        data,
        folder: &folder,
        patience,
    };
    // Only now: the earlier run can have gone on until here.
    if !is_marked(data) {
        remove_leftovers(data);
        return Start::Normal;
    }
    if !folder.join(BACK).exists() {
        let opened = exchange.forward().map_err(Problem::from);
        match opened.and_then(|()| opens(data, lock.clone())) {
            Ok(()) => {
                let marker = folder.join(FORWARD);
                let made = fs::read_to_string(&marker).ok();
                let made = made.and_then(|made| made.parse().ok()).unwrap_or_default();
                // With the marker, a later start would take the old state for one that can still come back.
                if let Err(error) = patiently(patience, || disk::remove(&marker)) {
                    eprintln!("the restore could not be finished: {error}");
                    return Start::Stuck;
                }
                remove_leftovers(data);
                return Start::Restored(made);
            }
            Err(problem) => eprintln!("the restored state cannot be used: {problem:?}"),
        }
    }
    match exchange.back() {
        Ok(()) => {
            remove_leftovers(data);
            Start::AsBefore
        }
        Err(error) => {
            eprintln!("the state before the restore is not back yet: {error}");
            Start::Stuck
        }
    }
}

/// What a backup or a restore has left behind that was not finished. It is emptied only with the lock.
fn remove_leftovers(data: &Path) {
    for folder in [RESTORE, COPY] {
        if let Err(error) = super::empty(&data.join(folder)) {
            // It only takes up space until the next start.
            eprintln!("{folder} could not be removed: {error}");
        }
    }
}

struct Exchange<'a> {
    data: &'a Path,
    folder: &'a Path,
    patience: Duration,
}

impl Exchange<'_> {
    /// A name is done as soon as its prepared part is gone from the folder `new`.
    fn forward(&self) -> io::Result<()> {
        let (new, old) = (self.folder.join(NEW), self.folder.join(OLD));
        fs::create_dir_all(&old)?;
        for name in PLACES {
            if !disk::exists(&new.join(name))? {
                continue;
            }
            self.go(name, self.data, &old)?;
            // Nothing lies beside a prepared database, see `prepare`.
            let (from, to) = (new.join(name), self.data.join(name));
            patiently(self.patience, || disk::move_new(&from, &to))?;
        }
        Ok(())
    }

    fn back(&self) -> io::Result<()> {
        let (new, old) = (self.folder.join(NEW), self.folder.join(OLD));
        let marker = self.folder.join(BACK);
        if !disk::exists(&marker)? {
            patiently(self.patience, || {
                disk::move_new(&self.folder.join(FORWARD), &marker)
            })?;
        }
        for name in PLACES {
            // What is there now is the restored part only if that is not in its folder.
            if !disk::exists(&new.join(name))? {
                self.go(name, self.data, &new)?;
            }
            // Also when the way forward or back ended between these two.
            self.go(name, &old, self.data)?;
        }
        if disk::exists(&old)? {
            // Fails if anything is left in it.
            fs::remove_dir(&old)?;
        }
        patiently(self.patience, || disk::remove(&marker))
    }

    /// Brings one part to another folder, if it is there. What lies beside a database goes first: as long as the database is
    /// in its old place, the next start does the rest, and it never lies beside another one.
    fn go(&self, name: &str, from: &Path, to: &Path) -> io::Result<()> {
        let beside = BESIDE.map(|ending| format!("{name}{ending}"));
        for name in beside.iter().map(String::as_str).chain([name]) {
            let (from, to) = (from.join(name), to.join(name));
            if disk::exists(&from)? {
                patiently(self.patience, || disk::move_new(&from, &to))?;
            }
        }
        Ok(())
    }
}

/// Tries again for a while. On Windows, other programs have a file open for a moment, for example to look for viruses.
fn patiently<T, E>(patience: Duration, action: impl Fn() -> Result<T, E>) -> Result<T, E> {
    let end = Instant::now() + patience;
    loop {
        match action() {
            Err(_) if Instant::now() < end => std::thread::sleep(PAUSE),
            done => return done,
        }
    }
}

/// Where the prepared state is made.
pub(super) fn prepared(data: &Path) -> PathBuf {
    data.join(RESTORE).join(NEW)
}
