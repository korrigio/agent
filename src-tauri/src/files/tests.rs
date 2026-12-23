//! Whatever happens while files are saved, nothing that the teacher wrote may be lost.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;

use tempfile::TempDir;

use super::disk::testing::{at_every_point, set_without_swap};
use super::history::{Event, version_of};
use super::*;

/// A teacher's folder and the app's data.
struct Desk {
    folder: TempDir,
    data: TempDir,
}

impl Desk {
    fn new(files: &[(&str, &str)]) -> (Self, Files) {
        let desk = Self {
            folder: tempfile::tempdir().unwrap(),
            data: tempfile::tempdir().unwrap(),
        };
        for (path, text) in files {
            desk.write(path, text);
        }
        let mut service = desk.open().unwrap();
        service.choose(desk.folder.path()).unwrap();
        (desk, service)
    }

    fn open(&self) -> Result<Files, Problem> {
        Files::open(self.data.path())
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

/// Prepares and saves in one go.
fn save(files: &mut Files, changes: Vec<Change>) -> Result<u32, Problem> {
    let answer = files.prepare("Beschreibung", changes)?;
    files.save(answer).map(|()| answer)
}

fn document(files: &mut Files, name: &str) -> u32 {
    let folder = files.list().unwrap().unwrap();
    let mut all = folder.found.files.iter().chain(&folder.gone);
    let file = all.find(|file| file.name == name);
    file.and_then(|file| file.document)
        .unwrap_or_else(|| panic!("{name} has no history"))
}

/// Events and contents of a document, the newest first.
fn history(files: &mut Files, name: &str) -> Vec<(Event, Option<String>)> {
    let document = document(files, name);
    let entries = files.entries(document).unwrap();
    let content = |entry: &Entry| {
        let version = entry.version.as_ref()?;
        Some(String::from_utf8(files.history.content(version).unwrap()).unwrap())
    };
    let entries = entries.iter().map(|entry| (entry.event, content(entry)));
    entries.collect()
}

fn restore(files: &mut Files, name: &str, text: &str) -> Result<(), Problem> {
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
    let map = [some(Event::Moved, "Karte"), some(Event::Original, "Karte")];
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
        some(Event::Undone, "Karte")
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
    let last = |files: &mut Files| {
        let folder = files.list().unwrap().unwrap();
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
    let folder = files.list().unwrap().unwrap();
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
    let folder = files.list().unwrap().unwrap();
    assert!(folder.found.unreadable && folder.found.files.len() == 2);
    fs::rename(&away, &versions).unwrap();
    assert!(!files.list().unwrap().unwrap().found.unreadable);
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
    let folder = files.list().unwrap().unwrap();
    let (gone, present) = (folder.gone[0].document.unwrap(), document(&mut files, "a"));
    assert_eq!((folder.gone.len(), gone != present), (1, true));
    save(&mut files, vec![edit("a", "b2", "b3")]).unwrap();
    let events = |files: &Files, document| {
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
        ("a2", "b2")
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
    files.choose(folder.path()).unwrap();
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
fn remembers_the_folder_and_runs_only_once() {
    let (desk, files) = Desk::new(&[("a", "1")]);
    assert_eq!(desk.open().err(), Some(Problem::AlreadyRunning));
    drop(files);
    let mut files = desk.open().unwrap();
    assert_eq!(files.list().unwrap().unwrap().found.files.len(), 1);
    drop(files);
    fs::rename(desk.folder.path(), desk.data.path().join("weg")).unwrap();
    let mut files = desk.open().unwrap();
    assert_eq!(files.list().err(), Some(Problem::FolderUnreadable));
    fs::rename(desk.data.path().join("weg"), desk.folder.path()).unwrap();
    assert!(files.list().is_ok(), "the folder is still the chosen one");

    let data = tempfile::tempdir().unwrap();
    let mut empty = Files::open(data.path()).unwrap();
    assert!(empty.list().unwrap().is_none());
    assert_eq!(empty.open_file("a").err(), Some(Problem::NoFolder));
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
    files: &'static [(&'static str, &'static str)],
    /// Runs before and is not disturbed. Returns what the operation needs.
    prepare: fn(&mut Files) -> u32,
    run: fn(&mut Files, u32) -> Result<(), Problem>,
}

const SAVE: Scenario = Scenario {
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
    run: Files::save,
};

const UNDO: Scenario = Scenario {
    files: SAVE.files,
    prepare: |files| {
        let answer = (SAVE.prepare)(files);
        files.save(answer).unwrap();
        answer
    },
    run: Files::undo,
};

const RESTORE: Scenario = Scenario {
    files: &[("a", "a1")],
    prepare: |files| save(files, vec![edit("a", "a1", "a2")]).unwrap(),
    run: |files, _| restore(files, "a", "a1"),
};

/// Ends the app at the point with this number, or never if there are fewer.
fn crash_at(point: usize, action: impl FnOnce()) -> bool {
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

/// Ends the app at every point of the operation. Then the repair at the next start is ended at its first
/// point, then at its second and so on, until it gets through.
fn survives_a_crash_everywhere(scenario: &Scenario, without_swap: bool) {
    set_without_swap(without_swap);
    let start = || {
        let (desk, mut files) = Desk::new(scenario.files);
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
        let folder = files.list().unwrap().unwrap();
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

/// The teacher saves, replaces or deletes a file at every point of saving and undoing. Nothing they wrote
/// may be missing afterwards, and the other files have their old or their new content.
fn survives_the_teacher(undoing: bool, without_swap: bool) {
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
    // One of each kind of change. Another file is changed before it and has to be taken back with it.
    for name in ["a", "Neu/Tief/d", "Ordner/b", "Neu/b", "c", "Weiter/c"] {
        let change = || match name {
            "a" => edit("a", "a1", "a2"),
            "Neu/Tief/d" => create("Neu/Tief/d", "d1"),
            "Ordner/b" | "Neu/b" => rename("Ordner/b", "b1", "Neu/b", None),
            _ => rename("c", "c1", "Weiter/c", Some("c2")),
        };
        for (kind, action) in actions.into_iter().enumerate() {
            for point in 0.. {
                let (desk, mut files) = Desk::new(SAVE.files);
                let changes = vec![edit("e", "e1", "e2"), change()];
                let answer = files.prepare("", changes).unwrap();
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
                    for (path, text) in old.iter().filter(|(path, _)| path.as_str() != name) {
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
    survives_the_teacher(false, false);
}

#[test]
fn survives_the_teacher_while_saving_without_swap() {
    survives_the_teacher(false, true);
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
    survives_the_teacher(true, false);
}

#[test]
fn survives_the_teacher_while_undoing_without_swap() {
    survives_the_teacher(true, true);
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
        assert!(!files.list().unwrap().unwrap().found.files.is_empty());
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

fn restart(desk: &Desk, files: Files) -> Files {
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
    assert!(files.list().unwrap().unwrap().last_change.is_none());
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
    let path = files.root().unwrap().join("a");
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
