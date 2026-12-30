//! What the entries of a timetable are about: their kind, and to which class of the teacher it seems to belong.

use std::collections::BTreeSet;

use super::short;
use crate::files::{Class, ClassKind};

/// Characters of a title.
const MAX_TITLE: usize = 80;
/// Of classes that only stand in the description.
const MAX_CLASSES: usize = 6;
const NO_TITLE: &str = "Ohne Titel";

/// With these words programs mark in the title what does not take place.
const CANCELLED: [&str; 8] = [
    "entfall",
    "entfällt",
    "ausfall",
    "fällt aus",
    "abgesagt",
    "storniert",
    "canceled",
    "cancelled",
];

/// The kind of an entry, which is the same for all lessons of a course, and whether its title says that it is cancelled.
///
/// Classes that are only in the description belong to it, so that the same subject in two classes is not one kind. Nothing else
/// of the description does, because it can be another one for each lesson.
pub(super) fn kind_of(title: &str, description: &str) -> (String, bool) {
    let (title, is_cancelled) = without_mark(title);
    let mut kind = short(&title, MAX_TITLE);
    let more: Vec<String> = match classes_in(&kind).is_empty() {
        true => classes_in(description)
            .into_iter()
            .take(MAX_CLASSES)
            .collect(),
        false => Vec::new(),
    };
    if !more.is_empty() {
        let more = more.join(", ");
        kind = match kind.is_empty() {
            true => more,
            false => format!("{kind} · {more}"),
        };
    }
    match kind.is_empty() {
        true => (NO_TITLE.into(), is_cancelled),
        false => (kind, is_cancelled),
    }
}

/// Takes a word for "cancelled" off the begin or the end of a title.
fn without_mark(title: &str) -> (String, bool) {
    let words: Vec<&str> = title.split_whitespace().collect();
    let bare = |word: &str| {
        word.trim_matches(|sign: char| !sign.is_alphanumeric())
            .to_lowercase()
    };
    let is_mark = |words: &[&str]| {
        let text: Vec<String> = words.iter().map(|word| bare(word)).collect();
        CANCELLED.contains(&text.join(" ").as_str())
    };
    let rest = [1, 2].into_iter().find_map(|count| {
        let after = words.len().checked_sub(count)?;
        match (is_mark(&words[..count]), is_mark(&words[after..])) {
            (true, _) => Some(&words[count..]),
            (_, true) => Some(&words[..after]),
            _ => None,
        }
    });
    match rest {
        // The word is all that it says.
        Some([]) => (title.into(), true),
        Some(rest) => {
            let is_between = |sign: char| sign.is_whitespace() || "-–—:|,;".contains(sign);
            (rest.join(" ").trim_matches(is_between).into(), true)
        }
        None => (title.into(), false),
    }
}

/// The names of classes in a text, each in one form: "08B" is "8b", and "10ab" is "10a" and "10b".
pub(super) fn classes_in(text: &str) -> BTreeSet<String> {
    let words = text.split(|sign: char| !sign.is_alphanumeric());
    words
        .flat_map(|word| class_names(&word.to_lowercase()))
        .collect()
}

fn class_names(word: &str) -> Vec<String> {
    let digits = word.len()
        - word
            .trim_start_matches(|sign: char| sign.is_ascii_digit())
            .len();
    let (number, letters) = word.split_at(digits);
    let year = number
        .parse()
        .ok()
        .filter(|year: &u8| (1..=13).contains(year));
    if let Some(year) = year {
        let is_class = digits <= 2
            && (1..=6).contains(&letters.len())
            && letters.bytes().all(|sign| (b'a'..=b'h').contains(&sign));
        return match is_class {
            true => letters
                .chars()
                .map(|letter| format!("{year}{letter}"))
                .collect(),
            false => Vec::new(),
        };
    }
    // The last years before the final exams, which have other names in each state.
    let highest = match word.as_bytes().first() {
        Some(b'q') => 13,
        Some(b's') => 4,
        Some(b'e' | b'j' | b'k') => 2,
        _ => return Vec::new(),
    };
    let year = word[1..]
        .parse()
        .ok()
        .filter(|year| (1..=highest).contains(year));
    match year {
        Some(_) => vec![word.into()],
        None if word == "ef" => vec![word.into()],
        None => Vec::new(),
    }
}

/// For each kind the class of the teacher to which it seems to belong. Nothing if two fit equally well.
pub(super) fn suggest(kinds: &[&str], classes: &[Class]) -> Vec<Option<u32>> {
    let best: Vec<Option<(Fit, u32)>> =
        kinds.iter().map(|kind| best_class(kind, classes)).collect();
    let is_taken = |class: u32| {
        let better = |(fit, of): &(Fit, u32)| *of == class && *fit > Fit::Class;
        best.iter().flatten().any(better)
    };
    let suggested = best.iter().map(|best| match best {
        // The class has the same pupils, but another subject belongs to it.
        Some((Fit::Class, class)) if is_taken(*class) => None,
        best => best.map(|(_, class)| class),
    });
    suggested.collect()
}

/// How well a class of the teacher fits, from the worst to the best.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Fit {
    /// Only "8b".
    Class,
    /// "8b" and "Geo", which is the begin of "Geografie".
    Subject,
    Name,
}

