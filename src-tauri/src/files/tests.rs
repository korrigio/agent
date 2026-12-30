//! Whatever happens while files are saved, nothing that the teacher wrote may be lost.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::ops::{Deref, DerefMut};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;

use tempfile::TempDir;

use super::disk::testing::{at_every_point, crash_at, set_without_swap};
use super::history::{Event, version_of};
use super::*;

/// A teacher's folder and the app's data.
struct Desk {
    folder: TempDir,
    data: TempDir,
}

/// The file service as one class uses it. With one folder, which is the whole desk, paths are written without its name.
/// Otherwise the folders of the class lie on the desk, so that paths are the same on the desk and in the class.
struct Lessons {
    files: Files,
    class: u32,
    prefix: String,
}

impl Deref for Lessons {
    type Target = Files;
    fn deref(&self) -> &Files {
        &self.files
    }
}

impl DerefMut for Lessons {
    fn deref_mut(&mut self) -> &mut Files {
        &mut self.files
    }
}

impl Lessons {
    fn new(files: Files, class: &Class) -> Self {
        let prefix = match class.folders.as_slice() {
            [only] => format!("{}/", only.name),
            _ => String::new(),
        };
        Self {
            files,
            class: class.id,
            prefix,
        }
    }

    fn inside(&self, path: &str) -> String {
        format!("{}{path}", self.prefix)
    }

    /// The path without the name of the only folder.
    fn short(&self, path: &str) -> String {
        path.strip_prefix(&self.prefix).unwrap_or(path).into()
    }

    fn plain<T>(&self, result: Result<T, Problem>) -> Result<T, Problem> {
        let short = |paths: Vec<String>| paths.iter().map(|path| self.short(path)).collect();
        result.map_err(|problem| match problem {
            Problem::Open(paths) => Problem::Open(short(paths)),
            Problem::Changed(paths) => Problem::Changed(short(paths)),
            Problem::NameTaken(paths) => Problem::NameTaken(short(paths)),
            Problem::Missing(paths) => Problem::Missing(short(paths)),
            Problem::NotAllowed(paths) => Problem::NotAllowed(short(paths)),
            problem => problem,
        })
    }

    fn list(&mut self) -> Result<Listing, Problem> {
        self.list_up_to(MAX_LISTED)
    }

    fn list_up_to(&mut self, max_entries: usize) -> Result<Listing, Problem> {
        let mut listing = self.files.list_up_to(self.class, max_entries)?;
        for file in listing.found.files.iter_mut().chain(&mut listing.gone) {
            *file = ListedFile::new(&self.short(&file.path()), file.document);
        }
        Ok(listing)
    }

    fn open_file(&mut self, path: &str) -> Result<Opened, Problem> {
        let opened = self.files.open_file(self.class, &self.inside(path));
        let opened = self.plain(opened)?;
        Ok(Opened {
            path: self.short(&opened.path),
            ..opened
        })
    }

    fn locate(&self, path: &str) -> Result<PathBuf, Problem> {
        self.files.locate(self.class, &self.inside(path))
    }

    fn entries(&self, document: u32) -> Result<Vec<Entry>, Problem> {
        self.files.entries(self.class, document)
    }

    fn prepare(&mut self, description: &str, mut changes: Vec<Change>) -> Result<u32, Problem> {
        for change in &mut changes {
            let paths = match change {
                Change::Create { path, .. } | Change::Edit { path, .. } => vec![path],
                Change::Move { from, to, .. } => vec![from, to],
                Change::Remove { path, same_as, .. } => vec![path, same_as],
            };
            for path in paths {
                *path = self.inside(path);
            }
        }
        let answer = self.files.prepare(self.class, description, changes);
        self.plain(answer)
    }

    fn save(&mut self, answer: u32) -> Result<(), Problem> {
        let saved = self.files.save(self.class, answer);
        self.plain(saved)
    }

    fn discard(&mut self, answer: u32) -> Result<(), Problem> {
        self.files.discard(self.class, answer)
    }

    fn undo(&mut self, answer: u32) -> Result<(), Problem> {
        let undone = self.files.undo(self.class, answer);
        self.plain(undone)
    }

    fn restore(&mut self, entry: u32) -> Result<(), Problem> {
        let restored = self.files.restore(self.class, entry);
        self.plain(restored)
    }
}

impl Desk {
    fn new(files: &[(&str, &str)]) -> (Self, Lessons) {
        Self::with_folders(&[""], files)
    }

    /// The class has these folders of the desk.
    fn with_folders(folders: &[&str], files: &[(&str, &str)]) -> (Self, Lessons) {
        let desk = Self {
            folder: tempfile::tempdir().unwrap(),
            data: tempfile::tempdir().unwrap(),
        };
        for (path, text) in files {
            desk.write(path, text);
        }
        let mut service = Files::open(desk.data.path()).unwrap();
        let class = service.create_class(&desk.folder.path().join(folders[0]), ClassKind::Class);
        let class = class.unwrap().id;
        for folder in &folders[1..] {
            let folder = desk.folder.path().join(folder);
            service.link_folder(class, &folder).unwrap();
        }
        let class = service.class(class).unwrap();
        (desk, Lessons::new(service, &class))
    }

    fn open(&self) -> Result<Lessons, Problem> {
        let files = Files::open(self.data.path())?;
        let class = files.classes()?.remove(0);
        Ok(Lessons::new(files, &class))
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.folder.path().join(path)).unwrap()
    }

    fn delete(&self, path: &str) {
        fs::remove_file(self.folder.path().join(path)).unwrap();
    }

    /// Everything in the folder, also hidden files and empty folders.
    fn all(&self) -> BTreeMap<String, String> {
        fn collect(root: &Path, folder: &Path, all: &mut BTreeMap<String, String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let below = path.strip_prefix(root).unwrap().to_str().unwrap();
                let name = below.replace('\\', "/");
                if path.is_dir() {
                    all.insert(name, "folder".into());
                    collect(root, &path, all);
                } else {
                    all.insert(name, fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut all = BTreeMap::new();
        collect(self.folder.path(), self.folder.path(), &mut all);
        all
    }
}

fn create(path: &str, text: &str) -> Change {
    Change::Create {
        path: path.into(),
        bytes: text.into(),
    }
}

fn edit(path: &str, before: &str, text: &str) -> Change {
    Change::Edit {
        path: path.into(),
        based_on: version_of(before.as_bytes()),
        bytes: text.into(),
    }
}

fn rename(from: &str, before: &str, to: &str, text: Option<&str>) -> Change {
    Change::Move {
        from: from.into(),
        to: to.into(),
        based_on: version_of(before.as_bytes()),
        bytes: text.map(Into::into),
    }
}

fn remove_copy(path: &str, text: &str, same_as: &str) -> Change {
    Change::Remove {
        path: path.into(),
        based_on: version_of(text.as_bytes()),
        same_as: same_as.into(),
    }
}

/// Prepares and saves in one go.
fn save(files: &mut Lessons, changes: Vec<Change>) -> Result<u32, Problem> {
    let answer = files.prepare("Beschreibung", changes)?;
    files.save(answer).map(|()| answer)
}

fn document(files: &mut Lessons, name: &str) -> u32 {
    let folder = files.list().unwrap();
    let mut all = folder.found.files.iter().chain(&folder.gone);
    let file = all.find(|file| file.name == name);
    file.and_then(|file| file.document)
        .unwrap_or_else(|| panic!("{name} has no history"))
}

/// Stands for a content that the app does not have, because it only moved the file.
const NOT_STORED: &str = "(nicht gespeichert)";

/// Events and contents of a document, the newest first.
fn history(files: &mut Lessons, name: &str) -> Vec<(Event, Option<String>)> {
    let document = document(files, name);
    let entries = files.entries(document).unwrap();
    let content = |entry: &Entry| {
        let version = entry.version.as_ref()?;
        if !entry.restorable {
            return Some(NOT_STORED.into());
        }
        Some(String::from_utf8(files.history.content(version).unwrap()).unwrap())
    };
    let entries = entries.iter().map(|entry| (entry.event, content(entry)));
    entries.collect()
}

fn restore(files: &mut Lessons, name: &str, text: &str) -> Result<(), Problem> {
    let document = document(files, name);
    let entries = files.entries(document).unwrap();
    let version = version_of(text.as_bytes());
    let mut entries = entries.iter();
    let entry = entries.find(|entry| entry.version.as_ref() == Some(&version));
    files.restore(entry.expect("the version is in the history").id)
}

fn named(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.into()).collect()
}

fn some(event: Event, text: &str) -> (Event, Option<String>) {
    (event, Some(text.into()))
}

#[test]
fn saves_all_files_of_an_answer_and_undoes_them_together() {
    let (desk, mut files) = Desk::new(&[("Plan.docx", "alt"), ("Karte.pdf", "Karte")]);
    let before = desk.all();
    let answer = save(
        &mut files,
        vec![
            edit("Plan.docx", "alt", "neu"),
            create("Globus/Blatt/Übung.docx", "Übung"),
            rename("Karte.pdf", "Karte", "Globus/Weltkarte.pdf", None),
        ],
    )
    .unwrap();
    assert_eq!(desk.read("Plan.docx"), "neu");
    assert_eq!(desk.read("Globus/Blatt/Übung.docx"), "Übung");
    assert_eq!(desk.read("Globus/Weltkarte.pdf"), "Karte");
    assert_eq!(desk.all().len(), 5, "{:?}", desk.all());
    let plan = [some(Event::Edited, "neu"), some(Event::Original, "alt")];
    assert_eq!(history(&mut files, "Plan.docx"), plan);
    assert_eq!(
        history(&mut files, "Übung.docx"),
        [some(Event::Created, "Übung")]
    );
    let map = [
        some(Event::Moved, NOT_STORED),
        some(Event::Original, NOT_STORED),
    ];
    assert_eq!(history(&mut files, "Weltkarte.pdf"), map);

    files.undo(answer).unwrap();
    assert_eq!(desk.all(), before);
    assert_eq!(files.undo(answer), Err(Problem::Unknown));
    assert_eq!(
        history(&mut files, "Plan.docx")[0],
        some(Event::Undone, "alt")
    );
    assert_eq!(
        history(&mut files, "Karte.pdf")[0],
        some(Event::Undone, NOT_STORED)
    );
    // The created file is gone but not lost.
    assert_eq!(history(&mut files, "Übung.docx")[0], (Event::Undone, None));
    restore(&mut files, "Übung.docx", "Übung").unwrap();
    assert_eq!(desk.read("Globus/Blatt/Übung.docx"), "Übung");
}

#[test]
fn goes_back_answer_by_answer() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    let first = save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    let second = save(&mut files, vec![edit("a", "2", "3")]).unwrap();
    let last = |files: &mut Lessons| {
        let folder = files.list().unwrap();
        folder.last_change.map(|change| change.answer)
    };
    assert_eq!(last(&mut files), Some(second));
    files.undo(second).unwrap();
    assert_eq!(
        (desk.read("a").as_str(), last(&mut files)),
        ("2", Some(first))
    );
    files.undo(first).unwrap();
    assert_eq!((desk.read("a").as_str(), last(&mut files)), ("1", None));
}

#[test]
fn does_not_overwrite_a_change_during_the_work() {
    let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "1")]);
    let opened = files.open_file("a").unwrap();
    assert_eq!(
        (opened.file.name.as_str(), opened.file.bytes),
        ("a", b"1".to_vec())
    );
    desk.write("a", "Lehrkraft");
    let changes = vec![edit("b", "1", "2"), edit("a", "1", "2")];
    let refused = save(&mut files, changes);
    assert_eq!(refused, Err(Problem::Changed(named(&["a"]))));
    assert_eq!(
        (desk.read("a").as_str(), desk.read("b").as_str()),
        ("Lehrkraft", "1")
    );
    assert_eq!(desk.all().len(), 2);
    // Built on the new version, it is saved.
    let opened = files.open_file("a").unwrap();
    assert_eq!(opened.version, version_of(b"Lehrkraft"));
    save(&mut files, vec![edit("a", "Lehrkraft", "beide")]).unwrap();
    let expected = [
        some(Event::Edited, "beide"),
        some(Event::Original, "Lehrkraft"),
    ];
    assert_eq!(history(&mut files, "a"), expected);
}

#[test]
fn waits_while_a_file_is_open_and_notices_what_was_saved_before_closing() {
    for lock in [
        ".~lock.Arbeitsblatt.docx#",
        "~$beitsblatt.docx",
        "~$Arbeitsblatt.docx",
    ] {
        let (desk, mut files) = Desk::new(&[("Arbeitsblatt.docx", "1"), ("b", "1")]);
        let changes = vec![edit("b", "1", "2"), edit("Arbeitsblatt.docx", "1", "2")];
        let answer = files.prepare("", changes).unwrap();
        desk.write(lock, "");
        let open = Err(Problem::Open(named(&["Arbeitsblatt.docx"])));
        assert_eq!(files.save(answer), open, "{lock}");
        assert_eq!(files.save(answer), open, "it still waits");
        desk.write("Arbeitsblatt.docx", "Lehrkraft");
        assert_eq!(files.save(answer), open);
        assert_eq!(desk.read("b"), "1");

        desk.delete(lock);
        let changed = Err(Problem::Changed(named(&["Arbeitsblatt.docx"])));
        assert_eq!(files.save(answer), changed);
        assert_eq!(desk.read("Arbeitsblatt.docx"), "Lehrkraft");
        files.discard(answer).unwrap();
        assert_eq!(files.save(answer), Err(Problem::Unknown));
        let changes = vec![
            edit("b", "1", "2"),
            edit("Arbeitsblatt.docx", "Lehrkraft", "beide"),
        ];
        save(&mut files, changes).unwrap();
        assert_eq!(desk.read("Arbeitsblatt.docx"), "beide");
        assert_eq!(desk.all().len(), 2);
    }
}

#[test]
fn saves_waiting_work_after_closing_without_changes() {
    let (desk, mut files) = Desk::new(&[("a.docx", "1")]);
    let answer = files.prepare("", vec![edit("a.docx", "1", "2")]).unwrap();
    desk.write("~$a.docx", "");
    assert!(files.save(answer).is_err());
    desk.delete("~$a.docx");
    // It also waits over a restart.
    drop(files);
    let mut files = desk.open().unwrap();
    files.save(answer).unwrap();
    assert_eq!(desk.read("a.docx"), "2");
    assert_eq!(files.save(answer), Err(Problem::Unknown), "only once");
}

/// As Word opens a document: others may read it, but not write, rename or delete it.
#[cfg(windows)]
#[test]
fn notices_a_program_that_has_the_file_open() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "1")]);
    let changes = vec![edit("b", "1", "2"), edit("a", "1", "2")];
    let answer = files.prepare("", changes).unwrap();
    let mut program = fs::OpenOptions::new();
    program.read(true).share_mode(FILE_SHARE_READ);
    let program = program.open(desk.folder.path().join("a")).unwrap();
    assert_eq!(files.save(answer), Err(Problem::Open(named(&["a"]))));
    assert_eq!(desk.read("b"), "1");
    drop(program);
    files.save(answer).unwrap();
    assert_eq!(
        (desk.read("a").as_str(), desk.read("b").as_str()),
        ("2", "2")
    );
}

#[test]
fn undo_and_restore_keep_a_later_edit() {
    let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "1")]);
    let changes = vec![edit("a", "1", "2"), edit("b", "1", "2"), create("c", "1")];
    let answer = save(&mut files, changes).unwrap();
    desk.write("a", "Lehrkraft a");
    desk.write("c", "Lehrkraft c");
    files.undo(answer).unwrap();
    assert_eq!(
        (desk.read("a").as_str(), desk.read("b").as_str()),
        ("1", "1")
    );
    let expected = [
        some(Event::Undone, "1"),
        some(Event::Outside, "Lehrkraft a"),
        some(Event::Edited, "2"),
        some(Event::Original, "1"),
    ];
    assert_eq!(history(&mut files, "a"), expected);
    restore(&mut files, "c", "Lehrkraft c").unwrap();
    assert_eq!(desk.read("c"), "Lehrkraft c");

    desk.write("a", "noch einmal");
    restore(&mut files, "a", "Lehrkraft a").unwrap();
    assert_eq!(desk.read("a"), "Lehrkraft a");
    let expected = [
        some(Event::Restored, "Lehrkraft a"),
        some(Event::Outside, "noch einmal"),
    ];
    assert_eq!(history(&mut files, "a")[..2], expected);
}

#[test]
fn undo_does_not_make_a_second_copy_of_a_renamed_file() {
    let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "1")]);
    let changes = vec![edit("a", "1", "2"), edit("b", "1", "2")];
    let answer = save(&mut files, changes).unwrap();
    fs::rename(desk.folder.path().join("a"), desk.folder.path().join("neu")).unwrap();
    assert_eq!(files.undo(answer), Err(Problem::Missing(named(&["a"]))));
    assert_eq!(desk.read("b"), "2");
    // It is still listed, and the teacher can bring back any version on purpose.
    let folder = files.list().unwrap();
    assert_eq!(folder.gone.len(), 1);
    let entries = files.entries(folder.gone[0].document.unwrap()).unwrap();
    assert!(entries.iter().all(|entry| !entry.current));
    restore(&mut files, "a", "2").unwrap();
    assert_eq!(desk.read("a"), "2");
}

