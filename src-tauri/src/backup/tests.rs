//! Whatever happens to a backup or in the middle of a restore: the app has one whole state, and the teacher's files stay as
//! they are.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::archive::Archive;
use super::*;
use crate::ai::{Choice, Service};
use crate::calendar::{
    Calendar, EventDetails, EventKind, FederalState, SequenceDetails, TodoDetails, YearChange,
};
use crate::files::disk::testing::{crash_at, set_room};
use crate::files::{Change, ClassKind, version_of};
use crate::key_store::Memory;
use crate::settings::Settings;
use crate::{agent, files};

/// All files below a folder with their contents. The file that locks the folder has none, and Windows lets nobody read it.
fn all(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(next) = waiting.pop() {
        for entry in fs::read_dir(next).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                waiting.push(path);
            } else {
                let name = path.strip_prefix(folder).unwrap().to_str().unwrap();
                let content = match name {
                    "lock" => Vec::new(),
                    _ => fs::read(&path).unwrap(),
                };
                found.insert(name.replace('\\', "/"), content);
            }
        }
    }
    found
}

/// The app's own folder with this state, in which every file contains the name of the state.
fn state(folder: &Path, name: &str, files: &[&str]) {
    for file in files {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }
}

const WHOLE: [&str; 6] = [
    "history.db",
    "versions/a",
    "chats.db",
    "work/c/a",
    "calendar.db",
    "settings.json",
];

/// What the app sees of its state.
fn seen(data: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut all = all(data);
    all.retain(|name, _| name != "lock" && !name.starts_with("restore/"));
    all
}

/// Ends the app at every point of the exchange, and then at every point of what the next starts do.
fn survives_every_crash(before: &[&str], opens: bool) {
    let is_new = |data: &Path| {
        let mut seen = seen(data);
        // Its own one, from a try before: SQLite knows what to do with it.
        seen.retain(|name, content| name != "chats.db-journal" || content != b"new");
        seen.keys()
            .eq(BTreeMap::from(WHOLE.map(|name| (name, ()))).keys())
            && seen.values().all(|content| content == b"new")
    };
    let mut crashes = 0;
    let mut is_last = false;
    for first in 0.. {
        if is_last {
            break;
        }
        for later in 0.. {
            let data = tempfile::tempdir().unwrap();
            let data = data.path();
            state(data, "old", before);
            state(&exchange::prepared(data), "new", &WHOLE);
            exchange::mark(data, 7).unwrap();
            let old = seen(data);
            let run = |end: &Cell<Option<Start>>| {
                end.set(Some(exchange::start(data, Duration::ZERO, |data, _| {
                    assert!(is_new(data), "{:?}", seen(data));
                    if opens {
                        return Ok(());
                    }
                    // What SQLite leaves behind when it cannot go on.
                    fs::write(data.join("chats.db-journal"), "new").unwrap();
                    Err(Problem::HistoryUnavailable)
                })));
            };
            let end = Cell::new(None);
            let mut crashed = crash_at(first, || run(&end));
            is_last = !crashed;
            let mut again = 0;
            while crashed {
                crashes += 1;
                again += 1;
                // The first start after the crash is ended too, and all others get one step further.
                crashed = crash_at(later + again - 1, || run(&end));
            }
            match end.get().unwrap() {
                Start::AsBefore if !opens => assert_eq!(seen(data), old),
                Start::Restored(7) if opens => assert!(is_new(data)),
                // The app ended when only the leftovers were still there.
                Start::Normal if opens => assert!(is_new(data)),
                Start::Normal => assert_eq!(seen(data), old),
                other => panic!("{other:?}"),
            }
            assert!(!data.join(RESTORE).exists());
            if is_last || again == 1 {
                break;
            }
        }
    }
    assert!(crashes > 60, "{crashes}");
}

#[test]
fn survives_a_crash_while_an_empty_app_gets_another_state() {
    survives_every_crash(&[], true);
}

#[test]
fn survives_a_crash_while_a_used_app_gets_another_state() {
    let mut before = WHOLE.to_vec();
    before.extend(["history.db-journal", "chats.db-journal", "versions/b"]);
    survives_every_crash(&before, true);
}

#[test]
fn survives_a_crash_while_everything_goes_back() {
    let mut before = WHOLE.to_vec();
    before.extend(["history.db-journal", "chats.db-journal", "versions/b"]);
    survives_every_crash(&before, false);
    // There was no calendar yet and nothing in the working folders.
    survives_every_crash(&["history.db", "chats.db", "history.db-journal"], false);
}

#[test]
fn opens_nothing_while_neither_state_is_complete() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    state(data, "old", &WHOLE);
    state(&exchange::prepared(data), "new", &WHOLE);
    exchange::mark(data, 7).unwrap();
    // Something is in the way of the first step, and also of the way back.
    state(&data.join(RESTORE).join("old"), "other", &["history.db"]);
    let start = || exchange::start(data, Duration::ZERO, |_, _| panic!("nothing is complete"));
    assert_eq!(start(), Start::Stuck);
    assert_eq!(start(), Start::Stuck);
    assert!(seen(data).values().all(|content| content == b"old"));

    // As soon as it is gone, the next start brings everything back.
    fs::remove_file(data.join(RESTORE).join("old/history.db")).unwrap();
    assert_eq!(start(), Start::AsBefore);
    assert_eq!(seen(data).len(), WHOLE.len());
    assert!(!data.join(RESTORE).exists());
}

