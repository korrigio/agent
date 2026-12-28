//! What the app does to files, and what differs between the systems. Nothing here replaces a file of the teacher without
//! keeping it: the only way over an existing one is `swap`, which leaves the old one under another name. Only
//! `write_whole`, which is for the app's own folder, replaces its file.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use super::names;

/// Whether to wait until data is really on the disk. Only a power cut makes a difference, which the unit tests
/// cannot try, and they save thousands of times.
pub const SYNC: bool = !cfg!(test);

/// Waits until a file is really on the disk.
pub fn sync(file: &File) -> io::Result<()> {
    if SYNC { file.sync_all() } else { Ok(()) }
}

/// Whether something has this name, also a link that leads nowhere.
pub fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Whether a new name already belongs to something else than the file that gets it, which is at `old`. Where the system makes
/// no difference between capital letters or between ways to store an accent, the file itself can be found under both names.
pub fn is_taken(path: &Path, old: Option<&Path>) -> io::Result<bool> {
    let found = match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        found => found?,
    };
    // A link with the new name is something else, wherever it leads.
    Ok(!found.is_file() || Some(fs::canonicalize(path)?.as_path()) != old)
}

/// Whether there is a file with exactly this name, and not only with a similar one under which the system finds it too.
pub fn has_name(path: &Path) -> io::Result<bool> {
    Ok(exists(path)? && fs::canonicalize(path)? == path)
}

/// Removes a folder in which nothing is left but what the systems put there by themselves, and make again.
pub fn remove_left(folder: &Path) {
    point();
    if fs::remove_dir(folder).is_ok() {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let names = entries.map(|entry| entry.map(|entry| entry.file_name()));
    let Ok(names) = names.collect::<io::Result<Vec<_>>>() else {
        return;
    };
    let is_cache = |name: &OsString| name == ".DS_Store" || name == "Thumbs.db";
    if names.iter().all(is_cache) {
        for name in names {
            let _ = fs::remove_file(folder.join(name));
        }
        let _ = fs::remove_dir(folder);
    }
}

/// Whether a program has the file open, as far as the system or a lock file shows it.
pub fn is_open(path: &Path) -> io::Result<bool> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for lock in names::locks(&name) {
        if exists(&path.with_file_name(lock))? {
            return Ok(true);
        }
    }
    match system::open_alone(path) {
        Err(error) if is_in_use(&error) => Ok(true),
        opened => opened.map(|()| false),
    }
}

/// Whether an operation failed because another program has the file open.
pub fn is_in_use(error: &io::Error) -> bool {
    system::is_in_use(error)
}

/// Why a file that the teacher has chosen cannot be read.
#[derive(Debug)]
pub enum Unread {
    Folder,
    TooLarge,
    Failed(io::Error),
}

