//! Lists and searches one folder. Only names are read, never the files.

use std::collections::VecDeque;
use std::path::Path;

use serde::Serialize;
use specta::Type;
use unicode_normalization::UnicodeNormalization;

use super::names;

#[derive(Debug, Default, Serialize, Type)]
pub struct Found {
    pub files: Vec<ListedFile>,
    /// There are more files than were looked at.
    pub truncated: bool,
    /// Something in the folder could not be opened.
    pub unreadable: bool,
    /// Folders of the class that cannot be reached, for example because the drive is not connected.
    pub missing: Vec<String>,
}

#[derive(Debug, PartialEq, Serialize, Type)]
pub struct ListedFile {
    /// The folder that contains it, with "/" between the parts. In a class it begins with the name of the linked folder.
    pub folder: String,
    pub name: String,
    /// The document whose history belongs to the file, if the app has changed it.
    pub document: Option<u32>,
}

impl ListedFile {
    pub fn new(path: &str, document: Option<u32>) -> Self {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        Self {
            folder: folder.into(),
            name: name.into(),
            document,
        }
    }

    /// The same file as seen from the class, in which its folder has this name.
    pub fn below(mut self, name: &str) -> Self {
        self.folder = match self.folder.as_str() {
            "" => name.into(),
            folder => format!("{name}/{folder}"),
        };
        self
    }

    pub fn has_same_path(&self, other: &Self) -> bool {
        self.folder == other.folder && self.name == other.name
    }
}

/// Files whose path below this folder contains all words, no matter how it is written.
pub fn search(root: &Path, words: &str, max_entries: usize) -> Option<Found> {
    // macOS often stores "ü" as "u" and two dots.
    let plain = |text: &str| text.nfc().collect::<String>().to_lowercase();
    let words = plain(words);
    let mut found = list(root, max_entries)?;
    found.files.retain(|file| {
        let path = plain(&format!("{}/{}", file.folder, file.name));
        words.split_whitespace().all(|word| path.contains(word))
    });
    Some(found)
}

