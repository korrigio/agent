//! Which documents of a list fit a class. Only what contradicts the class takes a document out; what a page does not say never does.
//! An old and a new curriculum both fit: which one counts only the teacher says.

use super::Wanted;
use super::lists::names_of_school;
use super::read::Entry;
use crate::agent::{Level, words};

/// Names of the same subject, in small letters.
const SAME: &[&[&str]] = &[
    &["mathematik", "mathe"],
    &["biologie", "bio"],
    &["erdkunde", "geographie", "geografie", "geo"],
    &[
        "kunst",
        "bildende kunst",
        "kunsterziehung",
        "kunst und gestaltung",
    ],
    &["theater", "darstellendes spiel"],
    &["latein", "lateinisch"],
    &["griechisch", "altgriechisch"],
    &["ethik", "ethikunterricht"],
    &["pädagogik", "erziehungswissenschaft"],
    &[
        "politik",
        "sozialkunde",
        "gemeinschaftskunde",
        "politische bildung",
        "sozialwissenschaften",
        "politikwissenschaft",
        "powi",
        "pgw",
        "wirtschaft politik",
    ],
    &[
        "wirtschaft",
        "wirtschaftslehre",
        "ökonomische bildung",
        "awt",
    ],
    &["arbeitslehre", "wirtschaft arbeit technik", "wat"],
    &["naturwissenschaften", "nawi", "natur und technik"],
    &[
        "evangelische religion",
        "evangelische religionslehre",
        "ev religion",
        "ev religionslehre",
        "religion evangelisch",
        "religion ev",
        "religion evangelische",
    ],
    &[
        "katholische religion",
        "katholische religionslehre",
        "kath religion",
        "kath religionslehre",
        "religion katholisch",
        "religion kath",
        "religion katholische",
    ],
    &["religion", "religionslehre", "religionsunterricht"],
];

const SCIENCES: &[&str] = &[
    "natur und technik",
    "naturwissenschaften",
    "naturwissenschaftliche fächer",
    "nawi",
];
const SOCIAL: &[&str] = &[
    "gesellschaftslehre",
    "gesellschaftswissenschaften",
    "gesellschaftswissenschaftliche fächer",
    "gesellschaftswissenschaftlichen fächer",
    "gesellschaftswissenschaftliches aufgabenfeld",
    "weltkunde",
];
const LANGUAGES: &[&str] = &[
    "2 fremdsprache",
    "moderne fremdsprachen",
    "neuere fremdsprachen",
    "neuere sprachen",
];

const FOREIGN_LANGUAGES: &[&str] = &[
    "arabisch",
    "chinesisch",
    "dänisch",
    "englisch",
    "farsi",
    "französisch",
    // "Herkunftssprache - Ersatz für 2. Fremdsprache" (SN) is only for this one.
    "herkunftssprache",
    "italienisch",
    "japanisch",
    "neugriechisch",
    "niederländisch",
    "polnisch",
    "portugiesisch",
    "russisch",
    "spanisch",
    "türkisch",
];

/// Subjects, by the first name in `SAME` or the only one, and the names of documents for all of them together.
const TOGETHER: &[(&[&str], &[&str])] = &[
    (&["physik", "chemie", "biologie"], SCIENCES),
    (&["erdkunde", "geschichte", "politik"], SOCIAL),
    (FOREIGN_LANGUAGES, LANGUAGES),
    (&["latein", "griechisch"], &["alte sprachen"]),
    (
        &["evangelische religion", "katholische religion"],
        &["religion"],
    ),
];

/// Documents with these words are beside a curriculum and never one, or are only for a special kind of lessons.
const BESIDE: &[&str] = &[
    "handreichung",
    "handreichungen",
    "leitfaden",
    "hinweise",
    "anregungen",
    "operatoren",
    "planungshilfe",
    "bilingual",
];

/// The names of a subject, and the first one of them.
fn names_of(subject: &str) -> (Vec<String>, String) {
    let subject = words(subject).join(" ");
    let same = SAME.iter().find(|names| names.contains(&subject.as_str()));
    match same {
        Some(same) => (
            same.iter().map(|name| (*name).to_owned()).collect(),
            same[0].into(),
        ),
        None => (vec![subject.clone()], subject),
    }
}

/// Whether these words stand in the text one after the other. "Deutsch als Zweitsprache" is another subject than "Deutsch".
fn has(text: &[String], name: &str) -> bool {
    let name: Vec<_> = name.split(' ').collect();
    text.windows(name.len()).enumerate().any(|(place, found)| {
        let next = text.get(place + name.len());
        found == name && !(name == ["deutsch"] && next.is_some_and(|next| next == "als"))
    })
}

