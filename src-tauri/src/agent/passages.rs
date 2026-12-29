//! Finds the pages of a curriculum or of a file that say something about some words. A word is also found within a longer one, because
//! German puts words together, and with another ending.

use std::cmp::Reverse;

use unicode_normalization::UnicodeNormalization;

use super::notes::words;
use super::search::{around, cut_out, searchable};
use crate::one_line;

/// More words only make every page a hit.
const MAX_WORDS: usize = 10;
const MAX_PAGES: usize = 8;
/// Of one page, each for another word.
const MAX_PASSAGES: usize = 2;
/// A shorter word, for example a number, only counts when it stands alone.
const SHORT: usize = 4;
/// So much of a word stays when its ending goes.
const STEM: usize = 5;
const ENDINGS: [&str; 7] = ["en", "er", "es", "em", "e", "n", "s"];

pub struct Found {
    /// The best ones first.
    pub hits: Vec<Hit>,
    /// Of all pages with at least one of the words.
    pub total: usize,
    /// Words that are on no page.
    pub nowhere: Vec<String>,
}

pub struct Hit {
    pub page: u32,
    /// How many of the different words are on it, and how often all of them together. More of the first is better.
    pub fit: (usize, usize),
    pub passages: Vec<String>,
}

/// A word as it is searched for.
struct Wanted {
    word: String,
    stem: String,
}

impl Wanted {
    fn new(word: String) -> Self {
        let stems = ENDINGS
            .iter()
            .filter_map(|ending| word.strip_suffix(ending));
        let stem = stems.into_iter().find(|stem| stem.chars().count() >= STEM);
        let stem = stem.unwrap_or(&word).into();
        Self { word, stem }
    }

    fn is_short(&self) -> bool {
        self.word.chars().count() < SHORT
    }

    /// How often it is in a text that `searchable` has made.
    fn count(&self, text: &str) -> usize {
        let places = text.match_indices(&self.stem);
        if !self.is_short() {
            return places.count();
        }
        let is_alone = |(at, found): &(usize, &str)| {
            let before = text[..*at].chars().next_back();
            let after = text[at + found.len()..].chars().next();
            let mut beside = before.into_iter().chain(after);
            !beside.any(char::is_alphanumeric)
        };
        places.filter(is_alone).count()
    }

    /// The first place where it is, with some text around it.
    fn passage(&self, text: &str) -> Option<String> {
        let (before, found, after) = match self.is_short() {
            false => around(text, &[&self.stem])?,
            true => {
                let signs: Vec<char> = text.nfc().collect();
                let mut words = signs.split_inclusive(|sign| !sign.is_alphanumeric());
                let mut from = 0;
                let to = words.find_map(|word| {
                    let end = from + word.iter().take_while(|it| it.is_alphanumeric()).count();
                    let is_it = searchable(&String::from_iter(&signs[from..end])) == self.word;
                    if !is_it {
                        from += word.len();
                    }
                    is_it.then_some(end)
                })?;
                cut_out(&signs, from, to)
            }
        };
        Some(format!("{before}{found}{after}"))
    }
}

/// Whether a word goes on in the next line, which it is divided from by a hyphen.
pub fn is_divided(line: &str, next: &str) -> bool {
    // "Natur- und Geisteswissenschaften" keeps its hyphen.
    let word = next.split(' ').next().unwrap_or_default();
    let is_other_word = matches!(word, "und" | "oder" | "bis") || word.starts_with("bzw");
    line.ends_with('-')
        && line.trim_end_matches('-').ends_with(char::is_alphabetic)
        && next.starts_with(char::is_lowercase)
        && !is_other_word
}

/// All in one line, and words that a line has divided are whole again. "Ohm'sch" is written as "Ohmsch".
fn in_one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for part in text.lines().map(one_line).filter(|part| !part.is_empty()) {
        if is_divided(&line, &part) {
            line.pop();
        } else if !line.is_empty() {
            line.push(' ');
        }
        line.extend(part.chars().filter(|sign| !matches!(sign, '\'' | '’')));
    }
    line
}

