//! The folder the teacher chooses, and the list of its files. The window only gets names: it can neither
//! choose a path itself nor learn where the folder is.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::Path;

use serde::Serialize;
use specta::Type;
use tauri_plugin_dialog::DialogExt;

/// Files and folders looked at before the list is cut off, for example when somebody chooses a whole drive.
const MAX_ENTRIES: usize = 5000;

#[derive(Debug, Serialize, Type)]
pub struct Folder {
    name: String,
    files: Vec<ListedFile>,
    /// There are more files than the list can show.
    truncated: bool,
    /// Something in the folder could not be opened.
    unreadable: bool,
}

#[derive(Debug, PartialEq, Serialize, Type)]
pub struct ListedFile {
    /// The subfolder with "/" between its parts, empty for files directly in the folder.
    folder: String,
    name: String,
}

#[derive(Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FolderError {
    Unreadable,
    Interrupted,
}

/// Lets the teacher choose a folder. Returns nothing when they cancel.
#[tauri::command]
pub async fn choose_folder(window: tauri::Window) -> Result<Option<Folder>, FolderError> {
    let choose_and_list = move || {
        let chosen = window
            .dialog()
            .file()
            .set_title("Ordner auswählen")
            .set_parent(&window)
            .blocking_pick_folder();
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let path = chosen.into_path().map_err(|_| FolderError::Unreadable)?;
        list(&path, MAX_ENTRIES).map(Some)
    };
    tauri::async_runtime::spawn_blocking(choose_and_list)
        .await
        .map_err(|_| FolderError::Interrupted)?
}

/// Lists level by level, so that a list that is cut off has the upper folders. Links are left out, because
/// they can lead out of the folder.
fn list(root: &Path, max_entries: usize) -> Result<Folder, FolderError> {
    let mut folder = Folder {
        name: root
            .file_name()
            .unwrap_or(root.as_os_str())
            .display()
            .to_string(),
        files: Vec::new(),
        truncated: false,
        unreadable: false,
    };
    // Paths, not opened folders: the system allows only a few hundred to be open at once.
    let mut waiting = VecDeque::from([(String::new(), root.to_path_buf())]);
    let mut seen = 0;
    while let Some((parent, path)) = waiting.pop_front() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            if path == root {
                return Err(FolderError::Unreadable);
            }
            folder.unreadable = true;
            continue;
        };
        for entry in entries {
            if seen == max_entries {
                folder.truncated = true;
                return Ok(folder);
            }
            seen += 1;
            let Ok((entry, kind)) = entry.and_then(|entry| {
                let kind = entry.file_type()?;
                Ok((entry, kind))
            }) else {
                folder.unreadable = true;
                continue;
            };
            if is_hidden(&entry.file_name()) {
                continue;
            }
            let name = entry.file_name().display().to_string();
            if kind.is_file() {
                folder.files.push(ListedFile {
                    folder: parent.clone(),
                    name,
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
    Ok(folder)
}

/// Names beginning with a dot, which includes the lock files of LibreOffice, and the lock files of Office.
fn is_hidden(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    name.starts_with(b".") || name.starts_with(b"~$")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Paths of the listed files, sorted.
    fn paths(folder: &Folder) -> Vec<String> {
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
        assert_eq!(
            folder.name,
            root.path().file_name().unwrap().to_str().unwrap()
        );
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
        let folder = list(root.path(), MAX_ENTRIES).unwrap();
        assert_eq!((folder.files.len(), folder.unreadable), (2000, false));
    }

    #[test]
    fn refuses_a_folder_that_cannot_be_read() {
        let missing = example().path().join("missing");
        assert_eq!(list(&missing, 100).err(), Some(FolderError::Unreadable));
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
}