#[test]
fn waits_for_the_app_that_is_still_ending() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    state(&exchange::prepared(data), "new", &WHOLE);
    exchange::mark(data, 7).unwrap();
    let opens = |_: &Path, _| Ok(());

    // It is open in another window.
    let lock = crate::files::lock(data).unwrap();
    assert_eq!(
        exchange::start(data, Duration::from_millis(150), opens),
        Start::Normal
    );
    assert!(seen(data).is_empty() && exchange::prepared(data).exists());

    let ends = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(lock);
    });
    assert_eq!(
        exchange::start(data, Duration::from_secs(20), opens),
        Start::Restored(7)
    );
    ends.join().unwrap();
    assert_eq!(seen(data).len(), WHOLE.len());
    assert_eq!(exchange::start(data, Duration::ZERO, opens), Start::Normal);
}

#[tokio::test]
async fn a_second_window_opens_nothing_that_is_about_to_be_exchanged() {
    let data = tempfile::tempdir().unwrap();
    let service = Arc::new(FileService::new(data.path().into()));
    fs::create_dir_all(data.path().join(RESTORE)).unwrap();
    exchange::mark(data.path(), 7).unwrap();
    let refused = service.with(|files| files.classes()).await;
    assert_eq!(refused, Err(Problem::AlreadyRunning));
    fs::remove_dir_all(data.path().join(RESTORE)).unwrap();
    assert_eq!(service.with(|files| files.classes()).await, Ok(vec![]));
}

#[test]
fn removes_what_was_not_finished_but_not_from_another_window() {
    let data = tempfile::tempdir().unwrap();
    let data = data.path();
    let opens = |_: &Path, _| panic!("there is nothing to open");
    state(
        data,
        "old",
        &["history.db", "backup/chats.db", "restore/new/history.db"],
    );
    let lock = crate::files::lock(data).unwrap();
    assert_eq!(exchange::start(data, Duration::ZERO, opens), Start::Normal);
    assert_eq!(all(data).len(), 4);
    drop(lock);
    assert_eq!(exchange::start(data, Duration::ZERO, opens), Start::Normal);
    assert_eq!(
        all(data).into_keys().collect::<Vec<_>>(),
        ["history.db", "lock"]
    );
}

/// The app of a teacher who has used it: a class with a file that was changed twice, an answer that waits, a chat with a
/// content in its working folder, a date, and settings.
struct Desk {
    folder: TempDir,
    data: TempDir,
}

const CHAT: &str = "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b";

impl Desk {
    fn new() -> Self {
        let desk = Self {
            folder: tempfile::tempdir().unwrap(),
            data: tempfile::tempdir().unwrap(),
        };
        let class = desk.folder.path().join("8b");
        fs::create_dir(&class).unwrap();
        fs::write(class.join("Plan.docx"), "eins").unwrap();
        let mut files = Files::open(desk.data()).unwrap();
        let class = files.create_class(&class, ClassKind::Class).unwrap();
        for (before, after) in [("eins", "zwei"), ("zwei", "drei")] {
            let edit = Change::Edit {
                path: "8b/Plan.docx".into(),
                based_on: version_of(before.as_bytes()),
                bytes: after.into(),
            };
            let answer = files.prepare(class.id, after, vec![edit]).unwrap();
            files.save(class.id, answer).unwrap();
        }
        let new = Change::Create {
            path: "8b/Neu.docx".into(),
            bytes: "wartet".into(),
        };
        files.prepare(class.id, "wartet", vec![new]).unwrap();
        drop(files);

        let classes = [class];
        agent::try_open_chats(desk.data(), &classes).unwrap();
        let chats = desk.database(CHATS);
        let choice = serde_json::to_string(&Choice::recommended(Service::Gemini)).unwrap();
        let query = "INSERT INTO chats (id, key, class, choice, web_search, name, at)
                     VALUES (5, ?, 1, ?, 1, 'Globus', unixepoch())";
        chats.execute(query, [CHAT, &choice]).unwrap();
        // The chat with the highest number is gone. Its number never comes again.
        chats
            .execute(
                "UPDATE sqlite_sequence SET seq = 9 WHERE name = 'chats'",
                [],
            )
            .unwrap();
        let content = version_of(b"entwurf");
        let file =
            json!({ "content": content, "size": 7, "base": null, "looked_at": [], "pages": null });
        let query = "INSERT INTO work (chat, path, file) VALUES (5, 'Entwurf.docx', ?)";
        chats.execute(query, [file.to_string()]).unwrap();
        crate::files::write_whole(&desk.data().join(WORK).join(CHAT).join(content), b"entwurf")
            .unwrap();

        let calendar = Calendar::new(desk.data().into(), Arc::new(Memory::default()));
        calendar.open(&classes).unwrap();
        calendar.write(None, exam("Globus")).unwrap();
        calendar.write_todo(None, to_do()).unwrap();
        let now = calendar.now().unwrap();
        let details = globe();
        let plan = YearChange::Add { details };
        calendar
            .change_year(1, now.day, None, &now, None, plan)
            .unwrap();
        let settings = Settings {
            introduced: true,
            state: Some(FederalState::BY),
            ..Settings::default()
        };
        SettingsFile::new(desk.data()).write(&settings).unwrap();
        desk
    }

    fn data(&self) -> &Path {
        self.data.path()
    }

    fn database(&self, name: &str) -> Connection {
        Connection::open(self.data().join(name)).unwrap()
    }

    /// Everything of this state, as `copy` gives it.
    fn copied(&self) -> Copied {
        let mut names: Vec<String> = seen(self.data()).into_keys().collect();
        names.retain(|name| !name.starts_with("backup/") && !name.ends_with(ENDING));
        let parts = names
            .into_iter()
            .map(|name| (name.clone(), self.data().join(name)));
        Copied {
            parts: parts.collect(),
            size: 1,
        }
    }

    /// A backup of it in the folder of the teacher.
    fn backup(&self) -> PathBuf {
        let file = self.folder.path().join("Sicherung.korrigio");
        write(&file, &self.copied(), &mut |_| {}).unwrap();
        file
    }

