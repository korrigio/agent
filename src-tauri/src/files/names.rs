//! Names of files. Those that come from the agent or its workspace are any text and are checked here.

use unicode_normalization::UnicodeNormalization;

/// Longest name that every usual file system accepts, in bytes.
const MAX_NAME: usize = 255;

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