#[test]
fn restoring_and_undoing_refuse_an_open_file_and_leave_nothing_waiting() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    let answer = save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    desk.write("~$a", "");
    let open = Err(Problem::Open(named(&["a"])));
    assert_eq!(files.undo(answer), open);
    assert_eq!(restore(&mut files, "a", "1"), open);
    assert!(files.history.answer(answer + 1).unwrap().is_none());
    desk.delete("~$a");
    files.undo(answer).unwrap();
    assert_eq!(desk.read("a"), "1");
}

#[test]
fn records_edits_outside_the_app_when_listing_and_opening() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    desk.write("a", "Lehrkraft");
    desk.write("~$a", "");
    assert_eq!(history(&mut files, "a").len(), 2, "not while it is open");
    desk.delete("~$a");
    assert_eq!(
        history(&mut files, "a")[0],
        some(Event::Outside, "Lehrkraft")
    );
    assert_eq!(history(&mut files, "a").len(), 3, "only once");
    desk.write("a", "noch einmal");
    files.open_file("a").unwrap();
    let document = files.history.documents().unwrap()[0].id;
    let entries = files.entries(document).unwrap();
    assert_eq!((entries.len(), entries[0].current), (4, true));
}

#[test]
fn lists_and_opens_files_when_an_edit_cannot_be_stored() {
    let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "1")]);
    save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    desk.write("a", "Lehrkraft");
    let versions = desk.data.path().join("versions");
    let away = desk.data.path().join("away");
    fs::rename(&versions, &away).unwrap();
    assert_eq!(files.open_file("a").unwrap().file.bytes, b"Lehrkraft");
    let folder = files.list().unwrap();
    assert!(folder.found.unreadable && folder.found.files.len() == 2);
    fs::rename(&away, &versions).unwrap();
    assert!(!files.list().unwrap().found.unreadable);
    assert_eq!(
        history(&mut files, "a")[0],
        some(Event::Outside, "Lehrkraft")
    );
}

#[test]
fn keeps_the_histories_apart_when_a_name_is_used_again() {
    let (desk, mut files) = Desk::new(&[("a", "a1"), ("b", "b1")]);
    let changes = vec![edit("a", "a1", "a2"), edit("b", "b1", "b2")];
    save(&mut files, changes).unwrap();
    desk.delete("a");
    let answer = save(&mut files, vec![rename("b", "b2", "a", None)]).unwrap();
    let folder = files.list().unwrap();
    let (gone, present) = (folder.gone[0].document.unwrap(), document(&mut files, "a"));
    assert_eq!((folder.gone.len(), gone != present), (1, true));
    save(&mut files, vec![edit("a", "b2", "b3")]).unwrap();
    let events = |files: &Lessons, document| {
        let entries = files.entries(document).unwrap().into_iter();
        entries.map(|entry| entry.event).collect::<Vec<_>>()
    };
    assert_eq!(events(&files, gone), [Event::Edited, Event::Original]);
    let expected = [Event::Edited, Event::Moved, Event::Edited, Event::Original];
    assert_eq!(events(&files, present), expected);
    // The deleted document comes back under its name as soon as that is free again.
    let entry = files.entries(gone).unwrap()[0].id;
    assert_eq!(files.restore(entry), Err(Problem::NameTaken(named(&["a"]))));
    files.undo(answer).unwrap();
    files.restore(entry).unwrap();
    assert_eq!(
        (desk.read("a").as_str(), desk.read("b").as_str()),
        ("a2", "b3"),
        "what was changed after the move goes back with the file"
    );
}

#[test]
fn names_the_file_that_changed_in_the_last_moment() {
    for (changes, name) in [
        (vec![rename("a", "1", "neu", None)], "a"),
        (vec![edit("a", "1", "2")], "a"),
    ] {
        let (desk, mut files) = Desk::new(&[("a", "1")]);
        let answer = files.prepare("", changes).unwrap();
        let file = desk.folder.path().join("a");
        let mut passed = 0;
        at_every_point(Some(Box::new(move || {
            // The first point is after the check of all files.
            if passed == 1 {
                fs::write(&file, "Lehrkraft").unwrap();
            }
            passed += 1;
        })));
        let refused = files.save(answer);
        at_every_point(None);
        assert_eq!(refused, Err(Problem::Changed(named(&[name]))));
        assert_eq!(desk.all().len(), 1);
        assert_eq!(desk.read("a"), "Lehrkraft");
    }
}

#[test]
fn says_that_a_file_is_missing_that_was_deleted_in_the_last_moment() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    let answer = files.prepare("", vec![edit("a", "1", "2")]).unwrap();
    let file = desk.folder.path().join("a");
    let mut passed = 0;
    at_every_point(Some(Box::new(move || {
        if passed == 1 {
            fs::remove_file(&file).unwrap();
        }
        passed += 1;
    })));
    let refused = files.save(answer);
    at_every_point(None);
    assert_eq!(refused, Err(Problem::Missing(named(&["a"]))));
    assert!(desk.all().is_empty());
}

#[test]
fn says_that_the_history_is_unavailable() {
    let data = tempfile::tempdir().unwrap();
    fs::write(data.path().join("versions"), "").unwrap();
    let opened = Files::open(data.path());
    assert_eq!(opened.err(), Some(Problem::HistoryUnavailable));
}

#[test]
fn does_not_take_a_name_that_exists() {
    let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "Lehrkraft"), ("Ordner/c", "1")]);
    let before = desk.all();
    let taken = Err(Problem::NameTaken(named(&["b"])));
    let changes = vec![edit("a", "1", "2"), create("b", "neu")];
    assert_eq!(save(&mut files, changes), taken);
    assert_eq!(save(&mut files, vec![rename("a", "1", "b", None)]), taken);
    assert_eq!(
        save(&mut files, vec![rename("a", "1", "b", Some("2"))]),
        taken
    );
    let folder = save(&mut files, vec![create("Ordner", "neu")]);
    assert_eq!(folder, Err(Problem::NameTaken(named(&["Ordner"]))));
    assert_eq!(desk.all(), before);
}

#[test]
fn refuses_names_and_answers_that_are_not_allowed() {
    let (desk, mut files) = Desk::new(&[("a", "1"), (".geheim", "1")]);
    let before = desk.all();
    let refused = |result: Result<u32, Problem>| {
        assert!(matches!(result, Err(Problem::NotAllowed(_))), "{result:?}");
    };
    for name in [
        "../a",
        "/tmp/a",
        "x/../../a",
        ".versteckt",
        "CON",
        "a:b",
        "x\\y",
        "",
        "x/",
    ] {
        refused(save(&mut files, vec![create(name, "")]));
        refused(save(&mut files, vec![rename("a", "1", name, None)]));
    }
    refused(save(&mut files, vec![edit(".geheim", "1", "2")]));
    refused(save(&mut files, vec![create("x", ""), create("x", "")]));
    refused(save(
        &mut files,
        vec![edit("a", "1", "2"), rename("a", "1", "b", None)],
    ));
    for path in ["../a", ".geheim", ""] {
        assert!(matches!(files.open_file(path), Err(Problem::NotAllowed(_))));
    }
    assert!(matches!(files.open_file("fehlt"), Err(Problem::Missing(_))));
    assert_eq!(desk.all(), before);
}

#[test]
fn keeps_its_own_data_out_of_reach() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let mut files = Files::open(&data).unwrap();
    let class = files.create_class(folder.path(), ClassKind::Class).unwrap();
    let mut files = Lessons::new(files, &class);
    let opened = files.open_file("data/history.db");
    assert!(matches!(opened, Err(Problem::NotAllowed(_))), "{opened:?}");
    let created = files.prepare("", vec![create("data/versions/x", "")]);
    assert!(
        matches!(created, Err(Problem::NotAllowed(_))),
        "{created:?}"
    );
}

/// Links to folders need no special rights on any system.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("cmd");
        command.args(["/c", "mklink", "/J"]).args([link, target]);
        assert!(command.status().unwrap().success());
    }
}

#[test]
fn does_not_follow_links_out_of_the_folder() {
    let (outside, _) = Desk::new(&[("a", "geheim")]);
    let (desk, mut files) = Desk::new(&[("innen/a", "1")]);
    link_folder(outside.folder.path(), &desk.folder.path().join("aus"));
    link_folder(
        &desk.folder.path().join("innen"),
        &desk.folder.path().join("ein"),
    );
    let refused = |problem: Option<Problem>| {
        assert!(
            matches!(problem, Some(Problem::NotAllowed(_))),
            "{problem:?}"
        );
    };
    refused(files.open_file("aus/a").err());
    refused(files.locate("aus/a").err());
    refused(save(&mut files, vec![edit("aus/a", "geheim", "x")]).err());
    refused(save(&mut files, vec![create("aus/b", "x")]).err());
    refused(save(&mut files, vec![create("aus/neu/b", "x")]).err());
    refused(save(&mut files, vec![rename("innen/a", "1", "aus/b", None)]).err());
    assert_eq!(outside.all().len(), 1);
    // A link that stays inside leads to the same document.
    assert_eq!(files.open_file("ein/a").unwrap().path, "innen/a");
    save(&mut files, vec![edit("ein/a", "1", "2")]).unwrap();
    assert_eq!(desk.read("innen/a"), "2");
}

#[cfg(unix)]
#[test]
fn keeps_the_rights_of_a_file() {
    use std::os::unix::fs::PermissionsExt;
    for without_swap in [false, true] {
        set_without_swap(without_swap);
        let (desk, mut files) = Desk::new(&[("a", "1")]);
        let path = desk.folder.path().join("a");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        #[cfg(target_os = "macos")]
        let tag = |arguments: &[&str]| {
            let mut command = std::process::Command::new("xattr");
            let output = command.args(arguments).arg(&path).output().unwrap();
            String::from_utf8(output.stdout).unwrap()
        };
        #[cfg(target_os = "macos")]
        tag(&["-w", "de.korrigio.test", "rot"]);
        save(&mut files, vec![edit("a", "1", "2")]).unwrap();
        assert_eq!(desk.read("a"), "2");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        #[cfg(target_os = "macos")]
        assert_eq!(tag(&["-p", "de.korrigio.test"]), "rot\n");
    }
}

#[test]
fn remembers_the_class_and_runs_only_once() {
    let (desk, files) = Desk::new(&[("a", "1")]);
    assert_eq!(desk.open().err(), Some(Problem::AlreadyRunning));
    drop(files);
    let mut files = desk.open().unwrap();
    assert_eq!(files.list().unwrap().found.files.len(), 1);
    drop(files);
    fs::rename(desk.folder.path(), desk.data.path().join("weg")).unwrap();
    let mut files = desk.open().unwrap();
    let name = files.class(files.class).unwrap().folders[0].name.clone();
    let listed = files.list().unwrap().found;
    assert_eq!(
        (listed.files, listed.missing.as_slice()),
        (vec![], [name.clone()].as_slice())
    );
    let unreadable = Problem::FolderUnreadable(vec![name]);
    assert_eq!(files.open_file("a").err(), Some(unreadable));
    fs::rename(desk.data.path().join("weg"), desk.folder.path()).unwrap();
    let listed = files.list().unwrap().found;
    assert!(
        listed.files.len() == 1 && listed.missing.is_empty(),
        "it still belongs to the class"
    );
}

#[test]
fn starts_again_while_another_program_still_has_a_copy_of_the_lock() {
    let (desk, files) = Desk::new(&[]);
    let copy = files._lock.0.try_clone().unwrap();
    drop(files);
    desk.open().unwrap();
    drop(copy);
}

#[test]
fn lists_documents_beyond_the_limit_as_present() {
    let (_desk, mut files) = Desk::new(&[("a", "1"), ("b", "1"), ("x/c", "1")]);
    save(&mut files, vec![edit("x/c", "1", "2")]).unwrap();
    let folder = files.list_up_to(2).unwrap();
    assert!(folder.found.truncated && folder.gone.is_empty());
}

/// What happens at the points of an operation, and the operation itself.
struct Scenario {
    folders: &'static [&'static str],
    files: &'static [(&'static str, &'static str)],
    /// Runs before and is not disturbed. Returns what the operation needs.
    prepare: fn(&mut Lessons) -> u32,
    run: fn(&mut Lessons, u32) -> Result<(), Problem>,
}

const SAVE: Scenario = Scenario {
    folders: &[""],
    files: &[("a", "a1"), ("Ordner/b", "b1"), ("c", "c1"), ("e", "e1")],
    prepare: |files| {
        let changes = vec![
            edit("a", "a1", "a2"),
            create("Neu/Tief/d", "d1"),
            rename("Ordner/b", "b1", "Neu/b", None),
            rename("c", "c1", "Weiter/c", Some("c2")),
            edit("e", "e1", "e2"),
        ];
        files.prepare("", changes).unwrap()
    },
    run: Lessons::save,
};

const UNDO: Scenario = Scenario {
    folders: &[""],
    files: SAVE.files,
    prepare: |files| {
        let answer = (SAVE.prepare)(files);
        files.save(answer).unwrap();
        answer
    },
    run: Lessons::undo,
};

/// Tidies up: a moved file, a copy that goes, folders that become empty, and a name in which only a capital letter and the
/// way to store an accent are different.
const TIDY: Scenario = Scenario {
    folders: &[""],
    files: &[
        ("Alt/Tief/karte.pdf", "k1"),
        ("Alt/Kopie.pdf", "k1"),
        ("u\u{308}bung.docx", "u1"),
        ("Bleibt/Blatt.docx", "b1"),
        ("Bleibt/Plan.docx", "p1"),
    ],
    prepare: |files| {
        let changes = vec![
            rename("Alt/Tief/karte.pdf", "k1", "Neu/Karte.pdf", None),
            remove_copy("Alt/Kopie.pdf", "k1", "Alt/Tief/karte.pdf"),
            rename("u\u{308}bung.docx", "u1", "Übung.docx", None),
            rename("Bleibt/Blatt.docx", "b1", "Neu/Tief/Blatt.docx", None),
        ];
        files.prepare("", changes).unwrap()
    },
    run: Lessons::save,
};

const UNDO_TIDY: Scenario = Scenario {
    folders: TIDY.folders,
    files: TIDY.files,
    prepare: |files| {
        let answer = (TIDY.prepare)(files);
        files.save(answer).unwrap();
        answer
    },
    run: Lessons::undo,
};

/// Moves from one folder of the class to another, as if they were on two drives.
const SAVE_ACROSS: Scenario = Scenario {
    folders: &["Eins", "Zwei"],
    files: &[("Eins/a", "a1"), ("Eins/b", "b1"), ("Zwei/c", "c1")],
    prepare: |files| {
        let changes = vec![
            rename("Eins/a", "a1", "Zwei/Neu/a", None),
            edit("Zwei/c", "c1", "c2"),
            rename("Eins/b", "b1", "Zwei/b", Some("b2")),
        ];
        files.prepare("", changes).unwrap()
    },
    run: Lessons::save,
};

const UNDO_ACROSS: Scenario = Scenario {
    folders: SAVE_ACROSS.folders,
    files: SAVE_ACROSS.files,
    prepare: |files| {
        let answer = (SAVE_ACROSS.prepare)(files);
        files.save(answer).unwrap();
        answer
    },
    run: Lessons::undo,
};

const RESTORE: Scenario = Scenario {
    folders: &[""],
    files: &[("a", "a1")],
    prepare: |files| save(files, vec![edit("a", "a1", "a2")]).unwrap(),
    run: |files, _| restore(files, "a", "a1"),
};

/// Renews one PDF and makes a new one.
const PDFS: Scenario = Scenario {
    folders: &[""],
    files: &[("Blatt.docx", "d1"), ("Folien.pptx", "p1")],
    prepare: |files| {
        save_pdfs(files, vec![pdf("Blatt.docx", "d1", "alt")]).unwrap();
        save(files, vec![edit("Blatt.docx", "d1", "d2")]).unwrap()
    },
    run: |files, _| {
        let new = vec![
            pdf("Blatt.docx", "d2", "neu"),
            pdf("Folien.pptx", "p1", "folien"),
        ];
        save_pdfs(files, new).map(drop)
    },
};

/// Ends the app at every point of the operation. Then the repair at the next start is ended at its first
/// point, then at its second and so on, until it gets through.
fn survives_a_crash_everywhere(scenario: &Scenario, without_swap: bool) {
    set_without_swap(without_swap);
    let start = || {
        let (desk, mut files) = Desk::with_folders(scenario.folders, scenario.files);
        let input = (scenario.prepare)(&mut files);
        (desk, files, input)
    };
    let (desk, mut files, input) = start();
    let before = desk.all();
    (scenario.run)(&mut files, input).unwrap();
    let after = desk.all();
    assert_ne!(before, after);

    let mut outcomes = [0, 0];
    for point in 0.. {
        let (desk, mut files, input) = start();
        let crashed = crash_at(point, || (scenario.run)(&mut files, input).unwrap());
        drop(files);
        for repair in 0.. {
            if !crash_at(repair, || drop(desk.open().unwrap())) {
                break;
            }
        }
        let mut files = desk.open().unwrap();
        let found = desk.all();
        assert!(files.history.unsettled_answers().unwrap().is_empty());
        if found == after {
            outcomes[1] += 1;
        } else {
            assert_eq!(found, before, "after a crash at point {point}");
            outcomes[0] += 1;
            // The finished work was not lost.
            (scenario.run)(&mut files, input).unwrap();
            assert_eq!(desk.all(), after);
        }
        let folder = files.list().unwrap();
        for file in folder.found.files.iter().chain(&folder.gone) {
            let events = file.document.map(|_| history(&mut files, &file.name));
            let outside = |(event, _): &(Event, _)| matches!(event, Event::Outside | Event::Kept);
            assert!(!events.iter().flatten().any(outside), "{events:?}");
        }
        if !crashed {
            assert!(outcomes[0] > 5 && outcomes[1] > 1, "{outcomes:?}");
            return;
        }
    }
}

