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
use crate::ai::{Message, Service, ToolCall};
use crate::files::{Problem, Version, version_of};

const TABLES: &str = "
BEGIN;
-- `closed`: the teacher began a new chat in the same folder.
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

/// The working folder: the files by their path in the teacher's folder.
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
    pub folder: PathBuf,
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
    /// `data` is the app's own folder. The file service has locked it against a second app.
    pub fn open(data: &Path) -> Result<Self, Problem> {
        let database = Connection::open(data.join("chats.db"))?;
        database.pragma_update(None, "synchronous", "FULL")?;
        database.pragma_update(None, "foreign_keys", true)?;
        match database.pragma_query_value(None, "user_version", |row| row.get(0))? {
            0 => database.execute_batch(TABLES)?,
            1 => {}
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

    /// The chat that is going on in this folder.
    pub fn current(&self, folder: &Path) -> Result<Option<Chat>, Problem> {
        let query = "SELECT id, key, service, web_search FROM chats
                     WHERE folder = ? AND NOT closed ORDER BY id DESC LIMIT 1";
        let row = self.database.query_row(query, [text(folder)?], |row| {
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
            folder: folder.into(),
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
        let mut query = self
            .database
            .prepare("SELECT path, file FROM work WHERE chat = ?")?;
        for row in query.query_map([id], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))? {
            let (path, file) = row?;
            chat.work.insert(path, from_json(&file)?);
        }
        Ok(Some(chat))
    }

    pub fn create(&self, folder: &Path, service: Service) -> Result<Chat, Problem> {
        let key = Uuid::new_v4();
        let query = "INSERT INTO chats (key, folder, service, web_search) VALUES (?, ?, ?, 1)
                     RETURNING id";
        let values = params![key.to_string(), text(folder)?, to_json(&service)];
        Ok(Chat {
            id: self.database.query_row(query, values, |row| row.get(0))?,
            key,
            folder: folder.into(),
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

fn text(path: &Path) -> Result<&str, Problem> {
    path.to_str().ok_or(Problem::FolderUnreadable)
}
