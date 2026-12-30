//! The classes of the teacher and the folders that belong to them. Every path that the agent and the window use begins
//! with the name of one of these folders, also when there is only one: a second folder never changes the paths of a chat
//! that is going on, and two files are never called the same.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, Serializer};
use specta::Type;
use unicode_normalization::UnicodeNormalization;

use super::history::{History, Transition, path, stored_as_text, text};
use super::{Files, Problem, disk, names};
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

/// What the teacher has made: one of their classes, or an area for another task beside them, for example as a coordinator. Both
/// have folders, chats, notes and dates, so everywhere in the code "class" stands for both. What only teaching has is refused for
/// an area with `teaches`. It never changes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[cfg_attr(test, derive(Default))]
#[serde(rename_all = "camelCase")]
pub enum ClassKind {
    #[cfg_attr(test, default)]
    Class,
    Area,
}

stored_as_text!(ClassKind);

/// Refuses an area where only a class makes sense: lessons, exams, a curriculum, a plan for the school year.
pub fn teaches(classes: &[Class], id: u32) -> Result<(), Problem> {
    match classes.iter().find(|class| class.id == id) {
        Some(class) if class.kind == ClassKind::Class => Ok(()),
        _ => Err(Problem::Unknown),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct Class {
    pub id: u32,
    pub name: String,
    pub kind: ClassKind,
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
    /// The other classes that use it too, for example a parallel one. It follows from the folders of all classes and is never stored.
    pub shared: Vec<SharedWith>,
}

/// Another class that has the same folder, or one around it or inside it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SharedWith {
    pub class: u32,
    /// The name of this class.
    pub name: String,
    pub kind: ClassKind,
    /// Only this folder below the linked one is shared, with "/" between the parts. Nothing if all of it is.
    pub part: Option<String>,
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
    /// The classes among those that use it too. An area does not count: it has no pupils who could see there what is only for this
    /// class.
    pub fn parallel(&self) -> impl Iterator<Item = &SharedWith> {
        let shared = self.shared.iter();
        shared.filter(|with| with.kind == ClassKind::Class)
    }

    /// Whether a parallel class uses all of it. A folder in which only a part is shared still belongs to this class.
    fn is_wholly_shared(&self) -> bool {
        self.parallel().any(|with| with.part.is_none())
    }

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

    /// The other classes for which a file with this path counts as well.
    pub fn shared_with(&self, path: &str) -> Vec<&SharedWith> {
        let Some((folder, parts)) = self.split(path) else {
            return Vec::new();
        };
        let is_in = |part: &String| {
            let part: Vec<&str> = part.split('/').collect();
            parts.starts_with(&part)
        };
        let shared = folder.shared.iter();
        let shared = shared.filter(|with| with.part.as_ref().is_none_or(is_in));
        shared.collect()
    }

    /// The first folder that no parallel class has as a whole, if there is one.
    fn own_folder(&self) -> Option<&LinkedFolder> {
        self.folders
            .iter()
            .find(|folder| !folder.is_wholly_shared())
    }

    /// The folder for what only this class needs. When all are shared, it is a subfolder with its name.
    pub fn own_place(&self) -> Result<String, Problem> {
        if let Some(own) = self.own_folder() {
            return Ok(own.name.clone());
        }
        let first = self.folders.first().ok_or(Problem::Unknown)?;
        let own = names::portable(&format!("Nur {}", self.name));
        Ok(format!("{}/{own}", first.name))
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

/// This name of a folder, and then the same one with a number. Unlike in `names::numbered`, a dot in it does not begin an ending.
fn with_numbers(name: &str) -> impl Iterator<Item = String> {
    let numbered = (2..).map(move |number| format!("{name} ({number})"));
    std::iter::once(name.to_owned()).chain(numbered)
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
    with_numbers(name)
        .find(is_free)
        .expect("there is always a next number")
}

/// The name of a folder for these two classes.
fn name_for(classes: &[Class; 2]) -> String {
    let mut names = [&classes[0].name, &classes[1].name];
    names.sort_by_key(|name| names::comparable(name));
    names::portable(&format!("{} und {} gemeinsam", names[0], names[1]))
}

/// Makes a folder in this place, with a number if there is something with the name already.
fn make_folder(parent: &Path, name: &str) -> io::Result<PathBuf> {
    for name in with_numbers(name) {
        let folder = parent.join(name);
        disk::point();
        match fs::create_dir(&folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            made => {
                made?;
                return fs::canonicalize(folder);
            }
        }
    }
    unreachable!("there is always a next number")
}

/// Removes the folder that was just made when it could not be stored.
fn unless_failed<T>(stored: Result<T, Problem>, made: &Path) -> Result<T, Problem> {
    if stored.is_err() {
        // Only an empty folder can be removed like this.
        let _ = fs::remove_dir(made);
    }
    stored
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

    /// Makes a class or an area with this folder and the name of the folder.
    pub fn create_class(&mut self, folder: &Path, kind: ClassKind) -> Result<Class, Problem> {
        let folder = readable(folder)?;
        let id = self.add(&free_name(&folder, &[]), &folder, kind)?;
        self.class(id)
    }

    /// Makes a class or an area with this name and a new, empty folder for it in `place`, which is made as well when it is not there.
    pub fn create_class_with_folder(
        &mut self,
        place: &Path,
        name: &str,
        kind: ClassKind,
    ) -> Result<Class, Problem> {
        let name = class_name(name).ok_or(Problem::Failed)?;
        let made = fs::create_dir_all(place).and_then(|()| {
            let place = fs::canonicalize(place)?;
            make_folder(&place, &names::portable(&name))
        });
        let folder = made.map_err(|cause| {
            eprintln!("no folder can be made for a class: {cause}");
            match Problem::from(cause) {
                Problem::NoSpace => Problem::NoSpace,
                _ => Problem::NoNewFolder,
            }
        })?;
        let id = unless_failed(self.add(&name, &folder, kind), &folder)?;
        self.class(id)
    }

    fn add(&mut self, name: &str, folder: &Path, kind: ClassKind) -> Result<u32, Problem> {
        let change = self.history.database.transaction()?;
        let id = add_class(&change, name, folder)?;
        change.execute(
            "UPDATE classes SET kind = ? WHERE id = ?",
            params![kind, id],
        )?;
        give_colour(&change, id)?;
        change.commit()?;
        Ok(id)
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
        if let Some(name) = class_name(name) {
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

    /// Lets another class use a folder of this one as well.
    pub fn share_folder(&mut self, class: u32, name: &str, with: u32) -> Result<(), Problem> {
        self.check_parallel(class, with)?;
        let folders = self.class(class)?.folders;
        let folder = folders.into_iter().find(|folder| folder.name == name);
        let folder = folder.ok_or(Problem::Unknown)?;
        folder.check()?;
        self.link_folder(with, &folder.path)
    }

    /// Only two classes can be parallel ones.
    fn check_parallel(&self, class: u32, with: u32) -> Result<(), Problem> {
        let classes = self.classes()?;
        teaches(&classes, class)?;
        teaches(&classes, with)?;
        match class == with {
            true => Err(Problem::Unknown),
            false => Ok(()),
        }
    }

    /// Makes an empty folder for both classes beside a folder of the first one, and returns its path in that class.
    pub fn make_shared_folder(&mut self, class: u32, with: u32) -> Result<String, Problem> {
        self.check_parallel(class, with)?;
        let classes = [self.class(class)?, self.class(with)?];
        let beside = classes[0].own_folder().or(classes[0].folders.first());
        let beside = beside.ok_or(Problem::Unknown)?;
        beside.check()?;
        let parent = beside.path.parent().ok_or(ErrorKind::NotFound.into());
        let made = parent.and_then(|parent| make_folder(parent, &name_for(&classes)));
        let folder = made.map_err(|cause: io::Error| {
            eprintln!("no folder can be made beside a class: {cause}");
            match Problem::from(cause) {
                Problem::NoSpace => Problem::NoSpace,
                _ => Problem::NoFolderBeside(vec![beside.name.clone()]),
            }
        })?;
        unless_failed(self.link_to_all(&classes, &folder), &folder)?;
        self.class(class)?.relative(&folder).ok_or(Problem::Failed)
    }

    /// A class that has a folder around this one reaches it already.
    fn link_to_all(&mut self, classes: &[Class], folder: &Path) -> Result<(), Problem> {
        disk::point();
        let change = self.history.database.transaction()?;
        for class in classes {
            if class.folder_of(folder).is_none() {
                let name = free_name(folder, &class.folders);
                add_folder(&change, class.id, &name, folder)?;
            }
        }
        Ok(change.commit()?)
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
            .prepare("SELECT id, name, kind, colour FROM classes ORDER BY id")?;
        let classes = query.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        let mut query = self
            .database
            .prepare("SELECT name, path FROM folders WHERE class = ? ORDER BY rowid")?;
        let mut found = Vec::new();
        for class in classes {
            let (id, name, kind, colour): (u32, String, ClassKind, Colour) = class?;
            let folders = query.query_map([id], |row| {
                Ok(LinkedFolder {
                    name: row.get(0)?,
                    path: path(row, 1)?,
                    shared: Vec::new(),
                })
            })?;
            found.push(Class {
                id,
                name,
                kind,
                colour,
                folders: folders.collect::<Result<_, _>>()?,
            });
        }
        let all = found.clone();
        for class in &mut found {
            for folder in &mut class.folders {
                folder.shared = sharing_of(class.id, &folder.path, &all);
            }
        }
        Ok(found)
    }
}

/// Which of the other classes reach something in this folder.
fn sharing_of(own: u32, folder: &Path, all: &[Class]) -> Vec<SharedWith> {
    let others = all.iter().filter(|class| class.id != own);
    let shared = others.flat_map(|class| {
        class.folders.iter().filter_map(|other| {
            let part = match other.path.strip_prefix(folder) {
                Ok(below) if below.as_os_str().is_empty() => None,
                Ok(below) => {
                    let parts = below.iter().map(|part| part.to_string_lossy());
                    Some(parts.collect::<Vec<_>>().join("/"))
                }
                Err(_) if folder.starts_with(&other.path) => None,
                Err(_) => return None,
            };
            Some(SharedWith {
                class: class.id,
                name: class.name.clone(),
                kind: class.kind,
                part,
            })
        })
    });
    shared.collect()
}

/// What the teacher wrote as a name, or nothing if it is empty.
fn class_name(written: &str) -> Option<String> {
    let name: String = one_line(written).chars().take(MAX_NAME).collect();
    (!name.is_empty()).then_some(name)
}

/// Adds a class with its first folder.
fn add_class(database: &Connection, name: &str, folder: &Path) -> Result<u32, Problem> {
    let query = "INSERT INTO classes (name) VALUES (?) RETURNING id";
    let id = database.query_row(query, [name], |row| row.get(0))?;
    add_folder(database, id, &free_name(folder, &[]), folder)?;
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
        add_class(&change, &free_name(&folder, &[]), &folder)?;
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

/// Until format 5 there were only classes.
pub const KINDS: &str = "BEGIN;
ALTER TABLE classes ADD COLUMN kind TEXT NOT NULL DEFAULT 'class';
PRAGMA user_version = 5;
COMMIT;";