#[test]
fn survives_a_crash_while_saving() {
    survives_a_crash_everywhere(&SAVE, false);
}

#[test]
fn survives_a_crash_while_saving_without_swap() {
    survives_a_crash_everywhere(&SAVE, true);
}

#[test]
fn survives_a_crash_while_undoing() {
    survives_a_crash_everywhere(&UNDO, false);
}

#[test]
fn survives_a_crash_while_undoing_without_swap() {
    survives_a_crash_everywhere(&UNDO, true);
}

#[test]
fn survives_a_crash_while_moving_to_another_folder() {
    survives_a_crash_everywhere(&SAVE_ACROSS, false);
    survives_a_crash_everywhere(&UNDO_ACROSS, false);
}

#[test]
fn survives_a_crash_while_moving_to_another_folder_without_swap() {
    survives_a_crash_everywhere(&SAVE_ACROSS, true);
    survives_a_crash_everywhere(&UNDO_ACROSS, true);
}

#[test]
fn survives_a_crash_while_tidying() {
    survives_a_crash_everywhere(&TIDY, false);
    survives_a_crash_everywhere(&UNDO_TIDY, false);
}

#[test]
fn survives_a_crash_while_tidying_without_swap() {
    survives_a_crash_everywhere(&TIDY, true);
    survives_a_crash_everywhere(&UNDO_TIDY, true);
}

#[test]
fn survives_a_crash_while_saving_pdfs() {
    survives_a_crash_everywhere(&PDFS, false);
    survives_a_crash_everywhere(&PDFS, true);
}

#[test]
fn survives_a_crash_while_restoring() {
    survives_a_crash_everywhere(&RESTORE, false);
    survives_a_crash_everywhere(&RESTORE, true);
}

fn is_in_history(files: &Files, text: &str) -> bool {
    let version = version_of(text.as_bytes());
    let documents = files.history.documents().unwrap();
    let mut entries = documents
        .iter()
        .flat_map(|document| files.history.entries(document.id).unwrap());
    entries.any(|entry| {
        entry.version.as_ref() == Some(&version) && files.history.content(&version).is_ok()
    })
}

/// One of each kind of change. Another file is changed before it and has to be taken back with it.
fn survives_the_teacher(across: bool, undoing: bool, without_swap: bool) {
    let (scenario, other, names): (_, fn() -> Change, &[&str]) = match across {
        false => (
            &SAVE,
            || edit("e", "e1", "e2"),
            &["a", "Neu/Tief/d", "Ordner/b", "Neu/b", "c", "Weiter/c"],
        ),
        true => (
            &SAVE_ACROSS,
            || edit("Zwei/c", "c1", "c2"),
            &["Eins/a", "Zwei/a", "Eins/b", "Zwei/b"],
        ),
    };
    let change = |name: &str| match name {
        "Eins/a" | "Zwei/a" => rename("Eins/a", "a1", "Zwei/a", None),
        "Eins/b" | "Zwei/b" => rename("Eins/b", "b1", "Zwei/b", Some("b2")),
        "a" => edit("a", "a1", "a2"),
        "Neu/Tief/d" => create("Neu/Tief/d", "d1"),
        "Ordner/b" | "Neu/b" => rename("Ordner/b", "b1", "Neu/b", None),
        _ => rename("c", "c1", "Weiter/c", Some("c2")),
    };
    let changes = |name: &str| vec![other(), change(name)];
    survives_the_teacher_at(scenario, names, changes, undoing, without_swap);
}

/// The teacher saves, replaces or deletes a file at every point of saving and undoing. Nothing they wrote
/// may be missing afterwards, and the other files have their old or their new content.
fn survives_the_teacher_at(
    scenario: &Scenario,
    names: &[&str],
    changes: impl Fn(&str) -> Vec<Change>,
    undoing: bool,
    without_swap: bool,
) {
    const TEXT: &str = "von der Lehrkraft";
    let actions: [fn(&Path); 3] = [
        |file| fs::write(file, TEXT).unwrap(),
        |file| {
            // As Office saves: under another name first.
            let other = file.with_file_name("Office.tmp");
            fs::write(&other, TEXT).unwrap();
            fs::rename(other, file).unwrap();
        },
        |file| drop(fs::remove_file(file)),
    ];
    set_without_swap(without_swap);
    for &name in names {
        for (kind, action) in actions.into_iter().enumerate() {
            for point in 0.. {
                let (desk, mut files) = Desk::with_folders(scenario.folders, scenario.files);
                let answer = files.prepare("", changes(name)).unwrap();
                if undoing {
                    files.save(answer).unwrap();
                }
                let old = desk.all();
                let file = desk.folder.path().join(name);
                let passed = Rc::new(Cell::new(0));
                let acted = Rc::new(Cell::new(false));
                let overwritten = Rc::new(RefCell::new(None));
                let (counter, done, by_teacher) =
                    (passed.clone(), acted.clone(), overwritten.clone());
                at_every_point(Some(Box::new(move || {
                    if counter.get() == point && file.parent().unwrap().is_dir() {
                        *by_teacher.borrow_mut() = fs::read_to_string(&file).ok();
                        action(&file);
                        done.set(true);
                    }
                    counter.set(counter.get() + 1);
                })));
                let result = match undoing {
                    true => files.undo(answer),
                    false => files.save(answer),
                };
                at_every_point(None);
                let case = format!("{name}, action {kind}, point {point}: {result:?}");
                assert_ne!(result, Err(Problem::Unfinished), "{case}");

                files.list().unwrap();
                let all = desk.all();
                assert!(
                    !all.keys().any(|name| name.ends_with(".tmp")),
                    "{case}: {all:?}"
                );
                if acted.get() && kind < 2 {
                    // Undoing takes the file back on purpose, but keeps the text in the history.
                    let kept = all.values().any(|text| text == TEXT)
                        || undoing && is_in_history(&files, TEXT);
                    assert!(kept, "{case}: {all:?}");
                    // It was undone knowingly and not swept away in the last moment.
                    let newest = files
                        .history
                        .documents()
                        .unwrap()
                        .into_iter()
                        .any(|document| {
                            let entries = files.history.entries(document.id).unwrap();
                            entries[0].version == Some(version_of(TEXT.as_bytes()))
                        });
                    assert!(!newest || all.values().any(|text| text == TEXT), "{case}");
                }
                for text in old.values().filter(|text| *text != "folder") {
                    let kept = all.values().any(|found| found == text)
                        || overwritten.borrow().as_ref() == Some(text)
                        || is_in_history(&files, text);
                    assert!(kept, "{case}: {text} is lost");
                }
                if result.is_err() {
                    // On macOS both spellings are the same file, so the teacher wrote into the original one.
                    let is_other = |path: &str| match cfg!(target_os = "macos") {
                        true => names::comparable(path) != names::comparable(name),
                        false => path != name,
                    };
                    for (path, text) in old.iter().filter(|(path, _)| is_other(path)) {
                        assert_eq!(all.get(path), Some(text), "{case}: {path}");
                    }
                }
                if passed.get() <= point {
                    break;
                }
            }
        }
    }
}

#[test]
fn survives_the_teacher_while_saving() {
    survives_the_teacher(false, false, false);
}

#[test]
fn survives_the_teacher_while_saving_without_swap() {
    survives_the_teacher(false, false, true);
}

#[test]
fn survives_the_teacher_while_moving_to_another_folder() {
    survives_the_teacher(true, false, false);
    survives_the_teacher(true, true, false);
}

#[test]
fn survives_the_teacher_while_moving_to_another_folder_without_swap() {
    survives_the_teacher(true, false, true);
    survives_the_teacher(true, true, true);
}

#[test]
fn survives_the_teacher_while_tidying() {
    let names = [
        "Alt/Tief/karte.pdf",
        "Neu/Karte.pdf",
        "Alt/Kopie.pdf",
        "u\u{308}bung.docx",
        "Übung.docx",
    ];
    let changes = |_: &str| {
        vec![
            edit("Bleibt/Plan.docx", "p1", "p2"),
            rename("Alt/Tief/karte.pdf", "k1", "Neu/Karte.pdf", None),
            remove_copy("Alt/Kopie.pdf", "k1", "Alt/Tief/karte.pdf"),
            rename("u\u{308}bung.docx", "u1", "Übung.docx", None),
        ]
    };
    for (undoing, without_swap) in [(false, false), (false, true), (true, false), (true, true)] {
        survives_the_teacher_at(&TIDY, &names, changes, undoing, without_swap);
    }
}

/// The app moves the first text aside, and before it can put it back, the teacher saves a second one.
#[test]
fn survives_a_teacher_who_saves_twice() {
    for (without_swap, gap) in (1..12).flat_map(|gap| [(false, gap), (true, gap)]) {
        set_without_swap(without_swap);
        for point in 0.. {
            let (desk, mut files) = Desk::new(&[("a", "1")]);
            let answer = files.prepare("", vec![edit("a", "1", "2")]).unwrap();
            let file = desk.folder.path().join("a");
            let passed = Rc::new(Cell::new(0));
            let overwritten = Rc::new(Cell::new(false));
            let (counter, by_teacher) = (passed.clone(), overwritten.clone());
            at_every_point(Some(Box::new(move || {
                if counter.get() == point {
                    fs::write(&file, "erster Text").unwrap();
                } else if counter.get() == point + gap {
                    let first = fs::read_to_string(&file).is_ok_and(|text| text == "erster Text");
                    by_teacher.set(first);
                    let other = file.with_file_name("Office.tmp");
                    fs::write(&other, "zweiter Text").unwrap();
                    fs::rename(other, &file).unwrap();
                }
                counter.set(counter.get() + 1);
            })));
            let result = files.save(answer);
            at_every_point(None);
            let case = format!("points {point} and {gap} more: {result:?}");
            files.list().unwrap();
            if passed.get() <= point + gap {
                break;
            }
            assert_eq!(desk.read("a"), "zweiter Text", "{case}");
            assert!(
                overwritten.get() || is_in_history(&files, "erster Text"),
                "{case}"
            );
        }
    }
}

#[test]
fn survives_the_teacher_while_undoing() {
    survives_the_teacher(false, true, false);
}

#[test]
fn survives_the_teacher_while_undoing_without_swap() {
    survives_the_teacher(false, true, true);
}

/// The app ends while saving, and the teacher saves before it is started again. By chance the text can be the
/// same as the agent's.
#[test]
fn survives_a_teacher_who_saves_before_the_next_start() {
    for (without_swap, text) in [
        (false, "Lehrkraft"),
        (true, "Lehrkraft"),
        (false, "2"),
        (true, "2"),
    ] {
        set_without_swap(without_swap);
        for point in 0.. {
            let (desk, mut files) = Desk::new(&[("a", "1")]);
            let answer = files.prepare("", vec![edit("a", "1", "2")]).unwrap();
            if !crash_at(point, || files.save(answer).unwrap()) {
                break;
            }
            drop(files);
            let by_teacher = desk.all().get("a").is_some_and(|text| text == "1");
            desk.write("a", text);
            let mut files = desk.open().unwrap();
            files.list().unwrap();
            let case = format!("point {point}, {text}: {:?}", desk.all());
            assert!(
                files.history.unsettled_answers().unwrap().is_empty(),
                "{case}"
            );
            assert_eq!(desk.all().len(), 1, "{case}");
            assert!(desk.read("a") == text || text == "2", "{case}");
            // The teacher overwrote the original only if it still lay under its name.
            let original = by_teacher || desk.read("a") == "1" || is_in_history(&files, "1");
            assert!(original, "{case}");
        }
    }
}

/// The app ends while saving, the teacher saves while the next start repairs it, and that ends as well.
#[test]
fn survives_the_teacher_and_a_crash_while_repairing() {
    for without_swap in [false, true] {
        set_without_swap(without_swap);
        let mut repairs = 0;
        for point in 0.. {
            let mut crashed = false;
            for edit_at in 0.. {
                let (desk, mut files) = Desk::new(&[("a", "1")]);
                let answer = files.prepare("", vec![edit("a", "1", "2")]).unwrap();
                crashed = crash_at(point, || files.save(answer).unwrap());
                drop(files);
                let file = desk.folder.path().join("a");
                // Whether the teacher acted, and whether that overwrote the original.
                let acted = Rc::new(Cell::new(None));
                let (action, mut passed) = (acted.clone(), 0);
                at_every_point(Some(Box::new(move || {
                    if passed == edit_at {
                        let before = fs::read_to_string(&file);
                        action.set(Some(before.is_ok_and(|text| text == "1")));
                        fs::write(&file, "Lehrkraft").unwrap();
                    } else if passed == edit_at + 1 {
                        std::panic::resume_unwind(Box::new("the second end"));
                    }
                    passed += 1;
                })));
                let _ = catch_unwind(AssertUnwindSafe(|| drop(desk.open().unwrap())));
                at_every_point(None);
                let Some(by_teacher) = acted.get() else {
                    break;
                };
                repairs += 1;
                let mut files = desk.open().unwrap();
                files.list().unwrap();
                let case = format!("points {point} and {edit_at}: {:?}", desk.all());
                assert!(
                    files.history.unsettled_answers().unwrap().is_empty(),
                    "{case}"
                );
                assert_eq!(desk.all().len(), 1, "{case}");
                let kept = desk.read("a") == "Lehrkraft" || is_in_history(&files, "Lehrkraft");
                assert!(kept, "{case}");
                let original = by_teacher || desk.read("a") == "1" || is_in_history(&files, "1");
                assert!(original, "{case}");
            }
            if !crashed {
                break;
            }
        }
        assert!(repairs > 5, "{repairs}");
    }
}

/// A folder in which nothing can be renamed or deleted stands for a file that is locked just then.
#[cfg(unix)]
#[test]
fn tries_again_when_repairing_fails() {
    use super::history::AnswerState;
    use std::os::unix::fs::PermissionsExt;
    let mut seen = [false, false];
    for point in 0.. {
        let (desk, mut files) = Desk::new(&[("a", "0"), ("b", "1")]);
        save(&mut files, vec![edit("a", "0", "1")]).unwrap();
        let answer = files.prepare("", vec![edit("a", "1", "2")]).unwrap();
        let other = files.prepare("", vec![edit("b", "1", "2")]).unwrap();
        let crashed = crash_at(point, || files.save(answer).unwrap());
        drop(files);
        if !crashed {
            break;
        }
        let lock = |mode| {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(desk.folder.path(), mode).unwrap();
        };
        let left = desk.all().len() > 2;
        lock(0o500);
        let mut files = desk.open().unwrap();
        let state = files.history.answer(answer).unwrap().unwrap().state;
        assert!(!files.list().unwrap().found.files.is_empty());
        let _ = files.open_file("a");
        match state {
            AnswerState::Saving if left => {
                seen[0] = true;
                assert_eq!(files.save(other), Err(Problem::Unfinished));
                lock(0o700);
                files.save(other).unwrap();
                assert_eq!(desk.read("a"), "1");
            }
            AnswerState::Tidying if left => {
                seen[1] = true;
                assert_eq!(
                    files.save(other),
                    Err(Problem::Failed),
                    "nothing can be written"
                );
                lock(0o700);
                files.save(other).unwrap();
                assert_eq!(desk.read("a"), "2");
            }
            _ => lock(0o700),
        }
        files.list().unwrap();
        assert_eq!(desk.all().len(), 2, "{:?}", desk.all());
        let events = history(&mut files, "a");
        assert!(
            events
                .iter()
                .all(|(event, _)| !matches!(event, Event::Outside | Event::Kept)),
            "{events:?}"
        );
    }
    assert_eq!(seen, [true, true]);
}

/// Lets time pass for everything in the history so far.
fn wait_days(desk: &Desk, days: u32) {
    let database = rusqlite::Connection::open(desk.data.path().join("history.db")).unwrap();
    let query = "UPDATE entries SET at = at - ?";
    database.execute(query, [days * 24 * 60 * 60]).unwrap();
}

fn restart(desk: &Desk, files: Lessons) -> Lessons {
    drop(files);
    desk.open().unwrap()
}

/// The contents that the app keeps, in the order of the alphabet.
fn kept(desk: &Desk) -> Vec<String> {
    let versions = fs::read_dir(desk.data.path().join("versions")).unwrap();
    let mut kept: Vec<_> = versions
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    kept.sort();
    kept
}