/// Lists level by level, so that a list that is cut off has the upper folders. Links are left out, because
/// they can lead out of the folder. Returns nothing if the folder itself cannot be read.
pub fn list(root: &Path, max_entries: usize) -> Option<Found> {
    let mut found = Found::default();
    // Paths, not opened folders: the system allows only a few hundred to be open at once.
    let mut waiting = VecDeque::from([(String::new(), root.to_path_buf())]);
    let mut seen = 0;
    while let Some((parent, path)) = waiting.pop_front() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            if path == root {
                return None;
            }
            found.unreadable = true;
            continue;
        };
        for entry in entries {
            if seen == max_entries {
                found.truncated = true;
                return Some(found);
            }
            seen += 1;
            let Ok((entry, kind)) = entry.and_then(|entry| {
                let kind = entry.file_type()?;
                Ok((entry, kind))
            }) else {
                found.unreadable = true;
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                // Such a name could not be found again from its text.
                found.unreadable = true;
                continue;
            };
            if names::is_hidden(&name) {
                continue;
            }
            if kind.is_file() {
                found.files.push(ListedFile {
                    folder: parent.clone(),
                    name,
                    document: None,
                });
            } else if kind.is_dir() {
                let subfolder = match parent.as_str() {
                    "" => name,
                    parent => format!("{parent}/{name}"),
                };
                waiting.push_back((subfolder, entry.path()));
            }
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Paths of the listed files, sorted.
    fn paths(folder: &Found) -> Vec<String> {
        let mut paths: Vec<_> = folder
            .files
            .iter()
            .map(|file| format!("{}|{}", file.folder, file.name))
            .collect();
        paths.sort();
        paths
    }

    fn example() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("Globus/Material")).unwrap();
        for file in [
            "Plan.docx",
            "Globus/Längengrade.pptx",
            "Globus/Material/Karte.pdf",
        ] {
            fs::write(root.path().join(file), "").unwrap();
        }
        root
    }

    const EXAMPLE: [&str; 3] = [
        "Globus/Material|Karte.pdf",
        "Globus|Längengrade.pptx",
        "|Plan.docx",
    ];

    #[test]
    fn lists_files_of_all_subfolders() {
        let root = example();
        let folder = list(root.path(), 100).unwrap();
        assert_eq!(paths(&folder), EXAMPLE);
        assert!(!folder.truncated && !folder.unreadable);
    }

    #[test]
    fn leaves_out_hidden_and_lock_files() {
        let root = example();
        for file in [".DS_Store", "~$Plan.docx", ".~lock.Plan.docx#"] {
            fs::write(root.path().join(file), "").unwrap();
        }
        assert_eq!(paths(&list(root.path(), 100).unwrap()), EXAMPLE);
    }

    #[test]
    fn stops_at_the_limit() {
        let root = example();
        let complete = list(root.path(), 5).unwrap();
        assert_eq!((complete.files.len(), complete.truncated), (3, false));
        let cut = list(root.path(), 4).unwrap();
        assert_eq!((cut.files.len(), cut.truncated), (2, true));
    }

    #[test]
    fn keeps_the_upper_folders_when_it_stops() {
        let root = tempfile::tempdir().unwrap();
        for folder in ["a", "b"] {
            fs::create_dir_all(root.path().join(folder).join("deep")).unwrap();
            fs::write(root.path().join(folder).join("deep/file"), "").unwrap();
            fs::write(root.path().join(folder).join("file"), "").unwrap();
        }
        // Two folders, then a file and a folder in each of them.
        let cut = list(root.path(), 6).unwrap();
        assert_eq!(paths(&cut), ["a|file", "b|file"]);
        assert!(cut.truncated);
    }

    #[test]
    fn lists_more_subfolders_than_the_system_lets_a_program_open() {
        let root = tempfile::tempdir().unwrap();
        for number in 0..2000 {
            let folder = root.path().join(number.to_string());
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("file"), "").unwrap();
        }
        let folder = list(root.path(), 5000).unwrap();
        assert_eq!((folder.files.len(), folder.unreadable), (2000, false));
    }

    #[test]
    fn refuses_a_folder_that_cannot_be_read() {
        let missing = example().path().join("missing");
        assert!(list(&missing, 100).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_links() {
        let (root, outside) = (example(), example());
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("Plan.docx"), root.path().join("a.docx"))
            .unwrap();
        assert_eq!(paths(&list(root.path(), 100).unwrap()), EXAMPLE);
    }

    #[cfg(unix)]
    #[test]
    fn reports_a_subfolder_that_cannot_be_read() {
        use std::os::unix::fs::PermissionsExt;
        let root = example();
        let closed = root.path().join("closed");
        fs::create_dir(&closed).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        let folder = list(root.path(), 100).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(paths(&folder), EXAMPLE);
        assert!(folder.unreadable && !folder.truncated);
    }

    #[test]
    fn finds_files_that_contain_all_words() {
        let root = example();
        // The same name as macOS can store it, with "u" and two dots.
        fs::write(root.path().join("Globus/U\u{308}bung.docx"), "").unwrap();
        for hidden in [".Karte.pdf", "~$Karte.docx"] {
            fs::write(root.path().join(hidden), "").unwrap();
        }
        let find = |words| paths(&search(root.path(), words, 100).unwrap());
        assert_eq!(find("karte"), ["Globus/Material|Karte.pdf"]);
        assert_eq!(find("globus PDF"), ["Globus/Material|Karte.pdf"]);
        assert_eq!(find("übung"), ["Globus|U\u{308}bung.docx"]);
        assert!(find("karte plan").is_empty());
        assert!(search(root.path(), "karte", 2).unwrap().truncated);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reports_a_name_that_is_not_text() {
        use std::os::unix::ffi::OsStrExt;
        let root = example();
        let name = std::ffi::OsStr::from_bytes(b"\xff.docx");
        fs::write(root.path().join(name), "").unwrap();
        let found = list(root.path(), 100).unwrap();
        assert_eq!(paths(&found), EXAMPLE);
        assert!(found.unreadable);
    }
}
