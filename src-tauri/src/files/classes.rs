//! The classes of the teacher and the folders that belong to them. Every path that the agent and the window use begins
//! with the name of one of these folders, also when there is only one: a second folder never changes the paths of a chat
//! that is going on, and two files are never called the same.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, Serializer};
use specta::Type;
use unicode_normalization::UnicodeNormalization;

use super::history::{History, Transition, path, stored_as_text, text};
use super::{Files, Problem, names};
use crate::one_line;

/// Longer is no name for a class.
const MAX_NAME: usize = 100;

/// What tells the classes apart at a glance. How each one looks is in `src/style.css`. Classes get them in this order.
/// Teal comes late, because in the window it also means what is open and what the teacher can do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[cfg_attr(test, derive(Default))]
#[serde(rename_all = "camelCase")]
pub enum Colour {
    #[cfg_attr(test, default)]
    Blue,
    Orange,
    Pink,
    Green,
    Violet,
    Yellow,
    Sky,
    Red,
    Brown,
    Teal,
    Lime,
    Grey,
}

impl Colour {
    const ALL: [Self; 12] = [
        Self::Blue,
        Self::Orange,
        Self::Pink,
        Self::Green,
        Self::Violet,
        Self::Yellow,
        Self::Sky,
        Self::Red,
        Self::Brown,
        Self::Teal,
        Self::Lime,
        Self::Grey,
    ];

    /// The first one that the fewest classes have, so two have the same only when there are more classes than colours.
    fn next(taken: &[Self]) -> Self {
        let uses = |colour: &Self| taken.iter().filter(|one| *one == colour).count();
        let next = Self::ALL.into_iter().min_by_key(uses);
        next.expect("there are colours")
    }
}

stored_as_text!(Colour);

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct Class {
    pub id: u32,
    pub name: String,
    pub colour: Colour,
    /// At least one. None of them lies inside another one.
    pub folders: Vec<LinkedFolder>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct LinkedFolder {
    /// The first part of all paths in it. It stays as it was when the folder was linked.
    pub name: String,
    /// Where it is, with all links resolved. The teacher sees it, the agent does not.
    #[serde(rename = "location", serialize_with = "as_the_teacher_knows_it")]
    #[specta(type = String)]
    pub path: PathBuf,
}

fn as_the_teacher_knows_it<S: Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&shown(path))
}

/// The place of a folder as the teacher knows it. It can come from another system.
pub(super) fn shown(path: &Path) -> String {
    let path = path.display().to_string();
    match (path.strip_prefix(r"\\?\UNC\"), path.strip_prefix(r"\\?\")) {
        (Some(on_server), _) => format!(r"\\{on_server}"),
        (_, Some(on_drive)) => on_drive.into(),
        _ => path,
    }
}

/// Whether a folder is still where it was linked. The drive can be unplugged, or a link can lead elsewhere now.
pub fn is_there(folder: &Path) -> bool {
    folder.is_dir() && fs::canonicalize(folder).is_ok_and(|now| now == folder)
}

impl LinkedFolder {
    /// Where it is, as the teacher knows it.
    pub fn location(&self) -> String {
        shown(&self.path)
    }

    pub fn check(&self) -> Result<(), Problem> {
        match is_there(&self.path) {
            true => Ok(()),
            false => Err(Problem::FolderUnreadable(vec![self.name.clone()])),
        }
    }
}

impl Class {
    pub fn folder_of(&self, path: &Path) -> Option<&LinkedFolder> {
        let mut folders = self.folders.iter();
        folders.find(|folder| path.starts_with(&folder.path))
    }

    /// The path as the agent and the window use it, with "/" between its parts, if it is in a folder of the class.
    pub fn relative(&self, path: &Path) -> Option<String> {
        let folder = self.folder_of(path)?;
        let mut relative = folder.name.clone();
        for part in path.strip_prefix(&folder.path).ok()? {
            relative.push('/');
            relative.push_str(part.to_str()?);
        }
        Some(relative)
    }

    /// The folder with which a path begins, and the parts below it. Nothing if it is not a plain path to a visible file.
    pub fn split<'a>(&self, path: &'a str) -> Option<(&LinkedFolder, Vec<&'a str>)> {
        let mut parts = names::parts(path)?;
        // macOS often stores "ü" as "u" and two dots.
        let name: String = parts.remove(0).nfc().collect();
        let folder = self.folders.iter().find(|folder| folder.name == name)?;
        (!parts.is_empty()).then_some((folder, parts))
    }

    /// Whether everything that a plan touches is in the folders of this class.
    pub fn contains(&self, plan: &[Transition]) -> bool {
        paths(plan).all(|path| self.folder_of(path).is_some())
    }

    /// Whether this folder lies below a folder of the class.
    pub fn contains_folder(&self, folder: &Path) -> bool {
        (self.folder_of(folder)).is_some_and(|linked| linked.path != folder)
    }

    /// The folders in which these paths are.
    pub fn touched<'a>(&self, paths: impl Iterator<Item = &'a Path>) -> Vec<&LinkedFolder> {
        let mut touched: Vec<&LinkedFolder> = Vec::new();
        for folder in paths.filter_map(|path| self.folder_of(path)) {
            if !touched.contains(&folder) {
                touched.push(folder);
            }
        }
        touched
    }
}