#[test]
fn forgets_versions_a_school_year_after_they_were_replaced() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    let old = save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    save(&mut files, vec![edit("a", "2", "3")]).unwrap();
    wait_days(&desk, 399);
    let mut files = restart(&desk, files);
    assert_eq!(history(&mut files, "a").len(), 3);
    assert_eq!(kept(&desk), ["1", "2", "3"]);

    wait_days(&desk, 2);
    let recent = save(&mut files, vec![edit("a", "3", "4")]).unwrap();
    let mut files = restart(&desk, files);
    // "3" is as old as "2", but was only replaced now.
    let expected = [some(Event::Edited, "4"), some(Event::Edited, "3")];
    assert_eq!(history(&mut files, "a"), expected);
    assert_eq!(kept(&desk), ["3", "4"]);
    files.undo(recent).unwrap();
    assert_eq!(desk.read("a"), "3");
    assert!(files.list().unwrap().last_change.is_none());
    assert_eq!(files.undo(old), Err(Problem::Unknown));
}

#[test]
fn keeps_the_newest_version_of_every_document() {
    let (desk, mut files) = Desk::new(&[("a", "a1"), ("b", "b1")]);
    save(
        &mut files,
        vec![edit("a", "a1", "a2"), edit("b", "b1", "b2")],
    )
    .unwrap();
    let created = save(&mut files, vec![create("c", "c1")]).unwrap();
    files.undo(created).unwrap();
    desk.delete("a");
    wait_days(&desk, 1000);
    let mut files = restart(&desk, files);
    assert_eq!(kept(&desk), ["a2", "b2", "c1"]);
    for (name, text) in [("a", "a2"), ("c", "c1")] {
        restore(&mut files, name, text).unwrap();
        assert_eq!(desk.read(name), text);
    }
}

/// The app can take a content aside that never replaced the version in the folder, see `History::keep`.
#[test]
fn keeps_the_version_in_the_folder_when_a_newer_one_was_taken_aside() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    let aside = files.history.store(b"Lehrkraft").unwrap();
    let path = files.locate("a").unwrap();
    files.history.keep(&path, &aside).unwrap();
    wait_days(&desk, 1000);
    let mut files = restart(&desk, files);
    let before = [some(Event::Kept, "Lehrkraft"), some(Event::Edited, "2")];
    assert_eq!(history(&mut files, "a"), before);
    // The teacher replaces the version in the folder only now, so it stays for another year.
    desk.write("a", "3");
    files.list().unwrap();
    let mut files = restart(&desk, files);
    assert_eq!(history(&mut files, "a")[0], some(Event::Outside, "3"));
    assert_eq!(history(&mut files, "a")[1..], before);
    restore(&mut files, "a", "2").unwrap();
    assert_eq!(desk.read("a"), "2");
}

/// The folder is on a drive that is not there at the start.
#[test]
fn keeps_what_an_unfinished_answer_needs() {
    for point in 0.. {
        let (desk, mut files) = Desk::new(&[("a", "1")]);
        let answer = files.prepare("", vec![edit("a", "1", "2")]).unwrap();
        let crashed = crash_at(point, || files.save(answer).unwrap());
        drop(files);
        wait_days(&desk, 1000);
        let away = desk.data.path().join("weg");
        fs::rename(desk.folder.path(), &away).unwrap();
        drop(desk.open().unwrap());
        fs::rename(&away, desk.folder.path()).unwrap();
        let mut files = desk.open().unwrap();
        if desk.read("a") == "1" {
            files.save(answer).unwrap();
        }
        assert_eq!(desk.read("a"), "2", "point {point}");
        assert_eq!(desk.all().len(), 1, "point {point}");
        if !crashed {
            return;
        }
    }
}

#[test]
fn keeps_all_entries_of_an_answer_that_is_not_tidied_up() {
    use super::history::AnswerState;
    let (desk, mut files) = Desk::new(&[("a", "a1"), ("b", "b1")]);
    let changes = vec![edit("a", "a1", "a2"), edit("b", "b1", "b2")];
    let answer = save(&mut files, changes).unwrap();
    desk.write("a", "a3");
    files.list().unwrap();
    let state = AnswerState::Tidying;
    files.history.set_state(answer, state).unwrap();
    wait_days(&desk, 1000);
    let away = desk.data.path().join("weg");
    fs::rename(desk.folder.path(), &away).unwrap();
    let files = restart(&desk, files);
    // Undoing matches them with the plan of the answer one by one.
    assert_eq!(files.history.documents_of(answer).unwrap().len(), 2);
    fs::rename(&away, desk.folder.path()).unwrap();
    restart(&desk, files);
    assert_eq!(kept(&desk), ["a3", "b2"]);
}

#[test]
fn starts_when_an_old_content_cannot_be_deleted() {
    let (desk, mut files) = Desk::new(&[]);
    let answer = files.prepare("", vec![create("a", "1")]).unwrap();
    files.discard(answer).unwrap();
    // A folder cannot be deleted like a file.
    let stuck = desk.data.path().join("versions/fest");
    fs::create_dir(&stuck).unwrap();
    restart(&desk, files);
    fs::remove_dir(&stuck).unwrap();
    assert!(kept(&desk).is_empty());
}

#[test]
fn keeps_what_a_waiting_answer_needs_until_it_is_given_up() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    let saved = files.prepare("", vec![edit("a", "2", "3")]).unwrap();
    let given_up = files.prepare("", vec![edit("a", "2", "4")]).unwrap();
    wait_days(&desk, 1000);
    let mut files = restart(&desk, files);
    assert_eq!(kept(&desk), ["2", "3", "4"]);
    files.discard(given_up).unwrap();
    let mut files = restart(&desk, files);
    assert_eq!(kept(&desk), ["2", "3"]);
    files.save(saved).unwrap();
    assert_eq!(desk.read("a"), "3");
}

#[test]
fn keeps_a_content_that_another_document_still_needs() {
    let (desk, mut files) = Desk::new(&[("a", "gleich"), ("b", "gleich")]);
    save(&mut files, vec![edit("a", "gleich", "a2")]).unwrap();
    wait_days(&desk, 1000);
    save(&mut files, vec![edit("b", "gleich", "b2")]).unwrap();
    let mut files = restart(&desk, files);
    assert_eq!(history(&mut files, "a"), [some(Event::Edited, "a2")]);
    assert_eq!(kept(&desk), ["a2", "b2", "gleich"]);
    restore(&mut files, "b", "gleich").unwrap();
    assert_eq!(desk.read("b"), "gleich");
}

#[test]
fn survives_a_crash_while_forgetting() {
    for point in 0.. {
        let (desk, mut files) = Desk::new(&[("a", "1"), ("b", "1")]);
        let changes = vec![edit("a", "1", "2"), edit("b", "1", "2")];
        save(&mut files, changes).unwrap();
        save(&mut files, vec![edit("a", "2", "3")]).unwrap();
        wait_days(&desk, 1000);
        save(&mut files, vec![edit("b", "2", "4")]).unwrap();
        let waiting = files.prepare("", vec![edit("a", "3", "5")]).unwrap();
        let given_up = files.prepare("", vec![edit("a", "3", "6")]).unwrap();
        files.discard(given_up).unwrap();
        drop(files);
        let crashed = crash_at(point, || drop(desk.open().unwrap()));
        // Every version that is still in the history has its content.
        let database = rusqlite::Connection::open(desk.data.path().join("history.db")).unwrap();
        let mut offered = database
            .prepare("SELECT version FROM entries WHERE version IS NOT NULL")
            .unwrap();
        for version in offered.query_map([], |row| row.get(0)).unwrap() {
            let version: String = version.unwrap();
            let content = desk.data.path().join("versions").join(&version);
            assert!(content.is_file(), "point {point}: {version}");
        }
        let mut files = desk.open().unwrap();
        assert_eq!(kept(&desk), ["2", "3", "4", "5"], "point {point}");
        assert_eq!(history(&mut files, "a"), [some(Event::Edited, "3")]);
        let expected = [some(Event::Edited, "4"), some(Event::Edited, "2")];
        assert_eq!(history(&mut files, "b"), expected);
        files.save(waiting).unwrap();
        assert_eq!(desk.read("a"), "5");
        if !crashed {
            assert!(point > 2, "{point}");
            return;
        }
    }
}

/// Folders of several classes beside each other, and the app's data.
struct School {
    root: TempDir,
    files: Files,
}

impl School {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let school = Self {
            files: Files::open(&root.path().join("data")).unwrap(),
            root,
        };
        for (path, text) in files {
            fs::create_dir_all(school.path(path).parent().unwrap()).unwrap();
            school.write(path, text);
        }
        school
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.path(path), text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }

    /// A class with these folders.
    fn class(&mut self, folders: &[&str]) -> u32 {
        self.of_kind(ClassKind::Class, folders)
    }

    fn of_kind(&mut self, kind: ClassKind, folders: &[&str]) -> u32 {
        let made = self.files.create_class(&self.path(folders[0]), kind);
        let id = made.unwrap().id;
        for folder in &folders[1..] {
            self.files.link_folder(id, &self.path(folder)).unwrap();
        }
        id
    }

    fn save(&mut self, class: u32, changes: Vec<Change>) -> Result<u32, Problem> {
        let answer = self.files.prepare(class, "", changes)?;
        self.files.save(class, answer).map(|()| answer)
    }

    fn last(&mut self, class: u32) -> Option<u32> {
        let last = self.files.list(class).unwrap().last_change;
        last.map(|change| change.answer)
    }

    /// All paths that the window shows.
    fn listed(&mut self, class: u32) -> Vec<String> {
        let files = self.files.list(class).unwrap().found.files.into_iter();
        let mut listed: Vec<_> = files.map(|file| file.path()).collect();
        listed.sort();
        listed
    }

    fn folders(&self, class: u32) -> Vec<String> {
        let folders = self.files.class(class).unwrap().folders.into_iter();
        folders.map(|folder| folder.name).collect()
    }

    /// Ends the app and starts it again.
    fn restart(self) -> Self {
        let Self { root, files } = self;
        drop(files);
        let files = Files::open(&root.path().join("data")).unwrap();
        Self { root, files }
    }
}

fn unreadable(names: &[&str]) -> Problem {
    Problem::FolderUnreadable(named(names))
}

#[test]
fn works_on_two_classes_in_turn() {
    let mut school = School::new(&[("8b/a", "1"), ("9c/a", "1"), ("Noten/8b", "geheim")]);
    let (first, second) = (school.class(&["8b"]), school.class(&["9c"]));
    let one = school.save(first, vec![edit("8b/a", "1", "8b")]).unwrap();
    let two = school.save(second, vec![edit("9c/a", "1", "9c")]).unwrap();
    let three = school.save(first, vec![create("8b/b", "neu")]).unwrap();
    assert_eq!(school.listed(first), ["8b/a", "8b/b"]);
    assert_eq!(school.listed(second), ["9c/a"]);
    assert_eq!(school.last(first), Some(three));
    assert_eq!(school.last(second), Some(two));

    // Neither class reaches the other one, nor what lies beside both.
    let not_allowed = |problem: Option<Problem>| {
        assert!(
            matches!(problem, Some(Problem::NotAllowed(_))),
            "{problem:?}"
        );
    };
    for path in ["9c/a", "Noten/8b", "8b/../9c/a", "8b", "a"] {
        not_allowed(school.files.open_file(first, path).err());
        not_allowed(school.files.locate(first, path).err());
        not_allowed(school.save(first, vec![create(path, "x")]).err());
        not_allowed(
            school
                .save(first, vec![rename("8b/a", "8b", path, None)])
                .err(),
        );
    }
    let files = &mut school.files;
    let of_second = files.list(second).unwrap().found.files[0].document.unwrap();
    let entry = files.entries(second, of_second).unwrap()[1].id;
    assert_eq!(
        files.entries(first, of_second).err(),
        Some(Problem::Unknown)
    );
    assert_eq!(files.restore(first, entry), Err(Problem::Unknown));
    assert_eq!(files.undo(first, two), Err(Problem::Unknown));
    let waiting = files.prepare(second, "", vec![create("9c/b", "")]);
    let waiting = waiting.unwrap();
    assert_eq!(files.save(first, waiting), Err(Problem::Unknown));
    assert_eq!(files.discard(first, waiting), Err(Problem::Unknown));

    school.files.undo(second, two).unwrap();
    school.files.undo(first, three).unwrap();
    school.files.undo(first, one).unwrap();
    assert_eq!(
        (school.read("8b/a"), school.read("9c/a")),
        ("1".into(), "1".into())
    );
    assert_eq!((school.last(first), school.last(second)), (None, None));
}

#[test]
fn tells_files_with_the_same_name_in_two_folders_apart() {
    let files = [
        ("A/Material/Karte", "a"),
        ("B/Material/Karte", "b"),
        ("B/x", "x"),
    ];
    let mut school = School::new(&files);
    let class = school.class(&["A/Material", "B/Material"]);
    assert_eq!(school.folders(class), ["Material", "Material (2)"]);
    let both = ["Material (2)/Karte", "Material/Karte"];
    assert_eq!(school.listed(class), both);
    let opened = school.files.open_file(class, both[0]).unwrap();
    assert_eq!(
        (opened.path.as_str(), opened.file.bytes),
        (both[0], b"b".to_vec())
    );
    let found = school.files.search(class, "karte").unwrap().files;
    assert_eq!(found.len(), 2);
    assert!(
        school
            .files
            .search(class, "material")
            .unwrap()
            .files
            .is_empty()
    );

    let changes = vec![edit(both[0], "b", "b2"), edit(both[1], "a", "a2")];
    let answer = school.save(class, changes).unwrap();
    let contents =
        |school: &School| ["A", "B"].map(|one| school.read(&format!("{one}/Material/Karte")));
    assert_eq!(contents(&school), ["a2", "b2"]);
    let taken = school.save(class, vec![rename(both[0], "b2", both[1], None)]);
    assert_eq!(taken, Err(Problem::NameTaken(named(&[both[1]]))));
    school.files.undo(class, answer).unwrap();
    assert_eq!(contents(&school), ["a", "b"]);

    // A file goes to the other folder and takes its history along.
    let moved = vec![rename(both[0], "b", "Material/Alt/Karte", None)];
    let moved = school.save(class, moved).unwrap();
    assert!(!school.path("B/Material/Karte").exists());
    let listed = school.files.list(class).unwrap();
    assert!(listed.gone.is_empty(), "{listed:?}");
    let there = listed
        .found
        .files
        .iter()
        .find(|file| file.folder == "Material/Alt");
    let document = there.unwrap().document.unwrap();
    assert_eq!(school.files.entries(class, document).unwrap().len(), 4);
    school.files.undo(class, moved).unwrap();
    assert_eq!(contents(&school), ["a", "b"]);
    assert!(!school.path("A/Material/Alt").exists());
}

/// Two folders can be on two drives, where renaming does not work. Another name for the same content shows whether a file
/// was renamed or copied.
#[test]
fn copies_a_file_into_another_folder_and_renames_it_within_one() {
    let files = [("A/a", "1"), ("A/b", "1"), ("B/x", "")];
    let mut school = School::new(&files);
    let class = school.class(&["A", "B"]);
    for name in ["a", "b"] {
        let from = school.path(&format!("A/{name}"));
        fs::hard_link(from, school.path(&format!("link {name}"))).unwrap();
    }
    let moves = vec![
        rename("A/a", "1", "B/a", None),
        rename("A/b", "1", "A/c", None),
    ];
    let answer = school.save(class, moves).unwrap();
    school.write("B/a", "neu");
    school.write("A/c", "neu");
    assert_eq!([school.read("link a"), school.read("link b")], ["1", "neu"]);
    // The same on the way back.
    fs::hard_link(school.path("B/a"), school.path("link c")).unwrap();
    school.files.undo(class, answer).unwrap();
    assert_eq!([school.read("A/a"), school.read("A/b")], ["neu", "neu"]);
    school.write("A/a", "zurück");
    assert_eq!(school.read("link c"), "neu");
}

#[test]
fn removing_a_class_or_a_folder_leaves_files_and_histories() {
    let mut school = School::new(&[("8b/a", "1"), ("Extra/b", "1")]);
    let class = school.class(&["8b", "Extra"]);
    let both = school
        .save(
            class,
            vec![edit("8b/a", "1", "2"), edit("Extra/b", "1", "2")],
        )
        .unwrap();
    let one = school.save(class, vec![edit("8b/a", "2", "3")]).unwrap();
    school.files.unlink_folder(class, "Extra").unwrap();
    assert_eq!(school.folders(class), ["8b"]);
    assert_eq!(school.listed(class), ["8b/a"]);
    let refused = school.files.open_file(class, "Extra/b").err();
    assert_eq!(refused, Some(Problem::NotAllowed(named(&["Extra/b"]))));
    assert_eq!(
        school.files.unlink_folder(class, "8b"),
        Err(Problem::Failed)
    );
    school.files.undo(class, one).unwrap();
    // This one also touches a folder that the class does not have any more.
    assert_eq!(school.last(class), None);
    assert_eq!(school.files.undo(class, both), Err(Problem::Unknown));

    school.files.remove_class(class).unwrap();
    assert!(school.files.classes().unwrap().is_empty());
    assert_eq!(school.files.list(class).err(), Some(Problem::Unknown));
    assert_eq!(
        school.files.open_file(class, "8b/a").err(),
        Some(Problem::Unknown)
    );
    assert_eq!(school.files.undo(class, both), Err(Problem::Unknown));
    assert_eq!(
        (school.read("8b/a"), school.read("Extra/b")),
        ("2".into(), "2".into())
    );

    let mut school = school.restart();
    let again = school.class(&["Extra", "8b"]);
    assert_ne!(
        again, class,
        "nothing of the old class belongs to a new one"
    );
    assert_eq!(school.last(again), Some(both));
    school.files.undo(again, both).unwrap();
    assert_eq!(
        (school.read("8b/a"), school.read("Extra/b")),
        ("1".into(), "1".into())
    );
}

