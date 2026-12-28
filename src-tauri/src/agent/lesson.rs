//! A lesson as one file, which a teacher gives to a colleague themselves: the app sends it to nobody. It is an ordinary ZIP with
//! the documents, a page that everybody can read, and a description for the app. It has what the teacher has seen before saving and
//! nothing else. Here is only the file: what goes along is prepared in `handover.rs`, and so is the chat that goes on with it.
//!
//! A file that comes in is not trusted. It is complete or refused, and only names that the app itself gives are understood.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::added::{MAX_ADDED_BYTES, MAX_FILE_BYTES, MAX_FILES, Prepared, picture};
use super::handover::{ChatOrigin, Taken};
use super::shared::PYTHON;
use super::{Agent, Chosen, Refusal, Refused};
use crate::files::{Class, Problem, Unread, comparable, disk, numbered, portable, read_chosen};
use crate::pages::ending_of;
use crate::photo;
use crate::workspace::{self, Limits, Outcome};

/// It grows with everything that an older version of the app would not understand or would leave out without a word.
const FORMAT: u32 = 1;

pub const ENDING: &str = "zip";
const DESCRIPTION: &str = "korrigio-agent.json";
/// For whoever does not have the app.
const PAGE: &str = "Zuerst lesen.html";
/// The folder with the documents.
const MATERIAL: &str = "Material";
/// The name of a lesson that has none.
const NAMELESS: &str = "Unterrichtsmaterial";

/// Far more than the description of ten files.
const MAX_DESCRIPTION: u64 = 1024 * 1024;
/// With what the systems add when somebody has unpacked it and packed it again.
const MAX_ENTRIES: usize = 100;
/// The documents are stored as they are, so the file is hardly larger than they are.
const MAX_BYTES: u64 = MAX_ADDED_BYTES + 2 * MAX_DESCRIPTION;

/// From these kinds `workspace/office/nameless.py` takes the names.
const WITH_NAMES: &[&str] = &[
    "docx", "pptx", "ppsx", "xlsx", "odt", "odp", "ods", "ggb", "pdf",
];
/// These have no place for a name beside their text.
const PLAIN: &[&str] = &["txt", "md", "csv"];
/// For a long PDF.
const CLEANING: Duration = Duration::from_secs(180);

#[derive(Serialize, Deserialize)]
struct Description {
    format: u32,
    title: String,
    summary: String,
    /// The names of the documents, in the order of the teacher.
    files: Vec<String>,
}

/// Why a lesson of a colleague cannot be opened. Nothing of it is there then.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "detail")]
pub enum LessonProblem {
    /// This is no lesson from this app.
    Foreign,
    /// Something is missing in it, was added or cannot be read.
    Damaged,
    /// A newer version of the app has made it.
    Newer,
    TooLarge,
    /// More than one file was dropped.
    Several,
    /// These documents in it are of no use.
    Files(Vec<Refused>),
    App(Problem),
}

impl From<Problem> for LessonProblem {
    fn from(problem: Problem) -> Self {
        Self::App(problem)
    }
}

impl From<ZipError> for LessonProblem {
    fn from(error: ZipError) -> Self {
        eprintln!("a lesson cannot be read: {error}");
        Self::Damaged
    }
}

