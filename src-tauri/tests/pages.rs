//! Turns documents into pictures with the converter supplied with the app. The files in `documents/` were made for
//! these tests; the other documents are made here by the Python of the closed workspace.

#[cfg(unix)]
mod common;

use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use korrigio_agent::pages::{self, Converter, Limits, PagePicture, Pages, PagesError, Stopped};
use korrigio_agent::workspace::{self, File, Outcome, Workspace};
use tokio::process::Command;

const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

fn app() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_korrigio-agent")
        .expect("cargo sets it")
        .into()
}

fn supplied() -> PathBuf {
    Path::new(REPOSITORY).join("converter/runtime")
}

/// One for all tests, as in the app. The folder of a teacher can have such a name.
fn pages() -> &'static Pages {
    static PAGES: OnceLock<Pages> = OnceLock::new();
    PAGES.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("Jürgen & Söhne/pages");
        Pages::new(&app(), &supplied(), None, &folder)
    })
}

fn stored(name: &str) -> File {
    let path = Path::new(REPOSITORY)
        .join("src-tauri/tests/documents")
        .join(name);
    File {
        name: name.into(),
        bytes: std::fs::read(path).unwrap(),
    }
}

/// Runs Python that saves one document, or changes the given one.
async fn made_from(files: &[File], code: &str) -> File {
    let program = format!("korrigio-agent-workspace{}", std::env::consts::EXE_SUFFIX);
    let workspace = Workspace::new(
        &app(),
        &app().with_file_name(program),
        &Path::new(REPOSITORY).join("workspace"),
    );
    match workspace
        .run(code, files, workspace::Limits::default())
        .await
    {
        Ok(Outcome::Finished(mut result)) if result.error.is_none() && result.files.len() == 1 => {
            result.files.remove(0)
        }
        other => panic!("no document: {other:?}"),
    }
}

async fn made(code: &str) -> File {
    made_from(&[], code).await
}

/// Three pages with a page break after the first and the second.
const SHEET: &str = r#"
from docx import Document
document = Document()
for number in (1, 2, 3):
    document.add_heading(f"Aufgabe {number}", 1)
    document.add_paragraph("Berechne die Beschleunigung des Körpers.")
    if number < 3:
        document.add_page_break()
document.save("Übung 1.docx")
"#;

fn slides(name: &str, content_type: &str) -> String {
    format!(
        r#"
from pptx import Presentation
slides = Presentation()
for number in (1, 2, 3):
    slide = slides.slides.add_slide(slides.slide_layouts[1])
    slide.shapes.title.text = f"Folie {{number}}"
    slide.placeholders[1].text = "Längengrade"
slides.part._content_type = "application/vnd.openxmlformats-officedocument.presentationml.{content_type}.main+xml"
slides.save("{name}")
"#
    )
}

/// A page with one paragraph: the text in this font.
#[cfg(target_os = "linux")]
fn in_font(font: &str) -> String {
    format!(
        r#"
from docx import Document
document = Document()
run = document.add_paragraph().add_run("Übungsblatt größer weiß 123 " * 12)
run.font.name = "{font}"
document.save("Schrift.docx")
"#
    )
}

/// How many bytes a page takes as a picture says enough here: an empty page is compressed to very little.
fn has_ink(picture: &PagePicture) -> bool {
    picture.jpeg.starts_with(&[0xff, 0xd8]) && picture.jpeg.len() > 25_000
}

async fn assert_three_pages(document: File, converted_by: Option<Converter>) {
    let seen = pages().look(&document, 1..=PAGES).await;
    let seen = seen.unwrap_or_else(|error| panic!("{}: {error}", document.name));
    assert_eq!(
        (seen.total, seen.converted_by),
        (3, converted_by),
        "{}",
        document.name
    );
    let numbers: Vec<_> = seen.pictures.iter().map(|picture| picture.page).collect();
    assert_eq!(numbers, [1, 2, 3], "{}", document.name);
    for picture in &seen.pictures {
        assert!(has_ink(picture), "{} page {}", document.name, picture.page);
        assert!(
            !picture.incomplete,
            "{} page {}",
            document.name, picture.page
        );
    }
    assert!(
        seen.pictures[0].jpeg != seen.pictures[1].jpeg,
        "{}",
        document.name
    );
}