#[test]
fn links_no_folder_inside_another_one() {
    let mut school = School::new(&[("8b/Globus/a", "1"), ("8bc/a", "1")]);
    let overlaps = |names: &[&str]| Err(Problem::FolderOverlaps(named(names)));
    let class = school.class(&["8b"]);
    let link = |school: &mut School, class, folder: &str| {
        let folder = school.path(folder);
        school.files.link_folder(class, &folder)
    };
    assert_eq!(link(&mut school, class, "8b/Globus"), overlaps(&["8b"]));
    assert_eq!(link(&mut school, class, "8b"), overlaps(&["8b"]));
    assert_eq!(link(&mut school, class, ""), overlaps(&["8b"]));
    assert_eq!(
        link(&mut school, class, "fehlt"),
        Err(unreadable(&["fehlt"]))
    );
    // Only the beginning of the name is the same.
    link(&mut school, class, "8bc").unwrap();
    assert_eq!(school.folders(class), ["8b", "8bc"]);

    // Another class can have a part of it. Both see the same document with the same history.
    let part = school.class(&["8b/Globus"]);
    let answer = school.save(part, vec![edit("Globus/a", "1", "2")]).unwrap();
    assert_eq!(
        (school.last(class), school.last(part)),
        (Some(answer), Some(answer))
    );
    let wide = vec![edit("8b/Globus/a", "2", "3"), create("8b/b", "")];
    let wide = school.save(class, wide).unwrap();
    assert_eq!(
        (school.last(class), school.last(part)),
        (Some(wide), None),
        "taking the older one back would lose the newer one of the other class"
    );
    assert_eq!(school.files.undo(part, wide), Err(Problem::Unknown));
    school.files.undo(class, wide).unwrap();
    assert_eq!(school.last(part), Some(answer));
    school.files.undo(class, answer).unwrap();
    assert_eq!(
        (school.read("8b/Globus/a"), school.last(part)),
        ("1".into(), None)
    );
}

/// With which classes each folder is shared, and which part of it.
fn shared(school: &School, class: u32) -> Vec<Vec<(u32, Option<String>)>> {
    let folders = school.files.class(class).unwrap().folders.into_iter();
    let shared = folders.map(|folder| {
        let shared = folder.shared.into_iter();
        shared.map(|with| (with.class, with.part)).collect()
    });
    shared.collect()
}

#[test]
fn knows_which_folders_other_classes_use_too() {
    let mut school = School::new(&[
        ("8a/a", "1"),
        ("8b/Globus/Karten/a", "1"),
        ("8bc/a", "1"),
        ("Beide/Blatt", "1"),
    ]);
    let first = school.class(&["8a", "Beide"]);
    assert_eq!(shared(&school, first), [vec![], vec![]]);
    let second = school.class(&["8b", "Beide"]);
    let third = school.class(&["8b/Globus/Karten", "8bc", "Beide"]);
    let part = Some("Globus/Karten".to_owned());
    assert_eq!(
        shared(&school, first),
        [vec![], vec![(second, None), (third, None)]]
    );
    assert_eq!(
        shared(&school, second),
        [vec![(third, part)], vec![(first, None), (third, None)]]
    );
    assert_eq!(
        shared(&school, third)[..2],
        [vec![(second, None)], vec![]],
        "8bc only begins like 8b"
    );
    let known = school.files.class(second).unwrap();
    let with = |path: &str| {
        let with = known.shared_with(path).into_iter();
        with.map(|with| with.class).collect::<Vec<_>>()
    };
    assert_eq!(with("Beide/Neu/Blatt"), [first, third]);
    assert_eq!(with("8b/Globus/Karten/a"), [third]);
    for own in ["8b/Globus/a", "8b/Globus/Karten 2/a", "8b/a", "fremd/a"] {
        assert!(with(own).is_empty(), "{own}");
    }

    school.files.rename_class(third, "8c").unwrap();
    let name = |school: &School| {
        let folders = school.files.class(first).unwrap().folders;
        folders[1].shared.last().map(|with| with.name.clone())
    };
    assert_eq!(name(&school), Some("8c".into()));
    // It ends by itself.
    school.files.unlink_folder(second, "Beide").unwrap();
    school.files.remove_class(third).unwrap();
    assert_eq!(shared(&school, first), [vec![], vec![]]);
    assert_eq!(shared(&school, second), [vec![]]);
}

#[test]
fn knows_where_things_for_one_class_go() {
    let mut school = School::new(&[("8a/a", "1"), ("8b/a", "1"), ("Beide/a", "1")]);
    let first = school.class(&["Beide", "8a"]);
    let place = |school: &School, class| school.files.class(class).unwrap().own_place().unwrap();
    assert_eq!(place(&school, first), "Beide");
    let second = school.class(&["Beide"]);
    assert_eq!(place(&school, first), "8a");
    // A name that no folder can have.
    school.files.rename_class(second, "8b/c: Mathe?").unwrap();
    assert_eq!(place(&school, second), "Beide/Nur 8b-c- Mathe-");
    let own = format!("{}/Test", place(&school, second));
    school.save(second, vec![create(&own, "neu")]).unwrap();
    assert_eq!(school.read("Beide/Nur 8b-c- Mathe-/Test"), "neu");
    // Only a part of it is shared.
    let around = school.class(&["8b"]);
    fs::create_dir(school.path("8b/Teil")).unwrap();
    school.class(&["8b/Teil"]);
    assert_eq!(place(&school, around), "8b");
}

#[test]
fn makes_a_folder_for_two_classes() {
    let mut school = School::new(&[("8a/a", "1"), ("8b/a", "1"), ("8a und 8b gemeinsam/x", "1")]);
    let (second, first) = (school.class(&["8b"]), school.class(&["8a"]));
    assert_eq!(
        school.files.make_shared_folder(first, first),
        Err(Problem::Unknown)
    );
    let made = school.files.make_shared_folder(second, first).unwrap();
    assert_eq!(
        made, "8a und 8b gemeinsam (2)",
        "the other one stays as it is"
    );
    assert_eq!(school.folders(first), ["8a", &made]);
    assert_eq!(school.folders(second), ["8b", &made]);
    assert_eq!(shared(&school, first), [vec![], vec![(second, None)]]);
    school
        .save(first, vec![create(&format!("{made}/Blatt"), "neu")])
        .unwrap();
    assert_eq!(
        school.listed(second),
        [format!("{made}/Blatt"), "8b/a".into()]
    );

    // Names that no folder can have.
    school.files.rename_class(first, "8a/c").unwrap();
    school.files.rename_class(second, "8b: Mathe?").unwrap();
    let made = school.files.make_shared_folder(first, second).unwrap();
    assert_eq!(made, "8a-c und 8b- Mathe- gemeinsam");

    // One class has the place around it already.
    let around = school.class(&[""]);
    let made = school.files.make_shared_folder(first, around).unwrap();
    assert_eq!(school.folders(around).len(), 1);
    assert!(school.folders(first).contains(&made));
    let part = (first, Some(made));
    assert!(shared(&school, around)[0].contains(&part));
}

#[test]
fn shares_a_folder_that_is_there() {
    let mut school = School::new(&[("8a/a", "1"), ("8b/a", "1")]);
    let (first, second) = (school.class(&["8a"]), school.class(&["8b"]));
    school.files.share_folder(first, "8a", second).unwrap();
    assert_eq!(school.folders(second), ["8b", "8a"]);
    assert_eq!(school.listed(second), ["8a/a", "8b/a"]);
    assert_eq!(
        school.files.share_folder(first, "8a", second),
        Err(Problem::FolderOverlaps(named(&["8a"])))
    );
    assert_eq!(
        school.files.share_folder(first, "fehlt", second),
        Err(Problem::Unknown)
    );
    fs::rename(school.path("8b"), school.path("weg")).unwrap();
    assert_eq!(
        school.files.share_folder(second, "8b", first),
        Err(unreadable(&["8b"]))
    );
    assert_eq!(
        school.files.make_shared_folder(second, first),
        Err(unreadable(&["8b"]))
    );
    assert_eq!(school.folders(first), ["8a"]);
}

#[test]
fn makes_a_class_with_a_new_folder() {
    let mut school = School::new(&[]);
    // Neither the documents nor the app's own folder in them has to be there.
    let place = school.path("Dokumente/Korrigio Agent");
    let make =
        |files: &mut Files, name| files.create_class_with_folder(&place, name, ClassKind::Area);
    let area = make(&mut school.files, "  Fach-\nbetreuung ").unwrap();
    assert_eq!(
        (area.name.as_str(), area.kind),
        ("Fach- betreuung", ClassKind::Area)
    );
    assert_eq!(school.folders(area.id), ["Fach- betreuung"]);
    assert!(place.join("Fach- betreuung").is_dir());
    let blatt = vec![create("Fach- betreuung/Blatt", "neu")];
    school.save(area.id, blatt).unwrap();

    // What is there already belongs to something else and is never taken.
    let second = make(&mut school.files, "Fach- betreuung").unwrap();
    assert_eq!(second.name, "Fach- betreuung");
    assert_eq!(school.folders(second.id), ["Fach- betreuung (2)"]);
    assert!(school.listed(second.id).is_empty());

    // The class keeps a name that no folder can have.
    let third = make(&mut school.files, "8b: Mathe/Physik").unwrap();
    assert_eq!(third.name, "8b: Mathe/Physik");
    assert_eq!(school.folders(third.id), ["8b- Mathe-Physik"]);

    assert_eq!(make(&mut school.files, " "), Err(Problem::Failed));
    assert_eq!(school.files.classes().unwrap().len(), 3);
}

#[test]
fn leaves_neither_class_nor_folder_when_one_of_them_fails() {
    let mut school = School::new(&[("Datei", "1")]);
    let make = |school: &mut School, place| {
        let place = school.path(place);
        school
            .files
            .create_class_with_folder(&place, "8b", ClassKind::Class)
    };
    assert_eq!(make(&mut school, "Datei"), Err(Problem::NoNewFolder));
    assert!(school.files.classes().unwrap().is_empty());
    let refuse = "CREATE TRIGGER refuse BEFORE INSERT ON folders
                  BEGIN SELECT RAISE(ABORT, 'no'); END";
    school.files.history.database.execute_batch(refuse).unwrap();
    assert_eq!(make(&mut school, "Ort"), Err(Problem::HistoryUnavailable));
    assert!(school.files.classes().unwrap().is_empty());
    assert!(!school.path("Ort/8b").exists());
}

/// Either both classes have the new folder, or none of them and there is no folder.
#[test]
fn leaves_no_folder_when_it_cannot_be_shared() {
    let mut school = School::new(&[("8a/a", "1"), ("8b/a", "1")]);
    let (first, second) = (school.class(&["8a"]), school.class(&["8b"]));
    let refuse = "CREATE TRIGGER refuse BEFORE INSERT ON folders WHEN NEW.class = 2
                  BEGIN SELECT RAISE(ABORT, 'no'); END";
    school.files.history.database.execute_batch(refuse).unwrap();
    assert_eq!(second, 2);
    let refused = school.files.make_shared_folder(first, second);
    assert_eq!(refused, Err(Problem::HistoryUnavailable));
    assert_eq!(school.folders(first), ["8a"]);
    assert!(!school.path("8a und 8b gemeinsam").exists());
}

#[cfg(unix)]
#[test]
fn says_where_no_folder_can_be_made() {
    use std::os::unix::fs::PermissionsExt;
    let mut school = School::new(&[("Laufwerk/8a/a", "1"), ("8b/a", "1")]);
    let (first, second) = (school.class(&["Laufwerk/8a"]), school.class(&["8b"]));
    let drive = school.path("Laufwerk");
    let allow = |mode| {
        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(&drive, mode).unwrap();
    };
    allow(0o555);
    let refused = school.files.make_shared_folder(first, second);
    allow(0o755);
    assert_eq!(refused, Err(Problem::NoFolderBeside(named(&["8a"]))));
    assert_eq!(school.folders(second), ["8b"]);
}

/// Two chats of two classes change the same file one after the other.
#[test]
fn each_class_can_undo_what_is_in_the_shared_folder() {
    let mut school = School::new(&[("8a/Test", "1"), ("8b/Test", "1"), ("Beide/a", "1")]);
    let first = school.class(&["8a", "Beide"]);
    let second = school.class(&["8b", "Beide"]);
    let one = school.save(first, vec![edit("Beide/a", "1", "2")]).unwrap();
    // The other chat still has the old version.
    let late = school.save(second, vec![edit("Beide/a", "1", "x")]);
    assert_eq!(late, Err(Problem::Changed(named(&["Beide/a"]))));
    let two = school
        .save(second, vec![edit("Beide/a", "2", "3")])
        .unwrap();
    assert_eq!([school.last(first), school.last(second)], [Some(two); 2]);
    school.files.undo(first, two).unwrap();
    assert_eq!(school.read("Beide/a"), "2");
    assert_eq!([school.last(first), school.last(second)], [Some(one); 2]);
    school.files.undo(second, one).unwrap();
    assert_eq!(school.read("Beide/a"), "1");

    // A sheet for both and a test for one class in one answer: the other class has to see that there is nothing to take back.
    let older = school
        .save(second, vec![edit("Beide/a", "1", "2")])
        .unwrap();
    let own = school
        .save(second, vec![edit("8b/Test", "1", "2")])
        .unwrap();
    let mixed = vec![edit("Beide/a", "2", "3"), edit("8a/Test", "1", "2")];
    let mixed = school.save(first, mixed).unwrap();
    assert_eq!(school.last(first), Some(mixed));
    assert_eq!(school.last(second), Some(own), "it has no file in common");
    school.files.undo(second, own).unwrap();
    assert_eq!(school.last(second), None);
    school.files.undo(first, mixed).unwrap();
    assert_eq!(school.last(second), Some(older));

    // An answer that is held back holds back older ones to its other files.
    let own = school
        .save(second, vec![edit("8b/Test", "1", "2")])
        .unwrap();
    assert_eq!(school.last(second), Some(own));
    let both = vec![edit("Beide/a", "2", "4"), edit("8b/Test", "2", "4")];
    let both = school.save(second, both).unwrap();
    let mixed = vec![edit("Beide/a", "4", "5"), edit("8a/Test", "1", "5")];
    school.save(first, mixed).unwrap();
    assert_eq!(
        school.last(second),
        None,
        "{both} changed 8b/Test after {own}"
    );

    // When the folder is no longer shared, its file and its changes are gone from this class.
    school.files.unlink_folder(second, "Beide").unwrap();
    assert_eq!(school.listed(second), ["8b/Test"]);
    assert_eq!(school.read("Beide/a"), "5");
}

#[test]
fn goes_on_with_the_other_folders_when_one_is_missing() {
    let mut school = School::new(&[("8b/a", "1"), ("Stick/b", "1"), ("Fremd/b", "1")]);
    let class = school.class(&["8b", "Stick"]);
    let changes = vec![edit("Stick/b", "1", "2"), create("Stick/Neu/c", "1")];
    let answer = school.save(class, changes).unwrap();
    let entry = {
        let listed = school.files.list(class).unwrap();
        let file = listed.found.files.iter().find(|file| file.name == "b");
        let document = file.unwrap().document.unwrap();
        school.files.entries(class, document).unwrap()[1].id
    };
    let created = school.save(class, vec![create("Stick/d", "1")]).unwrap();
    let across = vec![edit("8b/a", "1", "2"), create("Stick/e", "")];
    let across = school.files.prepare(class, "", across).unwrap();
    fs::rename(school.path("Stick"), school.path("weg")).unwrap();
    for replaced_by_a_link in [false, true] {
        if replaced_by_a_link {
            link_folder(&school.path("Fremd"), &school.path("Stick"));
        }
        let listed = school.files.list(class).unwrap();
        assert_eq!(listed.found.missing, ["Stick"]);
        let gone = |file: &ListedFile| file.folder.starts_with("Stick");
        assert!(!listed.gone.iter().any(gone), "{listed:?}");
        assert_eq!(school.listed(class), ["8b/a"]);
        assert_eq!(school.files.search(class, "").unwrap().files.len(), 1);
        let gone = Some(unreadable(&["Stick"]));
        let files = &mut school.files;
        assert_eq!(files.open_file(class, "8b/a").err(), None);
        assert_eq!(files.open_file(class, "Stick/b").err(), gone);
        assert_eq!(files.undo(class, answer).err(), gone);
        assert_eq!(files.undo(class, created).err(), gone);
        assert_eq!(files.restore(class, entry).err(), gone);
        assert_eq!(files.save(class, across).err(), gone);
        assert_eq!(school.save(class, vec![create("Stick/x", "")]).err(), gone);
        assert_eq!(school.read("8b/a"), "1");
        let new = format!("8b/{replaced_by_a_link}");
        school.save(class, vec![create(&new, "")]).unwrap();
        fs::remove_file(school.path(&new)).unwrap();
        assert_eq!(school.path("Stick").exists(), replaced_by_a_link);
    }
    assert_eq!(fs::read_dir(school.path("Fremd")).unwrap().count(), 1);
    // A junction on Windows is a folder.
    let link = school.path("Stick");
    fs::remove_file(&link)
        .or_else(|_| fs::remove_dir(&link))
        .unwrap();
    fs::rename(school.path("weg"), school.path("Stick")).unwrap();
    school.files.save(class, across).unwrap();
    school.files.undo(class, created).unwrap();
    school.files.undo(class, answer).unwrap();
    assert_eq!(
        (school.read("Stick/b"), school.read("8b/a")),
        ("1".into(), "2".into())
    );
}

