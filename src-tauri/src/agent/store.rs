//! What the app keeps of every chat: its name and state, what the teacher sees, what the model gets with the next
//! request, and the working folder with its contents. Each step is stored at once, so that a crash loses at most the
//! last one.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::report::{FeedbackAnswer, SuggestedFeedback};
use super::tools::{BelongsTo, EARLIER};
use super::{
    ChatOrigin, Item, MarkedPlace, SEARCH_OFF, SavedFile, SentFile, curricula, notes, search,
    templates, tidy,
};
use crate::ai::{Choice, Message, Service, ToolCall, without_marks};
use crate::backup::{self, BackupProblem};
use crate::files::{Class, Problem, Version, is_version, now, version_of, write_whole};
use crate::one_line;

/// What `Store::open` makes and converts to.
pub(crate) const FORMAT: i32 = 14;

/// Format 1. The current one is made from it step by step, also for a new database.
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

/// After this time without a step, a chat keeps only those contents that are nowhere else.
const KEEP_SAVED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Longer is no name for a chat, a subject, a series or a template. The window knows it too, see `MAX_NAME` in
/// `src/ChatActions.tsx`, `src/Notes.tsx` and `src/Templates.tsx`.
pub(super) const MAX_NAME: usize = 60;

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
    /// The teacher has added it to this chat. It stays as it is.
    #[serde(default)]
    pub added: bool,
}

impl WorkFile {
    pub fn new(content: Version, size: u64, base: Option<Version>) -> Self {
        Self {
            content,
            size,
            base,
            looked_at: BTreeSet::new(),
            pages: None,
            added: false,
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
    /// Without one it reaches no folder of the teacher.
    pub class: Option<u32>,
    /// That class is an area. It is known as soon as the agent works in the chat.
    pub is_area: bool,
    pub choice: Choice,
    pub web_search: bool,
    /// What the model gets with the next request.
    pub messages: Vec<Message>,
    /// Where each of them is stored.
    steps: Vec<i64>,
    pub work: Work,
}

/// What the teacher has sent with a message and the model does not know yet.
pub struct Enclosed {
    /// Of the message among all messages of the chat.
    pub position: usize,
    pub places: Vec<MarkedPlace>,
    pub files: Vec<SentFile>,
    pub origin: Option<ChatOrigin>,
}

/// How far a chat is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ending {
    /// The model has not said its last word.
    Open,
    Answered,
    /// The answer ends with a question to the teacher.
    Asks,
}

impl Ending {
    fn of(last: Option<&Message>) -> Self {
        match last {
            Some(Message::Model(round)) if round.tool_calls.is_empty() => {
                // Signs, brackets and smileys can follow the question mark.
                let follows = |sign: char| sign != '?' && !sign.is_alphanumeric();
                match round.text.trim_end_matches(follows).ends_with('?') {
                    true => Self::Asks,
                    false => Self::Answered,
                }
            }
            _ => Self::Open,
        }
    }
}

impl Chat {
    /// A chat that is not stored yet.
    pub fn new(class: Option<u32>, choice: Choice) -> Self {
        Self {
            id: 0,
            key: Uuid::new_v4(),
            class,
            is_area: false,
            choice,
            web_search: true,
            messages: Vec::new(),
            steps: Vec::new(),
            work: Work::new(),
        }
    }

    pub fn belongs_to(&self) -> BelongsTo {
        match (self.class, self.is_area) {
            (None, _) => BelongsTo::Nothing,
            (_, true) => BelongsTo::Area,
            (_, false) => BelongsTo::Class,
        }
    }

    /// Its class if it is one, and nothing for an area.
    pub fn teaching_class(&self) -> Option<u32> {
        self.class.filter(|_| !self.is_area)
    }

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
        Ending::of(self.messages.last()) != Ending::Open
    }
}

/// One step of a chat.
#[derive(Default)]
pub struct Step {
    pub message: Option<Message>,
    pub item: Option<Item>,
    /// The working folder after it, if it changed.
    pub work: Option<Work>,
    /// What the chat works with from this step on, if it is something else than before. It is stored together with an item
    /// that says it, before the step.
    pub choice: Option<Choice>,
}