/// The pages that fit best. Those with more of the different words come first, then those with more hits.
pub fn find(pages: &[(u32, String)], searched: &str) -> Found {
    let mut wanted: Vec<Wanted> = Vec::new();
    // It is written like the text of the pages.
    for word in words(&in_one_line(searched)) {
        let word = Wanted::new(word);
        if wanted.len() < MAX_WORDS && wanted.iter().all(|known| known.stem != word.stem) {
            wanted.push(word);
        }
    }
    let mut hits = Vec::new();
    let mut is_found = vec![false; wanted.len()];
    for (page, text) in pages {
        let text = in_one_line(text);
        let small = searchable(&text);
        let counts: Vec<usize> = wanted.iter().map(|word| word.count(&small)).collect();
        let different = counts.iter().filter(|count| **count > 0).count();
        if different == 0 {
            continue;
        }
        for (is_found, count) in is_found.iter_mut().zip(&counts) {
            *is_found |= *count > 0;
        }
        let fit = (different, counts.iter().sum::<usize>());
        hits.push((fit, *page, text, counts));
    }
    let total = hits.len();
    // The order of the pages stays where two are equally good.
    hits.sort_by_key(|(fit, ..)| Reverse(*fit));
    let hits = hits.into_iter().take(MAX_PAGES);
    let hits = hits.map(|(fit, page, text, counts)| {
        let mut on_page: Vec<&Wanted> = (wanted.iter().zip(counts))
            .filter_map(|(word, count)| (count > 0).then_some(word))
            .collect();
        // The place of a number says less.
        on_page.sort_by_key(|word| word.is_short());
        let mut passages: Vec<String> = Vec::new();
        for word in on_page {
            let is_shown = |passage: &String| word.count(&searchable(passage)) > 0;
            if passages.len() == MAX_PASSAGES || passages.iter().any(is_shown) {
                continue;
            }
            passages.extend(word.passage(&text));
        }
        Hit {
            page,
            fit,
            passages,
        }
    });
    Found {
        hits: hits.collect(),
        total,
        nowhere: (wanted.iter().zip(is_found))
            .filter(|(_, is_found)| !is_found)
            .map(|(word, _)| word.word.clone())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(texts: &[&str]) -> Vec<(u32, String)> {
        (1..).zip(texts.iter().map(|&text| text.into())).collect()
    }

    #[test]
    fn makes_divided_words_whole_again() {
        for (text, line) in [
            ("Längen-\ngrade und\n\n Breiten", "Längengrade und Breiten"),
            (
                "Natur-\nund Geistes-\nwissenschaften",
                "Natur- und Geisteswissenschaften",
            ),
            ("Ost-\nWest", "Ost- West"),
            ("Aufgabe 1 -\nneu", "Aufgabe 1 - neu"),
            ("das Ohm’sche und Ohm'sche", "das Ohmsche und Ohmsche"),
            ("", ""),
        ] {
            assert_eq!(in_one_line(text), line, "{text}");
        }
    }

    #[test]
    fn finds_words_in_others_and_with_other_endings() {
        let pages = pages(&[
            "Inhalt",
            "Die Durchschnitts-\ngeschwindigkeit eines Autos.",
            "GESCHWINDIGKEITEN und Kräfte, Kräfte",
            "Eine Kraft",
        ]);
        let found = find(&pages, "Geschwindigkeiten Kräfte Radioaktivität");
        let order: Vec<u32> = found.hits.iter().map(|hit| hit.page).collect();
        assert_eq!((order, found.total), (vec![3, 2], 2));
        assert_eq!(found.nowhere, ["radioaktivität"]);
        assert_eq!((found.hits[0].fit, found.hits[1].fit), ((2, 3), (1, 1)));
        assert_eq!(
            found.hits[0].passages,
            ["GESCHWINDIGKEITEN und Kräfte, Kräfte"]
        );
        assert_eq!(
            found.hits[1].passages,
            ["Die Durchschnittsgeschwindigkeit eines Autos."]
        );
        assert_eq!(find(&pages, " … ").total, 0);

        let pages = [(1, "Das Ohm’sche Gesetz".into()), (2, "zwischen".into())];
        for words in ["Ohm'sches", "ohmsche", "Ohm’sche"] {
            let found = find(&pages, words);
            assert_eq!((found.total, found.hits[0].page), (1, 1), "{words}");
        }
    }

    #[test]
    fn a_number_has_to_stand_alone() {
        let far = format!("Seite 18 {}Jahrgangsstufe 8: Mechanik", "und ".repeat(50));
        let both = format!("Optik auf Seite 18 {}Jahrgangsstufe 8", "und ".repeat(50));
        let one = &find(&[(1, both)], "8 Optik").hits[0];
        let last = &one.passages[1];
        assert!(last.ends_with("Jahrgangsstufe 8"), "{last}");
        let pages = pages(&[
            "Seite 18",
            "Jahrgangsstufe 8",
            "Stand 2008, Optik in 8",
            &far,
        ]);
        let found = find(&pages, "8 Optik");
        let hits = found.hits.iter();
        let hits = hits.map(|hit| (hit.page, hit.passages[0].as_str()));
        assert_eq!(
            hits.collect::<Vec<_>>(),
            [
                (3, "Stand 2008, Optik in 8"),
                (2, "Jahrgangsstufe 8"),
                (4, "… und und und und und und Jahrgangsstufe 8: Mechanik")
            ]
        );
    }

    #[test]
    fn shows_only_the_best_pages_and_counts_all() {
        let text = format!("Kraft {} Druck {}", "a ".repeat(100), "b ".repeat(100));
        let mut texts = vec!["Kraft"; 9];
        texts.push(&text);
        let found = find(&pages(&texts), "Kraft Druck Kraft");
        assert_eq!((found.hits.len(), found.total), (MAX_PAGES, 10));
        assert_eq!((found.hits[0].page, found.hits[1].page), (10, 1));
        let passages = &found.hits[0].passages;
        assert_eq!(passages.len(), 2);
        assert!(passages[0].starts_with("Kraft a") && passages[1].contains("a Druck b"));
    }
}