/// The app ends while it saves into two folders, and one of them is gone at the next start.
#[test]
fn an_unfinished_answer_is_only_in_the_way_of_its_own_folders() {
    let mut unfinished = 0;
    for point in 0.. {
        let mut school = School::new(&[("8b/a", "1"), ("Stick/b", "1"), ("9c/a", "1")]);
        let class = school.class(&["8b", "Stick"]);
        let other = school.class(&["9c"]);
        let changes = vec![edit("8b/a", "1", "2"), edit("Stick/b", "1", "2")];
        let answer = school.files.prepare(class, "", changes).unwrap();
        let files = &mut school.files;
        let crashed = crash_at(point, || files.save(class, answer).unwrap());
        fs::rename(school.path("Stick"), school.path("weg")).unwrap();
        let mut school = school.restart();
        school.save(other, vec![edit("9c/a", "1", "2")]).unwrap();
        assert_eq!(school.files.list(class).unwrap().found.missing, ["Stick"]);
        let is_saving = {
            let state = school.files.history.answer(answer).unwrap().unwrap().state;
            state == super::history::AnswerState::Saving
        };
        let created = school.save(class, vec![create("8b/neu", "")]);
        if is_saving {
            unfinished += 1;
            assert_eq!(created, Err(Problem::Unfinished), "point {point}");
        } else {
            created.unwrap();
        }
        fs::rename(school.path("weg"), school.path("Stick")).unwrap();
        school.files.list(class).unwrap();
        assert!(school.files.history.unsettled_answers().unwrap().is_empty());
        let both = (school.read("8b/a"), school.read("Stick/b"));
        assert_eq!(both.0, both.1, "point {point}");
        if !crashed {
            assert!(unfinished > 5, "{unfinished}");
            return;
        }
    }
}

#[test]
fn names_classes_and_folders() {
    let mut school = School::new(&[(". ~$8b/a", ""), ("Ku\u{308}che/a", ""), ("x/kÜche/a", "")]);
    let class = school.class(&[". ~$8b", "Ku\u{308}che", "x/kÜche"]);
    // macOS often stores "ü" as "u" and two dots, and capital letters make no difference there.
    assert_eq!(school.folders(class), ["8b", "Küche", "kÜche (2)"]);
    assert!(school.files.open_file(class, "8b/a").is_ok());
    assert!(school.files.open_file(class, "Ku\u{308}che/a").is_ok());
    let name = |school: &School| school.files.class(class).unwrap().name;
    assert_eq!(name(&school), "8b");
    school
        .files
        .rename_class(class, "  8b \n Geografie ")
        .unwrap();
    assert_eq!(name(&school), "8b Geografie");
    school.files.rename_class(class, "  ").unwrap();
    assert_eq!(name(&school), "8b Geografie");
    school.files.rename_class(class, &"ä".repeat(200)).unwrap();
    assert_eq!(name(&school).chars().count(), 100);
    assert_eq!(school.files.rename_class(99, "x"), Err(Problem::Unknown));
    let school = school.restart();
    assert_eq!(school.folders(class).len(), 3);
}

fn colours(school: &School) -> Vec<Colour> {
    let classes = school.files.classes().unwrap();
    classes.iter().map(|class| class.colour).collect()
}

/// A class for each of these folders.
fn with_classes(names: &[&str]) -> School {
    let files: Vec<String> = names.iter().map(|name| format!("{name}/a")).collect();
    let files: Vec<_> = files.iter().map(|file| (&**file, "")).collect();
    let mut school = School::new(&files);
    for name in names {
        school.class(&[name]);
    }
    school
}