impl From<io::Error> for Unread {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// Reads a file that the teacher has chosen, wherever it is, if it has at most `limit` bytes.
pub fn read_chosen(path: &Path, limit: u64) -> Result<Vec<u8>, Unread> {
    // Anything else, for example a pipe, could keep the app waiting for ever.
    let found = fs::metadata(path)?;
    if found.is_dir() {
        return Err(Unread::Folder);
    }
    if !found.is_file() {
        return Err(io::Error::from(ErrorKind::InvalidInput).into());
    }
    let mut bytes = Vec::new();
    // It can grow meanwhile.
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    match bytes.len() as u64 > limit {
        true => Err(Unread::TooLarge),
        false => Ok(bytes),
    }
}

/// Writes a file in the app's own folder, which is made if needed. Under its name there is always a whole content: the old
/// one or this one.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let mut part = tempfile::NamedTempFile::new_in(folder)?;
    part.write_all(bytes)?;
    sync(part.as_file())?;
    part.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Writes a helper file completely to the disk. It gets the rights of the file it will replace.
pub fn write(path: &Path, bytes: &[u8], replaces: Option<&Path>) -> io::Result<()> {
    point();
    if let Some(replaced) = replaces {
        system::take_tags(replaced, path);
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    system::hide(&mut options);
    let mut file = options.open(path)?;
    point();
    file.write_all(bytes)?;
    if cfg!(unix)
        && let Some(replaced) = replaces
    {
        // Some network drives and USB sticks have no rights to set.
        let _ = file.set_permissions(fs::metadata(replaced)?.permissions());
    }
    sync(&file)
}

/// Gives a finished file of the app its name, also in place of another one that the teacher wants to have replaced.
pub fn replace(new: &Path, target: &Path) -> io::Result<()> {
    point();
    system::patiently(|| fs::rename(new, target))?;
    sync_folders(new, target);
    Ok(())
}

/// Behind the name of a file that is not complete yet.
pub const UNFINISHED: &str = "unfertig";

/// Lets `write` make a file for the teacher beside its place, and gives it its name only when it is complete. Another file with
/// this name is replaced only if `replaces` says so.
pub fn finish<T, E: From<io::Error>>(
    target: &Path,
    replaces: bool,
    write: impl FnOnce(&Path) -> Result<T, E>,
) -> Result<T, E> {
    let mut unfinished = target.as_os_str().to_owned();
    unfinished.push(format!(".{UNFINISHED}"));
    let unfinished = PathBuf::from(unfinished);
    let written = write(&unfinished).and_then(|made| {
        match replaces {
            true => replace(&unfinished, target)?,
            false => move_new(&unfinished, target)?,
        }
        Ok(made)
    });
    if written.is_err()
        && let Err(error) = fs::remove_file(&unfinished)
        && error.kind() != ErrorKind::NotFound
    {
        // Its name says what it is.
        eprintln!("an unfinished file could not be deleted: {error}");
    }
    written
}

/// Puts `new` in the place of `target`, which is kept as `old`. When this fails halfway, all three are still
/// there under one of these names.
pub fn swap(new: &Path, target: &Path, old: &Path) -> io::Result<()> {
    system::show(new)?;
    point();
    if !testing::without_swap() && system::swap(new, target, old)? {
        return Ok(());
    }
    move_new(target, old)?;
    move_new(new, target)
}

/// Renames a file and fails if the new name exists.
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    point();
    system::move_new(from, to)?;
    sync_folders(from, to);
    Ok(())
}

/// Puts a finished helper file at a name that must be free.
pub fn place(new: &Path, target: &Path) -> io::Result<()> {
    system::show(new)?;
    move_new(new, target)
}

pub fn remove(path: &Path) -> io::Result<()> {
    point();
    system::patiently(|| fs::remove_file(path))
}

/// Without this a power cut could undo a renaming that is already recorded. Not every system can do it.
fn sync_folders(from: &Path, to: &Path) {
    if SYNC && cfg!(unix) {
        for path in [to, from] {
            let _ = path
                .parent()
                .map(File::open)
                .map(|folder| folder?.sync_all());
        }
    }
}

/// Where the disk can be full. Tests make it so.
pub fn room() -> io::Result<()> {
    #[cfg(test)]
    if testing::is_full() {
        return Err(ErrorKind::StorageFull.into());
    }
    Ok(())
}

/// A moment at which the app can end or the teacher can change a file. Tests stop or act here.
pub fn point() {
    #[cfg(test)]
    testing::reach_point();
}

#[cfg(unix)]
mod system {
    use std::fs::{self, OpenOptions};
    use std::io::{self, ErrorKind};
    use std::path::Path;

    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use rustix::io::Errno;

    /// Linux and macOS do not tell which files are open.
    pub fn open_alone(_: &Path) -> io::Result<()> {
        Ok(())
    }

    pub fn is_in_use(_: &io::Error) -> bool {
        false
    }

    pub fn hide(_: &mut OpenOptions) {}

    pub fn show(_: &Path) -> io::Result<()> {
        Ok(())
    }

    /// On macOS, copying takes the coloured tags of the Finder along.
    pub fn take_tags(replaced: &Path, path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        if cfg!(target_os = "macos") && fs::copy(replaced, path).is_ok() {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }

    pub fn swap(new: &Path, target: &Path, old: &Path) -> io::Result<bool> {
        match renameat_with(CWD, new, CWD, target, RenameFlags::EXCHANGE) {
            Ok(()) => super::move_new(new, old).map(|()| true),
            Err(error) if is_unsupported(error) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
        if !super::testing::without_swap() {
            match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
                Err(error) if is_unsupported(error) => {}
                result => return Ok(result?),
            }
        }
        if super::exists(to)? {
            return Err(ErrorKind::AlreadyExists.into());
        }
        fs::rename(from, to)
    }

    fn is_unsupported(error: Errno) -> bool {
        [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP, Errno::OPNOTSUPP].contains(&error)
    }

    pub fn patiently<T>(action: impl Fn() -> io::Result<T>) -> io::Result<T> {
        action()
    }
}

#[cfg(windows)]
mod system {
    use std::fs::OpenOptions;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use std::ptr::null;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{
        ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_LOCK_VIOLATION,
        ERROR_NOT_SUPPORTED, ERROR_SHARING_VIOLATION,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW, SetFileAttributesW,
    };

    /// How often and after which pause something is tried again while a program has the file open.
    const RETRIES: usize = 5;
    const PAUSE: Duration = Duration::from_millis(60);

