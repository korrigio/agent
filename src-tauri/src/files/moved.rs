//! A folder that is somewhere else now: on another computer, perhaps with another system, or because the teacher has moved
//! it. The teacher chooses it once, and the histories of its files go on. Only the app's own notes about paths change,
//! never a file.
//!
//! Paths of another system are only text here. This one could neither take them apart nor compare them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::Serialize;
use specta::Type;

use super::classes::{Class, is_there, readable, shown};
use super::history::{Transition, from_json, text, to_json};
use super::{Files, MAX_SEARCHED, Problem, disk, listing, names};

/// A folder of a class that is not where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MissingFolder {
    pub class: u32,
    pub class_name: String,
    pub name: String,
    /// Where it was.
    pub location: String,
}

/// Looks at the drives, which can take long when one of them is gone. So nobody should wait for the file service meanwhile.
pub fn find_missing(classes: &[Class]) -> Vec<MissingFolder> {
    let folders = |class: &Class| {
        let gone = class
            .folders
            .iter()
            .filter(|folder| !is_there(&folder.path));
        let missing = gone.map(|folder| MissingFolder {
            class: class.id,
            class_name: class.name.clone(),
            name: folder.name.clone(),
            location: shown(&folder.path),
        });
        missing.collect::<Vec<_>>()
    };
    classes.iter().flat_map(folders).collect()
}

/// With what the system that a path comes from separates its parts.
fn separator(path: &str) -> char {
    let is_drive = |path: &str| path.as_bytes().get(1) == Some(&b':');
    match path.starts_with('\\') || is_drive(path) {
        true => '\\',
        false => '/',
    }
}

