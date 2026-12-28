//! Names of files. Those that come from the agent or its workspace are any text and are checked here.

use unicode_normalization::UnicodeNormalization;

/// Longest name that every usual file system accepts, in bytes.
const MAX_NAME: usize = 255;

/// Longer is no ending.
const MAX_ENDING: usize = 10;

/// Stays free for a number that is put behind a name, for example " (2)".
const ROOM_FOR_NUMBER: usize = 10;

/// How the paths of files begin that the teacher has added to a chat. No linked folder gets this name.
pub const ADDED: &str = "Angehängt";

/// Names beginning with a dot, which includes the lock files of LibreOffice and the app's own helper files,
/// and the lock files of Office.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$")
}

/// The parts of a path like `Globus/Plan.docx`, or nothing if it is not a plain path to a visible file.
pub fn parts(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<_> = path.split('/').collect();
    let is_visible = |part: &&str| {
        !part.is_empty()
            && !is_hidden(part)
            && !part.contains('\0')
            // On Windows these would be a second separator, a drive or a hidden stream of a file.
            && !(cfg!(windows) && part.contains(['\\', ':']))
    };
    parts.iter().all(is_visible).then_some(parts)
}

/// How names are compared: capital letters make no difference, as on Windows and macOS, and neither does the way in which an
/// accent is stored. macOS often stores "ü" as "u" and two dots.
pub fn comparable(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// Whether Windows, macOS and Linux all accept the name, because folders are shared between them.
pub fn is_portable(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_uppercase();
    let numbered = |device| {
        stem.strip_prefix(device).is_some_and(|number| {
            let mut number = number.chars();
            matches!(number.next(), Some('0'..='9' | '¹' | '²' | '³')) && number.next().is_none()
        })
    };
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT");
    name.len() <= MAX_NAME
        && !device
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.contains(char::is_control)
}

/// A name that works everywhere and is not hidden, as close as possible to this one.
pub fn portable(name: &str) -> String {
    let allowed = |sign: char| match sign {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        sign if sign.is_control() => ' ',
        sign => sign,
    };
    let name: String = name.nfc().map(allowed).collect();
    let hides = |sign: char| sign.is_whitespace() || matches!(sign, '.' | '~' | '$');
    let name = name.trim_start_matches(hides);
    let is_no_end = |sign: char| sign.is_whitespace() || sign == '.';
    let name = name.trim_end_matches(is_no_end);
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if ending.len() <= MAX_ENDING => (stem, format!(".{ending}")),
        _ => (name, String::new()),
    };
    let mut end = stem.len().min(MAX_NAME - ending.len() - ROOM_FOR_NUMBER);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    let name = match stem[..end].trim_end_matches(is_no_end) {
        "" => format!("Datei{ending}"),
        stem => format!("{stem}{ending}"),
    };
    match is_portable(&name) {
        true => name,
        // The name of a device, for example "con.txt".
        false => format!("Datei {name}"),
    }
}

/// This name, and then the same one with a number: "Plan.docx", "Plan (2).docx" and so on.
pub fn numbered(name: &str) -> impl Iterator<Item = String> {
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) => (stem, format!(".{ending}")),
        None => (name, String::new()),
    };
    std::iter::once(name.into())
        .chain((2..).map(move |number| format!("{stem} ({number}){ending}")))
}

/// The lock files with which Office and LibreOffice mark an open document. Word leaves out the first one or
/// two characters of longer names.
pub fn locks(name: &str) -> Vec<String> {
    let mut shorter = name.chars();
    let mut locks = vec![format!(".~lock.{name}#"), format!("~${name}")];
    for _ in 0..2 {
        shorter.next();
        locks.push(format!("~${}", shorter.as_str()));
    }
    locks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_plain_paths() {
        for path in ["Plan.docx", "Globus/1.8 Übung/a b.pptx", "a..b", "~a"] {
            assert!(parts(path).is_some(), "{path}");
        }
        let outside = [
            "",
            "/",
            "/etc/passwd",
            "a//b",
            "a/",
            ".",
            "..",
            "../a",
            "a/../b",
        ];
        let hidden = [
            ".git/config",
            "a/.b",
            "~$Plan.docx",
            ".~lock.Plan.docx#",
            "a\0b",
        ];
        for path in outside.iter().chain(&hidden) {
            assert!(parts(path).is_none(), "{path:?}");
        }
        for path in ["C:\\a", "C:a", "a\\..\\b", "Plan.docx:hidden"] {
            assert_eq!(parts(path).is_none(), cfg!(windows), "{path}");
        }
    }

    #[test]
    fn creates_only_names_that_work_everywhere() {
        let long = "ä".repeat(127);
        for name in [
            "Längengrade (neu), 1.8.docx",
            "Console.docx",
            "COM10",
            "Com.txt",
            &long,
        ] {
            assert!(is_portable(name), "{name}");
        }
        let long = "ä".repeat(128);
        let signs = [
            "a:b", "a\\b", "a?", "a*", "a\"", "<a", "a>", "a|b", "a\nb", "a\u{7f}",
        ];
        let names = [
            "a.",
            "a ",
            "con",
            "NUL.txt",
            "Com1.docx",
            "lpt9",
            "aux .txt",
            "COM²",
            &long,
        ];
        for name in signs.iter().chain(&names) {
            assert!(!is_portable(name), "{name:?}");
        }
    }

    #[test]
    fn makes_names_that_work_everywhere() {
        for (name, expected) in [
            ("Längengrade (neu), 1.8.docx", "Längengrade (neu), 1.8.docx"),
            ("Bildschirmfoto 12:30.png", "Bildschirmfoto 12-30.png"),
            ("a\nb.txt", "a b.txt"),
            (".versteckt.pdf", "versteckt.pdf"),
            ("~$Plan.docx", "Plan.docx"),
            ("Tafel. ", "Tafel"),
            ("con.txt", "Datei con.txt"),
            ("U\u{308}bung.docx", "Übung.docx"),
            ("...", "Datei"),
            ("", "Datei"),
        ] {
            assert_eq!(portable(name), expected, "{name:?}");
        }
        let long = portable(&format!("{}.docx", "ä".repeat(200)));
        assert!(is_portable(&long) && long.ends_with("ä.docx") && long.len() > 200);
        // Cut right behind a dot.
        let cut = format!("{}.abcdefghijk", "a".repeat(244));
        assert_eq!(portable(&cut), "a".repeat(244));
        for name in ["a:b", "NUL", "a?.docx", ".a", "COM1.docx", "a\0b", &cut] {
            let name = portable(name);
            assert!(is_portable(&name) && parts(&name).is_some(), "{name:?}");
        }
    }

    #[test]
    fn knows_the_lock_files_of_office() {
        let locks = locks("Übungsblatt.docx");
        for lock in [
            ".~lock.Übungsblatt.docx#",
            "~$Übungsblatt.docx",
            "~$bungsblatt.docx",
            "~$ungsblatt.docx",
        ] {
            assert!(locks.iter().any(|known| known == lock), "{lock}");
        }
    }
}