/// Whether a text names the subject of the class, or several together with it. "Neuere Fremdsprachen: Spanisch" is only for one.
pub(super) fn names_subject(text: &str, subject: &str) -> bool {
    let text = words(text);
    let names_any = |names: &[&str]| names.iter().any(|name| has(&text, name));
    let (names, first) = names_of(subject);
    let own: Vec<_> = names.iter().map(String::as_str).collect();
    names_any(&own)
        || TOGETHER.iter().any(|(subjects, together)| {
            subjects.contains(&first.as_str()) && names_any(together) && !names_any(subjects)
        })
}

/// The years for which a document is, if its title names them, like "Jahrgangsstufen 7-10". Sentences about from when it counts name
/// years as well and mean something else.
pub(super) fn years_in(title: &str) -> Option<(u8, u8)> {
    const BEFORE: &[&str] = &[
        "jahrgangsstufe",
        "jahrgangsstufen",
        "klassenstufen",
        "schuljahrgänge",
        "klassen",
        "kl",
    ];
    if words(title)
        .iter()
        .any(|word| word == "gültig" || word == "ab")
    {
        return None;
    }
    if words(title).iter().any(|word| word == "orientierungsstufe") {
        return Some((5, 6));
    }
    let title = title.to_lowercase();
    let signs = |sign: char| sign.is_whitespace() || "()-–/,.".contains(sign);
    let mut parts = title.split(signs).filter(|part| !part.is_empty());
    parts.find(|part| BEFORE.contains(part))?;
    // "7-10", "5 - 10", "8 und 9"
    let years = parts.filter(|part| !matches!(*part, "und" | "bis"));
    let years: Vec<u8> = years.map_while(|part| part.parse().ok()).collect();
    let (first, last) = (*years.first()?, *years.last()?);
    (first <= last).then_some((first, last))
}

/// The years that the class can have. One that does not belong to the chosen level says nothing.
fn years_of(wanted: &Wanted) -> (u8, u8) {
    let (possible, usual) = match wanted.level {
        Level::Lower => (5..=10, (5, 10)),
        // It begins in different years.
        Level::Upper => (10..=13, (11, 13)),
    };
    match wanted.year.filter(|year| possible.contains(year)) {
        Some(year) => (year, year),
        None => usual,
    }
}

/// Whether a title names only another level.
fn is_for_other_level(title: &str, level: Level) -> bool {
    let words = words(title);
    let (mut lower, mut upper) = (false, false);
    for (place, word) in words.iter().enumerate() {
        match word.as_str() {
            "oberstufe" | "studienstufe" | "mss" | "kcgo" => upper = true,
            "sek" | "sekundarstufe" | "sekundarstufen" | "sekundarbereich" => {
                // "Sekundarstufen I und II"
                for number in words[place + 1..].iter().take(3) {
                    match number.as_str() {
                        "i" => lower = true,
                        "ii" => upper = true,
                        "und" => {}
                        _ => break,
                    }
                }
            }
            _ => {}
        }
    }
    // Some lists have these too.
    let is_early = |word: &String| matches!(word.as_str(), "primarstufe" | "grundschule");
    if !lower && !upper && words.iter().any(is_early) {
        return true;
    }
    match level {
        Level::Lower => upper && !lower,
        Level::Upper => lower && !upper,
    }
}

fn is_for_other_schools(schools: &[String], wanted: &Wanted) -> bool {
    /// These words begin what is for all types.
    const ALL: &[&str] = &["alle", "sekundarbereich", "schulart"];
    let own = names_of_school(wanted.state, &wanted.school);
    let is_own = |school: &String| {
        let school = school.to_lowercase();
        let mut names = own.iter().chain(ALL);
        school == "gymnasiale oberstufe" || names.any(|name| school.starts_with(name))
    };
    !own.is_empty() && !schools.is_empty() && !schools.iter().any(is_own)
}

pub(super) fn fits(entry: &Entry, wanted: &Wanted) -> bool {
    let title = words(&entry.title);
    let is_beside = BESIDE.iter().any(|word| title.iter().any(|it| it == word));
    let text = format!("{} / {}", entry.title, entry.subjects);
    let (first, last) = years_of(wanted);
    entry.is_curriculum
        && !is_beside
        && names_subject(&text, &wanted.subject)
        && !is_for_other_level(&entry.title, wanted.level)
        && entry
            .years
            .is_none_or(|(from, to)| from <= last && to >= first)
        && !is_for_other_schools(&entry.schools, wanted)
}