    /// Fails if any other program has the file open.
    pub fn open_alone(path: &Path) -> io::Result<()> {
        patiently(|| OpenOptions::new().read(true).share_mode(0).open(path)).map(drop)
    }

    pub fn is_in_use(error: &io::Error) -> bool {
        is_one_of(error, &[ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION])
    }

    pub fn hide(options: &mut OpenOptions) {
        options.attributes(FILE_ATTRIBUTE_HIDDEN);
    }

    pub fn show(path: &Path) -> io::Result<()> {
        let path = wide(path);
        // SAFETY: the path ends with a zero and lives until the call returns.
        check(unsafe { SetFileAttributesW(path.as_ptr(), FILE_ATTRIBUTE_NORMAL) })
    }

    /// `ReplaceFileW` keeps everything that belongs to the old file.
    pub fn take_tags(_: &Path, _: &Path) {}

    pub fn swap(new: &Path, target: &Path, old: &Path) -> io::Result<bool> {
        let (new, target, old) = (wide(new), wide(target), wide(old));
        let replaced = patiently(|| {
            // SAFETY: the paths end with a zero and live until the call returns.
            check(unsafe {
                ReplaceFileW(
                    target.as_ptr(),
                    new.as_ptr(),
                    old.as_ptr(),
                    REPLACEFILE_IGNORE_MERGE_ERRORS,
                    null(),
                    null(),
                )
            })
        });
        let unsupported = [
            ERROR_INVALID_FUNCTION,
            ERROR_NOT_SUPPORTED,
            ERROR_CALL_NOT_IMPLEMENTED,
        ];
        match replaced {
            Err(error) if is_one_of(&error, &unsupported) => Ok(false),
            replaced => replaced.map(|()| true),
        }
    }

    pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
        let (from, to) = (wide(from), wide(to));
        // SAFETY: the paths end with a zero and live until the call returns.
        patiently(|| {
            check(unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) })
        })
    }

    /// Virus scanners and OneDrive open a file for a moment after every change.
    pub fn patiently<T>(action: impl Fn() -> io::Result<T>) -> io::Result<T> {
        for _ in 0..RETRIES {
            match action() {
                Err(error) if is_in_use(&error) => std::thread::sleep(PAUSE),
                result => return result,
            }
        }
        action()
    }

    fn is_one_of(error: &io::Error, codes: &[u32]) -> bool {
        let code = error.raw_os_error().and_then(|code| code.try_into().ok());
        code.is_some_and(|code| codes.contains(&code))
    }

    fn check(succeeded: i32) -> io::Result<()> {
        match succeeded {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }
}

#[cfg(not(test))]
mod testing {
    pub fn without_swap() -> bool {
        false
    }
}

#[cfg(test)]
pub mod testing {
    use std::cell::{Cell, RefCell};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    thread_local! {
        static WITHOUT_SWAP: Cell<bool> = const { Cell::new(false) };
        static ACTION: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
        static ROOM: Cell<Option<usize>> = const { Cell::new(None) };
    }

    /// After so many more pieces the disk is full. Without a number it never is.
    pub fn set_room(pieces: Option<usize>) {
        ROOM.set(pieces);
    }

    pub fn is_full() -> bool {
        let room = ROOM.get();
        ROOM.set(room.map(|pieces| pieces.saturating_sub(1)));
        room == Some(0)
    }

    /// Behaves like a file system that can neither exchange files nor refuse to replace one.
    pub fn set_without_swap(without: bool) {
        WITHOUT_SWAP.set(without);
    }

    pub fn without_swap() -> bool {
        WITHOUT_SWAP.get()
    }

    /// The action is called at every point until it panics or is replaced.
    pub fn at_every_point(action: Option<Box<dyn FnMut()>>) {
        ACTION.set(action);
    }

    pub fn reach_point() {
        if let Some(mut action) = ACTION.take() {
            action();
            ACTION.set(Some(action));
        }
    }

    /// Ends the app at the point with this number, or never if there are fewer.
    pub fn crash_at(point: usize, action: impl FnOnce()) -> bool {
        struct Crash;
        let passed = Cell::new(0);
        at_every_point(Some(Box::new(move || {
            if passed.get() == point {
                // Unlike `panic!` this prints nothing.
                std::panic::resume_unwind(Box::new(Crash));
            }
            passed.set(passed.get() + 1);
        })));
        let result = catch_unwind(AssertUnwindSafe(action));
        at_every_point(None);
        match result {
            Ok(()) => false,
            Err(cause) if cause.is::<Crash>() => true,
            Err(cause) => std::panic::resume_unwind(cause),
        }
    }
}