    /// Goes on with another state that is prepared already.
    fn restart(&self) -> Start {
        exchange::mark(self.data(), 7).unwrap();
        start(self.data(), Duration::ZERO)
    }

    fn classes(&self) -> Vec<Class> {
        Files::open(self.data()).unwrap().classes().unwrap()
    }
}

/// A sequence in the plan of the school year.
fn globe() -> SequenceDetails {
    SequenceDetails {
        title: "Globus".into(),
        lessons: 8,
        section: "2.3".into(),
        note: "Kapitel 1".into(),
    }
}

fn exam(title: &str) -> EventDetails {
    EventDetails {
        class: Some(1),
        kind: EventKind::Exam,
        title: title.into(),
        first: "2027-01-18".into(),
        last: "2027-01-18".into(),
        begins: None,
        ends: None,
        note: String::new(),
    }
}

fn to_do() -> TodoDetails {
    TodoDetails {
        class: Some(1),
        text: "Globus holen".into(),
        due: None,
        done: None,
    }
}

fn try_prepare(data: &Path, file: &Path) -> Result<prepare::Prepared, BackupProblem> {
    prepare::prepare(data, file, &mut |_, _| {})
}

#[test]
fn brings_everything_into_an_empty_and_into_a_used_app() {
    let desk = Desk::new();
    let file = desk.backup();
    let empty = tempfile::tempdir().unwrap();
    let used = Desk::new();
    fs::write(used.data().join(VERSIONS).join("mehr"), "von hier").unwrap();
    let calendar = Calendar::new(used.data().into(), Arc::new(Memory::default()));
    calendar.open(&used.classes()).unwrap();
    calendar.write(None, exam("Von hier")).unwrap();
    drop(calendar);
    for data in [empty.path(), used.data()] {
        let before = seen(data);
        let mut told = Vec::new();
        let found = prepare::prepare(data, &file, &mut |read, all| told.push((read, all))).unwrap();
        assert_eq!(
            found.holds,
            Amount {
                classes: 1,
                areas: 0,
                chats: 1,
                events: 1
            }
        );
        assert!(now() - found.made < 60);
        assert!(told.iter().all(|(read, all)| read <= all) && told.last().unwrap().0 > 0);
        assert_eq!(told.last().unwrap().0, told.last().unwrap().1);
        // Nothing has happened yet.
        assert_eq!(seen(data), before);

        exchange::mark(data, found.made).unwrap();
        assert_eq!(start(data, Duration::ZERO), Start::Restored(found.made));
        assert!(!data.join(RESTORE).exists());
        assert!(!data.join(VERSIONS).join("mehr").exists());
        let chats = Connection::open(data.join(CHATS)).unwrap();
        let next = "INSERT INTO chats (key, choice, web_search) VALUES ('', '', 1) RETURNING id";
        assert_eq!(chats.query_row(next, [], |row| row.get(0)), Ok(10));
        let content = data.join(WORK).join(CHAT).join(version_of(b"entwurf"));
        assert_eq!(fs::read(content).unwrap(), b"entwurf");
        let settings = SettingsFile::new(data).read().unwrap();
        assert!(settings.introduced && settings.state == Some(FederalState::BY));
        let calendar = Calendar::new(data.into(), Arc::new(Memory::default()));
        let mut files = Files::open(data).unwrap();
        let class = files.classes().unwrap().remove(0);
        calendar.open(std::slice::from_ref(&class)).unwrap();
        let events = calendar.overview(None).unwrap().events;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].details, exam("Globus"));
        let todos = calendar.todos(None).unwrap().all;
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].todo.details, to_do());
        let now = calendar.now().unwrap();
        let plan = calendar.year_plan(class.id, now.day, None, &now).unwrap();
        assert_eq!(plan.sequences.len(), 1);
        assert_eq!(plan.sequences[0].details, globe());

        // The history goes on: all versions are there, and both changes can be taken back.
        let plan = desk.folder.path().join("8b/Plan.docx");
        let last = |files: &mut Files| {
            let listing = serde_json::to_value(files.list(class.id).unwrap()).unwrap();
            listing["last_change"]["answer"]
                .as_u64()
                .map(|id| id as u32)
        };
        for text in ["zwei", "eins"] {
            let answer = last(&mut files).unwrap();
            files.undo(class.id, answer).unwrap();
            assert_eq!(fs::read_to_string(&plan).unwrap(), text);
        }
        assert_eq!(last(&mut files), None);
        // The answer that waited can still be saved.
        files.save(class.id, 3).unwrap();
        let new = desk.folder.path().join("8b/Neu.docx");
        assert_eq!(fs::read_to_string(&new).unwrap(), "wartet");
        fs::remove_file(new).unwrap();
        fs::write(plan, "drei").unwrap();
    }
}

#[test]
fn leaves_out_what_is_missing_or_damaged_already() {
    let desk = Desk::new();
    let copied = desk.copied();
    let versions = desk.data().join(VERSIONS);
    fs::write(versions.join(version_of(b"eins")), "kaputt").unwrap();
    fs::remove_file(versions.join(version_of(b"zwei"))).unwrap();
    let file = desk.folder.path().join("a.korrigio");
    let saved = write(&file, &copied, &mut |_| {}).unwrap();
    assert_eq!(saved.left_out, 2);
    let empty = tempfile::tempdir().unwrap();
    try_prepare(empty.path(), &file).unwrap();
    let there = fs::read_dir(exchange::prepared(empty.path()).join(VERSIONS)).unwrap();
    assert_eq!(there.count(), copied.parts.len() - 5 - 2);
}

