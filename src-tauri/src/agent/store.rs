//! What the app keeps of every chat: what the teacher sees, what the model gets with the next request, and the
//! working folder with its contents. Each step is stored at once, so that a crash loses at most the last one.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Item;
use super::tools::EARLIER;
use crate::ai::{Message, Service, ToolCall};
use crate::files::{Class, Problem, Version, version_of};

/// Format 1. `convert` makes the current one from it, also for a new database.
const TABLES: &str = "
BEGIN;
-- `closed`: the teacher began a new chat in the same class.
CREATE TABLE chats (
    id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT NOT NULL, folder TEXT NOT NULL,
    service TEXT NOT NULL, web_search INTEGER NOT NULL, closed INTEGER NOT NULL DEFAULT 0
);
-- `message` is for the model as long as `in_context`, `item` for the teacher.
CREATE TABLE steps (
    id INTEGER PRIMARY KEY AUTOINCREMENT, chat INTEGER NOT NULL REFERENCES chats (id),
    message TEXT, item TEXT, in_context INTEGER NOT NULL
);
CREATE INDEX steps_of_chat ON steps (chat);
CREATE TABLE work (
    chat INTEGER NOT NULL REFERENCES chats (id), path TEXT NOT NULL, file TEXT NOT NULL,
    PRIMARY KEY (chat, path)
);
PRAGMA user_version = 1;
COMMIT;
";

/// The working folder: the files by their path, which begins with the name of a linked folder if the teacher has the file.
pub type Work = BTreeMap<String, WorkFile>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkFile {
    pub content: Version,
    pub size: u64,
    /// The version in the teacher's folder that it was made from. Nothing for a new file.
    pub base: Option<Version>,
    /// The pages of exactly this content that the model has looked at.
    pub looked_at: BTreeSet<usize>,
    /// How many pages it has, as soon as this is known.
    pub pages: Option<usize>,
}

impl WorkFile {
    pub fn new(content: Version, size: u64, base: Option<Version>) -> Self {
        Self {
            content,
            size,
            base,
            looked_at: BTreeSet::new(),
            pages: None,
        }
    }

    pub fn is_saved(&self) -> bool {
        self.base.as_ref() == Some(&self.content)
    }
}

/// A chat as the agent works with it.
pub struct Chat {
    pub id: u32,
    pub key: Uuid,
    pub class: u32,
    pub service: Service,
    pub web_search: bool,
    /// What the model gets with the next request.
    pub messages: Vec<Message>,
    /// Where each of them is stored.
    steps: Vec<i64>,
    pub work: Work,
}

impl Chat {
    /// Tool calls of the last round that have no result yet.
    pub fn open_calls(&self) -> Vec<ToolCall> {
        let mut answered = HashSet::new();
        for message in self.messages.iter().rev() {
            match message {
                Message::ToolResult(result) => {
                    answered.insert(result.call.as_str());
                }
                Message::Model(round) => {
                    let calls = round.tool_calls.iter();
                    return calls
                        .filter(|call| !answered.contains(call.id.as_str()))
                        .cloned()
                        .collect();
                }
                Message::Teacher(_) | Message::App(_) => break,
            }
        }
        Vec::new()
    }

    /// The model has said its last word.
    pub fn is_answered(&self) -> bool {
        matches!(self.messages.last(), Some(Message::Model(round)) if round.tool_calls.is_empty())
    }
}

/// One step of a chat.
#[derive(Default)]
pub struct Step {
    pub message: Option<Message>,
    pub item: Option<Item>,
    /// The working folder after it, if it changed.
    pub work: Option<Work>,
}

pub struct Store {
    database: Connection,
    contents: PathBuf,
}

impl Store {
    /// `data` is the app's own folder. The file service has locked it against a second app. An older format is converted
    /// with the classes that there are now.
    pub fn open(data: &Path, classes: &[Class]) -> Result<Self, Problem> {
        let mut database = Connection::open(data.join("chats.db"))?;
        database.pragma_update(None, "synchronous", "FULL")?;
        database.pragma_update(None, "foreign_keys", true)?;
        match database.pragma_query_value(None, "user_version", |row| row.get(0))? {
            0 => {
                database.execute_batch(TABLES)?;
                convert(&mut database, classes)?;
            }
            1 => convert(&mut database, classes)?,
            2 => {}
            newer => {
                let newer: i32 = newer;
                eprintln!("the chats have the unknown format {newer}");
                return Err(Problem::HistoryUnavailable);
            }
        }
        Ok(Self {
            database,
            contents: data.join("work"),
        })
    }

