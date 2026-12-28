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
    assert_eq!((found.out_of_reach.len(), found.documents.len()), (1, 3));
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
    // A subject whose only curriculum is on another computer is no change of the list.
    let foreign = row.replace("/a.pdf", "https://fremd.test/a.pdf");
    world.put(&sciences, table(&foreign));
    let found = search().await.unwrap();
    assert_eq!((found.documents.len(), found.out_of_reach.len()), (1, 1));
    // The pages of two subjects can have the same one.
    world.put(
        &format!("https://www.bildung-mv.de{physics}"),
        table(&foreign),
    );
    let found = search().await.unwrap();
    assert_eq!((found.documents.len(), found.out_of_reach.len()), (0, 1));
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
    assert_eq!(loaded.address, PHYSICS);
    assert_eq!(loaded.content, Content::Pdf(b"\n%PDF-1.7 Physik".into()));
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
    assert_eq!(found.out_of_reach, ["Physik"]);
    assert!(!found.documents.iter().any(|one| one.fits));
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
    let types: [(FederalState, Schools, Schools, Schools); 13] = [
        (
            BW,
            &["Gymnasium", "Gemeinschaftsschule"],
            &["Realschule", "Werkrealschule oder Hauptschule"],
            &["Förderschule"],
        ),
        (
            BY,
            &["Gymnasium"],
            &["Mittelschule", "Realschule"],
            &["Förderschule"],
        ),
        (
            SN,
            &["Gymnasium", "Gemeinschaftsschule"],
            &["Oberschule"],
            &["Förderschule"],
        ),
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
    for state in [HB, SL, TH] {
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
        "Mittelschule",
        "Oberschule",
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
        ("2. Fremdsprache", "Französisch", true),
        (
            "Herkunftssprache - Ersatz für 2. Fremdsprache",
            "Französisch",
            false,
        ),
        ("Herkunftssprache im Wahlbereich", "Herkunftssprache", true),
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

const BY_LIST: &str = "https://www.lehrplanplus.bayern.de/sitemap.xml";
const BY_PLAN: &str = "https://www.lehrplanplus.bayern.de/fachlehrplan/gymnasium/8/physik";
const BW_LIST: &str = "https://www.bildungsplaene-bw.de/,Lde/30823692";
const BW_OLD: &str = "https://www.bildungsplaene-bw.de/,Lde/BP2016BW_ALLG_GYM_PH.V2";
const BW_NEW: &str =
    "https://www.bildungsplaene-bw.de/,Lde/DE_BW_BILDUNGSPLAENE_GEN2X_BPBW_ALLG_GYM_PH(V3.0)";
const SN_SITE: &str = "https://www.schulportal.sachsen.de/lplandb/";

/// The addresses of BY, with these and many others.
fn sitemap(plans: &[&str], others: usize) -> String {
    let others = (0..others).map(|number| format!("fachlehrplan/gymnasium/9/fach{number}"));
    let plans = plans.iter().map(|plan| (*plan).to_owned()).chain(others);
    let plans = plans
        .map(|plan| format!("<url>\n<loc>https://www.lehrplanplus.bayern.de/{plan}</loc>\n</url>"));
    format!("<urlset>{}</urlset>", plans.collect::<String>())
}

/// The table of BW: version, name, date and address.
fn plans(rows: &[(&str, &str, &str, &str)], others: usize) -> String {
    let row = |cells: [&str; 4]| {
        let cells = cells.map(|cell| format!("<td><div>{cell}</div></td>"));
        format!("<tr>{}</tr>", cells.concat())
    };
    let link = |name: &str, address: &str| format!("<a href='{address}'>{name}</a>");
    let rows = rows
        .iter()
        .map(|(version, name, since, address)| row(["PH", version, &link(name, address), since]));
    let others = (0..others).map(|number| {
        let address = format!("/,Lde/BP2016BW_ALLG_GYM_F{number}");
        row([
            "F",
            "V1",
            &link(&format!("Fach {number}"), &address),
            "2016-03-23",
        ])
    });
    let rows: String = rows.chain([row([""; 4])]).chain(others).collect();
    html(&format!(
        "<table><tr><th>Kürzel</th><th>Version</th><th>Fachbezeichnung mit Fassung</th><th>Datum (Fassung)</th></tr>{rows}</table>"
    ))
}

/// A text as a script of SN gets it.
fn answer_with(page: &str) -> String {
    let page = page.replace('\\', "\\\\").replace('\'', "\\'");
    let page = page.replace('"', "\\\"").replace('\n', "\\r\\n");
    format!("'{page}'*SJX-SCRIPT*\n $('#a').hide();")
}

fn saxon_subjects(names: &[&str], others: usize) -> String {
    let others = (0..others).map(|number| format!("Fach {number}"));
    let names = names.iter().map(|name| (*name).to_owned()).chain(others);
    let names = (21..).zip(names).map(|(number, name)| {
        format!(
            "<li><a href=\"javascript:showAuswahlFach(1, {number}, 'f', 1)\">\n{name} </a></li>"
        )
    });
    answer_with(&format!("<ul>{}</ul>", names.collect::<String>()))
}

fn saxon_list(school: u32) -> String {
    format!("{SN_SITE}?rs=onchangeLehrplansucheSchulart2&rsargs[]=1&rsargs[]={school}&rsargs[]=2")
}

fn saxon_subject(school: u32, subject: u32) -> String {
    format!(
        "{SN_SITE}?rs=onchangeLehrplansucheFach2&rsargs[]=1&rsargs[]={school}&rsargs[]={subject}&rsargs[]=0"
    )
}

/// The plans of a subject, with some material below them.
fn saxon_plans(plans: &[(u32, &str, &str)]) -> String {
    let plans = plans.iter().map(|(number, year, more)| {
        format!(
            "<li><div><a href=\"/lplandb/index.php?lplanid={number}&amp;lplansc=x\">Physik</a><span> ({year})</span><span>, {more}</span></div></li>"
        )
    });
    let plans: String = plans.collect();
    answer_with(&format!(
        "<ul><li><b>Lehrplan</b></li>{plans}</ul><ul><li><a href=\"/lplandb/material/1/x\">Material</a></li></ul>"
    ))
}

/// The page of a plan in BY: the entries of its table of contents, and what is in its text.
fn year_page(contents: &str, text: &str) -> String {
    html(&format!(
        "<main><section id='content__intro'><h1><small>Fachlehrplan</small> Physik 8 – Versuche <small>Gymnasium, Physik, Jahrgangsstufe 8</small></h1></section>
         <nav id='flyer'><ol>{contents}</ol></nav><div id='content__sections'>{text}</div></main>"
    ))
}

const YEAR_CONTENTS: &str = "<li><a href='#1'>1 Strom</a></li>
    <li><a href='#2'>2 Mechanik</a><ol><li><a href='#3'>2.1 Kräfte</a></li></ol></li><li><a href='#4'></a></li>";

/// An entry in the text of BY.
fn entry(id: u32, heading: &str, text: &str) -> String {
    format!(
        "<section><div class='header' id='{id}'><h2><strong>Ph8</strong> <span>{heading}</span></h2>
         <div class='badge time'><span>ca. {id} Std.</span></div><button>Abschnitt hinzufügen</button></div>
         <div class='content'>{text}</div><div class='footer'><span>Neu</span></div></section>"
    )
}

fn year_text() -> String {
    let current = "<h3>Kompetenz\u{ad}erwartungen</h3><p>Die Schülerinnen und Schüler ...</p><ul>
        <li>rechnen mit R<sub>1</sub> und x<sup>2</sup>, <mark>z. B.</mark> am Netz.<dialog>Querverweise: Deutsch</dialog></li>
        <li>zeichnen <img src='a.png' alt='einen Kreis'> und <img src='b.png'>.</li></ul>";
    [
        "<div class='header'></div><section><p>In diesem Jahr geht es um Versuche.</p></section>",
        &entry(1, "Lernbereich 1: Strom", current),
        &entry(2, "Lernbereich 2: Mechanik", ""),
        &entry(3, "2.1 Kräfte", "<p>Kräfte messen</p>"),
        &entry(4, "Lernbereich 3: Optik", "<p>Licht</p>"),
        "<div id='info__toggle'><label>Weitere Informationen</label></div>",
    ]
    .concat()
}

/// The page of a new plan in BW.
fn new_plan(text: &str) -> String {
    let refs = "<div class='references_icons'>P</div><div class='references_boxes'><a href='#2.2(5)'>2.2 Verweis (5)</a></div>";
    html(&format!(
        "<main><nav id='nav-list'><a href='#1'>Zur vorherigen Übereinstimmung</a><a href='#1'>Zur nächsten Übereinstimmung</a>
         <ul class='nav-list'><li><a href='#1'>1 Leitgedanken</a></li><li><a href='#3'>3 Inhalte</a><ul>
         <li><a href='#3.1'>3.1 Klassen 7/8</a></li></ul></li></ul></nav>
         <h1>Physik</h1><div id='textcontent'><h3 id='1'><button>1 Leitgedanken</button></h3><p>Physik ist überall.</p>
         <div class='figure__copyright'>Alle Rechte vorbehalten</div><h3 id='3'><button>3 Inhalte</button></h3><h4 id='3.1'>3.1 Klas\u{ad}sen 7/8</h4>{text}{refs}</div></main>"
    ))
}

const LEVELS: &str = "<table><thead><tr><th colspan='3'>Die Schülerinnen und Schüler können ...</th></tr></thead><tbody>
    <tr class='bp_allg_content_item_table_niveau_bpx'><td>Niveau G</td><td>Niveau M</td><td>Niveau E</td></tr>
    <tr id='3.1(1)'><td><div>(1.G)</div><div>Stoffe <b>nennen</b></div></td><td></td><td><div>(1.E)</div><div>Stoffe erklären</div></td></tr>
    <tr><td>für alle</td></tr></tbody></table>";

/// A page of an old plan in BW, with what stands beside the text.
fn branch(above: &[&str], text: &str) -> String {
    let above = ["Bildungspläne 2016", "Gymnasium", "Physik (V2)"]
        .iter()
        .chain(above);
    let above =
        above.map(|one| format!("<li><span class='breadcrumb__item-label'>{one}</span></li>"));
    html(&format!(
        "<main><div class='breadcrumb'><ol>{}</ol></div><div class='BP_LEFTHAND sticky'><table><tr><td>Hypothesen bilden</td></tr></table></div>
         <div class='bereichsnavigationDiv'>Nachbar</div><div class='bildungsplan-download-link'><a href='/x'>Download als PDF</a></div>
         {text}<div class='bplink-cont'>PG_01</div><div class='uhlayercont'>Material</div><div class='BP_RIGHTHAND sticky2'>Umsetzungshilfen</div></main>",
        above.collect::<String>()
    ))
}

fn old_plan(links: &[&str]) -> String {
    let links = links
        .iter()
        .map(|link| format!("<tr><td><a href='{link}'>x</a></td></tr>"));
    html(&format!(
        "<main><a href='/,Lde/9685281'>Hinweis</a><section class='table composedcontent-ls_bp_fach'><table>{}</table></section></main>",
        links.collect::<String>()
    ))
}

impl World {
    /// Finds Physik in the Gymnasium of this state and loads the document at this place among those that fit.
    async fn load_from(&self, state: FederalState, place: usize) -> Result<Loaded, NotLoaded> {
        let wanted = Wanted {
            year: Some(8),
            ..wanted(state, "Gymnasium", Level::Lower)
        };
        let list = self.official.search(wanted.clone()).await?;
        let places = list.documents.iter().enumerate();
        let mut fitting = places.filter(|(_, one)| one.fits);
        let (document, _) = fitting.nth(place).unwrap();
        self.official
            .load(&wanted, list.number, document as u32)
            .await
    }

    async fn text_from(&self, state: FederalState, place: usize) -> Result<Text, OfficialProblem> {
        match self.load_from(state, place).await {
            Ok(Loaded {
                content: Content::Text(text),
                ..
            }) => Ok(text),
            Err(NotLoaded::Other(problem)) => Err(problem),
            other => panic!("{other:?}"),
        }
    }

    async fn with_baden() -> Self {
        let world = Self::new().await;
        let rows = [
            (
                "V2",
                "Physik – Fassung vom 25. März 2022 (V2)",
                "2022-03-25",
                BW_OLD,
            ),
            (
                "V3.0",
                "Physik – Fassung vom 08. April 2026 (V3.0)",
                "2026-04-08",
                BW_NEW,
            ),
        ];
        world.put(BW_LIST, plans(&rows, 60));
        world
    }
}

#[tokio::test]
async fn finds_the_plans_of_the_states_with_web_pages() {
    let world = World::new().await;
    let search = async |state, school: &str, level, year, subject: &str| {
        let wanted = Wanted {
            year,
            subject: subject.into(),
            ..wanted(state, school, level)
        };
        world.official.search(wanted).await
    };
    let physics = [
        "seite/hilfe",
        "fachlehrplan/realschule/8/physik/wpfg1",
        "fachlehrplan/realschule/8/physik/wpfg2-3",
        "fachlehrplan/gymnasium/7/nt_gym",
        "fachlehrplan/gymnasium/8/physik",
        "fachlehrplan/gymnasium/8/physik#79003",
        "fachlehrplan/gymnasium/8/pug",
        "fachlehrplan/gymnasium/12/physik/grundlegend",
        "fachlehrplan/gymnasium/12/physik/erhoeht",
        "fachlehrplan/gymnasium/12/physik/grundlegend-bio",
        "fachlehrplan/gymnasium/10/chemie/ch",
        "fachlehrplan/gymnasium/10/chemie/ch-ntg",
        "fachlehrplan/gymnasium/11/chemie/ch",
        "fachlehrplan/gymnasium/alle/physik",
    ];
    world.put(BY_LIST, sitemap(&physics, 150));
    let found = search(BY, "Gymnasium", Level::Lower, Some(8), "Physik")
        .await
        .unwrap();
    assert_eq!(fitting(&found), ["Physik 8 | Gymnasium | Jahrgangsstufe 8"]);
    assert_eq!(found.documents.len(), 159);
    let found = search(BY, "Gymnasium", Level::Lower, None, "Physik")
        .await
        .unwrap();
    assert_eq!(fitting(&found).len(), 2);
    let found = search(BY, "Gymnasium", Level::Lower, Some(8), "Politik")
        .await
        .unwrap();
    assert_eq!(
        fitting(&found),
        ["Politik und Gesellschaft 8 | Gymnasium | Jahrgangsstufe 8"]
    );
    let found = search(BY, "Gymnasium", Level::Upper, Some(12), "Physik")
        .await
        .unwrap();
    let begin = "Physik 12 | Gymnasium | Jahrgangsstufe 12 |";
    assert_eq!(
        fitting(&found),
        [
            format!("{begin} grundlegendes Anforderungsniveau"),
            format!("{begin} erhöhtes Anforderungsniveau"),
            format!("{begin} grundlegendes Anforderungsniveau, Biophysik")
        ]
    );
    // The same short form is another branch in another year.
    let found = search(BY, "Gymnasium", Level::Lower, Some(10), "Chemie")
        .await
        .unwrap();
    let begin = "Chemie 10 | Gymnasium | Jahrgangsstufe 10 |";
    assert_eq!(
        fitting(&found),
        [
            format!("{begin} HG, SG, MuG, WWG, SWG"),
            format!("{begin} NTG")
        ]
    );
    let found = search(BY, "Gymnasium", Level::Upper, Some(11), "Chemie")
        .await
        .unwrap();
    assert_eq!(
        fitting(&found),
        ["Chemie 11 | Gymnasium | Jahrgangsstufe 11 | NTG"]
    );
    let of_realschule: Vec<_> = (0..70)
        .map(|it| format!("fachlehrplan/realschule/9/f{it}"))
        .collect();
    let of_realschule = of_realschule.iter().map(String::as_str).chain(physics);
    world.put(BY_LIST, sitemap(&of_realschule.collect::<Vec<_>>(), 0));
    let found = search(BY, "Realschule", Level::Lower, Some(8), "Physik")
        .await
        .unwrap();
    let begin = "Physik 8 | Realschule | Jahrgangsstufe 8 | Wahlpflichtfächergruppe";
    assert_eq!(
        fitting(&found),
        [format!("{begin} 1"), format!("{begin} 2-3")]
    );
    world.put(BY_LIST, sitemap(&physics, 150));
    // The same addresses are too few for another type of school.
    let found = search(BY, "Realschule", Level::Lower, Some(8), "Physik").await;
    assert_eq!(found, Err(OfficialProblem::Changed));

    // All that are only there as PDFs lead to the same page.
    let rows = [
        ("V1", "Physik", "2016-03-23", "/,Lde/BP2016BW_ALLG_GYM_PH"),
        ("V2", "Physik – Fassung (V2)", "2022-03-25", BW_OLD),
        ("V3.0", "Physik – Fassung (V3.0)", "2026-04-08", BW_NEW),
        (
            "V2",
            "Englisch als erste Fremdsprache (V2)",
            "2025-03-10",
            "/23967688",
        ),
        (
            "V2",
            "Französisch als erste Fremdsprache (V2)",
            "2025-03-10",
            "/23967688",
        ),
        (
            "V2",
            "Französisch als zweite Fremdsprache (V2)",
            "2025-03-10",
            "/23967688",
        ),
    ];
    world.put(BW_LIST, plans(&rows, 60));
    let found = search(BW, "Gymnasium", Level::Lower, Some(8), "Physik")
        .await
        .unwrap();
    assert_eq!(
        fitting(&found),
        [
            "Physik (V1) | Gymnasium | Fassung V1 vom 2016-03-23",
            "Physik – Fassung (V2) | Gymnasium | Fassung V2 vom 2022-03-25",
            "Physik – Fassung (V3.0) | Gymnasium | Fassung V3.0 vom 2026-04-08",
        ]
    );
    assert_eq!((found.documents.len(), found.out_of_reach.len()), (63, 0));
    let found = search(BW, "Gymnasium", Level::Lower, Some(8), "Französisch")
        .await
        .unwrap();
    assert!(fitting(&found).is_empty());
    assert_eq!(
        found.out_of_reach,
        [
            "Französisch als erste Fremdsprache (V2)",
            "Französisch als zweite Fremdsprache (V2)"
        ]
    );

    // Two lists together. A subject that only one of them has is enough.
    world.put(
        &saxon_list(4),
        saxon_subjects(&["Physik", "2. Fremdsprache"], 12),
    );
    world.put(&saxon_list(2), saxon_subjects(&["Physik", "Latein"], 21));
    let old = (127, "2004", "Überarbeitung 2019, gültig für Jgst. 12");
    let new = (630, "2022", "für Sekundarstufe I, gültig für Kl. 7 - 10");
    world.put(
        &saxon_subject(4, 21),
        saxon_plans(&[(65, "2004", "Anpassung 2026")]),
    );
    world.put(&saxon_subject(2, 21), saxon_plans(&[new, old]));
    world.put(
        &saxon_subject(2, 22),
        saxon_plans(&[(70, "2004", "Überarbeitung 2019")]),
    );
    let found = search(SN, "Gemeinschaftsschule", Level::Lower, Some(8), "Physik")
        .await
        .unwrap();
    let new = "Physik (2022) | Gymnasium | für Sekundarstufe I, gültig für Kl. 7 - 10";
    let old = "Physik (2004) | Gymnasium | Überarbeitung 2019, gültig für Jgst. 12";
    assert_eq!(
        fitting(&found),
        ["Physik (2004) | Oberschule | Anpassung 2026", new, old]
    );
    let found = search(SN, "Gymnasium", Level::Upper, Some(12), "Physik")
        .await
        .unwrap();
    assert_eq!(fitting(&found), [new, old]);
    let latin = search(SN, "Gemeinschaftsschule", Level::Lower, Some(8), "Latein").await;
    assert_eq!(latin.unwrap().documents.len(), 1);
    // One plan for all second languages.
    let plan = saxon_plans(&[(117, "2008", "Überarbeitung 2019")]);
    world.put(
        &saxon_subject(4, 22),
        plan.replace("Physik", "2. Fremdsprache"),
    );
    let french = search(SN, "Oberschule", Level::Lower, Some(8), "Französisch").await;
    assert_eq!(
        fitting(&french.unwrap()),
        ["2. Fremdsprache (2008) | Oberschule | Überarbeitung 2019"]
    );
    let none = search(SN, "Gemeinschaftsschule", Level::Lower, Some(8), "Tanz").await;
    assert_eq!(none, Err(OfficialProblem::NoSubject));
}

#[tokio::test]
async fn refuses_changed_lists_of_the_states_with_web_pages() {
    let world = World::new().await;
    let refused = async |state, address: &str, page: String| {
        world.put(address, page);
        let found = world
            .official
            .search(wanted(state, "Gymnasium", Level::Lower))
            .await;
        found.err()
    };
    let changed = Some(OfficialProblem::Changed);
    let physics = "fachlehrplan/gymnasium/8/physik";
    assert_eq!(refused(BY, BY_LIST, sitemap(&[physics], 150)).await, None);
    for page in [
        sitemap(&[physics], 148),
        sitemap(&[physics], 200).replace("</urlset>", ""),
        sitemap(&[physics], 200)
            .replacen("</loc>", "", 1)
            .replace("</loc>", "<loc>"),
    ] {
        assert_eq!(refused(BY, BY_LIST, page).await, changed);
    }
    let row = [("V2", "Physik (V2)", "2022-03-25", BW_OLD)];
    assert_eq!(refused(BW, BW_LIST, plans(&row, 60)).await, None);
    for page in [
        plans(&row, 55),
        plans(&row, 60).replace("Kürzel", "Fach"),
        plans(&row, 60).replacen("href", "data-href", 1),
        // Other addresses than those of plans.
        plans(&row, 60).replace("BP2016BW", "BP2030BW"),
    ] {
        assert_eq!(refused(BW, BW_LIST, page).await, changed);
    }
    let subjects = saxon_subjects(&["Physik"], 21);
    world.put(&saxon_subject(2, 21), saxon_plans(&[(65, "2004", "neu")]));
    assert_eq!(refused(SN, &saxon_list(2), subjects.clone()).await, None);
    for page in [
        saxon_subjects(&["Physik"], 19),
        subjects.split("'*").next().unwrap().into(),
        subjects[1..].into(),
        subjects.replace("(1, 21,", "(1, x,"),
    ] {
        assert_eq!(refused(SN, &saxon_list(2), page).await, changed);
    }
    world.put(&saxon_list(2), subjects);
    let plans = saxon_plans(&[(65, "2004", "neu")]);
    for page in [
        saxon_plans(&[]),
        plans.replace("lplanid=65", "lplanid=fremd"),
    ] {
        assert_eq!(refused(SN, &saxon_subject(2, 21), page).await, changed);
    }
}

#[tokio::test]
async fn makes_parts_of_a_year_in_bavaria() {
    let world = World::new().await;
    world.put(BY_LIST, sitemap(&["fachlehrplan/gymnasium/8/physik"], 150));
    world.put(BY_PLAN, year_page(YEAR_CONTENTS, &year_text()));
    let loaded = world.load_from(BY, 0).await.unwrap();
    assert_eq!(loaded.title, "Fachlehrplan Physik 8 – Versuche");
    assert_eq!(loaded.address, BY_PLAN);
    let Content::Text(text) = loaded.content else {
        panic!("it is no text")
    };
    assert_eq!(
        text.parts,
        [
            "Fachlehrplan Physik 8 – Versuche\nIn diesem Jahr geht es um Versuche.",
            "1 Strom\nca. 1 Std.\nKompetenzerwartungen\nDie Schülerinnen und Schüler ...\n\
             - rechnen mit R_1 und x^2, z. B. am Netz.\n- zeichnen (Bild: einen Kreis) und (Bild) .",
            "2 Mechanik\nca. 2 Std.",
            "2 Mechanik > 2.1 Kräfte\nca. 3 Std.\nKräfte messen",
            "Ph8 Lernbereich 3: Optik\nca. 4 Std.\nLicht",
        ]
    );
    let contents: Vec<_> = text.contents.lines().skip(1).collect();
    assert_eq!(
        contents,
        [
            "Fachlehrplan Physik 8 – Versuche: part 1",
            "1 Strom: part 2",
            "2 Mechanik: part 3",
            "  2.1 Kräfte: part 4",
            "Ph8 Lernbereich 3: Optik: part 5",
        ]
    );

    // An entry whose text is gone says so. When most of them have none, the page has changed.
    let gone = year_text().replace("<p>Licht</p>", "");
    world.put(BY_PLAN, year_page(YEAR_CONTENTS, &gone));
    let text = world.text_from(BY, 0).await.unwrap();
    assert!(text.parts[4].ends_with("ca. 4 Std.\n(Hier steht auf der Seite kein Text.)"));
    let text = year_text();
    let one = "<li><a href='#1'>1 Strom</a></li>";
    for (contents, text) in [
        (
            YEAR_CONTENTS,
            gone.replace("<p>Kräfte messen</p>", "")
                .replace("<p>In diesem Jahr geht es um Versuche.</p>", ""),
        ),
        (YEAR_CONTENTS, text.replace("id='3'", "id='30'")),
        (YEAR_CONTENTS, text.replace("id='4'", "id='40'")),
        (
            YEAR_CONTENTS,
            text.replace("id='1'", "id='x'")
                .replace("id='2'", "id='1'")
                .replace("id='x'", "id='2'"),
        ),
        (
            YEAR_CONTENTS,
            text.replace("<h2>", "<b>").replace("</h2>", "</b>"),
        ),
        (&format!("{one}{one}"), text.clone()),
        ("", text.clone()),
    ] {
        world.put(BY_PLAN, year_page(contents, &text));
        let refused = world.text_from(BY, 0).await;
        assert_eq!(refused, Err(OfficialProblem::Changed), "{contents} {text}");
    }
    // Neither too many entries nor too many headings above each other.
    let link = |id: usize| format!("<li><a href='#{id}'>{id}</a></li>");
    let place = |id: usize| format!("<h2 id='{id}'>{id}</h2><p>Text</p>");
    let (whole, places): (String, String) = (
        (0..1_000).map(place).collect(),
        (0..1_001).map(place).collect(),
    );
    let deep = |depth: usize| format!("{}{}", "<ol>".repeat(depth), link(0));
    let first = place(0);
    for (contents, text, is_right) in [
        ((0..1_000).map(link).collect::<String>(), &whole, true),
        ((0..1_001).map(link).collect(), &places, false),
        (deep(19), &first, true),
        (deep(20), &first, false),
    ] {
        world.put(BY_PLAN, year_page(&contents, text));
        assert_eq!(world.text_from(BY, 0).await.is_ok(), is_right);
    }
    let page = year_page(YEAR_CONTENTS, &text);
    world.put(BY_PLAN, page.replace("content__intro", "intro"));
    assert_eq!(world.text_from(BY, 0).await, Err(OfficialProblem::Changed));
}

#[tokio::test]
async fn reads_a_new_plan_from_one_page() {
    let world = World::with_baden().await;
    world.put(BW_NEW, new_plan(LEVELS));
    let loaded = world.load_from(BW, 1).await.unwrap();
    assert_eq!(
        loaded.title,
        "Bildungsplan Physik – Fassung vom 08. April 2026 (V3.0)"
    );
    let Content::Text(text) = loaded.content else {
        panic!("it is no text")
    };
    assert_eq!(
        text.parts,
        [
            "1 Leitgedanken\nPhysik ist überall.",
            "3 Inhalte > 3.1 Klassen 7/8\nDie Schülerinnen und Schüler können ...\nNiveau G | Niveau M | Niveau E\n\
             Niveau G: (1.G) Stoffe nennen\nNiveau E: (1.E) Stoffe erklären\nfür alle",
        ]
    );
    let contents: Vec<_> = text.contents.lines().skip(1).collect();
    assert_eq!(
        contents,
        [
            "1 Leitgedanken: part 1",
            "3 Inhalte",
            "  3.1 Klassen 7/8: part 2"
        ]
    );

    // The largest plan has 10 MB.
    let large = format!("{LEVELS}<!--{}-->", " ".repeat(5 * 1024 * 1024));
    world.put(BW_NEW, new_plan(&large));
    assert_eq!(world.text_from(BW, 1).await, Ok(text));

    // A long entry becomes several parts, and every sign of it is there.
    let line = |number: usize| format!("Zeile {number} {}", "ä".repeat(500));
    let lines = (0..12).map(|number| format!("<p>{}</p>", line(number)));
    let long = format!("{}<p>{}</p>", lines.collect::<String>(), "ü".repeat(7_000));
    world.put(BW_NEW, new_plan(&long));
    let text = world.text_from(BW, 1).await.unwrap();
    let parts = &text.parts[1..];
    assert!(
        text.contents
            .ends_with(&format!("3.1 Klassen 7/8: parts 2 to {}", text.parts.len()))
    );
    assert!(parts[0].starts_with("3 Inhalte > 3.1 Klassen 7/8\nZeile 0"));
    let more = "3 Inhalte > 3.1 Klassen 7/8 (Fortsetzung)\n";
    assert!(parts[1..].iter().all(|part| part.starts_with(more)));
    assert!(parts.iter().all(|part| part.chars().count() < 3_100));
    let bodies = parts.iter().map(|part| part.split_once('\n').unwrap().1);
    let whole = bodies.collect::<Vec<_>>().join("\n");
    assert!((0..12).all(|number| whole.contains(&line(number))));
    assert_eq!(whole.matches('ü').count(), 7_000);
    // More than a thousand parts are no plan.
    world.put(BW_NEW, new_plan(&"ü".repeat(3_010_000)));
    assert_eq!(world.text_from(BW, 1).await, Err(OfficialProblem::Changed));
}

#[tokio::test]
async fn reads_an_old_plan_from_all_its_pages() {
    let world = World::with_baden().await;
    let part = |name: &str| format!("{BW_OLD}_{name}");
    let links = [
        &part("LG"),
        "/,Lde/BP2016BW_ALLG_GYM_PH.V2_PK",
        &part("PK_01"),
        &part("IK_7-8_01"),
        &part("IK_7-8_01"),
    ];
    world.put(BW_OLD, old_plan(&links.map(|link| link as &str)));
    world.put(
        &part("LG"),
        branch(
            &["1. Leitgedanken"],
            "<h2>1. Leitgedanken</h2><h3>1.1 Bildungswert</h3><p>Physik ist überall.</p>",
        ),
    );
    let menu = "<h1>Physik - Kompetenzen</h1><section class='composedcontent-ls_bp_fach'><a href='/'>2.1 Erkenntnis</a></section><p><a class='link link--internal' href='/'>2.1 Erkenntnis</a></p>";
    world.put(&part("PK"), branch(&["2. Kompetenzen"], menu));
    world.put(
        &part("PK_01"),
        branch(
            &["2. Kompetenzen", "2.1 Erkenntnis"],
            "<h2>2.1 Erkenntnis</h2><div>1.</div><div>messen</div>",
        ),
    );
    let page = branch(&["3. Standards", "3.1 Klassen 7/8", "3.1.1 Wärme"], "<h2>3.1.1 Wärme</h2>
        <table><tbody><tr><th>G</th><th>E</th></tr><tr><td></td><td><div>(1)</div>Wärme erklären</td></tr></tbody></table>");
    world.put(&part("IK_7-8_01"), page.clone());
    world.asked();
    let text = world.text_from(BW, 0).await.unwrap();
    assert_eq!(
        text.parts,
        [
            "1. Leitgedanken\n1.1 Bildungswert\nPhysik ist überall.",
            "2. Kompetenzen > 2.1 Erkenntnis\n1. messen",
            "3. Standards > 3.1 Klassen 7/8 > 3.1.1 Wärme\nG | E\nE: (1) Wärme erklären",
        ]
    );
    let contents: Vec<_> = text.contents.lines().skip(1).collect();
    assert_eq!(
        contents,
        [
            "1. Leitgedanken: part 1",
            "2. Kompetenzen",
            "  2.1 Erkenntnis: part 2",
            "3. Standards",
            "  3.1 Klassen 7/8",
            "    3.1.1 Wärme: part 3",
        ]
    );
    // The rules and the list, the rules and the plan, and each of its pages once.
    assert_eq!(world.asked().len(), 4 + 4);

    // A heading alone is no text. When most pages have no more, the plan has changed.
    let empty = |title: &str| branch(&[title], &format!("<h2>{title}</h2>"));
    world.put(&part("LG"), empty("1. Leitgedanken"));
    let text = world.text_from(BW, 0).await.unwrap();
    let gone = "1. Leitgedanken\n(Hier steht auf der Seite kein Text.)";
    assert_eq!(text.parts[0], gone);
    world.put(&part("PK_01"), empty("2.1 Erkenntnis"));
    assert_eq!(world.text_from(BW, 0).await, Err(OfficialProblem::Changed));
    world.put(&part("PK_01"), branch(&["2.1 Erkenntnis"], "<p>messen</p>"));

    // Without one page there is no plan.
    for (answer, problem) in [
        (Answer::Code(404), OfficialProblem::Changed),
        (Answer::Code(429), OfficialProblem::Refused),
        (Answer::Code(503), OfficialProblem::Offline),
        (
            Answer::Text(branch(&[], "<p>Text</p>")),
            OfficialProblem::Changed,
        ),
    ] {
        world.put(&part("IK_7-8_01"), answer);
        assert_eq!(world.text_from(BW, 0).await, Err(problem));
    }
    world.put(&part("IK_7-8_01"), page);
    let many: Vec<_> = (0..81).map(|number| part(&number.to_string())).collect();
    let many: Vec<_> = many.iter().map(String::as_str).collect();
    let foreign = "https://fremd.test/a";
    for links in [&[][..], &many, &[foreign]] {
        world.put(BW_OLD, old_plan(links));
        world.asked();
        assert_eq!(world.text_from(BW, 0).await, Err(OfficialProblem::Changed));
        assert_eq!(world.asked().len(), 4, "it asked for more than the plan");
    }
    // The PDFs are nothing for programs, also behind a redirect.
    world.put(
        "https://www.bildungsplaene-bw.de/robots.txt",
        "User-agent: *\nDisallow: /*.pdf$".to_owned(),
    );
    world.put(BW_OLD, Answer::To("/get/plan.pdf"));
    assert_eq!(world.text_from(BW, 0).await, Err(OfficialProblem::Refused));
}

#[tokio::test]
async fn a_plan_does_not_take_forever() {
    let mut world = World::with_baden().await;
    let pages: Vec<_> = (0..20).map(|number| format!("{BW_OLD}_{number}")).collect();
    for page in &pages {
        world.put(page, branch(&["1. Leitgedanken"], "<p>Text</p>"));
    }
    world.put(
        BW_OLD,
        old_plan(&pages.iter().map(String::as_str).collect::<Vec<_>>()),
    );
    // Each page comes soon enough, but all of them together do not.
    world.official.pause = Duration::from_millis(50);
    world.official.plan_patience = Duration::from_millis(300);
    assert_eq!(world.text_from(BW, 0).await, Err(OfficialProblem::Offline));
    assert!(world.asked().len() < 20);
    // Afterwards the app can load something else.
    world.put(BW_NEW, new_plan(LEVELS));
    assert!(world.text_from(BW, 1).await.is_ok());
}

#[tokio::test]
async fn loads_the_pdf_that_the_page_of_a_plan_links() {
    let world = World::new().await;
    world.put(&saxon_list(2), saxon_subjects(&["Physik"], 21));
    world.put(
        &saxon_subject(2, 21),
        saxon_plans(&[(65, "2004", "Überarbeitung 2026")]),
    );
    let plan = format!("{SN_SITE}lehrplan/65");
    let pdf = |number: u32| {
        format!("<a href='/lplandb/lehrplan/file/{number}/aCaTu'>Dokument als PDF</a>")
    };
    world.put(&plan, html(&(pdf(64) + &pdf(65))));
    world.put(
        &format!("{SN_SITE}lehrplan/file/65/aCaTu"),
        Answer::Bytes(b"%PDF-1.6".into()),
    );
    let loaded = world.load_from(SN, 0).await.unwrap();
    assert_eq!(
        (loaded.title.as_str(), &loaded.address),
        ("Lehrplan Physik (2004)", &plan)
    );
    assert_eq!(loaded.content, Content::Pdf(b"%PDF-1.6".into()));
    world.put(&plan, html(&pdf(64)));
    let refused = world.load_from(SN, 0).await.err();
    assert_eq!(refused, Some(NotLoaded::Other(OfficialProblem::Changed)));
}

/// What the app finds on a real site and loads from it, to compare with the pages in the browser.
async fn ask(state: FederalState, school: &'static str, year: u8) -> String {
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
            "{subject} {year}, {} documents, out of reach {:?}:",
            found.documents.len(),
            found.out_of_reach
        );
        for line in fitting(&found) {
            let _ = writeln!(printed, "  {line}");
        }
        let places = found.documents.iter().enumerate();
        let mut fitting = places.filter(|(_, one)| one.fits).map(|(place, _)| place);
        // The oldest and the newest one of BW are pages of another kind.
        let chosen = match (subject, state) {
            ("Physik", BW) => vec![fitting.next(), fitting.next_back()],
            ("Physik", _) | (_, BY | SN) => vec![fitting.next()],
            _ => Vec::new(),
        };
        for place in chosen.into_iter().flatten() {
            let begun = Instant::now();
            let loaded = official.load(&wanted, found.number, place as u32).await;
            let _ = match loaded {
                Err(problem) => writeln!(printed, "  > !!! {problem:?}"),
                Ok(one) => {
                    let _ = writeln!(printed, "  > {} {}", one.title, one.address);
                    match one.content {
                        Content::Pdf(bytes) => writeln!(printed, "    {} bytes", bytes.len()),
                        Content::Text(text) => {
                            let begins = text.parts.iter().map(|part| {
                                let begin: String = part.chars().take(160).collect();
                                begin.replace('\n', " / ")
                            });
                            let begins: Vec<_> = begins.collect();
                            writeln!(
                                printed,
                                "    {} parts after {:?}\n{}\n{}",
                                begins.len(),
                                begun.elapsed(),
                                text.contents,
                                begins.join("\n")
                            )
                        }
                    }
                }
            };
        }
    }
    printed
}

/// By hand, because it asks the real sites: `cargo test --lib real_sites -- --ignored --nocapture`. Compare what they print with
/// the pages in the browser.
#[tokio::test]
#[ignore = "it asks the real sites of the states"]
async fn finds_and_loads_from_the_real_sites() {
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

#[tokio::test]
#[ignore = "it asks the real sites of the states"]
async fn finds_and_loads_web_pages_from_the_real_sites() {
    let by = async { ask(BY, "Gymnasium", 8).await + &ask(BY, "Mittelschule", 8).await };
    let sn = async { ask(SN, "Gemeinschaftsschule", 8).await };
    let bw = async { ask(BW, "Gymnasium", 8).await + &ask(BW, "Realschule", 8).await };
    let (by, sn, bw) = tokio::join!(by, sn, bw);
    println!("{by}\n{sn}\n{bw}");
}