/// Refuses this file without touching the state that is there, and leaves nothing behind.
fn refuses(file: &Path, expected: BackupProblem, what: &str) {
    let data = tempfile::tempdir().unwrap();
    state(data.path(), "old", &WHOLE);
    let refused = try_prepare(data.path(), file).map(|_| ()).unwrap_err();
    assert_eq!(refused, expected, "{what}");
    assert_eq!(all(data.path()).len(), WHOLE.len(), "{what}");
}

#[test]
fn refuses_a_file_that_is_cut_off_or_changed() {
    let desk = Desk::new();
    let file = desk.backup();
    let whole = fs::read(&file).unwrap();
    let cut = desk.folder.path().join("cut.korrigio");
    for length in [60, 1000, whole.len() / 2, whole.len() - 30, whole.len() - 1] {
        fs::write(&cut, &whole[..length]).unwrap();
        refuses(&cut, BackupProblem::Damaged, &format!("{length} bytes"));
    }
    // One other byte in the middle of every entry.
    let mut zip = ZipArchive::new(File::open(&file).unwrap()).unwrap();
    let mut places = Vec::new();
    for at in 0..zip.len() {
        let entry = zip.by_index(at).unwrap();
        if entry.compressed_size() > 0 {
            let start = entry.data_start().unwrap();
            places.push((
                entry.name().unwrap().into_owned(),
                start + entry.compressed_size() / 2,
            ));
        }
    }
    assert!(places.len() > 8, "{places:?}");
    for (name, place) in places {
        let mut changed = whole.clone();
        changed[place as usize] ^= 1;
        fs::write(&cut, changed).unwrap();
        refuses(&cut, BackupProblem::Damaged, &name);
    }
}

#[test]
fn refuses_foreign_files() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.korrigio");
    for content in [
        "",
        "PK",
        "Liebe Frau Muster, das ist ein ganz anderer Text als eine Sicherung.",
    ] {
        fs::write(&file, content).unwrap();
        refuses(&file, BackupProblem::Foreign, content);
    }
    // An ordinary ZIP.
    let mut zip = ZipWriter::new(File::create(&file).unwrap());
    zip.start_file(
        "ein/anderer/ziemlich/langer/Name.txt",
        SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"Hallo").unwrap();
    zip.finish().unwrap();
    refuses(&file, BackupProblem::Foreign, "zip");
}