#[test]
fn every_class_has_a_colour_of_its_own_that_the_teacher_can_change() {
    use Colour::*;
    let names: Vec<String> = (0..13).map(|number| format!("{number} Mathe")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut school = with_classes(&names);
    let mut all = colours(&school);
    assert_eq!(all[..3], [Blue, Orange, Pink]);
    // Only with more classes than colours there is one twice.
    assert_eq!(all.pop(), Some(Blue));
    let is_new = |(index, colour): (usize, &Colour)| !all[..index].contains(colour);
    assert!(all.iter().enumerate().all(is_new), "{all:?}");

    let ids: Vec<u32> = (school.files.classes().unwrap().iter())
        .map(|class| class.id)
        .collect();
    // The colour of a class that is gone is free again.
    school.files.remove_class(ids[2]).unwrap();
    school.files.remove_class(ids[12]).unwrap();
    school.class(&["2 Mathe"]);
    assert_eq!(colours(&school).last(), Some(&Pink));
    // Violet would be the next one, but the teacher takes it for the class with teal, which is free then.
    school.files.remove_class(ids[4]).unwrap();
    school.files.colour_class(ids[9], Violet).unwrap();
    school.files.rename_class(ids[9], "Chor").unwrap();
    school.class(&["4 Mathe"]);
    assert_eq!(colours(&school).last(), Some(&Teal));
    let unknown = school.files.colour_class(99, Blue);
    assert_eq!(unknown, Err(Problem::Unknown));
    let school = school.restart();
    assert_eq!(school.files.class(ids[9]).unwrap().colour, Violet);
}

#[test]
fn gives_colours_to_the_classes_from_before() {
    let school = with_classes(&["a", "b", "c"]);
    let back = "ALTER TABLE classes DROP COLUMN kind; ALTER TABLE classes DROP COLUMN colour; PRAGMA user_version = 3;";
    school.files.history.database.execute_batch(back).unwrap();
    let expected = [Colour::Blue, Colour::Orange, Colour::Pink];
    assert_eq!(colours(&school.restart()), expected);
}

#[test]
fn what_was_there_before_the_areas_are_classes() {
    let mut school = with_classes(&["8b", "Oberstufe"]);
    let back = "ALTER TABLE classes DROP COLUMN kind; PRAGMA user_version = 4;";
    school.files.history.database.execute_batch(back).unwrap();
    school = school.restart();
    let area = school.of_kind(ClassKind::Area, &["Oberstufe"]);
    let school = school.restart();
    let classes = school.files.classes().unwrap();
    let kinds: Vec<_> = classes.iter().map(|class| class.kind).collect();
    use ClassKind::*;
    assert_eq!(kinds, [Class, Class, Area]);
    assert_eq!(teaches(&classes, classes[0].id), Ok(()));
    for refused in [area, 99] {
        assert_eq!(teaches(&classes, refused), Err(Problem::Unknown));
    }
}

/// An area for the whole school has the folders of the classes in it. Their exams stay where they always were.
#[test]
fn an_area_is_no_parallel_class() {
    let mut school = School::new(&[("Schule/8b/a", ""), ("Schule/9c/a", "")]);
    let class = school.class(&["Schule/8b"]);
    let area = school.of_kind(ClassKind::Area, &["Schule"]);
    let shared = |school: &School, id| {
        let folders = school.files.class(id).unwrap().folders;
        let shared = folders.into_iter().flat_map(|folder| folder.shared);
        let shared = shared.map(|with| (with.name, with.kind, with.part));
        shared.collect::<Vec<_>>()
    };
    assert_eq!(
        shared(&school, class),
        [("Schule".to_owned(), ClassKind::Area, None)]
    );
    let part = Some("8b".to_owned());
    assert_eq!(
        shared(&school, area),
        [("8b".to_owned(), ClassKind::Class, part)]
    );
    let place = |school: &School| school.files.class(class).unwrap().own_place().unwrap();
    assert_eq!(place(&school), "8b");
    let other = school.class(&["Schule/9c"]);
    for (class, with) in [(class, area), (area, class)] {
        let shared = school.files.share_folder(class, "Schule", with);
        assert_eq!(shared, Err(Problem::Unknown));
        let made = school.files.make_shared_folder(class, with);
        assert_eq!(made, Err(Problem::Unknown));
    }
    school.files.share_folder(class, "8b", other).unwrap();
    assert_eq!(place(&school), "8b/Nur 8b");
}

/// As the first version of the app left it: with one chosen folder, and answers that name their folder.
#[test]
fn converts_the_history_of_the_first_version() {
    let (desk, mut files) = Desk::new(&[("a", "1")]);
    let answer = save(&mut files, vec![edit("a", "1", "2")]).unwrap();
    drop(files);
    let folder = desk.folder.path().canonicalize().unwrap();
    let folder = folder.to_str().unwrap();
    let database = rusqlite::Connection::open(desk.data.path().join("history.db")).unwrap();
    database
        .execute_batch(
            "DROP TABLE pdfs; DROP TABLE folders; DROP TABLE classes; CREATE TABLE folder (path TEXT NOT NULL);
             ALTER TABLE answers RENAME COLUMN folders TO folder;
             UPDATE answers SET folder = folder ->> '$[0]', plan = replace(plan, '\"copied\":false,', '');
             PRAGMA user_version = 1;",
        )
        .unwrap();
    let query = "INSERT INTO folder VALUES (?)";
    database.execute(query, [folder]).unwrap();
    let read = "SELECT folder || plan FROM answers";
    let old: String = database.query_row(read, [], |row| row.get(0)).unwrap();
    assert!(old.starts_with(folder) && !old.contains("copied"), "{old}");
    drop(database);

    let mut files = desk.open().unwrap();
    assert_eq!(files.classes().unwrap().len(), 1);
    assert_eq!(history(&mut files, "a").len(), 2);
    files.undo(answer).unwrap();
    assert_eq!(desk.read("a"), "1");
    let mut files = restart(&desk, files);
    assert_eq!(history(&mut files, "a").len(), 3);
}

/// How many contents the app has stored.
fn stored(desk: &Desk) -> usize {
    fs::read_dir(desk.data.path().join("versions"))
        .unwrap()
        .count()
}

fn moved(desk: &Desk, from: &str, to: &str) {
    let root = desk.folder.path();
    fs::rename(root.join(from), root.join(to)).unwrap();
}

#[test]
fn moves_400_files_without_storing_them_and_takes_all_back() {
    let names: Vec<(String, String)> = (0..400)
        .map(|number| {
            (
                format!("Alt {}/Tief/{number}.pdf", number % 20),
                format!("Inhalt {number}"),
            )
        })
        .collect();
    let files: Vec<(&str, &str)> = (names.iter())
        .map(|(name, text)| (&**name, &**text))
        .collect();
    let (desk, mut files) = Desk::new(&files);
    let before = desk.all();
    let moves = names.iter().enumerate().map(|(number, (name, text))| {
        let to = format!("Neu/{:02}/Blatt {number}.pdf", number % 30);
        rename(name, text, &to, None)
    });
    let answer = save(&mut files, moves.collect()).unwrap();
    assert_eq!(stored(&desk), 0);
    let all = desk.all();
    assert_eq!(all.len(), 400 + 31, "the old folders are gone");
    assert_eq!(all["Neu/09/Blatt 9.pdf"], "Inhalt 9");
    let listing = files.list().unwrap();
    assert_eq!((listing.found.files.len(), listing.gone.len()), (400, 0));
    files.undo(answer).unwrap();
    assert_eq!((desk.all(), stored(&desk)), (before, 0));
}

#[test]
fn undoing_a_move_keeps_what_the_teacher_did_since_then() {
    let files = [
        ("Alt/a", "a1"),
        ("Alt/b", "b1"),
        ("Alt/c", "c1"),
        ("Alt/d", "d1"),
    ];
    let (desk, mut files) = Desk::new(&files);
    let moves = ["a", "b", "c", "d"].map(|name| {
        let to = format!("Neu/{name}");
        rename(&format!("Alt/{name}"), &format!("{name}1"), &to, None)
    });
    let answer = save(&mut files, moves.into()).unwrap();
    desk.write("Neu/a", "von der Lehrkraft");
    desk.delete("Neu/b");
    moved(&desk, "Neu/c", "Neu/anders");
    // Nobody can bring back what the app never had, so it is not offered either.
    assert!(files.list().unwrap().gone.is_empty());
    let edited = document(&mut files, "a");
    let entries = files.entries(edited).unwrap();
    let offered: Vec<_> = entries.iter().map(|entry| entry.restorable).collect();
    assert_eq!(offered, [true, false, false]);
    assert_eq!(files.restore(entries[2].id), Err(Problem::Unknown));
    files.undo(answer).unwrap();
    let all = desk.all();
    let found: Vec<_> = all.iter().filter(|(_, text)| *text != "folder").collect();
    let text = |text: &str| text.to_owned();
    let expected = [
        (&text("Alt/a"), &text("von der Lehrkraft")),
        (&text("Alt/d"), &text("d1")),
        (&text("Neu/anders"), &text("c1")),
    ];
    assert_eq!(found, expected);

    // When nothing is left of it, the teacher learns that.
    let answer = save(&mut files, vec![rename("Alt/d", "d1", "d", None)]).unwrap();
    desk.delete("d");
    assert_eq!(files.undo(answer), Err(Problem::Missing(named(&["d"]))));
}

#[test]
fn moves_a_file_that_is_too_large_to_be_stored() {
    let (desk, mut files) = Desk::with_folders(&["A", "B"], &[("A/x", ""), ("B/x", "x")]);
    let film = desk.folder.path().join("A/Film.mp4");
    let long = |path: &Path, length| File::create(path).unwrap().set_len(length).unwrap();
    long(&film, MAX_FILE_BYTES + 1);
    fs::copy(&film, desk.folder.path().join("A/Kopie.mp4")).unwrap();
    let version = files.version(files.class, "A/Film.mp4").unwrap();
    let to = |to: &str| Change::Move {
        from: "A/Film.mp4".into(),
        to: to.into(),
        based_on: version.clone(),
        bytes: None,
    };
    let too_large = |name: &str| Err(Problem::TooLarge(named(&[name])));
    assert_eq!(
        files.prepare("", vec![to("B/Film.mp4")]),
        too_large("A/Film.mp4")
    );
    let copy = Change::Remove {
        path: "A/Kopie.mp4".into(),
        based_on: version.clone(),
        same_as: "A/Film.mp4".into(),
    };
    assert_eq!(files.prepare("", vec![copy]), too_large("A/Kopie.mp4"));
    let answer = save(&mut files, vec![to("A/Neu/Film.mp4")]).unwrap();
    // The teacher makes it shorter, but it is still too large.
    long(
        &desk.folder.path().join("A/Neu/Film.mp4"),
        MAX_FILE_BYTES + 2,
    );
    files.list().unwrap();
    files.undo(answer).unwrap();
    assert_eq!(fs::metadata(&film).unwrap().len(), MAX_FILE_BYTES + 2);
    assert_eq!(stored(&desk), 0);
}

#[test]
fn a_removed_copy_can_come_back() {
    let (desk, mut files) = Desk::new(&[("Alt/Kopie", "k"), ("Karte", "k")]);
    let before = desk.all();
    let remove = || vec![remove_copy("Alt/Kopie", "k", "Karte")];
    let answer = save(&mut files, remove()).unwrap();
    assert_eq!(desk.all().into_keys().collect::<Vec<_>>(), ["Karte"]);
    let expected = [(Event::Removed, None), some(Event::Original, "k")];
    assert_eq!(history(&mut files, "Kopie"), expected);
    // Something else has its name now, and it stays as it is.
    desk.write("Alt/Kopie", "neu");
    let taken = Err(Problem::NameTaken(named(&["Alt/Kopie"])));
    assert_eq!(files.undo(answer), taken);
    assert_eq!(desk.read("Alt/Kopie"), "neu");
    fs::remove_dir_all(desk.folder.path().join("Alt")).unwrap();
    files.undo(answer).unwrap();
    assert_eq!(desk.all(), before);

    save(&mut files, remove()).unwrap();
    restore(&mut files, "Kopie", "k").unwrap();
    assert_eq!(desk.all(), before);
}

#[test]
fn never_removes_the_last_copy() {
    let (desk, mut files) = Desk::new(&[("a", "k"), ("b", "k"), ("c", "k"), ("d", "x")]);
    for changes in [
        vec![remove_copy("a", "k", "a")],
        vec![remove_copy("a", "k", "b"), remove_copy("b", "k", "a")],
        vec![remove_copy("a", "k", "b"), rename("a", "k", "neu", None)],
    ] {
        let refused = files.prepare("", changes);
        assert!(
            matches!(refused, Err(Problem::NotAllowed(_))),
            "{refused:?}"
        );
    }
    let refused = save(&mut files, vec![remove_copy("a", "k", "d")]);
    assert_eq!(
        refused,
        Err(Problem::Changed(named(&["d"]))),
        "it is another file"
    );

    // The one that shall stay goes or changes after the plan.
    let answer = files.prepare("", vec![remove_copy("a", "k", "b")]).unwrap();
    desk.write("b", "Lehrkraft");
    assert_eq!(files.save(answer), Err(Problem::Changed(named(&["b"]))));
    desk.delete("b");
    assert_eq!(files.save(answer), Err(Problem::Missing(named(&["b"]))));
    desk.write("b", "k");
    files.save(answer).unwrap();
    assert_eq!(desk.all().into_keys().collect::<Vec<_>>(), ["b", "c", "d"]);
}

#[test]
fn does_not_remove_a_copy_while_the_other_one_cannot_be_reached() {
    let (desk, mut files) = Desk::with_folders(&["A", "B"], &[("A/a", "k"), ("B/b", "k")]);
    let answer = files.prepare("", vec![remove_copy("A/a", "k", "B/b")]);
    let answer = answer.unwrap();
    moved(&desk, "B", "weg");
    let gone = Err(Problem::FolderUnreadable(named(&["B"])));
    assert_eq!(files.save(answer), gone);
    moved(&desk, "weg", "B");
    files.save(answer).unwrap();
    assert_eq!(desk.all().len(), 3);
}

#[test]
fn refuses_a_plan_that_could_not_be_carried_out() {
    let files = [("a", "a"), ("b", "b"), ("c", "c")];
    let (desk, mut files) = Desk::new(&files);
    let to = |from: &str, to: &str| rename(from, from, to, None);
    for changes in [
        vec![to("a", "Neu/x"), to("b", "Neu/X")],
        vec![to("a", "Neu/\u{fc}"), to("b", "Neu/u\u{308}")],
        vec![to("a", "Neu"), to("b", "Neu/b")],
    ] {
        let refused = files.prepare("", changes);
        assert!(
            matches!(refused, Err(Problem::NotAllowed(_))),
            "{refused:?}"
        );
    }
    let taken = Err(Problem::NameTaken(named(&["b"])));
    let refused = files.prepare("", vec![to("a", "b"), to("b", "Neu/b")]);
    assert_eq!(refused, taken);
    assert_eq!(desk.all().len(), 3);
}

#[test]
fn a_folder_goes_when_only_the_systems_own_files_are_left() {
    let files = [
        ("Alt/Tief/a", "a"),
        ("Alt/Tief/.DS_Store", ""),
        ("Alt/Thumbs.db", ""),
        ("Merkt/b", "b"),
        ("Merkt/.geheim", "x"),
        ("Merkt/.DS_Store", ""),
    ];
    let (desk, mut files) = Desk::new(&files);
    fs::create_dir(desk.folder.path().join("Leer")).unwrap();
    let moves = vec![
        rename("Alt/Tief/a", "a", "a", None),
        rename("Merkt/b", "b", "b", None),
    ];
    let answer = save(&mut files, moves).unwrap();
    let left = [
        "Leer",
        "Merkt",
        "Merkt/.DS_Store",
        "Merkt/.geheim",
        "a",
        "b",
    ];
    assert_eq!(desk.all().into_keys().collect::<Vec<_>>(), left);
    files.undo(answer).unwrap();
    assert_eq!(desk.read("Alt/Tief/a"), "a");
}

#[test]
fn a_file_that_would_get_its_own_name_stays() {
    let (desk, mut files) = Desk::new(&[("Alt/a", "a"), ("b", "b")]);
    // Another name for the same folder, as "alt" is on Windows and macOS.
    link_folder(
        &desk.folder.path().join("Alt"),
        &desk.folder.path().join("Weg"),
    );
    let changes = vec![
        rename("Alt/a", "a", "Weg/a", None),
        rename("b", "b", "c", None),
    ];
    let answer = files.prepare("", changes).unwrap();
    let changes = files.waiting_changes(files.class, answer).unwrap();
    assert_eq!(changes.len(), 1, "{changes:?}");
}

#[test]
fn changes_only_capital_letters() {
    let (desk, mut files) = Desk::new(&[("Neu/karte.pdf", "k")]);
    let answer = save(
        &mut files,
        vec![rename("Neu/karte.pdf", "k", "Neu/Karte.PDF", None)],
    );
    assert_eq!(
        desk.all().into_keys().collect::<Vec<_>>(),
        ["Neu", "Neu/Karte.PDF"]
    );
    files.undo(answer.unwrap()).unwrap();
    assert_eq!(
        desk.all().into_keys().collect::<Vec<_>>(),
        ["Neu", "Neu/karte.pdf"]
    );
}

/// The change of the agent that can be compared: its answer, whether the file has changed since then, and its old name.
fn change_of(files: &Lessons, path: &str, text: &str) -> Option<(u32, bool, Option<String>)> {
    let version = version_of(text.as_bytes());
    let found = files
        .files
        .change_of(files.class, &files.inside(path), &version);
    let short = |path: String| files.short(&path);
    found
        .unwrap()
        .map(|it| (it.answer, it.is_outdated, it.renamed_from.map(short)))
}

fn compared(files: &Lessons, path: &str, answer: u32) -> Result<Vec<(String, String)>, Problem> {
    let found = files
        .files
        .compared(files.class, &files.inside(path), answer)?;
    let text = |file: workspace::File| (file.name, String::from_utf8(file.bytes).unwrap());
    Ok(found.into_iter().map(text).collect())
}

#[test]
fn finds_the_newest_change_of_the_agent_to_a_file() {
    let (desk, mut files) = Desk::new(&[("a.txt", "1"), ("b.txt", "1"), ("c.txt", "1")]);
    let pair = |before: (&str, &str), after: (&str, &str)| {
        Ok(vec![
            (before.0.to_string(), before.1.to_string()),
            (after.0.to_string(), after.1.to_string()),
        ])
    };
    assert_eq!(change_of(&files, "a.txt", "1"), None);
    let changes = vec![edit("a.txt", "1", "2"), edit("b.txt", "1", "2")];
    let first = save(&mut files, changes).unwrap();
    assert_eq!(change_of(&files, "a.txt", "2"), Some((first, false, None)));
    assert_eq!(change_of(&files, "c.txt", "1"), None);
    let expected = pair(("b.txt", "1"), ("b.txt", "2"));
    assert_eq!(compared(&files, "b.txt", first), expected);

    // A second change of one of them, and only another name for the other one.
    let second = save(&mut files, vec![edit("a.txt", "2", "3")]).unwrap();
    save(&mut files, vec![rename("b.txt", "2", "neu/b.txt", None)]).unwrap();
    assert_eq!(change_of(&files, "a.txt", "3"), Some((second, false, None)));
    assert_eq!(
        change_of(&files, "neu/b.txt", "2"),
        Some((first, false, None))
    );
    // The history has not seen yet what the teacher just saved.
    desk.write("a.txt", "3 und mehr");
    let outdated = Some((second, true, None));
    assert_eq!(change_of(&files, "a.txt", "3 und mehr"), outdated);
    let expected = pair(("a.txt", "2"), ("a.txt", "3"));
    assert_eq!(compared(&files, "a.txt", second), expected);

    // Without the second change, the first one is the newest, and the teacher's work is in the history.
    files.undo(second).unwrap();
    assert_eq!(desk.read("a.txt"), "2");
    assert_eq!(change_of(&files, "a.txt", "2"), Some((first, false, None)));
    assert_eq!(compared(&files, "a.txt", second), Err(Problem::Unknown));
    assert!(history(&mut files, "a.txt").contains(&some(Event::Outside, "3 und mehr")));

    // A new name together with a new content.
    let both = rename("c.txt", "1", "d.txt", Some("2"));
    let answer = save(&mut files, vec![both]).unwrap();
    let renamed = Some((answer, false, Some("c.txt".into())));
    assert_eq!(change_of(&files, "d.txt", "2"), renamed);
    let expected = pair(("c.txt", "1"), ("d.txt", "2"));
    assert_eq!(compared(&files, "d.txt", answer), expected);
    // A new file has nothing to compare with.
    save(&mut files, vec![create("e.txt", "1")]).unwrap();
    assert_eq!(change_of(&files, "e.txt", "1"), None);
}

/// Writes all paths below a folder into the history as another computer had them.
fn write_paths(data: &Path, change: &dyn Fn(&str) -> String) {
    let database = rusqlite::Connection::open(data.join("history.db")).unwrap();
    for (table, column) in [("folders", "path"), ("documents", "path")] {
        let read = format!("SELECT rowid, {column} FROM {table}");
        let mut read = database.prepare(&read).unwrap();
        let rows = read
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap();
        for row in rows.collect::<Result<Vec<(i64, String)>, _>>().unwrap() {
            let query = format!("UPDATE {table} SET {column} = ? WHERE rowid = ?");
            database
                .execute(&query, rusqlite::params![change(&row.1), row.0])
                .unwrap();
        }
    }
    let mut read = database
        .prepare("SELECT id, folders, plan FROM answers")
        .unwrap();
    let rows = read
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();
    for row in rows
        .collect::<Result<Vec<(i64, String, String)>, _>>()
        .unwrap()
    {
        let changed = |json: &str| {
            fn all(value: &mut serde_json::Value, change: &dyn Fn(&str) -> String) {
                match value {
                    serde_json::Value::String(text) => *text = change(text),
                    serde_json::Value::Array(all_of) => {
                        all_of.iter_mut().for_each(|it| all(it, change))
                    }
                    serde_json::Value::Object(all_of) => {
                        all_of.values_mut().for_each(|it| all(it, change))
                    }
                    _ => {}
                }
            }
            let mut value = serde_json::from_str(json).unwrap();
            all(&mut value, change);
            value.to_string()
        };
        let query = "UPDATE answers SET folders = ?, plan = ? WHERE id = ?";
        database
            .execute(
                query,
                rusqlite::params![changed(&row.1), changed(&row.2), row.0],
            )
            .unwrap();
    }
}

/// The histories go on in a folder that comes from another computer, whatever system that has.
#[test]
fn a_folder_from_another_computer_keeps_its_histories() {
    let changes: [(&str, &str, char); 3] = [
        (r"\\?\C:\Schule\8b", r"C:\Schule\8b", '\\'),
        ("/Users/ada/8b", "/Users/ada/8b", '/'),
        ("/home/ada/8b", "/home/ada/8b", '/'),
    ];
    for (elsewhere, shown, sign) in changes {
        let mut school = School::new(&[("8b/Globus/Übung.docx", "1"), ("8b/b.docx", "1")]);
        let class = school.class(&["8b"]);
        school
            .save(class, vec![edit("8b/Globus/Übung.docx", "1", "2")])
            .unwrap();
        // This one also has a folder that comes and goes with it.
        let moved = rename("8b/b.docx", "1", "8b/Neu/b.docx", None);
        school.save(class, vec![moved]).unwrap();
        let waiting = vec![create("8b/Neu/c.docx", "1")];
        let waiting = school.files.prepare(class, "", waiting).unwrap();
        let here = school.path("8b").canonicalize().unwrap();
        let here = here.to_str().unwrap().to_owned();
        let School { root, files } = school;
        let data = root.path().join("data");
        drop(files);
        write_paths(&data, &|text| match text.strip_prefix(here.as_str()) {
            // As a Mac stores it.
            Some(below) => {
                let below = below.replace(std::path::MAIN_SEPARATOR, &sign.to_string());
                format!("{elsewhere}{}", below.replace('Ü', "U\u{308}"))
            }
            None => text.into(),
        });

        let mut files = Files::open(&data).unwrap();
        let missing = find_missing(&files.classes().unwrap());
        assert_eq!(missing.len(), 1);
        assert_eq!(
            (missing[0].name.as_str(), missing[0].location.as_str()),
            ("8b", shown)
        );
        assert_eq!(files.list(class).unwrap().found.missing, ["8b"]);
        files.find_folder(class, "8b", Path::new(&here)).unwrap();
        assert!(find_missing(&files.classes().unwrap()).is_empty());

        let listing = files.list(class).unwrap();
        assert!(listing.gone.is_empty(), "{:?}", listing.gone);
        let known = listing
            .found
            .files
            .iter()
            .filter(|file| file.document.is_some());
        let mut known: Vec<_> = known.map(ListedFile::path).collect();
        known.sort();
        assert_eq!(known, ["8b/Globus/Übung.docx", "8b/Neu/b.docx"]);
        files.save(class, waiting).unwrap();
        for _ in 0..3 {
            let last = files.list(class).unwrap().last_change.unwrap().answer;
            files.undo(class, last).unwrap();
        }
        let read = |path: &str| fs::read_to_string(Path::new(&here).join(path)).unwrap();
        assert_eq!(
            (read("Globus/Übung.docx"), read("b.docx")),
            ("1".into(), "1".into())
        );
        assert!(!Path::new(&here).join("Neu").exists());
        // An older version comes back too.
        let listed = files.list(class).unwrap().found.files;
        let sheet = listed
            .iter()
            .find(|file| file.name == "Übung.docx")
            .unwrap();
        let entries = files.entries(class, sheet.document.unwrap()).unwrap();
        let second = entries.iter().find(|entry| entry.event == Event::Edited);
        files.restore(class, second.unwrap().id).unwrap();
        assert_eq!(read("Globus/Übung.docx"), "2");
    }
}

#[test]
fn a_moved_folder_takes_the_folders_in_it_along() {
    let mut school = School::new(&[
        ("alt/8b/a", "1"),
        ("alt/8b/Prüfungen/b", "1"),
        ("neu/anderes", "1"),
        ("9a/c", "1"),
    ]);
    let whole = school.class(&["alt/8b"]);
    let part = school.class(&["alt/8b/Prüfungen", "9a"]);
    school.save(whole, vec![edit("8b/a", "1", "2")]).unwrap();
    school
        .save(part, vec![edit("Prüfungen/b", "1", "2")])
        .unwrap();
    fs::rename(school.path("alt/8b"), school.path("neu/8b")).unwrap();
    let old = school.files.classes().unwrap();

    // None of the known files is there, so two histories would be mixed.
    let wrong = school.path("neu");
    let refused = school.files.find_folder(whole, "8b", &wrong);
    assert_eq!(refused, Err(Problem::OtherFolder(vec!["8b".into()])));
    let nowhere = school.path("nirgends");
    assert_eq!(
        school.files.find_folder(whole, "8b", &nowhere),
        Err(unreadable(&["nirgends"]))
    );
    assert_eq!(
        school.files.find_folder(whole, "9a", &wrong),
        Err(Problem::Unknown)
    );
    assert_eq!(school.files.classes().unwrap(), old);

    // The other class would have a folder inside another one.
    let around = school.path("neu");
    school.files.link_folder(part, &around).unwrap();
    let old = school.files.classes().unwrap();
    let new = school.path("neu/8b");
    let refused = school.files.find_folder(whole, "8b", &new);
    assert_eq!(refused, Err(Problem::FolderOverlaps(vec!["neu".into()])));
    assert_eq!(school.files.classes().unwrap(), old);
    school.files.unlink_folder(part, "neu").unwrap();

    school.files.find_folder(whole, "8b", &new).unwrap();
    assert!(find_missing(&school.files.classes().unwrap()).is_empty());
    for class in [part, whole] {
        let last = school.last(class).unwrap();
        school.files.undo(class, last).unwrap();
    }
    assert_eq!(
        (school.read("neu/8b/a"), school.read("neu/8b/Prüfungen/b")),
        ("1".into(), "1".into())
    );
    // One that is there stays where it is.
    let other = school.path("neu");
    school.files.find_folder(whole, "8b", &other).unwrap();
    assert_eq!(
        school.files.class(whole).unwrap().folders[0].path,
        new.canonicalize().unwrap()
    );
}

#[test]
fn a_moved_folder_without_known_files_can_be_any() {
    let mut school = School::new(&[("alt/a", "1"), ("neu/b", "1")]);
    let class = school.class(&["alt"]);
    fs::remove_dir_all(school.path("alt")).unwrap();
    let new = school.path("neu");
    school.files.find_folder(class, "alt", &new).unwrap();
    assert_eq!(school.listed(class), ["alt/b"]);
}

/// With another history, nobody could take back what is only partly in a folder.
#[test]
fn says_when_an_answer_is_still_partly_in_a_folder() {
    let mut school = School::new(&[("8b/a", "1")]);
    let class = school.class(&["8b"]);
    let answer = vec![edit("8b/a", "1", "2")];
    let answer = school.files.prepare(class, "", answer).unwrap();
    // As if the app had ended while it was saving.
    let plan = school.files.history.answer(answer).unwrap().unwrap().plan;
    school.files.history.start_saving(answer, &plan).unwrap();
    fs::rename(school.path("8b"), school.path("weg")).unwrap();
    let mut school = school.restart();
    assert_eq!(school.files.check_settled(), Err(Problem::Unfinished));
    fs::rename(school.path("weg"), school.path("8b")).unwrap();
    assert_eq!(school.files.check_settled(), Ok(()));
}

/// A PDF with this text, made from a document that had this content.
fn pdf(document: &str, made_from: &str, text: &str) -> NewPdf {
    NewPdf {
        document: document.into(),
        made_from: version_of(made_from.as_bytes()),
        bytes: text.into(),
        replaces: None,
    }
}

fn save_pdfs(files: &mut Lessons, mut pdfs: Vec<NewPdf>) -> Result<SavedPdfs, Problem> {
    for pdf in &mut pdfs {
        pdf.document = files.inside(&pdf.document);
    }
    let saved = files.files.save_pdfs(files.class, pdfs);
    Ok(match files.plain(saved)? {
        SavedPdfs::Saved(paths) => {
            SavedPdfs::Saved(paths.iter().map(|path| files.short(path)).collect())
        }
        SavedPdfs::Foreign(foreign) => {
            let short = |pdf: ForeignPdf| ForeignPdf {
                path: files.short(&pdf.path),
                ..pdf
            };
            SavedPdfs::Foreign(foreign.into_iter().map(short).collect())
        }
    })
}

fn saved(paths: &[&str]) -> Result<SavedPdfs, Problem> {
    Ok(SavedPdfs::Saved(named(paths)))
}

fn foreign(path: &str, text: &str) -> Result<SavedPdfs, Problem> {
    Ok(SavedPdfs::Foreign(vec![ForeignPdf {
        path: path.into(),
        version: version_of(text.as_bytes()),
    }]))
}

/// Whether the app would offer to renew the PDF of a document that has this content.
fn is_old(files: &Lessons, document: &str, text: &str) -> bool {
    let version = version_of(text.as_bytes());
    let old = files
        .files
        .outdated_pdf(files.class, &files.inside(document), &version);
    old.is_some()
}

#[test]
fn saves_a_pdf_renews_it_and_undoes_both() {
    let (desk, mut files) = Desk::new(&[("Globus/1.8 Blatt.docx", "d1")]);
    let blatt = "Globus/1.8 Blatt.docx";
    let made = saved(&["Globus/1.8 Blatt.pdf"]);
    assert!(!is_old(&files, blatt, "d1"), "there is none yet");
    assert_eq!(save_pdfs(&mut files, vec![pdf(blatt, "d1", "eins")]), made);
    assert_eq!(desk.read("Globus/1.8 Blatt.pdf"), "eins");
    assert!(!is_old(&files, blatt, "d1"));
    let change = files.list().unwrap().last_change.unwrap();
    assert_eq!(change.description, "PDF von „1.8 Blatt.docx“ gespeichert");
    let events = history(&mut files, "1.8 Blatt.pdf");
    assert_eq!(events, [some(Event::Converted, "eins")]);
    let id = document(&mut files, "1.8 Blatt.pdf");
    let entry = files.entries(id).unwrap().remove(0);
    assert_eq!(entry.description, Some(change.description));

    // Once more: nothing happens, whatever the converter wrote this time.
    let before = stored(&desk);
    let again = save_pdfs(&mut files, vec![pdf(blatt, "d1", "eins, später")]);
    assert_eq!(again, made);
    assert_eq!(desk.read("Globus/1.8 Blatt.pdf"), "eins");
    assert_eq!(stored(&desk), before);

    // The teacher changes the document, and the PDF is renewed.
    desk.write(blatt, "d2");
    assert!(is_old(&files, blatt, "d2"));
    assert_eq!(save_pdfs(&mut files, vec![pdf(blatt, "d2", "zwei")]), made);
    assert_eq!(desk.read("Globus/1.8 Blatt.pdf"), "zwei");
    assert!(!is_old(&files, blatt, "d2"));
    // It is no change of the agent whose pages can be compared.
    assert_eq!(change_of(&files, "Globus/1.8 Blatt.pdf", "zwei"), None);

    // Undone it is out of date again, and then it is gone.
    let undo = |files: &mut Lessons| {
        let answer = files.list().unwrap().last_change.unwrap().answer;
        files.undo(answer).unwrap();
    };
    undo(&mut files);
    assert_eq!(desk.read("Globus/1.8 Blatt.pdf"), "eins");
    assert!(is_old(&files, blatt, "d2"));
    undo(&mut files);
    assert_eq!(desk.all().len(), 2, "the folder and the document");
    assert!(!is_old(&files, blatt, "d2"));
    assert!(files.list().unwrap().last_change.is_none());
}

#[test]
fn replaces_a_foreign_pdf_only_when_the_teacher_wants_exactly_that() {
    let (desk, mut files) = Desk::new(&[("a.docx", "d1"), ("a.pdf", "fremd"), ("b.docx", "b1")]);
    let refused = foreign("a.pdf", "fremd");
    assert!(!is_old(&files, "a.docx", "d1"));
    let both = || vec![pdf("b.docx", "b1", "b"), pdf("a.docx", "d1", "eins")];
    assert_eq!(save_pdfs(&mut files, both()), refused);
    assert_eq!(desk.all().len(), 3, "nothing was saved");

    let replacing = |replaced: &str, text: &str| {
        vec![NewPdf {
            replaces: Some(version_of(replaced.as_bytes())),
            ..pdf("a.docx", "d1", text)
        }]
    };
    // The teacher has agreed to another one.
    desk.write("a.pdf", "noch fremder");
    let saving = save_pdfs(&mut files, replacing("fremd", "eins"));
    assert_eq!(saving, foreign("a.pdf", "noch fremder"));
    let saving = save_pdfs(&mut files, replacing("noch fremder", "eins"));
    assert_eq!(saving, saved(&["a.pdf"]));
    assert_eq!(desk.read("a.pdf"), "eins");
    assert_eq!(
        history(&mut files, "a.pdf"),
        [
            some(Event::Converted, "eins"),
            some(Event::Original, "noch fremder")
        ]
    );

    // With something written into it, it is not the one of the app any more.
    desk.write("a.pdf", "eins mit Notizen");
    desk.write("a.docx", "d2");
    assert!(!is_old(&files, "a.docx", "d2"));
    let saving = save_pdfs(&mut files, vec![pdf("a.docx", "d2", "zwei")]);
    assert_eq!(saving, foreign("a.pdf", "eins mit Notizen"));
}

#[test]
fn tells_two_documents_with_the_same_name_apart() {
    let (desk, mut files) = Desk::new(&[("a.docx", "gleich"), ("a.pptx", "gleich")]);
    let both = vec![pdf("a.docx", "gleich", "w"), pdf("a.pptx", "gleich", "p")];
    let taken = Err(Problem::NameTaken(named(&["a.pdf"])));
    assert_eq!(save_pdfs(&mut files, both), taken);
    assert_eq!(desk.all().len(), 2);

    // On Windows and macOS these are the same name.
    desk.write("Ä.docx", "gleich");
    desk.write("ä.pptx", "gleich");
    let both = vec![pdf("Ä.docx", "gleich", "w"), pdf("ä.pptx", "gleich", "p")];
    let taken = Err(Problem::NameTaken(named(&["ä.pdf"])));
    assert_eq!(save_pdfs(&mut files, both), taken);

    save_pdfs(&mut files, vec![pdf("a.docx", "gleich", "w")]).unwrap();
    assert!(is_old(&files, "a.docx", "neuer"));
    assert!(!is_old(&files, "a.pptx", "neuer"));
    let saving = save_pdfs(&mut files, vec![pdf("a.pptx", "gleich", "p")]);
    assert_eq!(saving, foreign("a.pdf", "w"));
}

#[test]
fn saves_no_pdf_when_something_is_in_the_way() {
    let (desk, mut files) = Desk::new(&[
        ("a.docx", "d1"),
        ("b.docx", "b1"),
        ("b.pdf/Seite.txt", ""),
        ("c.PDF", "c1"),
    ]);
    let new = |document: &str, made_from: &str| vec![pdf(document, made_from, "neu")];
    let taken = Err(Problem::NameTaken(named(&["b.pdf"])));
    assert_eq!(save_pdfs(&mut files, new("b.docx", "b1")), taken);
    assert!(!is_old(&files, "b.docx", "b1"));
    let itself = Err(Problem::NotAllowed(named(&["c.PDF"])));
    assert_eq!(save_pdfs(&mut files, new("c.PDF", "c1")), itself);
    let large = NewPdf {
        bytes: vec![b' '; MAX_FILE_BYTES as usize + 1],
        ..pdf("a.docx", "d1", "")
    };
    let saving = save_pdfs(&mut files, vec![large]);
    assert!(matches!(saving, Err(Problem::TooLarge(_))), "{saving:?}");

    // The document has changed or gone while it was converted.
    let changed = Err(Problem::Changed(named(&["a.docx"])));
    assert_eq!(save_pdfs(&mut files, new("a.docx", "d0")), changed);
    let missing = Err(Problem::Missing(named(&["weg.docx"])));
    assert_eq!(save_pdfs(&mut files, new("weg.docx", "d1")), missing);
    assert_eq!(desk.all().len(), 5);

    // The document may be open, and the PDF that is replaced not.
    desk.write(".~lock.a.docx#", "");
    assert_eq!(
        save_pdfs(&mut files, new("a.docx", "d1")),
        saved(&["a.pdf"])
    );
    desk.write("a.docx", "d2");
    desk.write(".~lock.a.pdf#", "");
    let open = Err(Problem::Open(named(&["a.pdf"])));
    let saving = save_pdfs(&mut files, vec![pdf("a.docx", "d2", "noch neuer")]);
    assert_eq!(saving, open);
    assert!(is_old(&files, "a.docx", "d2"));
}

#[cfg(unix)]
#[test]
fn a_pdf_that_cannot_be_read_does_not_disturb_its_document() {
    use std::os::unix::fs::symlink;
    let (desk, files) = Desk::new(&[("a.docx", "d1"), ("b.docx", "d1")]);
    let stamp = |name: &str| files.files.stamp(files.class, &files.inside(name));
    let alone = stamp("a.docx").unwrap();
    symlink("nirgends", desk.folder.path().join("a.pdf")).unwrap();
    assert_eq!(stamp("a.docx"), Ok(alone.clone()));
    assert!(!is_old(&files, "a.docx", "d1"));
    // Outside the folder of the class.
    let outside = desk.data.path().join("geheim.pdf");
    fs::write(&outside, "geheim").unwrap();
    symlink(&outside, desk.folder.path().join("b.pdf")).unwrap();
    assert!(stamp("b.docx").is_ok() && !is_old(&files, "b.docx", "d1"));
    // The stamp tells when there is a PDF.
    desk.delete("a.pdf");
    desk.write("a.pdf", "x");
    assert_ne!(stamp("a.docx"), Ok(alone));
}

/// The teacher saves the PDF or its document at every point. Nothing they wrote and no old PDF may be missing afterwards.
#[test]
fn survives_the_teacher_while_saving_pdfs() {
    const TEXT: &str = "von der Lehrkraft";
    for without_swap in [false, true] {
        set_without_swap(without_swap);
        for name in ["Blatt.pdf", "Folien.pdf", "Blatt.docx"] {
            for point in 0.. {
                let (desk, mut files) = Desk::with_folders(PDFS.folders, PDFS.files);
                let input = (PDFS.prepare)(&mut files);
                let file = desk.folder.path().join(name);
                let passed = Rc::new(Cell::new(0));
                let counter = passed.clone();
                let replaced = Rc::new(RefCell::new(None));
                let by_teacher = replaced.clone();
                at_every_point(Some(Box::new(move || {
                    if counter.get() == point {
                        *by_teacher.borrow_mut() = fs::read_to_string(&file).ok();
                        fs::write(&file, TEXT).unwrap();
                    }
                    counter.set(counter.get() + 1);
                })));
                let result = (PDFS.run)(&mut files, input);
                at_every_point(None);
                let case = format!("{name}, point {point}: {result:?}");
                assert_ne!(result, Err(Problem::Unfinished), "{case}");
                files.list().unwrap();
                let all = desk.all();
                assert!(!all.keys().any(|name| name.ends_with(".tmp")), "{case}");
                let is_kept = |text: &str| {
                    all.values().any(|found| found == text) || is_in_history(&files, text)
                };
                assert!(passed.get() <= point || is_kept(TEXT), "{case}: {all:?}");
                let old = replaced.borrow().as_deref() == Some("alt");
                assert!(old || is_kept("alt"), "{case}: {all:?}");
                if passed.get() <= point {
                    break;
                }
            }
        }
    }
}

#[test]
fn converts_the_history_from_before_the_pdfs() {
    let (desk, mut files) = Desk::new(&[("a.docx", "1")]);
    save(&mut files, vec![edit("a.docx", "1", "2")]).unwrap();
    drop(files);
    let database = rusqlite::Connection::open(desk.data.path().join("history.db")).unwrap();
    let back = "DROP TABLE pdfs; ALTER TABLE classes DROP COLUMN kind; ALTER TABLE classes DROP COLUMN colour; PRAGMA user_version = 2;";
    database.execute_batch(back).unwrap();
    drop(database);
    let mut files = desk.open().unwrap();
    assert_eq!(history(&mut files, "a.docx").len(), 2);
    let saving = save_pdfs(&mut files, vec![pdf("a.docx", "2", "neu")]);
    assert_eq!(saving, saved(&["a.pdf"]));
    let files = restart(&desk, files);
    assert!(is_old(&files, "a.docx", "3"));
}

/// What was chosen under this name is followed through everything that the app does with it.
#[test]
fn follows_a_file_that_the_app_moves() {
    let (desk, mut files) = Desk::new(&[
        ("Karte", "k"),
        ("Alt/Karte", "k"),
        ("Blatt", "b"),
        ("Test", "t"),
    ]);
    let class = files.class;
    let chosen = |files: &Lessons, name: &str| {
        let (path, since) = files.follow_from_now(class, &files.inside(name)).unwrap();
        assert_eq!(path, files.inside(name));
        (path, since)
    };
    let now = |files: &Lessons, (path, since): &(String, u32)| {
        let (path, found) = files.follow(class, path, *since).unwrap();
        (files.short(&path), found)
    };
    let there = |path: &str| (path.to_owned(), Whereabouts::There);
    let [map, copy, sheet] = ["Karte", "Alt/Karte", "Blatt"].map(|name| chosen(&files, name));
    // The copy goes, and the one that stays gets another place in the same answer.
    let tidy = vec![
        remove_copy("Alt/Karte", "k", "Karte"),
        rename("Karte", "k", "Globus/Karte", None),
        rename("Blatt", "b", "Globus/Blatt", Some("b2")),
    ];
    let tidied = save(&mut files, tidy).unwrap();
    assert_eq!(now(&files, &map), there("Globus/Karte"));
    assert_eq!(now(&files, &copy), there("Globus/Karte"));
    assert_eq!(now(&files, &sheet), there("Globus/Blatt"));

    // Another file has the old name now, and is chosen as well.
    desk.write("Blatt", "neu");
    let other = chosen(&files, "Blatt");
    assert_eq!(now(&files, &other), there("Blatt"));
    assert_eq!(now(&files, &sheet), there("Globus/Blatt"));
    save(&mut files, vec![rename("Blatt", "neu", "Neu", None)]).unwrap();
    assert_eq!(now(&files, &other), there("Neu"));

    // Undoing brings the first ones back.
    files.undo(tidied).unwrap();
    assert_eq!(now(&files, &map), there("Karte"));
    assert_eq!(now(&files, &sheet), there("Blatt"));
    assert_eq!(now(&files, &other), there("Neu"));

    // An answer that was not saved has moved nothing.
    let test = chosen(&files, "Test");
    let waiting = vec![rename("Test", "t", "Wartet", None)];
    files.prepare("", waiting).unwrap();
    assert_eq!(now(&files, &test), there("Test"));
    // Outside the app nobody can follow it.
    let folder = desk.folder.path();
    fs::rename(folder.join("Test"), folder.join("Anders")).unwrap();
    assert_eq!(now(&files, &test), ("Test".into(), Whereabouts::Missing));
    let missing = files.follow_from_now(class, &files.inside("Test"));
    assert_eq!(
        files.plain(missing),
        Err(Problem::Missing(named(&["Test"])))
    );
}

#[test]
fn a_file_in_a_folder_that_is_not_there_is_not_gone() {
    let (desk, mut files) =
        Desk::with_folders(&["8b", "Mappe"], &[("8b/a", "1"), ("Mappe/b", "1")]);
    let class = files.class;
    let (path, since) = files.follow_from_now(class, "Mappe/b").unwrap();
    let unreachable = (path.clone(), Whereabouts::Unreachable);
    let (here, away) = (
        desk.folder.path().join("Mappe"),
        desk.folder.path().join("weg"),
    );
    fs::rename(&here, &away).unwrap();
    assert_eq!(files.follow(class, &path, since).unwrap(), unreachable);
    // The teacher shows where it is.
    files.find_folder(class, "Mappe", &away).unwrap();
    let found = files.follow(class, &path, since).unwrap();
    assert_eq!(found, (path.clone(), Whereabouts::There));
    files.unlink_folder(class, "Mappe").unwrap();
    assert_eq!(files.follow(class, &path, since).unwrap(), unreachable);
    // A path that leads out of the class, for example from a backup, is not followed.
    let outside = files.follow(class, "8b/../weg/b", 0).unwrap();
    assert_eq!(outside.1, Whereabouts::Unreachable);
}