    /// The chat that is going on in this class.
    pub fn current(&self, class: u32) -> Result<Option<Chat>, Problem> {
        let query = "SELECT id, key, service, web_search FROM chats
                     WHERE class = ? AND NOT closed ORDER BY id DESC LIMIT 1";
        let row = self.database.query_row(query, [class], |row| {
            let (id, key, service) = (row.get(0)?, row.get(1)?, row.get(2)?);
            Ok((id, key, service, row.get(3)?))
        });
        let Some((id, key, service, web_search)) = row.optional()? else {
            return Ok(None);
        };
        let (key, service): (String, String) = (key, service);
        let mut chat = Chat {
            id,
            key: Uuid::parse_str(&key).map_err(|_| damaged("the key of a chat"))?,
            class,
            service: from_json(&service)?,
            web_search,
            messages: Vec::new(),
            steps: Vec::new(),
            work: Work::new(),
        };
        let query = "SELECT id, message FROM steps
                     WHERE chat = ? AND in_context AND message IS NOT NULL ORDER BY id";
        let mut query = self.database.prepare(query)?;
        for row in query.query_map([id], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))? {
            let (step, message) = row?;
            chat.steps.push(step);
            chat.messages.push(from_json(&message)?);
        }
        chat.work = read_work(&self.database, id)?;
        Ok(Some(chat))
    }

    pub fn create(&self, class: u32, service: Service) -> Result<Chat, Problem> {
        let key = Uuid::new_v4();
        let query = "INSERT INTO chats (key, class, service, web_search) VALUES (?, ?, ?, 1)
                     RETURNING id";
        let values = params![key.to_string(), class, to_json(&service)];
        Ok(Chat {
            id: self.database.query_row(query, values, |row| row.get(0))?,
            key,
            class,
            service,
            web_search: true,
            messages: Vec::new(),
            steps: Vec::new(),
            work: Work::new(),
        })
    }

    /// Everything the teacher sees of a chat.
    pub fn items(&self, chat: &Chat) -> Result<Vec<Item>, Problem> {
        let query = "SELECT item FROM steps WHERE chat = ? AND item IS NOT NULL ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let items = query.query_map([chat.id], |row| row.get::<_, String>(0))?;
        items.map(|item| from_json(&item?)).collect()
    }

    /// Ends a chat. Files that are the same in the teacher's folder are not needed any more, unsaved work stays.
    pub fn close(&mut self, mut chat: Chat) -> Result<(), Problem> {
        chat.work.retain(|_, file| !file.is_saved());
        let change = self.database.transaction()?;
        change.execute("UPDATE chats SET closed = 1 WHERE id = ?", [chat.id])?;
        store_work(&change, chat.id, &chat.work)?;
        change.commit()?;
        self.tidy(&chat);
        Ok(())
    }

    /// Stores a step completely or not at all, and then takes it over into `chat`.
    pub fn add(&mut self, chat: &mut Chat, step: Step) -> Result<(), Problem> {
        let change = self.database.transaction()?;
        let id = add_step(&change, chat.id, step.message.as_ref(), step.item.as_ref())?;
        if let Some(work) = &step.work {
            store_work(&change, chat.id, work)?;
        }
        change.commit()?;
        if let Some(message) = step.message {
            chat.steps.push(id);
            chat.messages.push(message);
        }
        if let Some(work) = step.work {
            chat.work = work;
            self.tidy(chat);
        }
        Ok(())
    }

    /// From now on the service does not search the web in this chat.
    pub fn turn_search_off(&self, chat: &mut Chat) -> Result<(), Problem> {
        self.database
            .execute("UPDATE chats SET web_search = 0 WHERE id = ?", [chat.id])?;
        chat.web_search = false;
        Ok(())
    }

    /// Stores messages that were changed without moving them.
    pub fn rewrite(&mut self, chat: &Chat, changed: &[usize]) -> Result<(), Problem> {
        let change = self.database.transaction()?;
        for &position in changed {
            let message = to_json(&chat.messages[position]);
            let query = "UPDATE steps SET message = ? WHERE id = ?";
            change.execute(query, params![message, chat.steps[position]])?;
        }
        Ok(change.commit()?)
    }

    /// Gives the model other messages from now on. The teacher still sees the whole chat.
    pub fn replace_context(
        &mut self,
        chat: &mut Chat,
        messages: Vec<Message>,
        item: &Item,
    ) -> Result<(), Problem> {
        let change = self.database.transaction()?;
        change.execute(
            "UPDATE steps SET in_context = 0, message = NULL WHERE chat = ?",
            [chat.id],
        )?;
        let mut steps = Vec::new();
        for message in &messages {
            steps.push(add_step(&change, chat.id, Some(message), None)?);
        }
        add_step(&change, chat.id, None, Some(item))?;
        change.commit()?;
        chat.steps = steps;
        chat.messages = messages;
        Ok(())
    }

    /// Stores a content of the working folder. It is only there under its name once it is complete.
    pub fn put(&self, chat: &Chat, bytes: &[u8]) -> Result<Version, Problem> {
        let version = version_of(bytes);
        let folder = self.folder(chat);
        let stored = folder.join(&version);
        if !stored.exists() {
            fs::create_dir_all(&folder)?;
            let mut part = tempfile::NamedTempFile::new_in(&folder)?;
            part.write_all(bytes)?;
            part.as_file().sync_all()?;
            part.persist(&stored).map_err(|error| error.error)?;
        }
        Ok(version)
    }

    pub fn content(&self, chat: &Chat, version: &str) -> Result<Vec<u8>, Problem> {
        let bytes = fs::read(self.folder(chat).join(version))?;
        if version_of(&bytes) != version {
            return Err(damaged("a file of the working folder"));
        }
        Ok(bytes)
    }

    fn folder(&self, chat: &Chat) -> PathBuf {
        self.contents.join(chat.key.simple().to_string())
    }

    /// Deletes contents that no file has any more. What cannot be deleted now is deleted after a later step.
    fn tidy(&self, chat: &Chat) {
        let needed: HashSet<&str> = (chat.work.values())
            .flat_map(|file| [Some(&file.content), file.base.as_ref()])
            .flatten()
            .map(String::as_str)
            .collect();
        for entry in fs::read_dir(self.folder(chat))
            .into_iter()
            .flatten()
            .flatten()
        {
            if !entry
                .file_name()
                .to_str()
                .is_some_and(|name| needed.contains(name))
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// In format 1 a chat belonged to a folder, and paths began below it. A chat whose folder is in no class belongs to none.
fn convert(database: &mut Connection, classes: &[Class]) -> Result<(), Problem> {
    let change = database.transaction()?;
    change.execute_batch("ALTER TABLE chats ADD COLUMN class INTEGER")?;
    let chats: Vec<(u32, String)> = change
        .prepare("SELECT id, folder FROM chats")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (chat, folder) in chats {
        let linked = classes.iter().find_map(|class| {
            let mut folders = class.folders.iter();
            let linked = folders.find(|linked| linked.path == Path::new(&folder))?;
            Some((class.id, &linked.name))
        });
        let Some((class, name)) = linked else {
            continue;
        };
        change.execute(
            "UPDATE chats SET class = ? WHERE id = ?",
            params![class, chat],
        )?;
        let below = |path: String| format!("{name}/{path}");
        let (theirs, own): (Work, Work) =
            (read_work(&change, chat)?.into_iter()).partition(|(_, file)| file.base.is_some());
        let theirs = theirs.into_iter().map(|(path, file)| (below(path), file));
        let mut work: Work = theirs.collect();
        for (path, file) in own {
            // The agent chooses a path for a file that the teacher does not have yet when it saves it.
            let path = match work.contains_key(&path) {
                true => format!("{EARLIER}/{path}"),
                false => path,
            };
            work.insert(path, file);
        }
        store_work(&change, chat, &work)?;
        let items: Vec<(i64, String)> = change
            .prepare("SELECT id, item FROM steps WHERE chat = ? AND item IS NOT NULL")?
            .query_map([chat], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (step, item) in items {
            // The teacher can open these with a click.
            if let Item::Saved {
                description,
                files,
                unchecked,
            } = from_json(&item)?
            {
                let all_below = |paths: Vec<String>| paths.into_iter().map(below).collect();
                let item = to_json(&Item::Saved {
                    description,
                    files: all_below(files),
                    unchecked: all_below(unchecked),
                });
                let query = "UPDATE steps SET item = ? WHERE id = ?";
                change.execute(query, params![item, step])?;
            }
        }
    }
    change.execute_batch("ALTER TABLE chats DROP COLUMN folder; PRAGMA user_version = 2;")?;
    Ok(change.commit()?)
}

fn add_step(
    change: &Transaction<'_>,
    chat: u32,
    message: Option<&Message>,
    item: Option<&Item>,
) -> Result<i64, Problem> {
    let query = "INSERT INTO steps (chat, message, item, in_context) VALUES (?, ?, ?, ?)";
    let in_context = message.is_some();
    let (message, item) = (message.map(to_json), item.map(to_json));
    change.execute(query, params![chat, message, item, in_context])?;
    Ok(change.last_insert_rowid())
}

fn read_work(database: &Connection, chat: u32) -> Result<Work, Problem> {
    let mut query = database.prepare("SELECT path, file FROM work WHERE chat = ?")?;
    let files = query.query_map([chat], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
    let read = |file: rusqlite::Result<(String, String)>| {
        let (path, file) = file?;
        Ok((path, from_json(&file)?))
    };
    files.map(read).collect()
}

fn store_work(change: &Transaction<'_>, chat: u32, work: &Work) -> Result<(), Problem> {
    change.execute("DELETE FROM work WHERE chat = ?", [chat])?;
    for (path, file) in work {
        let query = "INSERT INTO work (chat, path, file) VALUES (?, ?, ?)";
        change.execute(query, params![chat, path, to_json(file)])?;
    }
    Ok(())
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("these types are always valid JSON")
}

fn from_json<T: DeserializeOwned>(json: &str) -> Result<T, Problem> {
    serde_json::from_str(json).map_err(|error| damaged(&format!("a step of a chat ({error})")))
}

fn damaged(what: &str) -> Problem {
    eprintln!("{what} is damaged");
    Problem::HistoryUnavailable
}