/// A chat without what was said in it.
pub struct Head {
    pub id: u32,
    pub key: Uuid,
    pub class: Option<u32>,
    pub choice: Choice,
    pub web_search: bool,
    pub name: String,
    /// When its last step was stored. Nothing for a chat from before the app kept this.
    pub at: Option<u32>,
    pub ending: Ending,
    /// The teacher has seen how the last work ended.
    pub seen: bool,
}

const HEADS: &str = "SELECT id, key, class, choice, web_search, name, at, ending, seen FROM chats";

/// The contents of one chat's working folder. They are files of their own, so that nobody has to wait for the database
/// while a large one is written.
pub struct Contents(PathBuf);

impl Contents {
    /// `data` is the app's own folder.
    pub fn of(data: &Path, chat: &Uuid) -> Self {
        Self(data.join(WORK).join(chat.simple().to_string()))
    }

    /// Stores a content. It is only there under its name once it is complete.
    pub fn put(&self, bytes: &[u8]) -> Result<Version, Problem> {
        let version = version_of(bytes);
        let stored = self.0.join(&version);
        if !stored.exists() {
            write_whole(&stored, bytes)?;
        }
        Ok(version)
    }

    pub fn read(&self, version: &str) -> Result<Vec<u8>, Problem> {
        let bytes = fs::read(self.0.join(version))?;
        if version_of(&bytes) != version {
            return Err(damaged("a file of the working folder"));
        }
        Ok(bytes)
    }