impl Agent {
    /// Takes the names of its authors out of a waiting copy, which goes along with the files `beside`. The teacher's own file stays as
    /// it is.
    pub(super) async fn forget_names(
        &self,
        id: u32,
        beside: &[u32],
    ) -> Result<Result<(), Refusal>, Problem> {
        let file = self.waiting_files(&[id])?.remove(0);
        let ending = ending_of(file.name());
        if PLAIN.contains(&ending.as_str()) {
            return Ok(Ok(()));
        }
        let cleaned = if WITH_NAMES.contains(&ending.as_str()) {
            self.nameless(&ending, &file).await?
        } else {
            let clean = move || match photo::format_of(file.bytes(), &ending) {
                Ok(Some(format)) => Ok(picture(
                    file.name(),
                    photo::without_notes(file.bytes(), format)?,
                )),
                _ => Err(Refusal::KeepsNames),
            };
            blocking(clean).await?
        };
        let cleaned = match cleaned {
            Ok(cleaned) => cleaned,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // It can have become a little larger, and the colleague's app has the same limits.
        let beside = self.waiting_files(beside)?;
        let beside: u64 = beside.iter().map(|file| file.bytes().len() as u64).sum();
        let fits = check_size(cleaned.bytes().len() as u64, beside);
        Ok(fits.map(|()| self.change_file(id, cleaned)))
    }

    async fn nameless(
        &self,
        ending: &str,
        file: &Prepared,
    ) -> Result<Result<Prepared, Refusal>, Problem> {
        let given = workspace::File {
            name: format!("datei.{ending}"),
            bytes: file.bytes().into(),
        };
        let wanted = format!("fertig.{ending}");
        let code = format!(
            "import nameless\nnameless.copy({}, {})",
            json!(given.name),
            json!(wanted)
        );
        let limits = Limits {
            time: CLEANING,
            ..Limits::default()
        };
        let ran = {
            let _memory = self.memory_for_teacher(PYTHON).await;
            self.workspace.run(&code, &[given], limits).await
        };
        let ran = ran.map_err(|error| {
            eprintln!("the names cannot be taken out of a document: {error}");
            Problem::Failed
        })?;
        let ran = match ran {
            Outcome::Finished(ran) => ran,
            Outcome::TimeOver | Outcome::OutputTooLarge => return Ok(Err(Refusal::TooLarge)),
        };
        if let Some(error) = ran.error {
            // The PDF can only be changed with a password.
            if error.contains("PermissionError") {
                return Ok(Err(Refusal::Locked));
            }
            let end = error.trim_end().lines().last().unwrap_or_default();
            eprintln!("the names cannot be taken out of a document: {end}");
            return Ok(Err(Refusal::Damaged));
        }
        let cleaned = ran.files.into_iter().find(|file| file.name == wanted);
        let cleaned = cleaned.ok_or(Problem::Failed)?;
        Ok(Ok(file.with_content(cleaned.bytes)))
    }

    /// Writes a lesson with these waiting files where the teacher wants it, and returns where it is.
    pub async fn save_lesson(
        &self,
        chosen: PathBuf,
        title: &str,
        summary: &str,
        files: &[u32],
    ) -> Result<String, Problem> {
        let files = self.waiting_files(files)?;
        let classes = self.classes().await?;
        let origin = ChatOrigin {
            chat: title.into(),
            class: None,
            summary: summary.into(),
        };
        let origin = origin.checked();
        let write = move || {
            let packed = pack(&origin, &files)?;
            let (target, replaces) = place(&chosen, &classes)?;
            disk::finish(&target, replaces, |unfinished| {
                disk::room()?;
                let mut file = File::create(unfinished)?;
                file.write_all(&packed)?;
                disk::sync(&file)
            })?;
            Ok(dunce::simplified(&target).display().to_string())
        };
        blocking(write).await?
    }

    /// Reads a lesson of a colleague. Its documents wait like added ones.
    pub async fn open_lesson(&self, file: PathBuf) -> Result<Taken, LessonProblem> {
        self.enter().await?;
        let read = move || {
            let bytes = read_chosen(&file, MAX_BYTES).map_err(|unread| match unread {
                Unread::TooLarge => LessonProblem::TooLarge,
                Unread::Folder => LessonProblem::Foreign,
                Unread::Failed(cause) => Problem::from(cause).into(),
            })?;
            unpack(&bytes)
        };
        let (origin, chosen) = blocking(read).await??;
        let added = self.add_files(chosen, &[]).await;
        if !added.refused.is_empty() {
            let ids: Vec<u32> = added.files.iter().map(|file| file.id).collect();
            self.remove_files(&ids);
            return Err(LessonProblem::Files(added.refused));
        }
        Ok(Taken {
            origin,
            files: added.files,
            problem: None,
        })
    }
}

/// Whether a file of this size can go along with others that have so many bytes together.
fn check_size(size: u64, beside: u64) -> Result<(), Refusal> {
    if size > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    match beside + size > MAX_ADDED_BYTES {
        true => Err(Refusal::TooLargeTogether),
        false => Ok(()),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Problem> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        eprintln!("a lesson was interrupted: {error}");
        Problem::Failed
    })
}