/// Every path from which or to which a plan brings a file, and those of files that have to stay.
pub fn paths(plan: &[Transition]) -> impl Iterator<Item = &Path> {
    let places = plan.iter().flat_map(|one| [&one.from, &one.to, &one.same]);
    places.flatten().map(|place| place.path.as_path())
}

/// The name for a folder in a class that has these already.
fn free_name(folder: &Path, linked: &[LinkedFolder]) -> String {
    let folder = dunce::simplified(folder);
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    let name: String = name
        .to_string_lossy()
        .nfc()
        .filter(|sign| !sign.is_control() && !matches!(sign, '/' | '\\' | ':'))
        .collect();
    // Otherwise it would count as hidden.
    let hides = |sign: char| sign.is_whitespace() || matches!(sign, '.' | '~' | '$');
    let name = match name.trim_start_matches(hides).trim_end() {
        "" => "Ordner",
        name => name,
    };
    let is_free = |name: &String| {
        let mut taken = linked.iter().map(|known| known.name.as_str());
        let is_other = |known: &str| names::comparable(known) != names::comparable(name);
        is_other(names::ADDED) && taken.all(is_other)
    };
    let numbered = (2..).map(|number| format!("{name} ({number})"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names.find(is_free).expect("there is always a next number")
}

/// The folder with all links resolved, if it can be read.
pub(super) fn readable(folder: &Path) -> Result<PathBuf, Problem> {
    let resolved = fs::canonicalize(folder).and_then(|resolved| {
        fs::read_dir(&resolved)?;
        Ok(resolved)
    });
    resolved.map_err(|cause| {
        eprintln!("{} cannot be read: {cause}", folder.display());
        Problem::FolderUnreadable(vec![free_name(folder, &[])])
    })
}

/// None of these touches a file.
impl Files {
    pub fn classes(&self) -> Result<Vec<Class>, Problem> {
        self.history.classes()
    }

    pub fn class(&self, id: u32) -> Result<Class, Problem> {
        let mut classes = self.classes()?.into_iter();
        classes.find(|class| class.id == id).ok_or(Problem::Unknown)
    }

    /// Makes a class with this folder and the name of the folder.
    pub fn create_class(&mut self, folder: &Path) -> Result<Class, Problem> {
        let folder = readable(folder)?;
        let change = self.history.database.transaction()?;
        let id = add_class(&change, &folder)?;
        give_colour(&change, id)?;
        change.commit()?;
        self.class(id)
    }

    pub fn colour_class(&mut self, id: u32, colour: Colour) -> Result<(), Problem> {
        let id = self.class(id)?.id;
        let query = "UPDATE classes SET colour = ? WHERE id = ?";
        self.history.database.execute(query, params![colour, id])?;
        Ok(())
    }

    /// Without a name it keeps the old one.
    pub fn rename_class(&mut self, id: u32, name: &str) -> Result<(), Problem> {
        let id = self.class(id)?.id;
        let name = one_line(name);
        let name: String = name.chars().take(MAX_NAME).collect();
        if !name.is_empty() {
            let query = "UPDATE classes SET name = ? WHERE id = ?";
            self.history.database.execute(query, params![name, id])?;
        }
        Ok(())
    }

    /// Forgets the class. Its folders and the histories of their files stay.
    pub fn remove_class(&mut self, id: u32) -> Result<(), Problem> {
        let query = "DELETE FROM classes WHERE id = ?";
        self.history.database.execute(query, [id])?;
        Ok(())
    }

    /// Two folders of a class must not overlap, because a file would have two names. Classes can share a folder.
    pub fn link_folder(&mut self, class: u32, folder: &Path) -> Result<(), Problem> {
        let class = self.class(class)?;
        let folder = readable(folder)?;
        let overlaps = |known: &&LinkedFolder| {
            known.path.starts_with(&folder) || folder.starts_with(&known.path)
        };
        let overlapping: Vec<_> = class.folders.iter().filter(overlaps).collect();
        if !overlapping.is_empty() {
            let names = overlapping.iter().map(|known| known.name.clone());
            return Err(Problem::FolderOverlaps(names.collect()));
        }
        let name = free_name(&folder, &class.folders);
        add_folder(&self.history.database, class.id, &name, &folder)
    }

    /// The window does not offer this for the last folder of a class.
    pub fn unlink_folder(&mut self, class: u32, name: &str) -> Result<(), Problem> {
        if self.class(class)?.folders.len() < 2 {
            return Err(Problem::Failed);
        }
        let query = "DELETE FROM folders WHERE class = ? AND name = ?";
        self.history.database.execute(query, params![class, name])?;
        Ok(())
    }
}

impl History {
    pub(super) fn classes(&self) -> Result<Vec<Class>, Problem> {
        let mut query = self
            .database
            .prepare("SELECT id, name, colour FROM classes ORDER BY id")?;
        let classes = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        let mut query = self
            .database
            .prepare("SELECT name, path FROM folders WHERE class = ? ORDER BY rowid")?;
        let mut found = Vec::new();
        for class in classes {
            let (id, name, colour): (u32, String, Colour) = class?;
            let folders = query.query_map([id], |row| {
                Ok(LinkedFolder {
                    name: row.get(0)?,
                    path: path(row, 1)?,
                })
            })?;
            found.push(Class {
                id,
                name,
                colour,
                folders: folders.collect::<Result<_, _>>()?,
            });
        }
        Ok(found)
    }
}

/// Adds a class that has the name of its folder.
fn add_class(database: &Connection, folder: &Path) -> Result<u32, Problem> {
    let name = free_name(folder, &[]);
    let query = "INSERT INTO classes (name) VALUES (?) RETURNING id";
    let id = database.query_row(query, [&name], |row| row.get(0))?;
    add_folder(database, id, &name, folder)?;
    Ok(id)
}

/// Gives a class its first colour.
fn give_colour(database: &Connection, id: u32) -> Result<(), Problem> {
    let mut query =
        database.prepare("SELECT colour FROM classes WHERE id <> ? AND colour <> ''")?;
    let taken = query.query_map([id], |row| row.get(0))?;
    let taken: Vec<Colour> = taken.collect::<Result<_, _>>()?;
    let query = "UPDATE classes SET colour = ? WHERE id = ?";
    database.execute(query, params![Colour::next(&taken), id])?;
    Ok(())
}

fn add_folder(database: &Connection, class: u32, name: &str, folder: &Path) -> Result<(), Problem> {
    let query = "INSERT INTO folders (class, name, path) VALUES (?, ?, ?)";
    database.execute(query, params![class, name, text(folder)?])?;
    Ok(())
}

/// Format 1 knew one chosen folder and named the folder of every answer. The folder becomes a class.
pub fn convert(database: &mut Connection) -> Result<(), Problem> {
    let change = database.transaction()?;
    change.execute_batch(
        "CREATE TABLE classes (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
         CREATE TABLE folders (
             class INTEGER NOT NULL REFERENCES classes (id) ON DELETE CASCADE,
             name TEXT NOT NULL, path TEXT NOT NULL, UNIQUE (class, name)
         );
         -- The linked folders that an answer touches, as a list.
         ALTER TABLE answers RENAME COLUMN folder TO folders;
         UPDATE answers SET folders = json_array(folders);",
    )?;
    let query = "SELECT path FROM folder";
    let folder = change.query_row(query, [], |row| path(row, 0)).optional()?;
    if let Some(folder) = folder {
        add_class(&change, &folder)?;
    }
    change.execute_batch("DROP TABLE folder; PRAGMA user_version = 2;")?;
    Ok(change.commit()?)
}

/// Until format 4 the classes had no colour. It is empty only until a class gets its first one.
pub fn convert_to_colours(database: &mut Connection) -> Result<(), Problem> {
    let change = database.transaction()?;
    change.execute_batch("ALTER TABLE classes ADD COLUMN colour TEXT NOT NULL DEFAULT ''")?;
    let ids: Vec<u32> = {
        let mut query = change.prepare("SELECT id FROM classes ORDER BY id")?;
        let ids = query.query_map([], |row| row.get(0))?;
        ids.collect::<Result<_, _>>()?
    };
    for id in ids {
        give_colour(&change, id)?;
    }
    change.pragma_update(None, "user_version", 4)?;
    Ok(change.commit()?)
}