const PAGES: usize = 10;

#[tokio::test]
async fn shows_every_page_of_a_word_file() {
    assert_three_pages(made(SHEET).await, Some(Converter::OnlyOffice)).await;
}

#[tokio::test]
async fn shows_every_slide_of_presentations() {
    let pptx = made(&slides("Folien.pptx", "presentation")).await;
    assert_three_pages(pptx, Some(Converter::OnlyOffice)).await;
    let ppsx = made(&slides("Folien.ppsx", "slideshow")).await;
    assert_three_pages(ppsx, Some(Converter::OnlyOffice)).await;
}

#[tokio::test]
async fn shows_every_page_of_other_formats() {
    for name in ["blatt.odt", "blatt.doc", "folien.ppt"] {
        assert_three_pages(stored(name), Some(Converter::OnlyOffice)).await;
    }
}

#[tokio::test]
async fn shows_a_scan() {
    let seen = pages().look(&stored("scan.pdf"), 1..=PAGES).await.unwrap();
    assert_eq!((seen.total, seen.converted_by), (2, None));
    assert_eq!(seen.pictures.len(), 2);
    for picture in &seen.pictures {
        assert!(has_ink(picture) && !picture.incomplete);
    }
}

#[tokio::test]
async fn shows_only_the_wanted_pages() {
    let document = made(SHEET).await;
    let numbers = async |wanted| {
        let seen = pages().look(&document, wanted).await.unwrap();
        assert_eq!(seen.total, 3);
        seen.pictures
            .iter()
            .map(|picture| picture.page)
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers(2..=2).await, [2]);
    assert_eq!(numbers(0..=1).await, [1]);
    assert_eq!(numbers(3..=usize::MAX).await, [3]);
    let missing = pages().look(&document, 4..=5).await;
    assert!(
        matches!(missing, Err(PagesError::NoSuchPage { total: 3 })),
        "{missing:?}"
    );
}

#[tokio::test]
async fn shows_no_more_than_a_request_can_take() {
    let code = r#"
from docx import Document
document = Document()
for number in range(24):
    document.add_page_break()
document.save("lang.docx")
"#;
    let seen = pages().look(&made(code).await, 1..=100).await.unwrap();
    assert_eq!(
        (seen.total, seen.pictures.len()),
        (25, pages::PAGES_AT_ONCE)
    );
}

#[tokio::test]
async fn shows_formulas() {
    let sheet = |formula: &str| {
        format!(
            r#"
from docx import Document
from docx.oxml import parse_xml
M = "http://schemas.openxmlformats.org/officeDocument/2006/math"
document = Document()
document.add_paragraph()._p.append(parse_xml(f'<m:oMath xmlns:m="{{M}}">{formula}</m:oMath>'))
document.save("Formel.docx")
"#
        )
    };
    let part = |tag: &str, text: &str| format!("<m:{tag}><m:r><m:t>{text}</m:t></m:r></m:{tag}>");
    let fraction = format!("<m:f>{}{}</m:f>", part("num", "Δv"), part("den", "Δt"));
    let mut pictures = Vec::new();
    for formula in [fraction.as_str(), "<m:r><m:t>ΔvΔt</m:t></m:r>", ""] {
        let mut seen = pages()
            .look(&made(&sheet(formula)).await, 1..=1)
            .await
            .unwrap();
        pictures.push(seen.pictures.remove(0).jpeg);
    }
    // The fraction is drawn, and as a fraction.
    assert!(pictures[0] != pictures[1]);
    assert!(pictures[0] != pictures[2]);
    assert!(pictures[1] != pictures[2]);
}

/// Where the lines of black text and pictures begin on each page, in pixels, and how many pixels there are red as the answers.
async fn lines_and_red(document: &File) -> (Vec<Vec<u32>>, Vec<usize>) {
    let seen = pages().look(document, 1..=PAGES).await.unwrap();
    assert_eq!(seen.converted_by, Some(Converter::OnlyOffice));
    let looked_at = seen.pictures.iter().map(|picture| {
        let page = image::load_from_memory(&picture.jpeg).unwrap().to_rgb8();
        let is_black = |row: &u32| {
            (0..page.width()).any(|column| page.get_pixel(column, *row).0.iter().all(|it| *it < 90))
        };
        let rows = (0..page.height()).filter(is_black);
        let red = page.pixels().filter(|it| it.0[0] > 150 && it.0[1] < 90);
        let (lines, _) = rows.fold((Vec::new(), None), |(mut lines, last), row| {
            if last.is_none_or(|last| row > last + 1) {
                lines.push(row);
            }
            (lines, Some(row))
        });
        (lines, red.count())
    });
    looked_at.unzip()
}