/// The name under which the dialog suggests to save it.
pub fn file_name(title: &str) -> String {
    let title = match title.trim() {
        "" => NAMELESS,
        title => title,
    };
    // A dot in the title is not the beginning of an ending.
    portable(&format!("{title}.{ENDING}"))
}

/// Where the lesson is saved, and whether it may replace a file there. The dialog has asked about that, but only for exactly this
/// name, and never in the folder of a class, where the history does not have the other file.
fn place(chosen: &Path, classes: &[Class]) -> Result<(PathBuf, bool), Problem> {
    let name = chosen.file_name().and_then(|name| name.to_str());
    let name = name.ok_or(Problem::Failed)?;
    let folder = fs::canonicalize(chosen.parent().ok_or(Problem::Failed)?)?;
    let is_whole = ending_of(name) == ENDING;
    let is_in_class = classes
        .iter()
        .any(|class| class.folder_of(&folder).is_some());
    if is_whole && !is_in_class {
        return Ok((folder.join(name), true));
    }
    let name = match is_whole {
        true => name.into(),
        false => format!("{name}.{ENDING}"),
    };
    for name in numbered(&name) {
        let place = folder.join(name);
        if !disk::exists(&place)? {
            return Ok((place, false));
        }
    }
    unreachable!("there is always a next number")
}

fn pack(origin: &ChatOrigin, files: &[Arc<Prepared>]) -> io::Result<Vec<u8>> {
    let mut names: Vec<String> = Vec::new();
    for file in files {
        let is_free = |name: &String| {
            let mut taken = names.iter();
            taken.all(|known| comparable(known) != comparable(name))
        };
        let name = portable(file.name());
        let free = numbered(&name).find(is_free);
        names.push(free.expect("there is always a next number"));
    }
    let title = match origin.chat.as_str() {
        "" => NAMELESS,
        title => title,
    };
    let page = page(title, &origin.summary, &names);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let compressed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(PAGE, compressed)?;
    zip.write_all(page.as_bytes())?;
    for (name, file) in names.iter().zip(files) {
        zip.start_file(format!("{MATERIAL}/{name}"), compressed)?;
        zip.write_all(file.bytes())?;
    }
    zip.start_file(DESCRIPTION, compressed)?;
    zip.write_all(&serde_json::to_vec_pretty(&Description {
        format: FORMAT,
        title: title.into(),
        summary: origin.summary.clone(),
        files: names,
    })?)?;
    Ok(zip.finish()?.into_inner())
}