fn best_class(kind: &str, classes: &[Class]) -> Option<(Fit, u32)> {
    let fits = classes
        .iter()
        .filter(|class| class.kind == ClassKind::Class)
        .filter_map(|class| Some((fit(kind, &class.name)?, class.id)));
    let fits: Vec<(Fit, u32)> = fits.collect();
    let best = fits
        .iter()
        .map(|(fit, _)| *fit)
        .reduce(|a, b| if b > a { b } else { a })?;
    let mut fits = fits.into_iter().filter(|(fit, _)| *fit == best);
    let first = fits.next();
    first.filter(|_| fits.next().is_none())
}

fn fit(kind: &str, class: &str) -> Option<Fit> {
    if kind.to_lowercase() == class.to_lowercase() {
        return Some(Fit::Name);
    }
    if classes_in(kind).is_disjoint(&classes_in(class)) {
        return None;
    }
    let subjects = subjects_in(class);
    let is_subject = |word: &String| {
        let begins = |subject: &String| subject.starts_with(word) || word.starts_with(subject);
        subjects.iter().any(begins)
    };
    Some(match subjects_in(kind).iter().any(is_subject) {
        true => Fit::Subject,
        false => Fit::Class,
    })
}

/// The words that are no names of classes.
fn subjects_in(text: &str) -> Vec<String> {
    let words = text
        .split(|sign: char| !sign.is_alphanumeric())
        .map(str::to_lowercase);
    let is_subject =
        |word: &String| word.starts_with(char::is_alphabetic) && class_names(word).is_empty();
    words.filter(is_subject).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Colour;

    #[test]
    fn a_kind_is_the_title_and_the_classes_that_it_leaves_out() {
        for (title, description, expected) in [
            ("Geo 8b", "Raum 203, Klasse 9c", "Geo 8b"),
            ("Geo", "8a", "Geo · 8a"),
            ("Geo", "Kap. 5, GEO 08B BEC, 45 Minuten", "Geo · 8b"),
            ("Geo", "10AB/10c", "Geo · 10a, 10b, 10c"),
            ("Geo", "Q12 E1 (R203)", "Geo · e1, q12"),
            // Another topic in each lesson makes no new kind.
            (
                "Konferenz",
                "Thema 3: das Jahr 2027, 14b, Q99, 8xy",
                "Konferenz",
            ),
            ("", "8b", "8b"),
            ("", "", "Ohne Titel"),
        ] {
            let kind = kind_of(title, description);
            assert_eq!(kind, (expected.into(), false), "{title}, {description}");
        }
        let long = kind_of(&"ä".repeat(500), "").0;
        assert_eq!(long.chars().count(), MAX_TITLE);
    }

    #[test]
    fn a_title_can_say_that_it_is_cancelled() {
        for title in [
            "Entfall: Geo 8b",
            "ENTFÄLLT Geo 8b",
            "[Abgesagt] Geo 8b",
            "Canceled: Geo 8b",
            "Fällt aus - Geo 8b",
            "Geo 8b (entfällt)",
            "Geo 8b – fällt aus",
        ] {
            assert_eq!(kind_of(title, ""), ("Geo 8b".into(), true), "{title}");
        }
        for title in ["Ausfallsicherung", "Geo 8b", "Plan bei Ausfall besprechen"] {
            assert_eq!(kind_of(title, ""), (title.into(), false), "{title}");
        }
        assert_eq!(kind_of("Entfall", ""), ("Entfall".into(), true));
    }

    #[test]
    fn suggests_a_class_only_when_one_fits_best() {
        let suggested = |kinds: &[&str], classes: &[&str]| {
            let classes: Vec<Class> = (1..)
                .zip(classes)
                .map(|(id, name)| Class {
                    id,
                    name: (*name).into(),
                    kind: match *name {
                        "Fachbetreuung Deutsch" => ClassKind::Area,
                        _ => ClassKind::Class,
                    },
                    colour: Colour::default(),
                    folders: Vec::new(),
                })
                .collect();
            suggest(kinds, &classes)
        };
        let classes = [
            "8b Geografie",
            "8b Mathe",
            "9c Geografie",
            "Theater AG",
            "Fachbetreuung Deutsch",
        ];
        for (kind, expected) in [
            ("Geo · 8b", Some(1)),
            ("M 08B", Some(2)),
            ("Ek 9c", Some(3)),
            ("theater ag", Some(4)),
            // Both classes have these pupils.
            ("Sport 8b", None),
            ("Geo 7a", None),
            ("Konferenz", None),
            // An area has no lessons.
            ("Fachbetreuung Deutsch", None),
        ] {
            assert_eq!(suggested(&[kind], &classes), [expected], "{kind}");
        }
        // The other lesson is certainly not the one of this class.
        let kinds = ["Geo 9c", "Klassenrat 9c"];
        assert_eq!(suggested(&kinds, &classes), [Some(3), None]);
        // "G" can be both.
        let both = ["8b Geografie", "8b Geschichte"];
        assert_eq!(suggested(&["G 8b", "Gs 8b"], &both), [None, None]);
    }
}