/// The solution of a sheet is the sheet, filled in: every task and picture stands on the same page in the same place.
#[tokio::test]
async fn a_solution_moves_nothing_on_the_sheet() {
    let sheet = made(
        r##"
import os, solution
from docx import Document
from docx.shared import Mm
from PIL import Image
Image.new("RGB", (400, 200), "black").save("bild.png")
sheet = Document()
for number in range(1, 5):
    sheet.add_heading(f"Aufgabe {number}", 1)
    sheet.add_paragraph(f"Berechne die Kraft {number}.")
    solution.add_lines(sheet, 3, height_mm=11)
    sheet.add_paragraph(f"Der Ort {number} liegt bei ____________________ Breite.")
    sheet.add_paragraph(f"Stimmt es {number}?  ☐ ja  ☐ nein")
    table = sheet.add_table(2, 2, style="Table Grid")
    table.cell(0, 0).text, table.cell(1, 0).text = "Stadt", f"Oslo {number}"
    table.rows[1].height = Mm(9)
sheet.add_picture("bild.png", width=Mm(60))
os.remove("bild.png")
sheet.save("Blatt.docx")
"##,
    )
    .await;
    let fill = |more: &str| {
        format!(
            r##"
import os, solution
from formula import frac, sub
from PIL import Image, ImageDraw
picture = Image.new("RGB", (400, 200), "black")
picture.save("alt.png")
ImageDraw.Draw(picture).rectangle((100, 50, 300, 150), fill="#C00000")
picture.save("neu.png")
filled = solution.load("Blatt.docx")
for number in range(1, 5):
    filled.lines(f"Berechne die Kraft {{number}}.", ("F = ", frac("W", "s")), " ist die Kraft, die den Wagen auf dem ganzen Weg nach vorn zieht, bis er am Ende steht.")
    filled.gaps(f"Der Ort {{number}} liegt bei ____ Breite.", "30° nördlicher")
    filled.tick(f"Stimmt es {{number}}? ☐ ja ☐ nein", "nein")
    filled.write(filled.table(f"Oslo {{number}}").cell(1, 1), ("x = ", sub("x", "0")))
filled.picture("alt.png", "neu.png")
{more}
filled.save("Blatt Lösung.docx")
os.remove("Blatt.docx")
os.remove("alt.png")
os.remove("neu.png")
"##
        )
    };
    let (empty, no_red) = lines_and_red(&sheet).await;
    assert!(empty.len() > 1, "a sheet of several pages");
    assert!(no_red.iter().all(|red| *red == 0), "{no_red:?}");
    // The edges of the red answers are partly dark in a JPEG, so there can be more lines, but none may be missing.
    let same = |other: &[Vec<u32>]| {
        other.len() == empty.len()
            && empty.iter().zip(other).all(|(lines, others)| {
                let is_there = |line: &u32| others.iter().any(|it| it.abs_diff(*line) <= 2);
                lines.iter().all(is_there)
            })
    };
    let (solution, red) =
        lines_and_red(&made_from(std::slice::from_ref(&sheet), &fill("")).await).await;
    assert!(same(&solution), "{empty:?}\n{solution:?}");
    assert!(
        red.iter().all(|red| *red > 500),
        "answers on every page: {red:?}"
    );
    let longer = fill("filled.document.paragraphs[1].add_run(' Und noch viel mehr.' * 9)");
    let (moved, _) = lines_and_red(&made_from(&[sheet], &longer).await).await;
    assert!(!same(&moved), "it would be seen");
}

/// Counts the requests that arrive and answers them with nothing.
fn listen() -> (u16, Arc<AtomicUsize>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    std::thread::spawn(move || {
        for connection in server.incoming() {
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = connection.unwrap().read(&mut [0; 1024]);
        }
    });
    (port, requests)
}

