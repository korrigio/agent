//! ChatGPT's own marks for sources. After a web search it can write `cite` and the numbers of its sources between three
//! characters from the private area of Unicode into a text. They mean nothing to anybody else, and the sources themselves
//! come beside the text.

use serde_json::Value;

const BEGIN: char = '\u{E200}';
const END: char = '\u{E201}';
const NEXT: char = '\u{E202}';
const NAME: &str = "cite";
/// A longer one is not a mark. It limits what waits for its end.
const MAX_MARK: usize = 2_000;

enum Mark {
    /// So many bytes.
    Whole(usize),
    /// It can still become one.
    Begun,
    None,
}

/// What stands at the beginning of a text that begins with `BEGIN`.
fn mark(text: &str) -> Mark {
    let rest = &text[BEGIN.len_utf8()..];
    let Some(sources) = rest.strip_prefix(NAME) else {
        return if NAME.starts_with(rest) {
            Mark::Begun
        } else {
            Mark::None
        };
    };
    if !sources.is_empty() && !sources.starts_with(NEXT) {
        return Mark::None;
    }
    for (place, sign) in sources.char_indices() {
        if place > MAX_MARK || matches!(sign, BEGIN | '\n') {
            return Mark::None;
        }
        if sign == END {
            return Mark::Whole(text.len() - sources.len() + place + END.len_utf8());
        }
    }
    Mark::Begun
}

/// Takes the marks out of a text that arrives in pieces, with the spaces before them. Everything else stays as it is.
#[derive(Default)]
pub(super) struct Marks {
    /// Spaces, and after them what can still become a mark.
    waiting: String,
}

impl Marks {
    /// What is certain to be text now.
    pub(super) fn pass(&mut self, piece: &str) -> String {
        let all = std::mem::take(&mut self.waiting) + piece;
        let mut text = String::new();
        let mut rest = all.as_str();
        while let Some(place) = rest.find(BEGIN) {
            let (before, from) = rest.split_at(place);
            match mark(from) {
                Mark::Whole(length) => {
                    text.push_str(before);
                    text.truncate(text.trim_end_matches(' ').len());
                    rest = &from[length..];
                }
                Mark::Begun => break,
                Mark::None => {
                    text.push_str(before);
                    text.push(BEGIN);
                    rest = &from[BEGIN.len_utf8()..];
                }
            }
        }
        let (last, begun) = rest.split_at(rest.find(BEGIN).unwrap_or(rest.len()));
        text.push_str(last);
        let certain = text.trim_end_matches(' ').len();
        self.waiting = text.split_off(certain) + begun;
        text
    }

    /// The text has ended. A mark that is not finished goes as well.
    pub(super) fn end(&mut self) -> String {
        let mut rest = std::mem::take(&mut self.waiting);
        if let Some(place) = rest.find(BEGIN) {
            rest.truncate(place);
            rest.truncate(rest.trim_end_matches(' ').len());
        }
        rest
    }
}

/// A whole text without the marks. Nothing if it has none.
pub(crate) fn without_marks(text: &str) -> Option<String> {
    if !text.contains(BEGIN) {
        return None;
    }
    let mut marks = Marks::default();
    let clean = marks.pass(text) + &marks.end();
    (clean != text).then_some(clean)
}

/// The arguments of a call without the marks, which would go into a file, a plan or a note.
pub(super) fn arguments_without_marks(arguments: String) -> String {
    if !arguments.contains(BEGIN) && !arguments.to_ascii_lowercase().contains("\\ue200") {
        return arguments;
    }
    let Ok(mut value) = serde_json::from_str(&arguments) else {
        return arguments;
    };
    if clean(&mut value) {
        value.to_string()
    } else {
        arguments
    }
}

fn clean(value: &mut Value) -> bool {
    match value {
        Value::String(text) => match without_marks(text) {
            Some(clean) => {
                *text = clean;
                true
            }
            None => false,
        },
        Value::Array(values) => values.iter_mut().fold(false, |any, it| clean(it) | any),
        Value::Object(values) => values.values_mut().fold(false, |any, it| clean(it) | any),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "\u{E200}cite\u{E202}turn551167view0\u{E201}";
    const TWO: &str = "\u{E200}cite\u{E202}turn1view0\u{E202}turn2search3\u{E201}";

    fn in_pieces(pieces: &[&str]) -> String {
        let mut marks = Marks::default();
        let mut text = String::new();
        for piece in pieces {
            text += &marks.pass(piece);
            assert!(!text.contains(BEGIN) && !text.contains("cite"), "{text}");
        }
        text + &marks.end()
    }

    #[test]
    fn marks_go_wherever_they_are_cut() {
        let text = format!("Größe  {ONE}. Dann {TWO} {ONE}\n\n  Ende {ONE}");
        let clean = "Größe. Dann\n\n  Ende";
        assert_eq!(without_marks(&text).unwrap(), clean);
        for (first, _) in text.char_indices() {
            for (second, _) in text.char_indices().filter(|(second, _)| *second >= first) {
                let pieces = [&text[..first], &text[first..second], &text[second..]];
                assert_eq!(in_pieces(&pieces), clean, "{first} {second}");
            }
        }
    }

    #[test]
    fn a_mark_without_an_end_takes_nothing_else_along() {
        let begun = "\u{E200}cite\u{E202}a";
        let text = format!("Eins {begun} zwei {ONE} drei");
        assert_eq!(
            without_marks(&text).unwrap(),
            format!("Eins {begun} zwei drei")
        );
    }

    #[test]
    fn an_unfinished_mark_at_the_end_goes() {
        for (end, _) in ONE.char_indices().skip(1) {
            let text = format!("Das gilt. {}", &ONE[..end]);
            assert_eq!(in_pieces(&[&text]), "Das gilt.");
        }
    }

    #[test]
    fn other_text_stays_as_it_is() {
        let long = format!("\u{E200}cite\u{E202}{}\u{E201}", "a".repeat(MAX_MARK + 1));
        for text in [
            "  a  b \n c  ",
            "\u{E200}x \u{E201} \u{E202}",
            "\u{E200}citex\u{E201}",
            "\u{E200}cite\u{E202}a\nb\u{E201}",
            "\u{F0B7} cite turn1view0",
            &long,
        ] {
            assert_eq!(without_marks(text), None);
            let mut marks = Marks::default();
            let signs = text.chars().map(|sign| marks.pass(&sign.to_string()));
            let passed: String = signs.collect();
            assert_eq!(passed + &marks.end(), text);
        }
    }

    #[test]
    fn arguments_change_only_with_a_mark() {
        let same = "{ \"b\": 1,  \"a\": \"\\ue200x\" }";
        assert_eq!(arguments_without_marks(same.into()), same);
        let raw = format!(r#"{{"a":["Text {ONE}."],"n":2}}"#);
        assert_eq!(arguments_without_marks(raw), r#"{"a":["Text."],"n":2}"#);
        let escaped = r#"{"a":"Text \uE200cite\ue202turn1view0\ue201."}"#;
        assert_eq!(arguments_without_marks(escaped.into()), r#"{"a":"Text."}"#);
    }
}
