//! The lists of the states, with invented pages of the same structure from a simulated internet. Only one test asks the real sites,
//! and only by hand.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::{Arc, Mutex as Lock};
use std::time::Instant;

use axum::body::Body;
use axum::extract::State;
use axum::http::{StatusCode, Uri, header::LOCATION};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::json;

use super::lists::Page;
use super::*;
use FederalState::*;

/// What a simulated site does with a request.
#[derive(Clone)]
enum Answer {
    Text(String),
    Bytes(Vec<u8>),
    Code(u16),
    To(&'static str),
    /// Breaks off in the middle.
    Half,
    /// Never ends.
    Silent,
}

impl From<String> for Answer {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

#[derive(Default)]
struct Internet {
    /// By the name of the computer, the path and the query.
    answers: HashMap<String, Answer>,
    asked: Vec<String>,
}

type Shared = Arc<Lock<Internet>>;

async fn answer(State(internet): State<Shared>, address: Uri) -> Response {
    let address = address.to_string().trim_start_matches('/').to_owned();
    let answer = {
        let mut internet = internet.lock().unwrap();
        internet.asked.push(address.clone());
        internet.answers.get(&address).cloned()
    };
    match answer {
        Some(Answer::Text(text)) => text.into_response(),
        Some(Answer::Bytes(bytes)) => bytes.into_response(),
        Some(Answer::Code(code)) => StatusCode::from_u16(code).unwrap().into_response(),
        Some(Answer::To(next)) => (StatusCode::FOUND, [(LOCATION, next)]).into_response(),
        Some(Answer::Half) => {
            let parts = [Ok("%PDF-1.7"), Err(std::io::Error::other("it broke off"))];
            Body::from_stream(stream::iter(parts)).into_response()
        }
        Some(Answer::Silent) => std::future::pending().await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

struct World {
    internet: Shared,
    official: Official,
}

impl World {
    async fn new() -> Self {
        let internet = Shared::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new()
            .fallback(answer)
            .with_state(internet.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            internet,
            official: Official::at(&origin),
        }
    }

    fn put(&self, address: &str, answer: impl Into<Answer>) {
        let address = address.trim_start_matches("https://").to_owned();
        let mut internet = self.internet.lock().unwrap();
        internet.answers.insert(address, answer.into());
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.internet.lock().unwrap().asked)
    }

    /// Hamburg's list with one curriculum for Physik at this address.
    async fn with_physics(address: &str) -> Self {
        let world = Self::new().await;
        world.put(HAMBURG, links(&[("", "Physik", address)], 16));
        world
    }

    /// Finds Physik in Hamburg and loads it.
    async fn load(&self) -> Result<Loaded, NotLoaded> {
        let list = self.official.search(hamburg()).await?;
        let physics = list.documents.iter().position(|one| one.fits).unwrap();
        let wanted = hamburg();
        let loaded = self.official.load(&wanted, list.number, physics as u32);
        loaded.await
    }
}

const HAMBURG: &str = "https://www.hamburg.de/politik-und-verwaltung/behoerden/bsfb/veroeffentlichungen/bildungsplaene/gym-seki-122942";
const PHYSICS: &str = "https://dokumente.hamburg.de/resource/physik-data.pdf";

fn wanted(state: FederalState, school: &str, level: Level) -> Wanted {
    Wanted {
        class: 1,
        level,
        state,
        school: school.into(),
        year: None,
        subject: "Physik".into(),
    }
}

fn hamburg() -> Wanted {
    wanted(HH, "Gymnasium", Level::Lower)
}

fn html(body: &str) -> String {
    format!("<!DOCTYPE html><html><head><title>Liste</title></head><body>{body}</body></html>")
}

/// Documents as heading, text and address, and so many others that the list is long enough.
fn links(documents: &[(&str, &str, &str)], others: usize) -> String {
    let mut body = String::new();
    for (heading, text, address) in documents {
        let _ = write!(
            body,
            "<h3>{heading}</h3><p><a href=\"{address}\">{text}</a>"
        );
    }
    for number in 0..others {
        // It begins like the curricula of all states.
        for mark in ["Kerncurriculum", "Kernlehrplan", "Fachlehrplan"] {
            let _ = write!(
                body,
                "<h3>Fach</h3><a href='/fach{mark}{number}.pdf'>{mark} Fach</a>"
            );
        }
    }
    html(&body)
}

fn entries(documents: &[(&str, &str, &[u32])], said: usize) -> String {
    let files: Vec<_> = documents
        .iter()
        .enumerate()
        .map(|(number, (name, extension, categories))| {
            let link = format!("https://bildung.rlp.de/lehrplaene/?item={number}&type=1");
            json!({ "name": name, "extension": extension, "link": link, "categories": categories, "size": 1 })
        })
        .collect();
    let categories = json!([
        { "uid": 1, "title": "Fach", "items": { "10": "Physik", "11": "Englisch" } },
        { "uid": 2, "title": "Schulart", "items": { "20": "Gymnasium", "21": "Realschule plus" } },
    ]);
    let quoted = |value: String| value.replace('&', "&amp;").replace('"', "&quot;");
    html(&format!(
        "<div data-files=\"{}\" data-categories=\"{}\"><span id=\"amount-3\">{said}</span></div>",
        quoted(json!(files).to_string()),
        quoted(categories.to_string()),
    ))
}

/// Rows of title, kind, types of schools, subjects and remark, with a document for each.
fn results(documents: &[(&str, &str, &str, &str, &str)], others: usize, said: usize) -> String {
    let mut rows = String::new();
    let lines = |texts: &str| {
        let lines = texts.split('|').filter(|text| !text.is_empty());
        lines
            .map(|text| format!("<div><!-- Wert --> {text}</div>"))
            .collect::<String>()
    };
    let other = ("Kerncurriculum Fach", "Kerncurriculum", "alle", "Fach", "");
    let others = std::iter::repeat_n(&other, others);
    for (number, (title, kind, schools, subjects, remark)) in
        documents.iter().chain(others).enumerate()
    {
        let _ = write!(
            rows,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td></td>
             <td><div>ab <span style='display:none'>2015-08-01</span> 01.08.2015</div></td>
             <td><a href='index.php?p=download&upload={number}' title='kc.pdf'><button>.pdf</button></a></td><td><a href='#'>Details</a></td></tr>",
            lines(title),
            lines(kind),
            lines(schools),
            lines(subjects),
            lines(remark),
        );
    }
    html(&format!(
        "<div class='alert alert-success'><p>{said} Ergebnisse für:</p></div>
         <table><thead><tr><th>Titel</th><th>Dokumentenart</th><th>Schulform</th><th>Fach</th><th>Hinweis</th><th>Link</th>
         <th>gültig</th><th>Download</th><th></th></tr></thead><tbody>{rows}</tbody></table>"
    ))
}

/// A list of subjects with a page for each.
fn subjects(names: &[(&str, &str)], others: usize, others_at: &str) -> String {
    let mut body = String::new();
    for (name, address) in names {
        let _ = write!(
            body,
            "<a href='{address}'>{name}</a><a href='{address}'>{name}</a>"
        );
    }
    for number in 0..others {
        let address = others_at.replace('*', &format!("fach{number}"));
        let _ = write!(body, "<a href='{address}'>Fach {number}</a>");
    }
    html(&body)
}

fn table(rows: &str) -> String {
    html(&format!(
        "<table><thead><tr><th>Bezeichnung</th><th>Schulart</th><th>Jahrgangsstufe</th></tr></thead><tbody>{rows}</tbody></table>"
    ))
}

const MV_LIST: &str = "https://www.bildung-mv.de/unterricht/rahmenplaene/rahmenplaene-fuer-die-allgemein-bildenden-faecher/";
const SH_LIST: &str = "https://fachportal.lernnetz.de/sh/fachanforderungen.html";
const RP_LIST: &str = "https://bildung.rlp.de/lehrplaene";
const NI_LIST: &str = "https://cuvo.nibis.de/cuvo.php?p=search&k0_0=Schulbereich&v0_0=Sek+I";

/// Titles of what fits, with what the page says beside them.
fn fitting(list: &OfficialList) -> Vec<String> {
    let fitting = list.documents.iter().filter(|one| one.fits);
    let line = |one: &OfficialDocument| {
        let mut parts = vec![one.title.clone()];
        parts.extend(one.about.iter().cloned());
        parts.join(" | ")
    };
    fitting.map(line).collect()
}

/// For each state the old and the new curriculum side by side, beside things that do not fit.
#[tokio::test]
async fn shows_the_old_and_the_new_curriculum_of_each_state() {
    let world = World::new().await;
    let search = async |state, school: &str, level| {
        let found = world.official.search(wanted(state, school, level)).await;
        fitting(&found.unwrap())
    };
    let address = |state, school: &str, level, page: usize| {
        list(state, school, level).unwrap().pages[page].address
    };
    let both = Level::ALL;

    let hessen = [
        (
            "Physik",
            "Kerncurriculum Physik - Sekundarstufe I (Hauptschule) (PDF/1.20 MB) Öffnet sich in einem neuen Fenster",
            "/sites/hs.pdf",
        ),
        (
            "Physik",
            "Kerncurriculum Physik - Sekundarstufe I (Gymnasium) (PDF/1.20 MB) Öffnet sich in einem neuen Fenster",
            "/sites/alt.pdf",
        ),
        (
            "Physik",
            "Kerncurriculum Physik, Ausgabe 2026 - Sekundarstufe I (Gymnasium) (PDF/1.2 MB)",
            "/sites/neu.pdf",
        ),
        (
            "Physik",
            "Leitfaden Physik - Sekundarstufe I (PDF/1.50 MB)",
            "/sites/leitfaden.pdf",
        ),
        ("Physik", "<img alt='PDF'>", "/sites/neu.pdf"),
    ];
    world.put(address(HE, "Gymnasium", both[0], 0), links(&hessen, 40));
    let found = search(HE, "Gymnasium", Level::Lower).await;
    let new = "Kerncurriculum Physik, Ausgabe 2026 - Sekundarstufe I (Gymnasium)";
    assert_eq!(
        found,
        ["Kerncurriculum Physik - Sekundarstufe I (Gymnasium)", new]
    );
    // These schools have all three branches.
    assert_eq!(search(HE, "Gesamtschule", Level::Lower).await.len(), 3);

    let nordrhein = [
        ("Physik", "Kernlehrplan Physik (2011)", "/alt.pdf"),
        (
            "Physik (NEU ab 2027/2028)",
            "Kernlehrplan Physik (2026)",
            "/neu.pdf",
        ),
        (
            "Physik (NEU ab 2027/2028)",
            "Schulint. LP Physik",
            "/beispiel.docx",
        ),
    ];
    world.put(address(NW, "Realschule", both[0], 0), links(&nordrhein, 30));
    assert_eq!(
        search(NW, "Realschule", Level::Lower).await,
        [
            "Kernlehrplan Physik (2011) | Realschule",
            "Kernlehrplan Physik (2026) | Realschule | Physik (NEU ab 2027/2028)",
        ]
    );
    for (page, name) in ["2013", "2022", "2026"].iter().enumerate() {
        let title = format!("Kernlehrplan Physik ({name})");
        let file = format!("/{name}.pdf");
        let list = links(&[("Physik", &title, &file)], 20);
        world.put(address(NW, "Gymnasium", both[1], page), list);
    }
    let found = search(NW, "Gymnasium", Level::Upper).await;
    assert_eq!(found.len(), 3);
    assert_eq!(
        found[2],
        "Kernlehrplan Physik (2026) | Gymnasiale Oberstufe, ab Schuljahr 2027/2028"
    );

    let documents = [
        ("", "Physik", "//dokumente.hamburg.de/physik-data.pdf"),
        (
            "",
            "Physik (gültig ab 2027)",
            "//dokumente.hamburg.de/neu-data.pdf",
        ),
        (
            "",
            "Naturwissenschaften/Technik",
            "//dokumente.hamburg.de/nt-data.pdf",
        ),
        ("", "Chemie", "//dokumente.hamburg.de/chemie-data.pdf"),
    ];
    world.put(HAMBURG, links(&documents, 16));
    let found = search(HH, "Gymnasium", Level::Lower).await;
    assert_eq!(found.len(), 3);
    assert_eq!(found[0], "Physik | Gymnasium, Sekundarstufe I");

    let sachsen_anhalt = [
        ("Physik", "Fachlehrplan", "/files/alt.pdf"),
        ("Physik", "Erprobungslehrplan", "/files/neu.pdf"),
        (
            "Physik",
            "Informationen zum Fachlehrplan",
            "/files/info.pdf",
        ),
        ("Chemie", "Fachlehrplan", "/files/chemie.pdf"),
    ];
    world.put(
        address(ST, "Gymnasium", both[0], 0),
        links(&sachsen_anhalt, 14),
    );
    assert_eq!(
        search(ST, "Gymnasium", Level::Lower).await,
        [
            "Physik: Fachlehrplan | Gymnasium",
            "Physik: Erprobungslehrplan | Gymnasium"
        ]
    );

    let berlin = [
        (
            "Teil C",
            "Phy\u{ad}sik (Jahrgangsstufen 7-10)",
            "https://bildungsserver.berlin-brandenburg.de/physik.pdf",
        ),
        (
            "Teil C",
            "Physik (ab 2027/28 in Klasse 7)",
            "https://berlin.de/neu.pdf?ts=1",
        ),
        ("Teil C", "Physik (Jahrgangsstufen 1-4)", "/klein.pdf"),
    ];
    world.put(address(BE, "Gymnasium", both[0], 0), links(&berlin, 16));
    let found = search(BE, "Gymnasium", Level::Lower).await;
    assert_eq!(
        found,
        [
            "Physik (Jahrgangsstufen 7-10) | Klasse 1 bis 10",
            "Physik (ab 2027/28 in Klasse 7) | Klasse 1 bis 10",
        ]
    );

    let brandenburg = [
        ("", "Teil C Physik", "/2022/RLP_2022_Physik.pdf"),
        ("", "Teil C Physik", "/2025/RLP_2025_Physik.pdf"),
        ("", "Teil C Physik", "/2025/RLP_2025_Physik.pdf"),
    ];
    world.put(
        address(BB, "Gymnasium", both[1], 0),
        links(&brandenburg, 22),
    );
    let found = search(BB, "Gymnasium", Level::Upper).await;
    assert_eq!(
        found,
        [
            "Teil C Physik | Gymnasiale Oberstufe | RLP_2022_Physik.pdf",
            "Teil C Physik | Gymnasiale Oberstufe | RLP_2025_Physik.pdf",
        ]
    );

    let mut rheinland: Vec<(&str, &str, &[u32])> = vec![
        ("Physik: Sekundarstufe I", "pdf", &[10, 20, 21]),
        (
            "Physik: Sekundarstufe I (gültig ab 01.08.2026)",
            "pdf",
            &[10, 20],
        ),
        ("Physik: Sekundarstufe II", "pdf", &[10, 20]),
        ("Physik: Handreichung", "pdf", &[10, 20]),
        ("Physik an anderen Schulen", "pdf", &[10, 21]),
        ("Physik zum Bearbeiten", "doc", &[10, 20]),
    ];
    rheinland.extend([("Fach", "pdf", &[11, 20][..]); 60]);
    world.put(RP_LIST, entries(&rheinland, 66));
    assert_eq!(
        search(RP, "Gymnasium", Level::Lower).await,
        [
            "Physik: Sekundarstufe I | Gymnasium, Realschule plus",
            "Physik: Sekundarstufe I (gültig ab 01.08.2026) | Gymnasium",
        ]
    );
    assert_eq!(
        search(RP, "Gymnasium", Level::Upper).await,
        ["Physik: Sekundarstufe II | Gymnasium"]
    );

    let niedersachsen = [
        (
            "Kerncurriculum Naturwissenschaften",
            "Kerncurriculum",
            "Gymnasium-Sek.I",
            "Chemie|Physik",
            "für 5-8, ab 2016 auch 9",
        ),
        (
            "Kerncurriculum Physik",
            "Kerncurriculum",
            "Hauptschule|Oberschule|und 3 weitere.",
            "Physik",
            "",
        ),
        (
            "Kerncurriculum Physik",
            "Kerncurriculum",
            "Hauptschule|Oberschule",
            "Physik",
            "",
        ),
        (
            "Bildungsstandards Physik",
            "Bildungsstandards",
            "Gymnasium-Sek.I",
            "Physik",
            "",
        ),
    ];
    world.put(NI_LIST, results(&niedersachsen, 40, 44));
    assert_eq!(
        search(NI, "Gymnasium", Level::Lower).await,
        [
            "Kerncurriculum Naturwissenschaften | Gymnasium-Sek.I | für 5-8, ab 2016 auch 9 | gültig ab 01.08.2015",
            "Kerncurriculum Physik | Hauptschule, Oberschule, und 3 weitere. | gültig ab 01.08.2015",
        ]
    );

    let below = format!(
        "{}*/",
        MV_LIST.trim_start_matches("https://www.bildung-mv.de")
    );
    let physics = below.replace('*', "physik");
    world.put(MV_LIST, subjects(&[("Physik", &physics)], 17, &below));
    let row = |title: &str, file: &str, schools: &str, years: &str| {
        format!(
            "<tr><td><a href='/{file}.pdf'>{title}</a></td><td>{schools}</td><td>{years}</td></tr>"
        )
    };
    let rows = [
        row(
            "Rahmenplan Physik, gültig ab 01.08.2027, aufwachsend",
            "neu",
            "Gymnasium, Gesamtschule",
            "7-10",
        ),
        row(
            "Rahmenplan Physik, gültig bis 31.07.2031, auslaufend",
            "alt",
            "Gymnasium, Gesamtschule",
            "7-10",
        ),
        row(
            "Rahmenplan Physik",
            "regs",
            "Regionale Schule, Gesamtschule",
            "7-10",
        ),
        row("Rahmenplan Physik", "sek2", "Gymnasium", "11-12"),
        row(
            "Rahmenplan Physik",
            "fg",
            "berufliches Gymnasium, Abendgymnasium",
            "11-13",
        ),
    ];
    world.put(
        &format!("https://www.bildung-mv.de{physics}"),
        table(&rows.concat()),
    );
    let found = search(MV, "Gymnasium", Level::Lower).await;
    assert_eq!(
        found,
        [
            "Rahmenplan Physik, gültig ab 01.08.2027, aufwachsend | Gymnasium, Gesamtschule | Jahrgangsstufe 7-10",
            "Rahmenplan Physik, gültig bis 31.07.2031, auslaufend | Gymnasium, Gesamtschule | Jahrgangsstufe 7-10",
        ]
    );
    assert_eq!(search(MV, "Gymnasium", Level::Upper).await.len(), 1);

    let faecher = "sh/fachanforderungen/*.html";
    let list = subjects(
        &[("Physik", "sh/fachanforderungen/physik.html")],
        16,
        faecher,
    );
    let base = "<head><base href='https://fachportal.lernnetz.de/'>";
    world.put(SH_LIST, list.replace("<head>", base));
    let link = |file: &str| {
        format!(
            "<a href='sh/fachanforderungen/physik.html?file=files/{file}&amp;cid=1'>{file} <span>(3,2 MiB)</span></a>"
        )
    };
    let page = html(&format!(
        "<h3>Sekundarstufe I/II</h3><p>Sie treten 2026/27 aufwachsend in Kraft.</p><p>{}</p><p>Sie laufen aus.</p><ul><li>{}</li><li>{}</li></ul>
         <a href='https://www.kmk.org/Fachanforderungen Physik.pdf'>Fachanforderungen Physik aller Länder</a>",
        link("Fachanforderungen Physik Sekundarstufe (2026).pdf"),
        link("Fachanforderungen Physik Sekundarstufe (2022).pdf"),
        link("Fachanforderungen Physik Primarstufe (2024).pdf"),
    ));
    world.put(
        "https://fachportal.lernnetz.de/sh/fachanforderungen/physik.html",
        page.replace("<head>", base),
    );
    let found = world
        .official
        .search(wanted(SH, "Gymnasium", Level::Lower))
        .await
        .unwrap();
    assert_eq!(
        fitting(&found),
        [
            "Fachanforderungen Physik Sekundarstufe (2026) | Sie treten 2026/27 aufwachsend in Kraft.",
            "Fachanforderungen Physik Sekundarstufe (2022) | Sie laufen aus.",
        ]
    );
    // The one of all states is on another computer.
    assert_eq!((found.has_more, found.documents.len()), (true, 3));
    // Every subject has its own page, and only the one that fits was asked for.
    assert!(
        !world
            .asked()
            .iter()
            .any(|address| address.contains("fach1"))
    );
}

#[tokio::test]
async fn refuses_a_list_that_has_changed() {
    let world = World::new().await;
    let refused = async |state, school: &str, page: String| {
        let list = list(state, school, Level::Lower).unwrap();
        world.put(list.pages[0].address, page);
        let found = world
            .official
            .search(wanted(state, school, Level::Lower))
            .await;
        found.unwrap_err()
    };
    let physics: [(&str, &str, &str); 1] = [("Physik", "Kerncurriculum Physik", "/physik.pdf")];
    // Fewer curricula than there can be.
    for (state, school) in [
        (BB, "Gymnasium"),
        (BE, "Gymnasium"),
        (HE, "Gymnasium"),
        (HH, "Gymnasium"),
        (NW, "Gymnasium"),
        (ST, "Gymnasium"),
        (MV, "Gymnasium"),
        (SH, "Gymnasium"),
    ] {
        assert_eq!(
            refused(state, school, links(&physics, 2)).await,
            OfficialProblem::Changed
        );
    }
    let many: Vec<(&str, &str, &[u32])> = vec![("Physik", "pdf", &[10, 20]); 59];
    assert_eq!(
        refused(RP, "Gymnasium", entries(&many, 59)).await,
        OfficialProblem::Changed
    );
    assert_eq!(
        refused(NI, "Gymnasium", results(&[], 39, 39)).await,
        OfficialProblem::Changed
    );
    // Half a page.
    let whole = links(&physics, 40);
    let half = whole.replace("</html>", "");
    assert_eq!(
        refused(HE, "Gymnasium", half).await,
        OfficialProblem::Changed
    );
    // An address that cannot be used, of a curriculum.
    let wrong = [(
        "Physik",
        "Kerncurriculum Physik",
        "http://kultus.hessen.de/a.pdf",
    )];
    assert_eq!(
        refused(HE, "Gymnasium", links(&wrong, 40)).await,
        OfficialProblem::Changed
    );
    let long = format!("/{}.pdf", "a".repeat(2_000));
    let wrong = [("Physik", "Kerncurriculum Physik", long.as_str())];
    assert_eq!(
        refused(HE, "Gymnasium", links(&wrong, 40)).await,
        OfficialProblem::Changed
    );
    assert_eq!(
        refused(HE, "Gymnasium", links(&physics, 200)).await,
        OfficialProblem::Changed
    );

    let ports = [(
        "Physik",
        "Kerncurriculum Physik",
        "https://kultus.hessen.de:8443/a.pdf",
    )];
    assert_eq!(
        refused(HE, "Gymnasium", links(&ports, 40)).await,
        OfficialProblem::Changed
    );

    // Other numbers than the page itself says.
    let many: Vec<(&str, &str, &[u32])> = vec![("Physik", "pdf", &[10, 20]); 70];
    assert_eq!(
        refused(RP, "Gymnasium", entries(&many, 71)).await,
        OfficialProblem::Changed
    );
    let broken = entries(&many, 70).replace("extension", "endung");
    assert_eq!(
        refused(RP, "Gymnasium", broken).await,
        OfficialProblem::Changed
    );
    let renamed = entries(&many, 70).replace("Schulart", "Schulform");
    assert_eq!(
        refused(RP, "Gymnasium", renamed).await,
        OfficialProblem::Changed
    );
    assert_eq!(
        refused(NI, "Gymnasium", results(&[], 50, 51)).await,
        OfficialProblem::Changed
    );
    let renamed = results(&[], 50, 50).replace("Schulform", "Schule");
    assert_eq!(
        refused(NI, "Gymnasium", renamed).await,
        OfficialProblem::Changed
    );
    let cells = results(&[], 50, 50).replacen("<td></td>", "", 1);
    assert_eq!(
        refused(NI, "Gymnasium", cells).await,
        OfficialProblem::Changed
    );
}

/// The lists of these states are complete only with the pages of the subjects.
#[tokio::test]
async fn a_missing_page_of_a_subject_is_no_shorter_list() {
    let world = World::new().await;
    let below = format!(
        "{}*/",
        MV_LIST.trim_start_matches("https://www.bildung-mv.de")
    );
    let (physics, sciences) = (below.replace('*', "physik"), below.replace('*', "nawi"));
    let names = [
        ("Physik", physics.as_str()),
        ("Naturwissenschaften", sciences.as_str()),
    ];
    world.put(MV_LIST, subjects(&names, 17, &below));
    let row =
        "<tr><td><a href='/a.pdf'>Rahmenplan Physik</a></td><td>Gymnasium</td><td>7-10</td></tr>";
    world.put(&format!("https://www.bildung-mv.de{physics}"), table(row));
    let search = async || {
        world
            .official
            .search(wanted(MV, "Gymnasium", Level::Lower))
            .await
    };
    assert_eq!(search().await, Err(OfficialProblem::Changed));
    let sciences = format!("https://www.bildung-mv.de{sciences}");
    world.put(&sciences, Answer::Code(503));
    assert_eq!(search().await, Err(OfficialProblem::Offline));
    world.put(&sciences, table(&row.replace("<td>7-10</td>", "")));
    assert_eq!(search().await, Err(OfficialProblem::Changed));
    world.put(&sciences, table(&row.replace("/a.", "/b.")));
    assert_eq!(search().await.unwrap().documents.len(), 2);
    let mut other = wanted(MV, "Gymnasium", Level::Lower);
    other.subject = "Töpfern".into();
    assert_eq!(
        world.official.search(other).await,
        Err(OfficialProblem::NoSubject)
    );
}

#[tokio::test]
async fn a_list_of_several_pages_needs_all_of_them() {
    let world = World::new().await;
    let upper = wanted(NW, "Gymnasium", Level::Upper);
    let pages = list(NW, "Gymnasium", Level::Upper).unwrap().pages;
    for page in pages {
        // The same document on each of them counts once.
        let physics = [("Physik", "Kernlehrplan Physik", "/physik.pdf")];
        world.put(page.address, links(&physics, 20));
    }
    let found = world.official.search(upper.clone()).await.unwrap();
    let expected = "Kernlehrplan Physik | Gymnasiale Oberstufe, ab Schuljahr 2013";
    assert_eq!(fitting(&found), [expected]);
    for page in &pages[1..] {
        let whole = links(&[], 20);
        world.put(page.address, Answer::Code(500));
        let found = world.official.search(upper.clone()).await;
        assert_eq!(found, Err(OfficialProblem::Offline));
        world.put(page.address, html("Hier ist nichts mehr."));
        let found = world.official.search(upper.clone()).await;
        assert_eq!(found, Err(OfficialProblem::Changed));
        world.put(page.address, whole);
    }

    let faecher = "/sh/fachanforderungen/*.html";
    let physics = faecher.replace('*', "physik");
    world.put(SH_LIST, subjects(&[("Physik", &physics)], 16, faecher));
    let empty = html("<a href='/leitfaden.pdf'>Leitfaden Physik.pdf (1 MiB)</a>");
    world.put(&format!("https://fachportal.lernnetz.de{physics}"), empty);
    let found = world.official.search(wanted(SH, "Gymnasium", Level::Lower));
    assert_eq!(found.await, Err(OfficialProblem::Changed));
}

/// The years of a class take out only what is for other years.
#[tokio::test]
async fn knows_for_which_years_a_document_is() {
    let world = World::new().await;
    let documents = [
        ("", "Physik (Jahrgangsstufen 5-6)", "/a.pdf"),
        ("", "Physik (Klassenstufen 8 und 9)", "/b.pdf"),
        ("", "Physik (Jahrgangsstufen 7 - 10)", "/c.pdf"),
        ("", "Physik (Jahrgangsstufen 11-13)", "/d.pdf"),
        ("", "Physik", "/e.pdf"),
    ];
    for level in Level::ALL {
        let address = list(BB, "Gymnasium", level).unwrap().pages[0].address;
        world.put(address, links(&documents, 22));
    }
    for (level, year, files) in [
        (Level::Lower, None, "abce"),
        (Level::Lower, Some(6), "ae"),
        (Level::Lower, Some(9), "bce"),
        (Level::Lower, Some(10), "ce"),
        // The year of the class does not belong to this level.
        (Level::Lower, Some(12), "abce"),
        (Level::Upper, None, "de"),
        (Level::Upper, Some(10), "ce"),
        (Level::Upper, Some(8), "de"),
    ] {
        let mut wanted = wanted(BB, "Gymnasium", level);
        wanted.year = year;
        let found = world.official.search(wanted).await.unwrap();
        let fits = found.documents[..documents.len()]
            .iter()
            .map(|one| one.fits);
        let fitting = fits.zip("abcde".chars()).filter(|(fits, _)| *fits);
        let fitting: String = fitting.map(|(_, file)| file).collect();
        assert_eq!(fitting, files, "{level:?} {year:?}");
    }
}

#[tokio::test]
async fn loads_only_what_the_teacher_chose_from_the_last_search() {
    let world = World::with_physics(PHYSICS).await;
    world.put(PHYSICS, Answer::Bytes(b"\n%PDF-1.7 Physik".into()));
    let loaded = world.load().await.unwrap();
    assert_eq!(loaded.title, "Bildungsplan Physik");
    assert_eq!((loaded.address.as_str(), loaded.bytes.len()), (PHYSICS, 16));
    let asked = world.asked();
    let list = HAMBURG.trim_start_matches("https://");
    let document = PHYSICS.trim_start_matches("https://");
    let rules = [
        "www.hamburg.de/robots.txt",
        "dokumente.hamburg.de/robots.txt",
    ];
    assert_eq!(asked, [rules[0], list, rules[1], document]);

    let official = &world.official;
    let first = official.search(hamburg()).await.unwrap().number;
    let last = official.search(hamburg()).await.unwrap().number;
    let outdated = Err(NotLoaded::Other(OfficialProblem::Outdated));
    let load = async |wanted: &Wanted, number, document| {
        let loaded = official.load(wanted, number, document).await;
        loaded.map(|_| ())
    };
    assert_eq!(load(&hamburg(), first, 0).await, outdated);
    assert_eq!(load(&hamburg(), last, 999).await, outdated);
    let changes: [fn(&mut Wanted); 6] = [
        |it| it.level = Level::Upper,
        |it| it.class = 2,
        |it| it.school = "Stadtteilschule".into(),
        |it| it.year = Some(9),
        |it| it.subject = "Chemie".into(),
        |it| it.state = HE,
    ];
    for change in changes {
        let mut other = hamburg();
        change(&mut other);
        assert_eq!(load(&other, last, 0).await, outdated, "{other:?}");
    }
    // A search that fails leaves the one before.
    world.put(HAMBURG, Answer::Code(500));
    assert_eq!(
        official.search(hamburg()).await,
        Err(OfficialProblem::Offline)
    );
    assert_eq!(load(&hamburg(), last, 0).await, Ok(()));
}

#[tokio::test]
async fn asks_only_the_computers_on_the_list() {
    use OfficialProblem::*;
    for (next, end) in [
        ("https://dokumente.hamburg.de/neu.pdf", None),
        ("/neu.pdf", None),
        ("https://fremd.test/neu.pdf", Some(Changed)),
        (
            "https://dokumente.hamburg.de.fremd.test/neu.pdf",
            Some(Changed),
        ),
        ("https://dokumente.hamburg.de:8443/neu.pdf", Some(Changed)),
        ("https://name@dokumente.hamburg.de/neu.pdf", Some(Changed)),
        ("http://dokumente.hamburg.de/neu.pdf", Some(Changed)),
        ("https://127.0.0.1/neu.pdf", Some(Changed)),
        // In a circle.
        (PHYSICS, Some(Changed)),
    ] {
        let world = World::with_physics(PHYSICS).await;
        world.put(PHYSICS, Answer::To(next));
        world.put(
            "dokumente.hamburg.de/neu.pdf",
            Answer::Bytes(b"%PDF-".into()),
        );
        let loaded = world.load().await.map(|_| ());
        assert_eq!(loaded.err(), end.map(NotLoaded::Other), "{next}");
        let foreign = |address: &String| !address.contains("hamburg.de/");
        assert!(!world.asked().iter().any(foreign), "{next}");
    }
    // What is on other computers is never offered.
    let world = World::with_physics("https://fremd.test/physik.pdf").await;
    let found = world.official.search(hamburg()).await.unwrap();
    assert!(found.has_more && !found.documents.iter().any(|one| one.fits));
    assert_eq!(found.documents.len(), 48);
}

#[tokio::test]
async fn keeps_to_the_rules_of_the_site() {
    use OfficialProblem::*;
    let rules = "https://dokumente.hamburg.de/robots.txt";
    let text = |text: &str| Answer::Text(text.into());
    for (answer, end) in [
        (text("User-agent: *\nDisallow: /anderes"), None),
        (text("User-agent: *\nDisallow: /*.pdf$"), Some(Refused)),
        (text("User-agent: *\nCrawl-delay: 31"), Some(Refused)),
        (Answer::Code(404), None),
        (Answer::Code(410), None),
        (Answer::Code(401), Some(Refused)),
        (Answer::Code(403), Some(Refused)),
        (Answer::Code(429), Some(Refused)),
        (Answer::Code(500), Some(Offline)),
        (Answer::Code(408), Some(Offline)),
        (Answer::To("https://www.hamburg.de/robots.txt"), None),
        (Answer::Code(418), Some(Changed)),
        (Answer::Bytes(vec![0xff, 0xfe]), Some(Changed)),
        (Answer::Bytes(vec![b'a'; 500 * 1024 + 1]), Some(Changed)),
        (Answer::To("https://fremd.test/robots.txt"), Some(Changed)),
        (Answer::Half, Some(Offline)),
    ] {
        let world = World::with_physics(PHYSICS).await;
        world.put(PHYSICS, Answer::Bytes(b"%PDF-".into()));
        world.put(rules, answer);
        let loaded = world.load().await.map(|_| ());
        assert_eq!(loaded.err(), end.map(NotLoaded::Other));
        let was_asked = world
            .asked()
            .iter()
            .any(|it| it.ends_with("physik-data.pdf"));
        assert_eq!(was_asked, end.is_none());
    }
}

#[tokio::test]
async fn rules_that_have_moved_count_as_well() {
    let world = World::with_physics(PHYSICS).await;
    let moved = Answer::To("https://www.hamburg.de/regeln.txt");
    world.put("https://dokumente.hamburg.de/robots.txt", moved);
    let rules = "User-agent: *\nDisallow: /*.pdf$".to_owned();
    world.put("https://www.hamburg.de/regeln.txt", rules);
    let refused = NotLoaded::Other(OfficialProblem::Refused);
    assert_eq!(world.load().await.map(|_| ()), Err(refused));
    assert!(world.asked().contains(&"www.hamburg.de/regeln.txt".into()));
}

/// The server of HH breaks off connections that begin with the large key.
#[test]
fn begins_a_connection_with_a_small_key() {
    let protection = protection().unwrap();
    let keys = &protection.crypto_provider().kx_groups;
    let names: Vec<_> = keys.iter().map(|key| key.name()).collect();
    assert!(names.contains(&NamedGroup::X25519) && !names.contains(&NamedGroup::X25519MLKEM768));
}

/// The addresses of some states say behind the question mark which document it is.
#[tokio::test]
async fn the_rules_count_for_the_whole_address() {
    let world =
        World::with_physics("https://dokumente.hamburg.de/index.php?datei=physik.pdf").await;
    let rules = "User-agent: *\nDisallow: /*?*datei=".to_owned();
    world.put("https://dokumente.hamburg.de/robots.txt", rules);
    let refused = NotLoaded::Other(OfficialProblem::Refused);
    assert_eq!(world.load().await.map(|_| ()), Err(refused));
}

#[tokio::test]
async fn waits_as_long_as_the_site_wants() {
    let mut world = World::with_physics(PHYSICS).await;
    let short = Duration::from_millis(50);
    world.official.pause = short;
    let search = async || {
        let begin = Instant::now();
        world.official.search(hamburg()).await.unwrap();
        begin.elapsed()
    };
    assert!(search().await >= short);
    let rules = "User-agent: *\nCrawl-delay: 0.4".to_owned();
    world.put("https://www.hamburg.de/robots.txt", rules);
    assert!(search().await >= Duration::from_millis(400));
}

#[tokio::test]
async fn says_why_there_is_no_document() {
    use OfficialProblem::*;
    let large = [
        b"%PDF-".to_vec(),
        vec![0; crate::agent::MAX_CURRICULUM_BYTES],
    ]
    .concat();
    for (answer, end) in [
        (Answer::Code(403), Refused.into()),
        (Answer::Code(429), Refused.into()),
        (Answer::Code(404), Changed.into()),
        (Answer::Code(503), Offline.into()),
        (Answer::Half, Offline.into()),
        (Answer::Text(html("Bist du ein Mensch?")), NoPdf.into()),
        (Answer::Bytes(Vec::new()), NoPdf.into()),
        (Answer::Bytes(large), NotLoaded::TooLarge),
    ] {
        let world = World::with_physics(PHYSICS).await;
        world.put(PHYSICS, answer);
        assert_eq!(world.load().await.map(|_| ()), Err(end));
    }
    let world = World::with_physics(PHYSICS).await;
    for (answer, end) in [
        (Answer::Bytes(vec![b'a'; 4 * 1024 * 1024 + 1]), Changed),
        (Answer::Bytes(b"Pr\xfcfung </html>".into()), Changed),
        (Answer::Code(403), Refused),
        (Answer::Half, Offline),
    ] {
        world.put(HAMBURG, answer);
        assert_eq!(world.official.search(hamburg()).await, Err(end));
    }
    let nowhere = Official::at("http://127.0.0.1:9");
    assert_eq!(nowhere.search(hamburg()).await, Err(Offline));
}

#[tokio::test]
async fn does_one_thing_at_a_time() {
    let world = World::with_physics(PHYSICS).await;
    let number = world.official.search(hamburg()).await.unwrap().number;
    world.put(PHYSICS, Answer::Silent);
    let wanted = hamburg();
    let loading = world.official.load(&wanted, number, 0);
    let meanwhile = async {
        while !world
            .asked()
            .iter()
            .any(|it| it.ends_with("physik-data.pdf"))
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let busy = world.official.search(hamburg()).await;
        assert_eq!(busy, Err(OfficialProblem::Busy));
        let busy = world.official.load(&wanted, number, 0).await.map(|_| ());
        assert_eq!(busy, Err(OfficialProblem::Busy.into()));
    };
    tokio::select! {
        _ = loading => panic!("it cannot end"),
        () = meanwhile => {}
    }
    // The one that was given up does not stay in the way, and the last search still counts.
    world.put(PHYSICS, Answer::Bytes(b"%PDF-".into()));
    world.official.load(&wanted, number, 0).await.unwrap();
}

/// For all types of schools that `src/schools.ts` has for these states.
#[test]
fn knows_which_lists_it_can_read() {
    let of = |state, school: &str| {
        let search = |level| possible_search(Some(state), school, "Physik", level);
        Level::ALL.map(search).map(|it| it == Search::Possible)
    };
    type Schools = &'static [&'static str];
    // With an own list for both levels, only for the lower one, and for none.
    let types: [(FederalState, Schools, Schools, Schools); 10] = [
        (
            BB,
            &["Gymnasium", "Gesamtschule"],
            &["Oberschule", "Förderschule"],
            &[],
        ),
        (
            BE,
            &[
                "Gymnasium",
                "Gemeinschaftsschule",
                "Integrierte Sekundarschule",
            ],
            &["Förderschule"],
            &[],
        ),
        (
            HE,
            &["Gymnasium", "Gesamtschule"],
            &["Hauptschule", "Mittelstufenschule", "Realschule"],
            &["Förderschule"],
        ),
        (
            HH,
            &["Gymnasium", "Stadtteilschule"],
            &[],
            &["Förderschule"],
        ),
        (
            MV,
            &["Gymnasium", "Gesamtschule"],
            &["Regionale Schule"],
            &["Förderschule"],
        ),
        (
            NI,
            &["Gymnasium", "Gesamtschule"],
            &["Hauptschule", "Oberschule", "Realschule", "Förderschule"],
            &[],
        ),
        (
            NW,
            &["Gymnasium", "Gesamtschule"],
            &["Hauptschule", "Realschule", "Sekundarschule"],
            &["Förderschule"],
        ),
        (
            RP,
            &["Gymnasium", "Integrierte Gesamtschule"],
            &["Realschule plus", "Förderschule"],
            &[],
        ),
        (
            SH,
            &["Gymnasium", "Gemeinschaftsschule"],
            &[],
            &["Förderschule"],
        ),
        (
            ST,
            &["Gymnasium"],
            &["Sekundarschule", "Gemeinschaftsschule"],
            &["Gesamtschule", "Förderschule"],
        ),
    ];
    for (state, both, lower, none) in types {
        for (schools, expected) in [
            (both, [true, true]),
            (lower, [true, false]),
            (none, [false, false]),
        ] {
            for school in schools {
                assert_eq!(of(state, school), expected, "{state:?} {school}");
            }
        }
    }
    // The class can still have a type of another state.
    assert_eq!(of(HH, "Realschule"), [false, false]);
    for state in [BW, BY, HB, SL, SN, TH] {
        assert_eq!(of(state, "Gymnasium"), [false, false]);
        assert_eq!(
            possible_search(Some(state), "", "", Level::Lower),
            Search::ByHand
        );
    }
    assert_eq!(
        possible_search(None, "Gymnasium", "Physik", Level::Lower),
        Search::ByHand
    );
    assert_eq!(
        possible_search(Some(HE), "", "Physik", Level::Lower),
        Search::Incomplete
    );
    assert_eq!(
        possible_search(Some(HE), "Gymnasium", "", Level::Lower),
        Search::Incomplete
    );
}

#[test]
fn every_list_is_on_the_computers_of_its_state() {
    let schools = [
        "Gymnasium",
        "Hauptschule",
        "Realschule",
        "Gesamtschule",
        "Sekundarschule",
        "Gemeinschaftsschule",
        "Stadtteilschule",
    ];
    for state in lists::STATES {
        for (school, level) in schools
            .iter()
            .flat_map(|school| Level::ALL.map(|level| (school, level)))
        {
            for page in list(state, school, level)
                .iter()
                .flat_map(|list| list.pages)
            {
                let address = Url::parse(page.address).unwrap();
                let hosts = list(state, school, level).unwrap().hosts;
                assert!(is_own(&address, hosts) && page.least > 0, "{address}");
            }
        }
    }
}

#[test]
fn recognises_the_subject_and_the_years() {
    for (text, subject, is_named) in [
        ("Kernlehrplan Erdkunde (2020)", "Geographie", true),
        ("Mathematik (NEU ab 2022/2023)", "mathe", true),
        ("Deutsch als Zweitsprache", "Deutsch", false),
        ("Deutsch als Zweitsprache", "Deutsch als Zweitsprache", true),
        ("Neuere Fremdsprachen: Spanisch", "Französisch", false),
        ("Neuere Fremdsprachen", "Französisch", true),
        ("Alte Sprachen: Latein und Griechisch", "Latein", true),
        (
            "Gesellschaftslehre (Erdkunde, Geschichte, Politik)",
            "Sozialkunde",
            true,
        ),
        ("Religion, evangelische", "Ev. Religion", true),
        ("Religion", "Katholische Religionslehre", true),
        ("Katholische Religionslehre", "Evangelische Religion", false),
        ("Biophysik", "Physik", false),
        ("Fach", "", false),
    ] {
        assert_eq!(names_subject(text, subject), is_named, "{text} {subject}");
    }
    // As MV writes it. "Kunst- und" stays.
    let divided =
        "<a href='/sh/fachanforderungen/a.html'>Gesellschafts-<br>wissen\u{ad}schaften</a>
                   <a href='/sh/fachanforderungen/b.html'>Kunst-<br>und<br>Werkunterricht</a>";
    let page = Page {
        address: SH_LIST,
        about: "",
        least: 1,
    };
    let names = read_subjects(&page, &Url::parse(SH_LIST).unwrap(), &html(divided)).unwrap();
    let names: Vec<_> = names.into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        ["Gesellschaftswissenschaften", "Kunst- und Werkunterricht"]
    );
    for (title, years) in [
        ("Physik (Jahrgangsstufen 7-10)", Some((7, 10))),
        ("Physik: Klassenstufen 7–10", Some((7, 10))),
        ("Gesellschaftslehre: IGS und RS+, Kl. 7-10", Some((7, 10))),
        ("Naturwissenschaften Orientierungsstufe", Some((5, 6))),
        (
            "Physik (gültig für die Klassenstufen 5-8, später mehr)",
            None,
        ),
        ("Geografie (ab 2026/27 in Klasse 11)", None),
        ("Physik (2022)", None),
        ("Jahrgangsstufe 10-7", None),
        ("Religion Schuljahrgänge 5 - 10", Some((5, 10))),
        ("Kultur für die Klassenstufen 8 und 9", Some((8, 9))),
        ("Physik für die Klassen 7 bis 10", Some((7, 10))),
        ("Gesellschaftslehre, Kl. 5/6", Some((5, 6))),
        ("Physik, Klassen und Kurse", None),
    ] {
        assert_eq!(fits::years_in(title), years, "{title}");
    }
}

#[test]
fn stores_and_links_only_its_own_addresses() {
    let long = format!("https://bildung.rlp.de/{}", "a".repeat(2_000));
    for (address, is_stored, is_linked) in [
        ("https://bildung.rlp.de/lehrplaene/?a=1", true, true),
        ("https://fremd.test/a.pdf", true, false),
        ("http://bildung.rlp.de/a", false, false),
        ("javascript:alert(1)", false, false),
        ("https://bildung.rlp.de/a b", false, true),
        ("", false, false),
        (long.as_str(), false, true),
    ] {
        assert_eq!(is_stored_address(address), is_stored, "{address}");
        assert_eq!(is_official(address), is_linked, "{address}");
    }
}

/// By hand, because it asks the real sites: `cargo test --lib real_sites -- --ignored --nocapture`. Compare what it prints with
/// the pages in the browser.
#[tokio::test]
#[ignore = "it asks the real sites of the states"]
async fn finds_and_loads_from_the_real_sites() {
    let ask = |state, school: &'static str, year| async move {
        // Not by the name of the app: it is only a check.
        let official = Official::with("curriculum-list-check/1.0", None, PAUSE);
        let mut printed = format!("=== {state:?} {school}\n");
        for (subject, year) in [("Physik", year), ("Geschichte", year), ("Mathematik", 12)] {
            let level = if year > 10 {
                Level::Upper
            } else {
                Level::Lower
            };
            let mut wanted = wanted(state, school, level);
            (wanted.subject, wanted.year) = (subject.into(), Some(year));
            let found = official.search(wanted.clone()).await;
            let found = match found {
                Ok(found) => found,
                Err(problem) => {
                    let _ = writeln!(printed, "{subject} {year}: !!! {problem:?}");
                    continue;
                }
            };
            let _ = writeln!(
                printed,
                "{subject} {year}, {} documents:",
                found.documents.len()
            );
            for line in fitting(&found) {
                let _ = writeln!(printed, "  {line}");
            }
            let first = found.documents.iter().position(|one| one.fits);
            if let (Some(first), "Physik") = (first, subject) {
                let loaded = official.load(&wanted, found.number, first as u32).await;
                let loaded = loaded.map(|one| (one.title, one.address, one.bytes.len()));
                let _ = writeln!(printed, "  > {loaded:?}");
            }
        }
        printed
    };
    let all = [
        ask(BE, "Gymnasium", 8),
        ask(HE, "Gymnasium", 8),
        ask(HH, "Gymnasium", 8),
        ask(MV, "Gymnasium", 8),
        ask(NI, "Gymnasium", 8),
        ask(NW, "Gesamtschule", 8),
        ask(RP, "Gymnasium", 8),
        ask(SH, "Gymnasium", 8),
        ask(ST, "Gymnasium", 8),
    ];
    for printed in futures_util::future::join_all(all).await {
        println!("{printed}");
    }
    // The same computer as for some documents of BE.
    println!("{}", ask(BB, "Gymnasium", 8).await);
}