    /// Deletes contents that no file has any more. What cannot be deleted now is deleted after a later step.
    fn tidy(&self, work: &Work) {
        let needed = needed(work);
        for entry in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if !name.to_str().is_some_and(|name| needed.contains(name)) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// The contents that belong to a working folder.
fn needed(work: &Work) -> HashSet<Version> {
    let contents = work
        .values()
        .flat_map(|file| [Some(&file.content), file.base.as_ref()]);
    contents.flatten().cloned().collect()
}

/// The folder with the contents of all chats.
const WORK: &str = "work";

pub struct Store {
    pub(super) database: Connection,
    /// The app's own folder.
    data: PathBuf,
}

impl Store {
    /// `data` is the app's own folder. The file service has locked it against a second app. An older format is converted
    /// with the classes that there are now.
    pub fn open(data: &Path, classes: &[Class]) -> Result<Self, Problem> {
        let mut database = Connection::open(data.join("chats.db"))?;
        database.pragma_update(None, "synchronous", "FULL")?;
        database.pragma_update(None, "foreign_keys", true)?;
        let format: i32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(0..=FORMAT).contains(&format) {
            eprintln!("the chats have the unknown format {format}");
            return Err(Problem::HistoryUnavailable);
        }
        if format < 1 {
            database.execute_batch(TABLES)?;
        }
        if format < 2 {
            to_format_2(&mut database, classes)?;
        }
        if format < 3 {
            to_format_3(&mut database)?;
        }
        if format < 4 {
            let tables = notes::TABLES;
            database.execute_batch(&format!("BEGIN; {tables} PRAGMA user_version = 4; COMMIT;"))?;
        }
        if format < 5 {
            let table = tidy::TABLE;
            database.execute_batch(&format!("BEGIN; {table} PRAGMA user_version = 5; COMMIT;"))?;
        }
        if format < 6 {
            to_format_6(&mut database)?;
        }
        if format < 7 {
            search::to_format_7(&mut database)?;
        }
        if format < 8 {
            let table = templates::TABLE;
            database.execute_batch(&format!("BEGIN; {table} PRAGMA user_version = 8; COMMIT;"))?;
        }
        if format < 9 {
            let tables = curricula::TABLES;
            database.execute_batch(&format!("BEGIN; {tables} PRAGMA user_version = 9; COMMIT;"))?;
        }
        if format < 10 {
            let column = curricula::ADDRESS;
            database.execute_batch(&format!(
                "BEGIN; {column} PRAGMA user_version = 10; COMMIT;"
            ))?;
        }
        if format < 11 {
            // Since then a chat can come from a colleague, and so from no class. An older app could not read it.
            database.pragma_update(None, "user_version", 11)?;
        }
        if format < 12 {
            to_format_12(&mut database)?;
        }
        if format < 13 {
            // Since then a chat can have a message to Felix that the agent suggests. An older app could not read it.
            database.pragma_update(None, "user_version", 13)?;
        }
        if format < 14 {
            database.execute_batch(LISTS_OF_DATES)?;
        }
        let mut store = Self {
            database,
            data: data.into(),
        };
        // A class can have been removed just before the app ended.
        for class in store.named_classes()? {
            if !classes.iter().any(|known| known.id == class) {
                store.forget_class(class)?;
            }
        }
        if let Err(problem) = store.make_room() {
            // It only takes up space until the next start.
            eprintln!("old contents of chats could not be removed: {problem:?}");
        }
        Ok(store)
    }

    /// Copies the chats as they are now into the new file `chats.db` in this folder. The contents of their working folders only
    /// get a second name there, because a later step can delete the first one. Returns the names of all contents, also of
    /// those that are not there any more.
    pub fn copy_to(&self, folder: &Path) -> Result<Vec<String>, BackupProblem> {
        backup::copy_database(&self.database, &folder.join("chats.db"))?;
        let mut names = Vec::new();
        for head in self.heads()? {
            let contents = Contents::of(&self.data, &head.key).0;
            let needed = needed(&read_work(&self.database, head.id)?);
            if needed.is_empty() {
                continue;
            }
            let chat = head.key.simple().to_string();
            fs::create_dir_all(folder.join(WORK).join(&chat))?;
            for content in needed {
                let name = format!("{WORK}/{chat}/{content}");
                let (from, to) = (contents.join(&content), folder.join(&name));
                // Not every drive can give a file two names.
                match fs::hard_link(&from, &to).or_else(|_| fs::copy(&from, &to).map(drop)) {
                    Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
                    _ => names.push(name),
                }
            }
        }
        Ok(names)
    }

    /// How many chats there are. Refused if a content of a working folder has a name that the app never gives, or a template or a
    /// curriculum is not like the app stores it, because the store can come from a file.
    pub fn checked_count(&self) -> Result<usize, Problem> {
        self.check_templates()?;
        self.check_curricula()?;
        let heads = self.heads()?;
        for head in &heads {
            if !needed(&read_work(&self.database, head.id)?)
                .iter()
                .all(|it| is_version(it))
            {
                return Err(damaged("a working folder"));
            }
        }
        Ok(heads.len())
    }

    /// All chats, the newest first.
    pub fn heads(&self) -> Result<Vec<Head>, Problem> {
        let query = format!("{HEADS} ORDER BY at DESC, id DESC");
        let mut query = self.database.prepare(&query)?;
        let mut rows = query.query([])?;
        let mut heads = Vec::new();
        while let Some(row) = rows.next()? {
            heads.push(head(row)?);
        }
        Ok(heads)
    }

    pub fn head(&self, id: u32) -> Result<Head, Problem> {
        let mut query = self.database.prepare(&format!("{HEADS} WHERE id = ?"))?;
        let mut rows = query.query([id])?;
        head(rows.next()?.ok_or(Problem::Unknown)?)
    }

    pub fn chat(&self, id: u32) -> Result<Chat, Problem> {
        let head = self.head(id)?;
        let mut chat = Chat {
            id,
            key: head.key,
            web_search: head.web_search,
            ..Chat::new(head.class, head.choice)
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
        Ok(chat)
    }

    /// Stores a new chat together with its first step, a message of the teacher, and takes both over into `chat`. A name that
    /// is only the beginning of the message is not final: the model finds a better one.
    pub fn create(
        &mut self,
        chat: &mut Chat,
        step: Step,
        name: &str,
        is_final: bool,
    ) -> Result<(), Problem> {
        let change = self.database.transaction()?;
        let query =
            "INSERT INTO chats (key, class, choice, web_search, name, named) VALUES (?, ?, ?, ?, ?, ?)
                     RETURNING id";
        let (key, choice) = (chat.key.to_string(), to_json(&chat.choice));
        let values = params![key, chat.class, choice, chat.web_search, name, is_final];
        chat.id = change.query_row(query, values, |row| row.get(0))?;
        let stored = store_step(&change, chat, &step)?;
        change.commit()?;
        self.take_over(chat, step, stored);
        Ok(())
    }

    /// Everything the teacher sees of a chat.
    pub fn items(&self, chat: u32) -> Result<Vec<Item>, Problem> {
        let query = "SELECT item FROM steps WHERE chat = ? AND item IS NOT NULL ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let items = query.query_map([chat], |row| row.get::<_, String>(0))?;
        items.map(|item| from_json(&item?)).collect()
    }

    /// All files that these chats have saved, the newest first and each once. The query looks for `Item::Saved` as it is
    /// written in JSON, so that not every step has to be read.
    pub fn saved(&self, chats: &[u32]) -> Result<Vec<SavedFile>, Problem> {
        let query = r#"SELECT id, item FROM steps WHERE chat = ? AND item LIKE '%"kind":"saved"%'"#;
        let mut query = self.database.prepare_cached(query)?;
        let mut steps: Vec<(i64, u32, Vec<String>)> = Vec::new();
        for &chat in chats {
            for step in
                query.query_map([chat], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?
            {
                let (id, item) = step?;
                if let Item::Saved { files, .. } = from_json(&item)? {
                    steps.push((id, chat, files));
                }
            }
        }
        steps.sort_by_key(|(id, ..)| Reverse(*id));
        let mut seen = HashSet::new();
        let files = steps.into_iter().flat_map(|(_, chat, files)| {
            files.into_iter().map(move |path| SavedFile { path, chat })
        });
        Ok(files
            .filter(|file| seen.insert(file.path.clone()))
            .collect())
    }

    /// The message to Felix that the agent has suggested in a chat, and its step. The query looks for it as it is written in JSON.
    pub fn suggested_feedback(
        &self,
        chat: u32,
    ) -> Result<Option<(i64, SuggestedFeedback)>, Problem> {
        let query = r#"SELECT id, item FROM steps WHERE chat = ? AND item LIKE '%"kind":"suggestedFeedback"%'"#;
        let mut query = self.database.prepare_cached(query)?;
        for step in query.query_map([chat], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))? {
            let (id, item) = step?;
            if let Item::SuggestedFeedback(suggested) = from_json(&item)? {
                return Ok(Some((id, suggested)));
            }
        }
        Ok(None)
    }

    /// Notes what the teacher has done with it. What was sent stays sent, also when they said "Nein" while it was on its way.
    /// Returns whether something has changed.
    pub fn answer_feedback(&self, chat: u32, answer: FeedbackAnswer) -> Result<bool, Problem> {
        let (step, suggested) = self.suggested_feedback(chat)?.ok_or(Problem::Unknown)?;
        if suggested.answer == FeedbackAnswer::Sent || suggested.answer == answer {
            return Ok(false);
        }
        let item = Item::SuggestedFeedback(SuggestedFeedback {
            answer,
            ..suggested
        });
        let query = "UPDATE steps SET item = ? WHERE id = ?";
        self.database
            .execute(query, params![to_json(&item), step])?;
        Ok(true)
    }

    /// Stores a step completely or not at all, and then takes it over into `chat`.
    pub fn add(&mut self, chat: &mut Chat, step: Step) -> Result<(), Problem> {
        let change = self.database.transaction()?;
        let outdated = match step.choice {
            Some(choice) => store_choice(&change, chat, choice)?,
            None => Vec::new(),
        };
        let stored = store_step(&change, chat, &step)?;
        change.commit()?;
        if let Some(choice) = step.choice {
            chat.web_search |= choice.model.service() != chat.choice.model.service();
            chat.choice = choice;
            for position in outdated.into_iter().rev() {
                chat.steps.remove(position);
                chat.messages.remove(position);
            }
        }
        self.take_over(chat, step, stored);
        Ok(())
    }

    fn take_over(&self, chat: &mut Chat, step: Step, stored: i64) {
        if let Some(message) = step.message {
            chat.steps.push(stored);
            chat.messages.push(message);
        }
        if let Some(work) = step.work {
            chat.work = work;
            Contents::of(&self.data, &chat.key).tidy(&chat.work);
        }
    }

    /// What the teacher wrote first, if nobody has given the chat a name yet.
    pub fn unnamed(&self, chat: u32) -> Result<Option<String>, Problem> {
        let query = "SELECT item FROM steps JOIN chats ON chats.id = chat
                     WHERE chat = ? AND NOT named AND item IS NOT NULL ORDER BY steps.id LIMIT 1";
        let item = self.database.query_row(query, [chat], |row| row.get(0));
        let item: Option<String> = item.optional()?;
        match item.map(|item| from_json(&item)).transpose()? {
            Some(Item::Teacher { text, .. }) => Ok(Some(text)),
            _ => Ok(None),
        }
    }

    /// The name that the model gives, unless somebody was faster.
    pub fn name(&self, chat: u32, name: &str) -> Result<(), Problem> {
        let query = "UPDATE chats SET name = ?, named = 1 WHERE id = ? AND NOT named";
        self.database.execute(query, params![name, chat])?;
        Ok(())
    }

    /// The name that the teacher gives.
    pub fn rename(&self, chat: u32, name: &str) -> Result<(), Problem> {
        let query = "UPDATE chats SET name = ?, named = 1 WHERE id = ?";
        self.database.execute(query, params![name, chat])?;
        Ok(())
    }

    pub fn assign(&self, chat: u32, class: u32) -> Result<(), Problem> {
        let query = "UPDATE chats SET class = ? WHERE id = ?";
        self.database.execute(query, [class, chat])?;
        Ok(())
    }

    /// All classes that something in the store belongs to.
    fn named_classes(&self) -> Result<Vec<u32>, Problem> {
        let query = "SELECT class FROM chats WHERE class IS NOT NULL UNION
                     SELECT class FROM notes WHERE class IS NOT NULL UNION SELECT class FROM subjects UNION
                     SELECT class FROM tidying UNION SELECT class FROM class_details UNION
                     SELECT class FROM curricula_in_use";
        let mut query = self.database.prepare(query)?;
        let classes = query.query_map([], |row| row.get(0))?;
        Ok(classes.collect::<Result<_, _>>()?)
    }

    /// The chats of a class that does not exist any more go on without one, and what was remembered about it goes.
    pub fn forget_class(&mut self, class: u32) -> Result<(), Problem> {
        let change = self.database.transaction()?;
        for query in [
            "UPDATE chats SET class = NULL WHERE class = ?",
            "DELETE FROM notes WHERE class = ?",
            "DELETE FROM subjects WHERE class = ?",
            "DELETE FROM tidying WHERE class = ?",
            "DELETE FROM class_details WHERE class = ?",
            "DELETE FROM curricula_in_use WHERE class = ?",
        ] {
            change.execute(query, [class])?;
        }
        Ok(change.commit()?)
    }

    pub fn set_seen(&self, chat: u32, seen: bool) -> Result<(), Problem> {
        let query = "UPDATE chats SET seen = ? WHERE id = ?";
        self.database.execute(query, params![seen, chat])?;
        Ok(())
    }

    /// Deletes a chat with its working folder. Nothing of the teacher's is in it.
    pub fn delete(&mut self, chat: u32) -> Result<(), Problem> {
        let contents = Contents::of(&self.data, &self.head(chat)?.key).0;
        let change = self.database.transaction()?;
        for query in [
            "DELETE FROM work WHERE chat = ?",
            "DELETE FROM said WHERE chat = ?",
            "DELETE FROM steps WHERE chat = ?",
            "DELETE FROM chats WHERE id = ?",
        ] {
            change.execute(query, [chat])?;
        }
        change.commit()?;
        if contents.exists()
            && let Err(cause) = fs::remove_dir_all(contents)
        {
            // The chat is gone all the same, and the next start tries it again.
            eprintln!("the contents of chat {chat} could not be removed: {cause}");
        }
        Ok(())
    }

    /// Removes working folders without a chat.
    fn remove_lost_contents(&self) -> Result<(), Problem> {
        let heads = self.heads()?;
        let known: HashSet<PathBuf> = (heads
            .iter()
            .map(|head| Contents::of(&self.data, &head.key).0))
        .collect();
        let folder = self.data.join(WORK);
        if !folder.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if !known.contains(&path)
                && let Err(cause) = fs::remove_dir_all(&path)
            {
                // One of them must not keep the others.
                eprintln!("{} could not be removed: {cause}", path.display());
            }
        }
        Ok(())
    }

    /// Files that are the same in the teacher's folder are not kept for ever. The agent opens them again when it needs them.
    /// Its unsaved work stays.
    fn make_room(&mut self) -> Result<(), Problem> {
        self.remove_lost_contents()?;
        let old = now().saturating_sub(KEEP_SAVED.as_secs() as u32);
        for head in self.heads()? {
            if head.at.is_none_or(|at| at > old) {
                continue;
            }
            let mut work = read_work(&self.database, head.id)?;
            let before = work.len();
            work.retain(|_, file| !file.is_saved());
            if work.len() < before {
                let change = self.database.transaction()?;
                store_work(&change, head.id, &work)?;
                change.commit()?;
                Contents::of(&self.data, &head.key).tidy(&work);
            }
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

    /// Marked places, files and the origin of the teacher's messages since the last round, the newest first.
    pub fn enclosed(&self, chat: &Chat) -> Result<Vec<Enclosed>, Problem> {
        let mut enclosed = Vec::new();
        for (position, message) in chat.messages.iter().enumerate().rev() {
            match message {
                Message::Model(_) => break,
                Message::Teacher(said) if said.note.is_empty() => {
                    let query = "SELECT item FROM steps WHERE id = ?";
                    let step = [chat.steps[position]];
                    // After shortening, the message is stored without the item. By then the model knows them.
                    let item: Option<String> =
                        (self.database).query_row(query, step, |row| row.get(0))?;
                    if let Some(item) = item
                        && let Item::Teacher {
                            places,
                            files,
                            origin,
                            ..
                        } = from_json(&item)?
                        && !(places.is_empty() && files.is_empty() && origin.is_none())
                    {
                        enclosed.push(Enclosed {
                            position,
                            places,
                            files,
                            origin,
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(enclosed)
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
        touch(&change, chat.id, messages.last())?;
        change.commit()?;
        chat.steps = steps;
        chat.messages = messages;
        Ok(())
    }
}

/// In format 1 a chat belonged to a folder, and paths began below it. A chat whose folder is in no class belongs to none.
fn to_format_2(database: &mut Connection, classes: &[Class]) -> Result<(), Problem> {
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

/// Until format 2 a new chat closed the one before, and chats had neither a name nor a time.
fn to_format_3(database: &mut Connection) -> Result<(), Problem> {
    let change = database.transaction()?;
    change.execute_batch(
        r#"DELETE FROM work WHERE chat NOT IN (SELECT chat FROM steps);
           DELETE FROM chats WHERE id NOT IN (SELECT chat FROM steps);
           ALTER TABLE chats DROP COLUMN closed;
           -- As long as it is not `named`, the name is the beginning of the first message.
           ALTER TABLE chats ADD COLUMN name TEXT NOT NULL DEFAULT '';
           ALTER TABLE chats ADD COLUMN named INTEGER NOT NULL DEFAULT 0;
           ALTER TABLE chats ADD COLUMN at INTEGER;
           ALTER TABLE chats ADD COLUMN ending TEXT NOT NULL DEFAULT '"open"';
           ALTER TABLE chats ADD COLUMN seen INTEGER NOT NULL DEFAULT 1;"#,
    )?;
    let chats: Vec<u32> = change
        .prepare("SELECT id FROM chats")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for chat in chats {
        let one = |query: &str| -> Result<Option<String>, Problem> {
            Ok(change
                .query_row(query, [chat], |row| row.get(0))
                .optional()?)
        };
        let first = one("SELECT item FROM steps WHERE chat = ? AND item IS NOT NULL ORDER BY id")?;
        let name = match first.map(|item| from_json(&item)).transpose()? {
            Some(Item::Teacher { text, .. }) => short_name(&text),
            _ => String::new(),
        };
        let last = one("SELECT message FROM steps
                        WHERE chat = ? AND in_context AND message IS NOT NULL ORDER BY id DESC")?;
        let last = last.map(|message| from_json(&message)).transpose()?;
        let query = "UPDATE chats SET name = ?, ending = ? WHERE id = ?";
        let ending = to_json(&Ending::of(last.as_ref()));
        change.execute(query, params![name, ending, chat])?;
    }
    change.execute_batch("PRAGMA user_version = 3;")?;
    Ok(change.commit()?)
}

/// Until format 5 a chat had a service, and the app chose the model.
fn to_format_6(database: &mut Connection) -> Result<(), Problem> {
    let change = database.transaction()?;
    change.execute_batch("ALTER TABLE chats ADD COLUMN choice TEXT NOT NULL DEFAULT ''")?;
    for service in [Service::ChatGpt, Service::Gemini] {
        let choice = to_json(&Choice::recommended(service));
        let query = "UPDATE chats SET choice = ? WHERE service = ?";
        change.execute(query, params![choice, to_json(&service)])?;
    }
    change.execute_batch("ALTER TABLE chats DROP COLUMN service; PRAGMA user_version = 6;")?;
    Ok(change.commit()?)
}

/// Until format 13 a change of the calendar had one date or none on each side. An older app could not read the lists, nor a change of a
/// plan for the school year.
const LISTS_OF_DATES: &str = "
BEGIN;
UPDATE steps SET item = json_set(
    item,
    '$.before', json(iif(json_type(item, '$.before') = 'object', json_array(json_extract(item, '$.before')), '[]')),
    '$.after', json(iif(json_type(item, '$.after') = 'object', json_array(json_extract(item, '$.after')), '[]'))
) WHERE json_extract(item, '$.kind') = 'eventChange';
PRAGMA user_version = 14;
COMMIT;
";

/// Until format 11 the marks of ChatGPT for its sources were stored with an answer.
fn to_format_12(database: &mut Connection) -> Result<(), Problem> {
    let change = database.transaction()?;
    let marked: Vec<(i64, u32, Option<String>, Option<String>)> = {
        let mut query = change.prepare(
            "SELECT id, chat, message, item FROM steps
             WHERE instr(message, char(0xE200)) OR instr(item, char(0xE200))",
        )?;
        let rows = query.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    for (step, chat, message, item) in marked {
        if let Some(message) = message
            && let Message::Model(mut round) = from_json(&message)?
            && let Some(text) = without_marks(&round.text)
        {
            round.text = text;
            let query = "UPDATE steps SET message = ? WHERE id = ?";
            change.execute(query, params![to_json(&Message::Model(round)), step])?;
        }
        if let Some(item) = item
            && let mut item = from_json(&item)?
            && let Item::Agent { text, .. } = &mut item
            && let Some(clean) = without_marks(text)
        {
            *text = clean;
            let query = "UPDATE steps SET item = ? WHERE id = ?";
            change.execute(query, params![to_json(&item), step])?;
            change.execute("DELETE FROM said WHERE step = ?", [step])?;
            search::add(&change, chat, step, &item)?;
        }
    }
    change.execute_batch("PRAGMA user_version = 12;")?;
    Ok(change.commit()?)
}

/// A text as a name: one line, not too long, cut between words.
pub fn short_name(text: &str) -> String {
    let line = one_line(text);
    if line.chars().count() <= MAX_NAME {
        return line;
    }
    let beginning: String = line.chars().take(MAX_NAME).collect();
    // The last word can be cut in the middle, and "…" needs room as well.
    match beginning.rsplit_once(' ') {
        Some((words, _)) => format!("{words}…"),
        None => beginning.chars().take(MAX_NAME - 1).chain(['…']).collect(),
    }
}

fn head(row: &Row<'_>) -> Result<Head, Problem> {
    let text = |column| row.get::<_, String>(column);
    Ok(Head {
        id: row.get(0)?,
        key: Uuid::parse_str(&text(1)?).map_err(|_| damaged("the key of a chat"))?,
        class: row.get(2)?,
        choice: from_json(&text(3)?)?,
        web_search: row.get(4)?,
        name: row.get(5)?,
        at: row.get(6)?,
        ending: from_json(&text(7)?)?,
        seen: row.get(8)?,
    })
}

/// Stores what the chat works with from now on. Another service may be able to search the web, so the notes that say the
/// opposite leave the context. Returns their positions.
fn store_choice(
    change: &Transaction<'_>,
    chat: &Chat,
    choice: Choice,
) -> Result<Vec<usize>, Problem> {
    let query = "UPDATE chats SET choice = ? WHERE id = ?";
    change.execute(query, params![to_json(&choice), chat.id])?;
    add_step(change, chat.id, None, Some(&Item::Changed(choice)))?;
    if choice.model.service() == chat.choice.model.service() {
        return Ok(Vec::new());
    }
    change.execute("UPDATE chats SET web_search = 1 WHERE id = ?", [chat.id])?;
    let messages = chat.messages.iter().enumerate();
    let outdated =
        messages.filter(|(_, it)| matches!(it, Message::App(text) if text == SEARCH_OFF));
    let outdated: Vec<usize> = outdated.map(|(position, _)| position).collect();
    for &position in &outdated {
        let query = "UPDATE steps SET in_context = 0, message = NULL WHERE id = ?";
        change.execute(query, [chat.steps[position]])?;
    }
    Ok(outdated)
}

/// Stores everything of a step and returns where its message is.
fn store_step(change: &Transaction<'_>, chat: &Chat, step: &Step) -> Result<i64, Problem> {
    let stored = add_step(change, chat.id, step.message.as_ref(), step.item.as_ref())?;
    if let Some(work) = &step.work {
        store_work(change, chat.id, work)?;
    }
    let last = step.message.as_ref().or(chat.messages.last());
    touch(change, chat.id, last)?;
    Ok(stored)
}

/// Notes that something was stored in a chat whose last message is this one.
fn touch(change: &Transaction<'_>, chat: u32, last: Option<&Message>) -> Result<(), Problem> {
    let query = "UPDATE chats SET at = ?, ending = ? WHERE id = ?";
    let ending = to_json(&Ending::of(last));
    change.execute(query, params![now(), ending, chat])?;
    Ok(())
}

fn add_step(
    change: &Transaction<'_>,
    chat: u32,
    message: Option<&Message>,
    item: Option<&Item>,
) -> Result<i64, Problem> {
    let query = "INSERT INTO steps (chat, message, item, in_context) VALUES (?, ?, ?, ?)";
    let in_context = message.is_some();
    let (message, json) = (message.map(to_json), item.map(to_json));
    change.execute(query, params![chat, message, json, in_context])?;
    let step = change.last_insert_rowid();
    if let Some(item) = item {
        search::add(change, chat, step, item)?;
    }
    Ok(step)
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

pub(super) fn from_json<T: DeserializeOwned>(json: &str) -> Result<T, Problem> {
    serde_json::from_str(json).map_err(|error| damaged(&format!("a step of a chat ({error})")))
}

pub(super) fn damaged(what: &str) -> Problem {
    eprintln!("{what} is damaged");
    Problem::HistoryUnavailable
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Round;

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(short_name(" Kapitel\n 1.8  planen "), "Kapitel 1.8 planen");
        let long = short_name(&"Längengrade und ".repeat(9));
        assert_eq!(
            long,
            "Längengrade und Längengrade und Längengrade und Längengrade…"
        );
        assert_eq!(short_name(&"ä".repeat(99)).chars().count(), MAX_NAME);
        let two = |first: usize| short_name(&format!("{} b", "a".repeat(first)));
        assert_eq!(two(MAX_NAME - 2).chars().count(), MAX_NAME);
        assert!(two(MAX_NAME - 2).ends_with(" b"), "it just fits");
        assert_eq!(two(MAX_NAME).chars().count(), MAX_NAME);
        assert!(two(MAX_NAME).ends_with('…'));
        assert_eq!(short_name(" \n"), "");
    }

    #[test]
    fn only_a_question_at_the_end_waits_for_the_teacher() {
        let ending = |text: &str| {
            let round = Round::only_text(text);
            Ending::of(Some(&Message::Model(round)))
        };
        for text in [
            "Passt das?",
            "Passt **das?**",
            "Passt das? 😊\n",
            "(Oder B?)",
        ] {
            assert_eq!(ending(text), Ending::Asks, "{text}");
        }
        for text in ["Was ist das? Ein Globus.", "Fertig.", ""] {
            assert_eq!(ending(text), Ending::Answered, "{text}");
        }
        let asked = Message::Teacher("Passt das?".into());
        assert_eq!(Ending::of(Some(&asked)), Ending::Open);
    }
}