const RED_PICTURE: &str = r#"
from PIL import Image
Image.new("RGB", (100, 100), "red").save("bild.png")
"#;

/// A Word file with a red picture, or with a link to a picture instead.
fn with_picture(link: Option<&str>) -> String {
    let link = link.unwrap_or_default();
    format!(
        r#"{RED_PICTURE}
import os
from docx import Document
from docx.opc.constants import RELATIONSHIP_TYPE
from docx.oxml.ns import qn
from docx.shared import Cm
document = Document()
document.add_picture("bild.png", width=Cm(10), height=Cm(10))
os.remove("bild.png")
if link := "{link}":
    [picture] = document.element.body.xpath(".//a:blip")
    del picture.attrib[qn("r:embed")]
    picture.set(qn("r:link"), document.part.relate_to(link, RELATIONSHIP_TYPE.IMAGE, is_external=True))
document.save("Bild.docx")
"#
    )
}

/// Puts a linked picture into `blatt.odt`.
fn with_link(link: &str) -> String {
    format!(
        r#"
import zipfile
with zipfile.ZipFile("blatt.odt") as archive:
    parts = {{name: archive.read(name) for name in archive.namelist()}}
frame = '<text:p><draw:frame text:anchor-type="as-char" svg:width="10cm" svg:height="10cm"><draw:image xlink:href="{link}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame></text:p></office:text>'
text = parts["content.xml"].decode()
assert "</office:text>" in text
parts["content.xml"] = text.replace("</office:text>", frame).encode()
with zipfile.ZipFile("blatt.odt", "w") as archive:
    for name, content in parts.items():
        archive.writestr(name, content)
"#
    )
}