/// Whether this is the whole path of a file or folder of any system that leads nowhere else than it says.
pub fn is_plain(path: &str) -> bool {
    let is_name =
        |part: &str| !part.is_empty() && part != "." && part != ".." && !part.contains('\0');
    let below = |rest: &str, sign: char| rest.is_empty() || rest.split(sign).all(is_name);
    match separator(path) {
        '/' => path.strip_prefix('/').is_some_and(|rest| below(rest, '/')),
        _ => {
            let rest = path.strip_prefix(r"\\?\").or(path.strip_prefix(r"\\"));
            let rest = rest.unwrap_or(path).trim_end_matches('\\');
            let letter = rest.bytes().next().filter(u8::is_ascii_alphabetic);
            let is_drive = |(at, part): (usize, &str)| {
                at == 0 && part.len() == 2 && letter.is_some() && path.contains(r":\")
            };
            let mut parts = rest.split('\\').enumerate();
            // Windows takes "/" for a separator too, and what follows ":" is a hidden stream of a file.
            !rest.is_empty()
                && !rest.contains('/')
                && below(rest, '\\')
                && parts.all(|part| !part.1.contains(':') || is_drive(part))
        }
    }
}

/// Everything that lay in one folder and lies in another one now.
struct Moved {
    old: String,
    new: PathBuf,
    /// The files and folders in the new place as this disk spells them, by how names are compared. Nothing where two of them
    /// differ only in that.
    there: HashMap<String, Option<String>>,
}

impl Moved {
    fn new(old: &Path, new: PathBuf) -> Result<Self, Problem> {
        let mut there: HashMap<String, Option<String>> = HashMap::new();
        let found = listing::list(&new, MAX_SEARCHED).unwrap_or_default();
        for file in &found.files {
            let path = file.path();
            let path = path.trim_start_matches('/');
            let ends = path.match_indices('/').map(|(end, _)| end);
            for end in ends.chain([path.len()]) {
                let path = &path[..end];
                let known = there.entry(names::comparable(path));
                let known = known.or_insert_with(|| Some(path.into()));
                if known.as_deref() != Some(path) {
                    *known = None;
                }
            }
        }
        Ok(Self {
            old: text(old)?.into(),
            new,
            there,
        })
    }

    /// Where something is now that was at this path. Nothing if it was elsewhere, or if this system cannot have such a name.
    fn place(&self, path: &str) -> Option<PathBuf> {
        if path == self.old {
            return Some(self.new.clone());
        }
        let sign = separator(&self.old);
        // Only the root of a drive ends with it.
        let below = path.strip_prefix(self.old.trim_end_matches(sign))?;
        let below = below.strip_prefix(sign)?;
        let below = below.split(sign).collect::<Vec<_>>().join("/");
        let join = |below: &str| {
            let mut place = self.new.clone();
            place.extend(names::parts(below)?);
            Some(place)
        };
        let same = join(&below)?;
        if disk::has_name(&same).unwrap_or(false) {
            return Some(same);
        }
        // macOS often stores "ü" as "u" and two dots. When the file is gone, its folder can still be there.
        let ends = below.rmatch_indices('/').map(|(end, _)| end);
        let spelled = [below.len()].into_iter().chain(ends).find_map(|end| {
            let known = self.there.get(&names::comparable(&below[..end]))?;
            Some(format!("{}{}", known.as_ref()?, &below[end..]))
        });
        spelled.map_or(Some(same), |spelled| join(&spelled))
    }

    fn change(&self, path: &mut PathBuf) {
        if let Some(place) = path.to_str().and_then(|path| self.place(path)) {
            *path = place;
        }
    }

    fn change_plan(&self, plan: &mut [Transition]) {
        for one in plan {
            let places = [&mut one.from, &mut one.to, &mut one.same].into_iter();
            for place in places.flatten() {
                self.change(&mut place.path);
            }
            for folder in one.made_folders.iter_mut().chain(&mut one.left_folders) {
                self.change(folder);
            }
        }
    }

    /// The class afterwards. Refused if one of its folders would lie inside another one.
    fn class(&self, mut class: Class) -> Result<Class, Problem> {
        let before = class.folders.clone();
        for folder in &mut class.folders {
            self.change(&mut folder.path);
        }
        let mut overlapping = Vec::new();
        for (at, (now, before)) in class.folders.iter().zip(&before).enumerate() {
            let others = class.folders.iter().enumerate();
            let others = others.filter(|(other, _)| now != before && *other != at);
            let overlaps = others.filter(|(_, other)| {
                now.path.starts_with(&other.path) || other.path.starts_with(&now.path)
            });
            overlapping.extend(overlaps.map(|(_, other)| other.name.clone()));
        }
        match overlapping.is_empty() {
            true => Ok(class),
            false => Err(Problem::FolderOverlaps(overlapping)),
        }
    }
}

impl Files {
    /// The teacher says where a folder of the class is now. What lay in it before, for any class, counts as moved with it. A
    /// folder that is there again meanwhile stays as it is.
    pub fn find_folder(&mut self, class: u32, name: &str, chosen: &Path) -> Result<(), Problem> {
        let folders = self.class(class)?.folders;
        let folder = folders.into_iter().find(|folder| folder.name == name);
        let folder = folder.ok_or(Problem::Unknown)?;
        if is_there(&folder.path) {
            return Ok(());
        }
        let moved = Moved::new(&folder.path, readable(chosen)?)?;
        let classes = self.classes()?.into_iter();
        let classes = classes.map(|class| moved.class(class));
        let classes = classes.collect::<Result<Vec<_>, _>>()?;

        let documents = self.history.documents()?.into_iter();
        let place = |path: &Path| path.to_str().and_then(|path| moved.place(path));
        let documents = documents.filter_map(|document| Some((place(&document.path)?, document)));
        let documents: Vec<_> = documents.collect();
        let known = documents.iter().filter(|(_, it)| it.version.is_some());
        let known: Vec<_> = known.map(|(place, _)| place).collect();
        // In the wrong folder two histories would be mixed, and nobody could separate them again.
        if !known.is_empty() && !known.iter().any(|place| place.is_file()) {
            return Err(Problem::OtherFolder(vec![name.into()]));
        }

        disk::point();
        let change = self.history.database.transaction()?;
        for class in &classes {
            for folder in &class.folders {
                let query = "UPDATE folders SET path = ? WHERE class = ? AND name = ?";
                change.execute(query, params![text(&folder.path)?, class.id, folder.name])?;
            }
        }
        for (place, document) in &documents {
            // Its time can be the same by chance, so each file is read once.
            let query = "UPDATE documents SET path = ?, size = NULL, modified = NULL WHERE id = ?";
            change.execute(query, params![text(place)?, document.id])?;
        }
        let answers = (change.prepare("SELECT id, folders, plan FROM answers")?)
            .query_map([], |row| {
                Ok((row.get(0)?, from_json(row, 1)?, from_json(row, 2)?))
            })?
            .collect::<Result<Vec<(u32, Vec<PathBuf>, Vec<Transition>)>, _>>()?;
        for (id, mut folders, mut plan) in answers {
            folders.iter_mut().for_each(|folder| moved.change(folder));
            moved.change_plan(&mut plan);
            let query = "UPDATE answers SET folders = ?, plan = ? WHERE id = ?";
            change.execute(query, params![to_json(&folders), to_json(&plan), id])?;
        }
        Ok(change.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_paths_of_all_systems() {
        for path in [
            "/",
            "/home/ada/8b/Übung 1.docx",
            r"/home/ada/a\b",
            r"C:\Schule\8b",
            r"\\?\C:\Schule\8b\Plan.docx",
            r"\\?\C:\",
            r"\\?\UNC\server\schule\8b",
            r"\\server\schule\8b",
        ] {
            assert!(is_plain(path), "{path}");
        }
        for path in [
            "",
            "8b/Plan.docx",
            "../8b",
            "/home/../etc",
            "/home/./ada",
            "/home//ada",
            "/home/ada/",
            "/a\0b",
            r"C:\Schule\..\Windows",
            r"\\?\C:\Schule\.\8b",
            r"C:\Schule/../Windows",
            r"\\?\",
            r"C:Schule",
            "C:",
            r"1:\Schule",
            r"C:\Schule\a:b",
        ] {
            assert!(!is_plain(path), "{path:?}");
        }
    }

    fn moved(old: &str, new: &Path) -> Moved {
        Moved::new(Path::new(old), new.into()).unwrap()
    }

    #[test]
    fn finds_what_lay_in_a_folder_of_any_system() {
        let folder = tempfile::tempdir().unwrap();
        let new = folder.path().canonicalize().unwrap();
        for (old, file, other) in [
            (
                r"\\?\C:\Schule\8b",
                r"\\?\C:\Schule\8b\Globus\1.docx",
                r"\\?\C:\Schule\8bc\1.docx",
            ),
            (r"\\?\D:\", r"\\?\D:\Globus\1.docx", r"\\?\C:\Globus\1.docx"),
            (
                "/Users/ada/8b",
                "/Users/ada/8b/Globus/1.docx",
                "/Users/ada/8bc/1.docx",
            ),
        ] {
            let moved = moved(old, &new);
            assert_eq!(moved.place(old).as_ref(), Some(&new));
            let place = moved.place(file).unwrap();
            assert_eq!(place, new.join("Globus").join("1.docx"), "{file}");
            assert_eq!(moved.place(other), None);
        }
        // Nothing leads out of the new folder.
        let moved = moved("/a", &new);
        for path in ["/a/../b", "/a//b", "/a/.versteckt", "/a/"] {
            assert_eq!(moved.place(path), None, "{path}");
        }
        assert_eq!(moved.place(r"/a/c:\b").is_some(), !cfg!(windows));
    }

    #[test]
    fn finds_names_that_this_disk_spells_in_another_way() {
        let folder = tempfile::tempdir().unwrap();
        let new = folder.path().canonicalize().unwrap();
        std::fs::create_dir(new.join("Übungen")).unwrap();
        std::fs::write(new.join("Übungen/Längengrade.docx"), "").unwrap();
        let moved = moved("/a", &new);
        let there = new.join("Übungen").join("Längengrade.docx");
        for path in [
            "/a/U\u{308}bungen/La\u{308}ngengrade.docx",
            "/a/übungen/längengrade.docx",
        ] {
            assert_eq!(moved.place(path).as_ref(), Some(&there), "{path}");
        }
        assert_eq!(moved.place("/a/U\u{308}bungen"), Some(new.join("Übungen")));
        let gone = new.join("Übungen").join("Weg.docx");
        assert_eq!(moved.place("/a/U\u{308}bungen/Weg.docx"), Some(gone));
        assert_eq!(
            moved.place("/a/Neu/Weg.docx"),
            Some(new.join("Neu").join("Weg.docx"))
        );
    }
}