/// Writes the entries of a backup again after somebody has changed them and the list.
fn forge(file: &Path, change: impl FnOnce(&mut Vec<(String, Vec<u8>)>, &mut Value)) {
    let mut zip = ZipArchive::new(File::open(file).unwrap()).unwrap();
    let mut entries = Vec::new();
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).unwrap();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        entries.push((entry.name().unwrap().into_owned(), content));
    }
    let (name, list) = entries.pop().unwrap();
    let mut list: Value = serde_json::from_slice(&list).unwrap();
    change(&mut entries, &mut list);
    entries.push((name, list.to_string().into()));
    let mut zip = ZipWriter::new(File::create(file).unwrap());
    for (name, content) in entries {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&content).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn refuses_a_changed_list() {
    let desk = Desk::new();
    type Entries = Vec<(String, Vec<u8>)>;
    type Forgery = (&'static str, BackupProblem, fn(&mut Entries, &mut Value));
    let add = |entries: &mut Entries, list: &mut Value, name: &str| {
        let content = b"x".to_vec();
        let listed = json!({ "name": name, "size": 1, "sha256": version_of(&content) });
        list["entries"].as_array_mut().unwrap().push(listed);
        entries.push((name.into(), content));
    };
    for name in [
        "../a",
        "/etc/a",
        "versions/../../a",
        "versions/a",
        "work/a/b",
        "lock",
        "restore/ready",
        "C:\\a",
        "history.db-journal",
    ] {
        let file = desk.backup();
        forge(&file, |entries, list| add(entries, list, name));
        refuses(&file, BackupProblem::Damaged, name);
    }
    let forgeries: [Forgery; 7] = [
        ("newer", BackupProblem::Newer, |_, list| {
            *list = json!({ "format": 5, "something": "else" });
        }),
        ("no format", BackupProblem::Damaged, |_, list| {
            list["format"] = json!(0)
        }),
        ("no list", BackupProblem::Damaged, |_, list| {
            *list = json!([])
        }),
        ("a store is missing", BackupProblem::Damaged, |_, list| {
            let entries = list["entries"].as_array_mut().unwrap();
            entries.retain(|entry| entry["name"] != CALENDAR);
        }),
        ("twice", BackupProblem::Damaged, |_, list| {
            let entries = list["entries"].as_array_mut().unwrap();
            entries.push(entries[0].clone());
        }),
        (
            "a content under the name of another one",
            BackupProblem::Damaged,
            |entries, list| {
                let name = format!("{VERSIONS}/{}", version_of(b"y"));
                let listed = json!({ "name": name, "size": 1, "sha256": version_of(b"x") });
                list["entries"].as_array_mut().unwrap().push(listed);
                entries.push((name, b"x".to_vec()));
            },
        ),
        (
            "settings that nobody can read",
            BackupProblem::Damaged,
            |entries, list| {
                let (_, content) = entries
                    .iter_mut()
                    .find(|(name, _)| name == SETTINGS)
                    .unwrap();
                *content = b"{ half".to_vec();
                for entry in list["entries"].as_array_mut().unwrap() {
                    if entry["name"] == SETTINGS {
                        *entry =
                            json!({ "name": SETTINGS, "size": 6, "sha256": version_of(b"{ half") });
                    }
                }
            },
        ),
    ];
    for (what, expected, change) in forgeries {
        let file = desk.backup();
        forge(&file, change);
        refuses(&file, expected, what);
    }
}

#[test]
fn refuses_a_database_that_the_app_has_not_written() {
    let elsewhere = tempfile::tempdir().unwrap();
    let content = "a".repeat(64);
    let of_pdfs = |version: &str, made_from: &str| {
        format!("INSERT INTO pdfs VALUES ('{version}', '{made_from}', 'docx')")
    };
    let of_templates = |values: &str| {
        format!("INSERT INTO templates (name, purpose, kind, content) VALUES ({values})")
    };
    // Everything in it is right, except for the changed field.
    let of_curricula =
        |field: &str, value: &str| format!("{} UPDATE {field} = {value};", right_curriculum());
    let plan = |field: &str, value: Value| {
        format!(
            "UPDATE answers SET plan = json_set(plan, '$[0].{field}', json('{value}')) WHERE id = 1"
        )
    };
    let out = json!("/a/../b");
    let place = json!({ "path": "/a/../b", "version": version_of(b"eins") });
    let version = json!({ "path": "/a/b", "version": "../../etc/passwd" });
    let of_chat =
        json!({ "content": "../a", "size": 1, "base": null, "looked_at": [], "pages": null });
    let damaged: Vec<(&str, String)> = vec![
        (
            HISTORY,
            "UPDATE documents SET path = '/home/ada/../../etc/passwd'".into(),
        ),
        (HISTORY, "UPDATE documents SET path = 'Plan.docx'".into()),
        (HISTORY, "UPDATE documents SET path = x'00ff'".into()),
        (HISTORY, "UPDATE documents SET version = '../a'".into()),
        (HISTORY, "UPDATE entries SET version = '../a'".into()),
        (HISTORY, "UPDATE folders SET path = '/home/ada/..'".into()),
        (HISTORY, "UPDATE folders SET name = '../8b'".into()),
        (HISTORY, "UPDATE folders SET name = '8b/Prüfungen'".into()),
        (
            HISTORY,
            format!("UPDATE answers SET folders = '[{out}]' WHERE id = 1"),
        ),
        (HISTORY, plan("from", place.clone())),
        (HISTORY, plan("to", place.clone())),
        (HISTORY, plan("same", place)),
        (HISTORY, plan("to", version)),
        (HISTORY, plan("made_folders", json!([out]))),
        (HISTORY, plan("left_folders", json!([out]))),
        (HISTORY, "UPDATE answers SET plan = '{ half'".into()),
        (HISTORY, of_pdfs("../a", &content)),
        (HISTORY, of_pdfs(&content, "../a")),
        (
            HISTORY,
            "CREATE TRIGGER t AFTER INSERT ON entries BEGIN DELETE FROM classes; END".into(),
        ),
        (HISTORY, "CREATE VIEW v AS SELECT 1".into()),
        (
            HISTORY,
            "PRAGMA foreign_keys = OFF; DELETE FROM classes".into(),
        ),
        (HISTORY, "UPDATE classes SET colour = 'teal; x'".into()),
        (HISTORY, "DROP TABLE entries".into()),
        (HISTORY, "PRAGMA user_version = 0".into()),
        (CHATS, "UPDATE chats SET key = '../a'".into()),
        (CHATS, format!("UPDATE work SET file = '{of_chat}'")),
        (CHATS, of_templates("'a', '', 'exe', x'00'")),
        (CHATS, of_templates("'', '', 'docx', x'00'")),
        (
            CHATS,
            of_templates("'a' || char(10) || 'b', '', 'docx', x'00'"),
        ),
        (
            CHATS,
            of_templates("printf('%.61c', 'a'), '', 'docx', x'00'"),
        ),
        (
            CHATS,
            of_templates("'a', printf('%.201c', 'a'), 'docx', x'00'"),
        ),
        (
            CHATS,
            of_templates("'a', '# Neu' || char(10), 'docx', x'00'"),
        ),
        (
            CHATS,
            of_templates("'a', '', 'docx', zeroblob(20 * 1024 * 1024 + 1)"),
        ),
        (CHATS, of_curricula("curricula SET title", "''")),
        (
            CHATS,
            of_curricula("curricula SET title", "'a' || char(10) || '# Neu'"),
        ),
        (
            CHATS,
            of_curricula("curricula SET title", "printf('%.101c', 'a')"),
        ),
        (
            CHATS,
            of_curricula("curricula SET subject", "printf('%.61c', 'a')"),
        ),
        (
            CHATS,
            of_curricula("curricula SET school", "'a' || char(10) || 'b'"),
        ),
        (CHATS, of_curricula("curricula SET state", "'XX'")),
        (CHATS, of_curricula("curricula SET added", "'gestern'")),
        (CHATS, of_curricula("curricula SET source", "'../a'")),
        (
            CHATS,
            of_curricula("curricula SET address", "'http://bildung.rlp.de/a.pdf'"),
        ),
        (
            CHATS,
            of_curricula("curricula SET address", "'https://a.test/' || printf('%.2000c', 'a')"),
        ),
        (
            CHATS,
            of_curricula("curricula SET content", "zeroblob(50 * 1024 * 1024 + 1)"),
        ),
        (
            CHATS,
            of_curricula(
                "curricula SET title = 'a'; WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i + 1 FROM n WHERE i < 1001)
                 INSERT INTO curriculum_pages SELECT 1, i, '' FROM n; UPDATE curricula SET title",
                "'a'",
            ),
        ),
        (CHATS, of_curricula("curricula_in_use SET level", "'middle'")),
        (
            CHATS,
            of_curricula("class_details SET school", "printf('%.61c', 'a')"),
        ),
        (CHATS, of_curricula("class_details SET year", "14")),
        (CHATS, of_curricula("class_details SET confirmed", "'bald'")),
        (
            CHATS,
            "CREATE TRIGGER t AFTER INSERT ON steps BEGIN DELETE FROM chats; END".into(),
        ),
        (CALENDAR, "CREATE VIEW v AS SELECT 1".into()),
        (CALENDAR, "DROP TABLE changes".into()),
        (CALENDAR, "UPDATE todos SET text = 'a' || char(10) || 'b'".into()),
        (CALENDAR, "UPDATE todos SET due = 'bald'".into()),
        (
            CALENDAR,
            "UPDATE todos SET due = '2027-01-18', kind = 'a', number = 1, day = ''".into(),
        ),
        (
            CALENDAR,
            "INSERT INTO todo_changes (chat, call, before, after) VALUES ('a', 'b', '[]', '{}')".into(),
        ),
        (
            CALENDAR,
            "INSERT INTO changes (chat, call, before, after) VALUES ('a', 'b', '[]',
                 '[{\"id\":1,\"details\":{\"class\":1,\"kind\":\"exam\",\"title\":\"a\",\"first\":\"bald\",\"last\":\"bald\",\"note\":\"\"}}]')"
                .into(),
        ),
        (
            CALENDAR,
            "INSERT INTO plan_changes (chat, call, before, after) VALUES ('a', 'b', '[]', '[]')".into(),
        ),
        (CALENDAR, "UPDATE sequences SET lessons = 0".into()),
        (CALENDAR, "UPDATE plans SET begins = 'bald'".into()),
    ];
    let newer = [
        (HISTORY, files::HISTORY_FORMAT),
        (CHATS, agent::CHATS_FORMAT),
        (CALENDAR, crate::calendar::FORMAT),
    ]
    .map(|(store, format)| (store, format!("PRAGMA user_version = {}", format + 1)));
    let damaged = damaged.into_iter().map(|it| (it, BackupProblem::Damaged));
    let all = damaged.chain(newer.into_iter().map(|it| (it, BackupProblem::Newer)));
    // One desk for all of them would keep the changes.
    std::thread::scope(|scope| {
        for ((store, change), expected) in all {
            let elsewhere = elsewhere.path();
            scope.spawn(move || {
                let desk = Desk::new();
                desk.database(store).execute_batch(&change).unwrap();
                refuses(&desk.backup(), expected, &change);
                assert_eq!(fs::read_dir(elsewhere).unwrap().count(), 0);
            });
        }
    });
}