/// A document could otherwise carry data out of the closed workspace, or files of the computer into a picture. The
/// converter draws a black box where a linked picture is missing.
#[tokio::test]
async fn follows_no_link_in_a_document() {
    let (port, requests) = listen();
    let folder = tempfile::tempdir().unwrap();
    let picture = folder.path().join("bild.png");
    std::fs::write(&picture, made(RED_PICTURE).await.bytes).unwrap();
    let web = format!("http://127.0.0.1:{port}/bild.png");
    let local = url::Url::from_file_path(&picture).unwrap().to_string();
    let path = picture.to_str().unwrap().replace('\\', "/");
    let look = async |document: File| {
        let seen = pages().look(&document, 1..=PAGES).await.unwrap();
        assert_eq!(seen.converted_by, Some(Converter::OnlyOffice));
        let pictures = seen.pictures.into_iter().map(|picture| picture.jpeg);
        pictures.collect::<Vec<_>>()
    };

    let with_web = look(made(&with_picture(Some(&web))).await).await;
    for link in [&local, &path] {
        let with_local = look(made(&with_picture(Some(link))).await).await;
        assert!(with_local == with_web, "{link}");
    }
    let embedded = look(made(&with_picture(None)).await).await;
    assert!(embedded != with_web, "a red picture would be seen");

    let with_web = look(made_from(&[stored("blatt.odt")], &with_link(&web)).await).await;
    let with_local = look(made_from(&[stored("blatt.odt")], &with_link(&local)).await).await;
    assert!(with_local == with_web);
    assert_eq!(requests.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn says_why_a_document_cannot_be_shown() {
    // If LibreOffice was tried, the result would be that it is missing.
    let missing = PathBuf::from("/missing/soffice");
    let folder = tempfile::tempdir().unwrap();
    let pages = Pages::new(&app(), &supplied(), Some(missing), folder.path());
    for name in ["gesperrt.docx", "gesperrt.pdf"] {
        let result = pages.look(&stored(name), 1..=1).await;
        assert!(
            matches!(result, Err(PagesError::Locked)),
            "{name}: {result:?}"
        );
    }
    let mut table = stored("blatt.odt");
    table.name = "Noten.xlsx".into();
    let result = pages.look(&table, 1..=1).await;
    assert!(
        matches!(result, Err(PagesError::UnknownFormat)),
        "{result:?}"
    );
    let mut damaged = stored("blatt.odt");
    damaged.bytes.truncate(2_000);
    let result = pages.look(&damaged, 1..=1).await;
    assert!(
        matches!(&result, Err(PagesError::App(reason)) if reason.contains("soffice")),
        "{result:?}"
    );
}

#[tokio::test]
async fn recognises_damaged_documents() {
    for name in ["blatt.odt", "blatt.doc", "folien.ppt", "scan.pdf"] {
        let beginning = stored(name).bytes[..2_000].to_vec();
        for bytes in [beginning, b"kein Dokument".to_vec()] {
            let document = File {
                name: name.into(),
                bytes,
            };
            let result = pages().look(&document, 1..=1).await;
            assert!(
                matches!(result, Err(PagesError::Damaged)),
                "{name}: {result:?}"
            );
        }
    }
}

/// The first picture of the scan cannot be read any more.
#[tokio::test]
async fn says_that_something_is_missing_on_a_page() {
    let mut scan = stored("scan.pdf");
    let start = scan
        .bytes
        .windows(3)
        .position(|bytes| bytes == [0xff, 0xd8, 0xff]);
    let start = start.unwrap();
    scan.bytes[start..start + 600].fill(0);
    let seen = pages().look(&scan, 1..=2).await.unwrap();
    let incomplete: Vec<_> = seen
        .pictures
        .iter()
        .map(|picture| picture.incomplete)
        .collect();
    assert_eq!(incomplete, [true, false]);
}

#[tokio::test]
async fn keeps_the_limits_while_drawing() {
    let folder = tempfile::tempdir().unwrap();
    let with = |limits| {
        let pages = Pages::new(&app(), &supplied(), None, folder.path());
        pages.with_limits(limits)
    };
    let little = with(Limits {
        memory: 1,
        ..Limits::default()
    });
    let result = little.look(&stored("scan.pdf"), 1..=2).await;
    assert!(
        matches!(result, Err(PagesError::TooMuchMemory)),
        "{result:?}"
    );
    let short = with(Limits {
        time: Duration::ZERO,
        ..Limits::default()
    });
    let result = short.look(&stored("scan.pdf"), 1..=1).await;
    assert!(matches!(result, Err(PagesError::TimeOver)), "{result:?}");
}

fn python() -> Command {
    Command::new(if cfg!(windows) { "python" } else { "python3" })
}

/// A full pipe would stop the program, and all of the text would fill the app's memory.
#[tokio::test]
async fn keeps_the_beginning_of_a_long_text() {
    let mut command = python();
    let code = "import sys; sys.stdout.write('o' * 1_000_000); sys.stderr.write('e' * 1_000_000)";
    command.args(["-c", code]);
    let ended = pages::run(command, Limits::default()).await.unwrap();
    assert!(ended.status.success());
    assert!(ended.output == "o".repeat(64 * 1024));
    assert!(ended.message == "e".repeat(64 * 1024));
}

/// Python that starts itself again and waits. Only the second one works, until it is ended.
fn endless(work: &str) -> Command {
    let mut command = python();
    command.args([
        "-c",
        "import subprocess, sys; subprocess.run([sys.executable, '-c', sys.argv[1]])",
        &format!("import time\nblocks = []\nwhile True:\n    {work}\n    time.sleep(0.01)"),
    ]);
    command
}

/// The second program writes the mark again and again as long as it lives.
async fn assert_ended(mark: &Path) {
    assert!(mark.exists(), "the second program never ran");
    tokio::time::sleep(Duration::from_millis(300)).await;
    std::fs::remove_file(mark).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!mark.exists(), "the second program still runs");
}

#[tokio::test]
async fn ends_everything_that_takes_too_long_or_too_much() {
    let folder = tempfile::tempdir().unwrap();
    let mark = folder.path().join("mark");
    let write = format!("open(r'{}', 'w').close()", mark.display());

    let limits = Limits {
        time: Duration::from_secs(4),
        ..Limits::default()
    };
    let result = pages::run(endless(&write), limits).await;
    assert_eq!(result.unwrap_err(), Stopped::TimeOver);
    assert_ended(&mark).await;

    let limits = Limits {
        memory: 300_000_000,
        ..Limits::default()
    };
    let fill = format!("{write}; blocks.append(b'x' * 10_000_000)");
    let result = pages::run(endless(&fill), limits).await;
    assert_eq!(result.unwrap_err(), Stopped::TooMuchMemory);
    assert_ended(&mark).await;

    // The teacher stops the answer, and the call is dropped.
    let call = pages::run(endless(&write), Limits::default());
    assert!(
        tokio::time::timeout(Duration::from_secs(4), call)
            .await
            .is_err()
    );
    assert_ended(&mark).await;
}

#[tokio::test]
async fn names_a_missing_program() {
    let folder = tempfile::tempdir().unwrap();
    let missing = Pages::new(&app(), folder.path(), None, &folder.path().join("pages"));
    let result = missing.look(&stored("blatt.odt"), 1..=1).await;
    let Err(PagesError::App(reason)) = result else {
        panic!("{result:?}");
    };
    assert!(reason.contains("x2t"), "{reason}");
}

/// Many systems have some of these fonts themselves, and then the pictures of the pages would not show that the
/// supplied ones are missing.
#[tokio::test]
async fn lists_the_supplied_fonts() {
    let list = pages().fonts().await.unwrap();
    let list = std::fs::read_to_string(list.join("AllFonts.js")).unwrap();
    for name in [
        "Carlito",
        "Caladea",
        "Liberation Sans",
        "Liberation Serif",
        "Liberation Mono",
        "Asana Math",
    ] {
        assert!(list.contains(&format!("\"{name}\"")), "{name} is missing");
    }
    // No system has this one, so the supplied folder was really read.
    assert!(list.contains("ASC.ttf"));
    let supplied = supplied().join("fonts/liberation/LiberationSans-Regular.ttf");
    assert!(supplied.is_file());
}

/// A computer without fonts of Microsoft, as in the checks on GitHub.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn replaces_missing_fonts() {
    let look = async |font: &str| {
        let mut seen = pages()
            .look(&made(&in_font(font)).await, 1..=1)
            .await
            .unwrap();
        seen.pictures.remove(0).jpeg
    };
    let unknown = look("Gibt Es Nicht").await;
    for (missing, replacement) in [
        ("Calibri Light", "Carlito"),
        ("Calibri", "Carlito"),
        ("Cambria", "Caladea"),
        ("Arial", "Liberation Sans"),
        ("Times New Roman", "Liberation Serif"),
        ("Courier New", "Liberation Mono"),
    ] {
        let installed = Command::new("fc-list").arg(missing).output().await.unwrap();
        if !installed.stdout.is_empty() {
            assert!(std::env::var_os("CI").is_none(), "{missing} is installed");
            continue;
        }
        let picture = look(missing).await;
        assert!(picture == look(replacement).await, "{missing}");
        // An unknown font also becomes Liberation Sans.
        if missing != "Arial" {
            assert!(picture != unknown, "{missing}");
        }
    }
}