/// What a colleague without the app reads. It loads nothing and has no scripts.
fn page(title: &str, summary: &str, files: &[String]) -> String {
    let (title, summary) = (as_html(title), as_html(summary));
    let summary = match summary.as_str() {
        "" => String::new(),
        summary => format!("<h2>Ziel und Konzept</h2>\n<p class=\"summary\">{summary}</p>\n"),
    };
    let files: String = files
        .iter()
        .map(|name| format!("<li>{}</li>\n", as_html(name)))
        .collect();
    let files = match files.as_str() {
        "" => String::new(),
        files => format!("<h2>Dateien im Ordner „{MATERIAL}“</h2>\n<ul>\n{files}</ul>\n"),
    };
    format!(
        "<!doctype html>
<html lang=\"de\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width\">
<title>{title}</title>
<style>
body {{ max-width: 42rem; margin: 2rem auto; padding: 0 1rem; font: 1.05rem/1.6 sans-serif; color: #222; }}
.summary {{ white-space: pre-wrap; }}
footer {{ margin-top: 3rem; border-top: 1px solid #ccc; font-size: 0.9rem; }}
</style>
</head>
<body>
<h1>{title}</h1>
{summary}{files}<footer><p>Mit der kostenlosen App Korrigio Agent kannst du diese ZIP-Datei öffnen und das Material an deine Klasse \
anpassen: <a href=\"https://korrigio.de/agent\">korrigio.de/agent</a></p></footer>
</body>
</html>
"
    )
}

fn as_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The paths of all entries.
fn paths(zip: &ZipArchive<Cursor<&[u8]>>) -> Result<Vec<String>, ZipError> {
    zip.file_names()
        .map(|path| path.map(String::from))
        .collect()
}

/// The description in the ZIP. Whoever has unpacked the lesson and packed it again often has a folder around it.
fn find_description(paths: &[String]) -> Option<&String> {
    let mut paths = paths.iter();
    paths.find(|path| path.rsplit('/').next() == Some(DESCRIPTION))
}

pub(super) fn is_lesson(bytes: &[u8]) -> bool {
    let paths = ZipArchive::new(Cursor::new(bytes)).and_then(|zip| paths(&zip));
    paths.is_ok_and(|paths| find_description(&paths).is_some())
}

fn unpack(bytes: &[u8]) -> Result<(ChatOrigin, Vec<Chosen>), LessonProblem> {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(bytes)) else {
        return Err(LessonProblem::Foreign);
    };
    let paths = paths(&zip)?;
    let found = find_description(&paths).ok_or(LessonProblem::Foreign)?;
    if paths.len() > MAX_ENTRIES {
        return Err(LessonProblem::Damaged);
    }
    let description = read(&mut zip, found, MAX_DESCRIPTION)?.ok_or(LessonProblem::Damaged)?;
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    // The rest of a newer description can look different.
    match serde_json::from_slice(&description) {
        Ok(Format { format: 1..=FORMAT }) => {}
        Ok(Format { format }) if format > FORMAT => return Err(LessonProblem::Newer),
        _ => return Err(LessonProblem::Damaged),
    }
    let description: Description =
        serde_json::from_slice(&description).map_err(|_| LessonProblem::Damaged)?;

    let mut wanted = HashSet::new();
    let is_right = |name: &String| portable(name) == *name && is_known_kind(name);
    let are_right =
        (description.files.iter()).all(|name| is_right(name) && wanted.insert(comparable(name)));
    // The systems put hidden files beside the others.
    let folder = format!("{}{MATERIAL}/", found.trim_end_matches(DESCRIPTION));
    let inside: Vec<(String, &String)> = (paths.iter())
        .filter_map(|path| {
            let name = path.strip_prefix(&folder)?;
            let is_file = !name.is_empty() && !name.starts_with('.');
            is_file.then(|| (comparable(name), path))
        })
        .collect();
    let is_complete = inside.len() == wanted.len()
        && inside
            .iter()
            .all(|(name, _)| wanted.contains(name.as_str()));
    if !are_right || !is_complete || wanted.len() > MAX_FILES {
        return Err(LessonProblem::Damaged);
    }
    let mut room = MAX_ADDED_BYTES;
    let mut files = Vec::new();
    for name in description.files {
        let known = inside.iter().find(|(known, _)| *known == comparable(&name));
        let (_, path) = known.ok_or(LessonProblem::Damaged)?;
        let bytes =
            read(&mut zip, path, room.min(MAX_FILE_BYTES))?.ok_or(LessonProblem::TooLarge)?;
        room -= bytes.len() as u64;
        files.push(Chosen::Copy { name, bytes });
    }
    let origin = ChatOrigin {
        chat: description.title,
        class: None,
        summary: description.summary,
    };
    Ok((origin.checked(), files))
}

/// Whether the app itself would have put a file with this name into a lesson.
fn is_known_kind(name: &str) -> bool {
    let ending = ending_of(name);
    let ending = ending.as_str();
    WITH_NAMES.contains(&ending) || PLAIN.contains(&ending) || photo::endings().contains(&ending)
}

/// One entry of the ZIP, or nothing if it is larger than this, whatever its header says.
fn read(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    limit: u64,
) -> Result<Option<Vec<u8>>, LessonProblem> {
    let mut bytes = Vec::new();
    let mut entry = zip.by_name(name)?.take(limit + 1);
    entry.read_to_end(&mut bytes).map_err(ZipError::from)?;
    Ok((bytes.len() as u64 <= limit).then_some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> ChatOrigin {
        ChatOrigin {
            chat: "Der <Globus>".into(),
            class: None,
            summary: "Ziel: Orte & Längen.\nDann üben.".into(),
        }
    }

    fn file(name: &str, content: &str) -> Arc<Prepared> {
        Arc::new(Prepared::new(name, content.into()))
    }

    /// Every entry of a lesson, changed and packed again. An empty content takes the entry out.
    fn forged(lesson: &[u8], changes: &[(&str, &[u8])]) -> Vec<u8> {
        let mut old = ZipArchive::new(Cursor::new(lesson)).unwrap();
        let mut entries = Vec::new();
        for path in paths(&old).unwrap() {
            let bytes = read(&mut old, &path, MAX_BYTES).unwrap().unwrap();
            entries.push((path, bytes));
        }
        for (path, bytes) in changes {
            entries.retain(|(known, _)| known != path);
            if !bytes.is_empty() {
                entries.push(((*path).into(), bytes.to_vec()));
            }
        }
        packed(&entries)
    }

    fn packed(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(name.as_str(), options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn described(files: serde_json::Value) -> Vec<u8> {
        let all = json!({ "format": 1, "title": "T", "summary": "S", "files": files });
        serde_json::to_vec(&all).unwrap()
    }

    fn names(files: &[Chosen]) -> Vec<(&str, &[u8])> {
        let copies = files.iter().map(|file| match file {
            Chosen::Copy { name, bytes } => (name.as_str(), bytes.as_slice()),
            _ => panic!("only copies come out of a lesson"),
        });
        copies.collect()
    }

    fn lesson() -> Vec<u8> {
        let files = [
            file("Übung.docx", "PK eins"),
            file("übung.docx", "PK zwei"),
            file("a:b.txt", "drei"),
        ];
        pack(&origin(), &files).unwrap()
    }

    fn refusal(bytes: &[u8]) -> LessonProblem {
        unpack(bytes).map(|(origin, _)| origin).unwrap_err()
    }

    #[test]
    fn what_was_packed_comes_out_again_in_its_order() {
        let lesson = lesson();
        assert!(is_lesson(&lesson));
        let (read, files) = unpack(&lesson).unwrap();
        assert_eq!(read, origin());
        // Each name exists once on every system.
        let expected: [(&str, &[u8]); 3] = [
            ("Übung.docx", b"PK eins"),
            ("übung (2).docx", b"PK zwei"),
            ("a-b.txt", b"drei"),
        ];
        assert_eq!(names(&files), expected);
        // Without documents there is still the concept.
        let (_, files) = unpack(&pack(&origin(), &[]).unwrap()).unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn everybody_can_read_the_page_and_nothing_in_it_is_code() {
        let lesson = lesson();
        let mut zip = ZipArchive::new(Cursor::new(&*lesson)).unwrap();
        let page = read(&mut zip, PAGE, MAX_BYTES).unwrap().unwrap();
        let page = String::from_utf8(page).unwrap();
        for part in [
            "<h1>Der &lt;Globus&gt;</h1>",
            "Ziel: Orte &amp; Längen.\nDann üben.",
            "<li>übung (2).docx</li>",
            "https://korrigio.de/agent",
        ] {
            assert!(page.contains(part), "{part}: {page}");
        }
        assert!(!page.contains("<Globus>") && !page.contains("<script"));
    }

    #[test]
    fn a_lesson_that_somebody_has_unpacked_and_packed_again_is_still_one() {
        let lesson = lesson();
        let mut old = ZipArchive::new(Cursor::new(&*lesson)).unwrap();
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for path in paths(&old).unwrap() {
            let bytes = read(&mut old, &path, MAX_BYTES).unwrap().unwrap();
            // macOS stores "ü" as two signs.
            let path = path.replace('Ü', "U\u{308}").replace('ü', "u\u{308}");
            entries.push((format!("Globus/{path}"), bytes));
        }
        for path in [
            "Globus/.DS_Store",
            "Globus/Material/.DS_Store",
            "__MACOSX/Globus/Material/._a-b.txt",
        ] {
            entries.push((path.into(), b"x".to_vec()));
        }
        let (_, files) = unpack(&packed(&entries)).unwrap();
        assert_eq!(names(&files)[0], ("Übung.docx", &b"PK eins"[..]));
        assert_eq!(files.len(), 3);
    }

    #[test]
    fn a_lesson_is_complete_or_refused() {
        let whole = lesson();
        assert_eq!(refusal(b"kein ZIP"), LessonProblem::Foreign);
        assert_eq!(refusal(&whole[..whole.len() / 2]), LessonProblem::Foreign);
        assert_eq!(
            refusal(&forged(&whole, &[(DESCRIPTION, b"")])),
            LessonProblem::Foreign
        );
        assert!(!is_lesson(&forged(&whole, &[(DESCRIPTION, b"")])));
        // A newer one can look different in everything else.
        let newer = forged(&whole, &[(DESCRIPTION, br#"{"format": 2, "titel": 1}"#)]);
        assert_eq!(refusal(&newer), LessonProblem::Newer);
        let too_many: Vec<String> = (0..11).map(|number| format!("{number}.txt")).collect();
        let entries: Vec<String> = too_many
            .iter()
            .map(|name| format!("Material/{name}"))
            .collect();
        let mut eleven: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|name| (name.as_str(), &b"x"[..]))
            .collect();
        let all = described(json!(too_many));
        eleven.push((DESCRIPTION, &all));
        let bare = packed(&[]);
        for damaged in [
            forged(&whole, &[(DESCRIPTION, b"{}")]),
            forged(&whole, &[(DESCRIPTION, br#"{"format": 0}"#)]),
            forged(&whole, &[(DESCRIPTION, br#"{"format": 1}"#)]),
            forged(&whole, &[("Material/a-b.txt", b"")]),
            forged(&whole, &[("Material/mehr.txt", b"x")]),
            forged(&whole, &[("Material/tief/mehr.txt", b"x")]),
            forged(&bare, &eleven),
        ] {
            assert_eq!(refusal(&damaged), LessonProblem::Damaged);
        }
        let entries: Vec<_> = (0..=MAX_ENTRIES)
            .map(|number| format!("{number}"))
            .collect();
        let many: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|name| (name.as_str(), &b"x"[..]))
            .collect();
        assert_eq!(refusal(&forged(&whole, &many)), LessonProblem::Damaged);
        // The checksum of a content is wrong.
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [
            (DESCRIPTION, &*described(json!(["a.txt"]))),
            ("Material/a.txt", b"INHALT"),
        ] {
            zip.start_file(name, stored).unwrap();
            zip.write_all(content).unwrap();
        }
        let mut broken = zip.finish().unwrap().into_inner();
        assert_eq!(names(&unpack(&broken).unwrap().1).len(), 1);
        let at = broken
            .windows(6)
            .position(|part| part == b"INHALT")
            .unwrap();
        broken[at] = b'X';
        assert_eq!(refusal(&broken), LessonProblem::Damaged);
    }

    #[test]
    fn only_names_and_kinds_of_the_app_are_taken() {
        for name in [
            "../a.txt",
            "/etc/a.txt",
            "C:\\a.txt",
            "a/b.txt",
            "..\\a.txt",
            ".a.txt",
            "con.txt",
            "a.txt ",
            "a\u{202e}\n.txt",
            "a.exe",
            "a.html",
            "a.docm",
            "a.zip",
            "a.doc",
            "a",
            "",
        ] {
            let path = format!("Material/{name}");
            let forged = forged(
                &packed(&[]),
                &[(&path, b"x"), (DESCRIPTION, &described(json!([name])))],
            );
            assert_eq!(refusal(&forged), LessonProblem::Damaged, "{name:?}");
        }
        let twice = described(json!(["a.txt", "A.txt"]));
        let forged = forged(
            &packed(&[]),
            &[
                ("Material/a.txt", b"x"),
                ("Material/A.txt", b"y"),
                (DESCRIPTION, &twice),
            ],
        );
        assert_eq!(refusal(&forged), LessonProblem::Damaged);
    }

    #[test]
    fn a_small_file_cannot_become_a_huge_one() {
        let zeros = vec![0; MAX_FILE_BYTES as usize + 1];
        let largest = &zeros[1..];
        // One that is too large alone, and three that are only too large together.
        for contents in [vec![&zeros[..]], vec![largest; 3]] {
            let names: Vec<String> = (0..contents.len()).map(|at| format!("{at}.txt")).collect();
            let mut entries: Vec<(String, &[u8])> = (names.iter())
                .zip(contents)
                .map(|(name, content)| (format!("Material/{name}"), content))
                .collect();
            let description = described(json!(names));
            entries.push((DESCRIPTION.into(), &description));
            let entries: Vec<(&str, &[u8])> = (entries.iter())
                .map(|(name, content)| (name.as_str(), *content))
                .collect();
            let bomb = forged(&packed(&[]), &entries);
            assert!(bomb.len() < 1024 * 1024);
            assert_eq!(refusal(&bomb), LessonProblem::TooLarge);
        }
        let long = vec![b' '; MAX_DESCRIPTION as usize + 1];
        let bomb = forged(&packed(&[]), &[(DESCRIPTION, &long)]);
        assert_eq!(refusal(&bomb), LessonProblem::Damaged);
    }

    #[test]
    fn a_colleague_can_open_whatever_is_saved() {
        let half = MAX_ADDED_BYTES / 2;
        assert_eq!(check_size(half, half), Ok(()));
        assert_eq!(check_size(half, half + 1), Err(Refusal::TooLargeTogether));
        assert_eq!(check_size(MAX_FILE_BYTES + 1, 0), Err(Refusal::TooLarge));
    }

    #[test]
    fn replaces_only_what_the_dialog_has_asked_about() {
        let folder = tempfile::tempdir().unwrap();
        let own = fs::canonicalize(folder.path()).unwrap();
        let to = |name: &str| place(&own.join(name), &[]).unwrap();
        fs::write(own.join("Globus.zip"), "alt").unwrap();
        assert_eq!(to("Globus.zip"), (own.join("Globus.zip"), true));
        assert_eq!(to("Karte.ZIP"), (own.join("Karte.ZIP"), true));
        // Nobody was asked about the name with the ending.
        assert_eq!(to("Globus"), (own.join("Globus (2).zip"), false));
        assert_eq!(to("Plan 1.8"), (own.join("Plan 1.8.zip"), false));
        assert_eq!(file_name(" 1.8: Der Globus "), "1.8- Der Globus.zip");
        assert_eq!(file_name(" "), "Unterrichtsmaterial.zip");
    }
}