/// Adds a curriculum as the app would do it.
fn right_curriculum() -> String {
    let source = version_of(b"lehrplan");
    format!(
        "INSERT INTO curricula (title, subject, state, school, added, source, contents, content, address)
             VALUES ('a', '', 'BY', '', '2027-01-18', '{source}', '', x'00', 'https://bildung.rlp.de/a.pdf');
         INSERT INTO curriculum_pages VALUES (1, 1, 'a');
         INSERT INTO curricula_in_use VALUES (1, 'lower', 1);
         INSERT INTO class_details VALUES (1, '', 8, '2027-07-31', NULL);"
    )
}

/// Otherwise the changes in the test before could be refused for another reason.
#[test]
fn accepts_a_curriculum_that_is_right() {
    let desk = Desk::new();
    desk.database(CHATS)
        .execute_batch(&right_curriculum())
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    try_prepare(data.path(), &desk.backup()).unwrap();
}

#[test]
fn takes_nothing_but_rows_from_a_database() {
    let desk = Desk::new();
    desk.database(HISTORY)
        .execute_batch("CREATE TABLE more (a); INSERT INTO more VALUES (1); ALTER TABLE documents ADD COLUMN b")
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    try_prepare(data.path(), &desk.backup()).unwrap();
    let new = Connection::open(exchange::prepared(data.path()).join(HISTORY)).unwrap();
    let fresh = tempfile::tempdir().unwrap();
    files::convert(fresh.path()).unwrap();
    let fresh = Connection::open(fresh.path().join(HISTORY)).unwrap();
    let schema = |database: &Connection| {
        let query = "SELECT group_concat(sql) FROM (SELECT sql FROM sqlite_schema ORDER BY name)";
        database
            .query_row(query, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    assert_eq!(schema(&new), schema(&fresh));
}

#[test]
fn reads_what_older_versions_have_written() {
    let desk = Desk::new();
    let folder = desk.classes()[0].folders[0]
        .path
        .to_str()
        .unwrap()
        .to_owned();
    // As the first version of the history, see `converts_the_history_of_the_first_version` in the file service.
    desk.database(HISTORY)
        .execute_batch(
            "DROP TABLE pdfs; DROP TABLE folders; DROP TABLE classes; CREATE TABLE folder (path TEXT NOT NULL);
             ALTER TABLE answers RENAME COLUMN folders TO folder;
             UPDATE answers SET folder = folder ->> '$[0]'; PRAGMA user_version = 1;",
        )
        .unwrap();
    desk.database(HISTORY)
        .execute("INSERT INTO folder VALUES (?)", [folder])
        .unwrap();
    desk.database(CHATS)
        .execute_batch("DROP TABLE curricula_in_use; DROP TABLE curriculum_pages; DROP TABLE curricula; DROP TABLE class_details;
             DROP TABLE templates; DROP TABLE said; PRAGMA user_version = 6",
        )
        .unwrap();
    // There were no lessons yet, and nothing about them.
    desk.database(CALENDAR)
        .execute_batch(crate::calendar::AS_FORMAT_7)
        .unwrap();
    desk.database(CALENDAR)
        .execute_batch(
            "DROP TABLE weekly; DROP TABLE singles; DROP TABLE letters; DROP TABLE source; DROP TABLE kinds;
             DROP TABLE lessons; DROP TABLE prepared; DROP TABLE remarks; DROP TABLE chosen; DROP TABLE plans; DROP TABLE sequences; DROP TABLE plan_calls; DROP TABLE todos; DROP TABLE todo_changes; PRAGMA user_version = 1;",
        )
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let file = desk.backup();
    forge(&file, |_, list| {
        assert_eq!(list["format"], json!(4));
        list["format"] = json!(1);
    });
    let found = try_prepare(data.path(), &file).unwrap();
    assert_eq!(
        found.holds,
        Amount {
            classes: 1,
            areas: 0,
            chats: 1,
            events: 1
        }
    );
    assert_eq!(found.classes[0].name, "8b");
}

/// As an app without areas has left it, and then with one.
#[test]
fn an_area_comes_back_as_one_and_what_was_there_before_as_classes() {
    let desk = Desk::new();
    let back = "ALTER TABLE classes DROP COLUMN kind; PRAGMA user_version = 4;";
    desk.database(HISTORY).execute_batch(back).unwrap();
    let old = desk.backup();
    let data = tempfile::tempdir().unwrap();
    let found = try_prepare(data.path(), &old).unwrap();
    assert_eq!((found.holds.classes, found.holds.areas), (1, 0));
    assert_eq!(found.classes[0].kind, ClassKind::Class);

    let folder = desk.folder.path().join("Oberstufe");
    fs::create_dir(&folder).unwrap();
    let mut files = Files::open(desk.data()).unwrap();
    files.create_class(&folder, ClassKind::Area).unwrap();
    drop(files);
    fs::remove_file(&old).unwrap();
    let new = desk.backup();
    let data = tempfile::tempdir().unwrap();
    let found = try_prepare(data.path(), &new).unwrap();
    assert_eq!((found.holds.classes, found.holds.areas), (1, 1));
    assert_eq!(found.classes[1].kind, ClassKind::Area);
}

/// It can have another content with the same size and time, so it is read once.
#[test]
fn compares_every_file_after_a_restore() {
    let desk = Desk::new();
    let class = desk.classes().remove(0);
    let mut files = Files::open(desk.data()).unwrap();
    files.list(class.id).unwrap();
    drop(files);
    let plan = desk.folder.path().join("8b/Plan.docx");
    let time = fs::metadata(&plan).unwrap().modified().unwrap();
    let file = desk.backup();
    fs::write(&plan, "vier").unwrap();
    File::options()
        .write(true)
        .open(&plan)
        .unwrap()
        .set_modified(time)
        .unwrap();
    // As long as nobody restores anything, both say that it is the same file.
    let known = |data: &Path| {
        let mut files = Files::open(data).unwrap();
        files.list(1).unwrap();
        files.entries(1, 1).unwrap().len()
    };
    assert_eq!(known(desk.data()), 3);
    try_prepare(desk.data(), &file).unwrap();
    assert_eq!(desk.restart(), Start::Restored(7));
    assert_eq!(known(desk.data()), 4);
}

/// What was not saved yet is nowhere else, so it is always there.
#[test]
fn keeps_what_waits_also_without_older_versions() {
    let desk = Desk::new();
    let mut files = Files::open(desk.data()).unwrap();
    let copy = desk.data().join("copy.db");
    let waiting = files.copy_to(&copy, false).unwrap();
    assert_eq!(waiting, [version_of(b"wartet")]);
    assert_eq!(files.content_sizes().unwrap(), (4 * 3 + 6, 6));
    fs::remove_file(&copy).unwrap();
    assert_eq!(files.copy_to(&copy, true).unwrap().len(), 4);
}

/// SQLite has other ways to say that the disk is full than the system.
#[test]
fn a_full_disk_is_never_taken_for_a_damaged_store() {
    let full = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL);
    let full = || rusqlite::Error::SqliteFailure(full, None);
    assert_eq!(Problem::from(full()), Problem::NoSpace);
    assert_eq!(prepare::from_given(full()), BackupProblem::NoSpace);
    assert_eq!(prepare::damaged(Problem::NoSpace), BackupProblem::NoSpace);
    let refused = Err::<(), _>(Problem::from(io::Error::from(ErrorKind::StorageFull)));
    assert_eq!(
        refused.map_err(BackupProblem::from),
        Err(BackupProblem::NoSpace)
    );

    let data = tempfile::tempdir().unwrap();
    let database = Connection::open(data.path().join("a.db")).unwrap();
    database
        .execute_batch("PRAGMA max_page_count = 2; CREATE TABLE a (b);")
        .unwrap();
    let written = database.execute("INSERT INTO a VALUES (zeroblob(99999))", []);
    assert_eq!(
        written.map_err(BackupProblem::from),
        Err(BackupProblem::NoSpace)
    );
}

#[test]
fn an_answer_that_was_just_being_saved_touches_no_folder() {
    let desk = Desk::new();
    let plan = desk.folder.path().join("8b/Plan.docx");
    let history = desk.database(HISTORY);
    // The first answer once more, as an undo and as one of the agent, and one that still had to be tidied up.
    history
        .execute_batch(
            "INSERT INTO answers (key, folders, kind, description, state, plan)
             SELECT key, folders, 'undo', '', 'saving', plan FROM answers WHERE id = 2;
             UPDATE answers SET state = 'saving' WHERE id = 3; UPDATE answers SET state = 'tidying' WHERE id = 1;",
        )
        .unwrap();
    let key: String = history
        .query_row("SELECT key FROM answers WHERE id = 2", [], |row| row.get(0))
        .unwrap();
    drop(history);
    let file = desk.backup();
    // Meanwhile the teacher has written something, and a file of the app lies beside it.
    let helper = plan.with_file_name(format!(".~korrigio-{key}-0-old.tmp"));
    fs::write(&helper, "zwei").unwrap();
    fs::write(desk.folder.path().join("8b/Neu.docx"), "wartet").unwrap();
    let before = all(&desk.folder.path().join("8b"));

    let used = Desk::new();
    try_prepare(used.data(), &file).unwrap();
    assert_eq!(used.restart(), Start::Restored(7));
    let mut files = Files::open(used.data()).unwrap();
    files.list(1).unwrap();
    assert_eq!(all(&desk.folder.path().join("8b")), before);
    drop(files);
    let history = used.database(HISTORY);
    let mut states = history
        .prepare("SELECT state FROM answers ORDER BY id")
        .unwrap();
    let states = states.query_map([], |row| row.get::<_, String>(0)).unwrap();
    assert_eq!(
        states.map(Result::unwrap).collect::<Vec<_>>(),
        ["saved", "saved", "waiting"]
    );
}

/// A folder outside the class in an answer that waits or is undone is never removed.
#[test]
fn removes_no_folder_outside_the_class() {
    let desk = Desk::new();
    let outside = desk.folder.path().canonicalize().unwrap().join("leer");
    fs::create_dir(&outside).unwrap();
    let folders = json!([outside]).to_string();
    let change = "UPDATE answers SET plan =
                  json_set(plan, '$[0].left_folders', json(?1), '$[0].made_folders', json(?1))";
    desk.database(HISTORY).execute(change, [folders]).unwrap();
    let used = Desk::new();
    try_prepare(used.data(), &desk.backup()).unwrap();
    assert_eq!(used.restart(), Start::Restored(7));
    let mut files = Files::open(used.data()).unwrap();
    files.save(1, 3).unwrap();
    files.undo(1, 2).unwrap();
    assert!(desk.folder.path().join("8b/Neu.docx").exists() && outside.exists());
}

#[test]
fn goes_back_when_the_restored_state_cannot_be_opened() {
    let desk = Desk::new();
    let used = Desk::new();
    let before = seen(used.data());
    try_prepare(used.data(), &desk.backup()).unwrap();
    // Something destroys it between the check and the next start.
    fs::write(exchange::prepared(used.data()).join(CALENDAR), "kaputt").unwrap();
    assert_eq!(used.restart(), Start::AsBefore);
    assert_eq!(seen(used.data()), before);
    assert_eq!(used.classes().len(), 1);
}

#[test]
fn leaves_nothing_behind_when_the_disk_is_full() {
    let desk = Desk::new();
    let copied = desk.copied();
    let target = desk.folder.path().join("a.korrigio");
    fs::write(&target, "die von gestern").unwrap();
    let file = desk.backup();
    let data = tempfile::tempdir().unwrap();
    state(data.path(), "old", &WHOLE);
    let mut full = [0, 0];
    for pieces in 0.. {
        set_room(Some(pieces));
        let written = write(&target, &copied, &mut |_| {});
        set_room(Some(pieces));
        let prepared = try_prepare(data.path(), &file).map(|_| ());
        set_room(None);
        if written.is_ok() && prepared.is_ok() {
            break;
        }
        match written {
            Err(problem) => {
                assert_eq!(problem, BackupProblem::NoSpace);
                assert_eq!(fs::read_to_string(&target).unwrap(), "die von gestern");
                full[0] += 1;
            }
            Ok(_) => fs::write(&target, "die von gestern").unwrap(),
        }
        if let Err(problem) = prepared {
            assert_eq!(problem, BackupProblem::NoSpace);
            assert_eq!(all(data.path()).len(), WHOLE.len());
            full[1] += 1;
        }
        assert!(
            !all(desk.folder.path())
                .keys()
                .any(|name| name.ends_with(disk::UNFINISHED))
        );
    }
    assert!(full.iter().all(|times| *times > 5), "{full:?}");
}

#[test]
fn a_file_with_the_name_of_a_backup_is_always_whole() {
    let desk = Desk::new();
    let copied = desk.copied();
    let target = desk.folder.path().join("a.korrigio");
    let unfinished = desk.folder.path().join("a.korrigio.unfertig");
    for is_replaced in [false, true] {
        for point in 0.. {
            let _ = fs::remove_file(&target);
            if is_replaced {
                fs::write(&target, "die von gestern").unwrap();
            }
            let crashed = crash_at(point, || {
                drop(write(&target, &copied, &mut |_| {}).unwrap())
            });
            if !crashed {
                assert!(point > 5);
                break;
            }
            match is_replaced {
                true => assert_eq!(fs::read_to_string(&target).unwrap(), "die von gestern"),
                false => assert!(!target.exists()),
            }
            assert!(unfinished.exists());
        }
        // The next one takes the place of what was left behind.
        assert!(!unfinished.exists());
        Archive::open(&target).unwrap().check(&mut |_| {}).unwrap();
    }
}

#[test]
fn takes_only_places_where_nobody_else_reads_it() {
    let desk = Desk::new();
    let classes = desk.classes();
    let place = |chosen: PathBuf| place(&chosen, &classes, desk.data());
    let folder = desk.folder.path().canonicalize().unwrap();
    for (name, expected) in [
        ("Sicherung.korrigio", "Sicherung.korrigio"),
        ("Sicherung.KORRIGIO", "Sicherung.KORRIGIO"),
        ("Sicherung 1.2", "Sicherung 1.2.korrigio"),
    ] {
        assert_eq!(place(folder.join(name)), Ok(folder.join(expected)));
    }
    // The dialog has not asked about this one.
    fs::write(folder.join("a.korrigio"), "").unwrap();
    assert_eq!(place(folder.join("a")), Ok(folder.join("a (2).korrigio")));
    assert_eq!(
        place(folder.join("a.korrigio")),
        Ok(folder.join("a.korrigio"))
    );

    fs::create_dir(folder.join("8b/Globus")).unwrap();
    for inside in ["8b/a", "8b/Globus/a.korrigio"] {
        let refused = BackupProblem::BadPlace(Some("8b".into()));
        assert_eq!(place(folder.join(inside)), Err(refused));
    }
    let own = desk.data().join(VERSIONS).join("a");
    assert_eq!(place(own), Err(BackupProblem::BadPlace(None)));
}