/// A crash comes from the PDF. That the files could not be read or written, or an answer nobody expects, does not.
#[cfg(unix)]
#[tokio::test]
async fn tells_a_crash_from_a_fault_of_the_app() {
    let folder = tempfile::tempdir().unwrap();
    let app = folder.path().join("app");
    let pages = Pages::new(&app, &supplied(), None, &folder.path().join("pages"));
    let look = async |commands: &str| {
        common::write_script(&app, commands);
        pages.look(&stored("scan.pdf"), 1..=1).await
    };
    // Not ABRT: the system would store a core dump and report a crash.
    for crash in ["exit 101", "kill -KILL $$"] {
        let result = look(crash).await;
        assert!(matches!(result, Err(PagesError::Damaged)), "{result:?}");
    }
    for fault in ["echo voll >&2; exit 1", "echo voll"] {
        let result = look(fault).await;
        assert!(
            matches!(&result, Err(PagesError::App(reason)) if reason.contains("voll")),
            "{result:?}"
        );
    }
}

/// A converter that lists the fonts like the supplied one and does something else for every document.
#[cfg(unix)]
fn other_converter(folder: &Path, conversion: &str) {
    let supplied = supplied().canonicalize().unwrap();
    let list_fonts = supplied.join("x2t");
    let commands = format!(
        "[ \"$1\" = -create-allfonts ] && exec '{}' \"$@\"\n{conversion}",
        list_fonts.display()
    );
    common::write_script(&folder.join("x2t"), &commands);
    std::os::unix::fs::symlink(supplied.join("fonts"), folder.join("fonts")).unwrap();
}

/// Further pages of a long document, and the same document in the panel of the teacher, come without a new conversion.
#[cfg(unix)]
#[tokio::test]
async fn converts_a_document_only_once() {
    let folder = tempfile::tempdir().unwrap();
    let done = folder.path().join("done");
    let convert = supplied().canonicalize().unwrap().join("x2t");
    let count = format!("echo . >> '{}'", done.display());
    other_converter(
        folder.path(),
        &format!("{count}\nexec '{}' \"$@\"", convert.display()),
    );
    let pages = Pages::new(&app(), folder.path(), None, &folder.path().join("pages"));
    let conversions = || std::fs::read_to_string(&done).unwrap().lines().count();
    let sheet = stored("blatt.odt");
    let first = pages.look(&sheet, 1..=1).await.unwrap();
    let rest = pages.look(&sheet, 2..=3).await.unwrap();
    assert_eq!((first.total, rest.total, conversions()), (3, 3, 1));
    assert_eq!(rest.converted_by, Some(Converter::OnlyOffice));
    // The same content under another name is still the same document.
    let renamed = File {
        name: "Kopie.ODT".into(),
        ..stored("blatt.odt")
    };
    assert!(pages.kept(&renamed).is_some());
    let other = stored("blatt.doc");
    assert!(pages.kept(&other).is_none());
    pages.look(&other, 1..=1).await.unwrap();
    assert_eq!(conversions(), 2);
    // Nothing but the two documents and the list of the fonts stays.
    let left = std::fs::read_dir(folder.path().join("pages")).unwrap();
    assert_eq!(left.count(), 3);
}

/// LibreOffice would need as long, or as much memory.
#[cfg(unix)]
#[tokio::test]
async fn tries_no_second_converter_after_a_limit() {
    let folder = tempfile::tempdir().unwrap();
    other_converter(folder.path(), "exec /bin/sleep 60");
    let pages = Pages::new(
        &app(),
        folder.path(),
        Some("/missing/soffice".into()),
        &folder.path().join("pages"),
    );
    let pages = pages.with_limits(Limits {
        time: Duration::from_secs(8),
        ..Limits::default()
    });
    let result = pages.look(&stored("blatt.odt"), 1..=1).await;
    assert!(matches!(result, Err(PagesError::TimeOver)), "{result:?}");
}

/// A success without a PDF is a failure.
#[cfg(unix)]
#[tokio::test]
async fn does_not_believe_a_success_without_a_pdf() {
    let folder = tempfile::tempdir().unwrap();
    other_converter(folder.path(), "exit 0");
    let pages = Pages::new(&app(), folder.path(), None, &folder.path().join("pages"));
    let result = pages.look(&stored("blatt.odt"), 1..=1).await;
    assert!(matches!(result, Err(PagesError::Damaged)), "{result:?}");
}

/// Has to be asked for, because not every computer has LibreOffice: `cargo test --test pages -- --ignored`
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs LibreOffice"]
async fn uses_libre_office_when_the_supplied_converter_fails() {
    let folder = tempfile::tempdir().unwrap();
    other_converter(folder.path(), "exit 88");
    let libre_office = pages::find_libre_office().expect("LibreOffice is not installed");
    let pages = Pages::new(
        &app(),
        folder.path(),
        Some(libre_office),
        &folder.path().join("pages"),
    );
    for name in ["blatt.odt", "blatt.doc", "folien.ppt"] {
        let seen = pages.look(&stored(name), 1..=PAGES).await.unwrap();
        let expected = (3, Some(Converter::LibreOffice));
        assert_eq!((seen.total, seen.converted_by), expected, "{name}");
        assert!(seen.pictures.iter().all(has_ink), "{name}");
    }
    let (port, requests) = listen();
    let link = format!("http://127.0.0.1:{port}/bild.png");
    let linked = made(&with_picture(Some(&link))).await;
    pages.look(&linked, 1..=1).await.unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 0);
    let mut damaged = stored("folien.ppt");
    damaged.bytes.truncate(2_000);
    let result = pages.look(&damaged, 1..=1).await;
    assert!(matches!(result, Err(PagesError::Damaged)), "{result:?}");
}
