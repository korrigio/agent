//! The agent: a chat in which the model works with the teacher's files until its answer is finished.
//!
//! Every step is stored before the next one begins. A chat that stops for any reason, also a crash, goes on from
//! there: calls of tools without a result are done again, which every tool allows.

mod commons;
mod save;
mod shorten;
mod store;
mod tools;

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;

use crate::ai::{self, Ai, Message, Request, Round, Service, Source, ToolResult};
use crate::files::{Class, FileService, Files, Problem};
use crate::pages::Pages;
use crate::workspace::{self, Workspace};
pub use commons::Commons;
use store::{Chat, Step, Store, WorkFile};

/// Always complete: the model has to know how to plan before its first answer, and also after a long chat was shortened.
/// What it needs only for making documents is in `workspace/office/` and is read before the first file.
const INSTRUCTIONS: &str = concat!(
    include_str!("instructions.md"),
    "\n",
    include_str!("teaching.md")
);

/// A longer text of the teacher becomes a file in the working folder, so that it never has to be shortened.
const MAX_MESSAGE_CHARS: usize = 20_000;

/// How often in a row the model may write more than fits into one answer.
const MAX_CUT_OFF: u32 = 2;

const CUT_OFF: &str = "Your last answer was too long and is lost. Work in smaller steps: write long programs \
and texts in several parts.";
const SEARCH_OFF: &str = "Web search is not available with the teacher's account. Go on without it, and say so \
where it matters. Do not guess what you would have looked up.";
const NOT_DONE: &str = "This was not done. The teacher wrote a new message instead.";

/// How long and how large the work may get. Tests use smaller ones.
#[derive(Clone, Copy)]
pub struct Limits {
    /// Pauses before new tries when the service cannot be reached or is overloaded.
    pub waits: [Duration; 4],
    /// Rounds for one message of the teacher.
    pub rounds: u32,
    /// Tokens of one request. Above 272,000 OpenAI charges more, and all models work worse with very long chats.
    pub tokens: u64,
    /// Shortening for less would only cost time.
    pub worth_removing: u64,
    /// For one Python program.
    pub python: workspace::Limits,
    /// All pictures of one request, as they are sent.
    pub picture_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            waits: [2, 10, 30, 60].map(Duration::from_secs),
            rounds: 100,
            tokens: 200_000,
            worth_removing: 50_000,
            python: workspace::Limits {
                time: Duration::from_secs(120),
                ..workspace::Limits::default()
            },
            picture_bytes: 12 * 1024 * 1024,
        }
    }
}

/// One entry of the chat as the teacher sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum Item {
    Teacher {
        text: String,
    },
    Agent {
        text: String,
        sources: Vec<Source>,
        /// HTML from Google that has to be shown unchanged with the text.
        search_suggestions: Option<String>,
    },
    Listed,
    Opened {
        files: Vec<String>,
    },
    Calculated,
    LookedAt {
        file: String,
    },
    Saved {
        description: String,
        files: Vec<String>,
        /// Documents among them whose pages could not be shown to the agent.
        unchecked: Vec<String>,
    },
    SearchedPictures {
        words: String,
    },
    FetchedPicture {
        title: String,
    },
    SearchOff,
    Shortened,
}

/// What the window learns while the agent works.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Progress {
    /// The next piece of the answer that is just being written.
    Text(String),
    /// The text so far does not count: the round failed or was stopped.
    TextLost,
    Item(Item),
    /// The agent waits and then tries again.
    Waiting(ai::Problem),
}

pub type OnProgress<'a> = dyn FnMut(Progress) + Send + 'a;

/// Why the agent stopped before it was finished. The chat can go on in every case.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "problem")]
pub enum Pause {
    /// The teacher stopped it.
    Stopped,
    /// The app was closed or crashed.
    Interrupted,
    TooManySteps,
    Ai(ai::Problem),
    Files(Problem),
}

impl From<ai::Problem> for Pause {
    fn from(problem: ai::Problem) -> Self {
        match problem {
            ai::Problem::Cancelled => Self::Stopped,
            problem => Self::Ai(problem),
        }
    }
}

impl From<Problem> for Pause {
    fn from(problem: Problem) -> Self {
        Self::Files(problem)
    }
}

/// The chat of a class as the window shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    /// The service with which it began and stays.
    pub service: Service,
    pub items: Vec<Item>,
    /// Nothing if the agent has finished or is working.
    pub pause: Option<Pause>,
}

pub struct Agent {
    pub ai: Arc<Ai>,
    pub files: Arc<FileService>,
    pub workspace: Workspace,
    pub pages: Pages,
    pub commons: Commons,
    /// The app's own folder.
    pub data: PathBuf,
    pub limits: Limits,
    pub state: State,
}

/// What the agent remembers while the app runs.
#[derive(Default)]
pub struct State {
    store: Mutex<Option<Store>>,
    working: Mutex<Option<CancellationToken>>,
    pauses: Mutex<HashMap<u32, Pause>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The agent works as long as this exists. Only one chat at a time.
struct Working<'a> {
    agent: &'a Agent,
    stop: CancellationToken,
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        *lock(&self.agent.state.working) = None;
    }
}

impl Agent {
    /// All classes. The window learns them only from here, so the chats are open, and those of an older version converted,
    /// before a class can be changed.
    pub async fn classes(&self) -> Result<Vec<Class>, Problem> {
        let classes = self.files.with(|files| files.classes()).await?;
        if let Err(problem) = self.open_store(&classes) {
            // The classes and their files can be used all the same. The chat says it again.
            eprintln!("the chats cannot be opened: {problem:?}");
        }
        Ok(classes)
    }

    /// The chat of the class, or nothing if there is none.
    pub async fn conversation(&self, class: u32) -> Result<Option<Conversation>, Problem> {
        self.enter(class).await?;
        let Some(chat) = self.store(|store| store.current(class))? else {
            return Ok(None);
        };
        self.show(&chat).map(Some)
    }

    /// Adds a message of the teacher and works until the answer is finished or something is in the way. The first message
    /// of a chat decides with which service it is held.
    pub async fn send(
        &self,
        class: u32,
        text: &str,
        service: Service,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<Conversation, Problem> {
        let working = self.start()?;
        self.enter(class).await?;
        let mut chat = self.store(|store| match store.current(class)? {
            Some(chat) => Ok(chat),
            None => store.create(class, service),
        })?;
        // The services refuse a chat with an open call.
        for call in chat.open_calls() {
            let message = Message::ToolResult(ToolResult {
                call: call.id,
                tool: call.name,
                text: NOT_DONE.into(),
                pictures: Vec::new(),
            });
            self.add(&mut chat, message, None)?;
        }
        let item = Item::Teacher { text: text.into() };
        let step = self.teacher_message(&chat, text, item.clone())?;
        self.store(|store| store.add(&mut chat, step))?;
        on_progress(Progress::Item(item));
        self.work(chat, working, on_progress).await
    }

    /// Goes on with a chat that was paused.
    pub async fn resume(
        &self,
        class: u32,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<Conversation, Problem> {
        let working = self.start()?;
        self.enter(class).await?;
        let chat = self.store(|store| store.current(class))?;
        self.work(chat.ok_or(Problem::Unknown)?, working, on_progress)
            .await
    }

    /// Stops the agent. A file that is just being saved is still finished.
    pub fn stop(&self) {
        if let Some(stop) = &*lock(&self.state.working) {
            stop.cancel();
        }
    }

    pub fn is_working(&self) -> bool {
        lock(&self.state.working).is_some()
    }

    /// Ends the chat of the class, so that the next message begins a new one.
    pub async fn close(&self, class: u32) -> Result<(), Problem> {
        let _working = self.start()?;
        self.enter(class).await?;
        self.store(|store| match store.current(class)? {
            Some(chat) => store.close(chat),
            None => Ok(()),
        })
    }

    fn start(&self) -> Result<Working<'_>, Problem> {
        let mut working = lock(&self.state.working);
        if working.is_some() {
            return Err(Problem::Failed);
        }
        let stop = CancellationToken::new();
        *working = Some(stop.clone());
        Ok(Working { agent: self, stop })
    }

    /// Every way to a chat begins here. Afterwards the store is open, and the class exists.
    async fn enter(&self, class: u32) -> Result<(), Problem> {
        let classes = self.files.with(|files| files.classes()).await?;
        self.open_store(&classes)?;
        let exists = classes.iter().any(|known| known.id == class);
        exists.then_some(()).ok_or(Problem::Unknown)
    }

    /// The file service, from which the classes come, has made the app's folder and locked it for this app.
    fn open_store(&self, classes: &[Class]) -> Result<(), Problem> {
        let mut store = lock(&self.state.store);
        if store.is_none() {
            *store = Some(Store::open(&self.data, classes)?);
        }
        Ok(())
    }

    /// Uses the store of the chats. Its steps are short, so they may block.
    fn store<T>(&self, work: impl FnOnce(&mut Store) -> Result<T, Problem>) -> Result<T, Problem> {
        let mut store = lock(&self.state.store);
        work(store.as_mut().ok_or(Problem::HistoryUnavailable)?)
    }

    fn add(&self, chat: &mut Chat, message: Message, item: Option<Item>) -> Result<(), Problem> {
        let step = Step {
            message: Some(message),
            item,
            work: None,
        };
        self.store(|store| store.add(chat, step))
    }

    fn show(&self, chat: &Chat) -> Result<Conversation, Problem> {
        let pause = match lock(&self.state.pauses).get(&chat.id) {
            Some(pause) => Some(pause.clone()),
            None if chat.is_answered() || self.is_working() => None,
            None => Some(Pause::Interrupted),
        };
        Ok(Conversation {
            service: chat.service,
            items: self.store(|store| store.items(chat))?,
            pause,
        })
    }

    /// The message for the model. A very long text is a file of which the message has the beginning.
    fn teacher_message(&self, chat: &Chat, text: &str, item: Item) -> Result<Step, Problem> {
        let mut step = Step {
            message: Some(Message::Teacher(text.into())),
            item: Some(item),
            work: None,
        };
        if let Some((end, _)) = text.char_indices().nth(MAX_MESSAGE_CHARS) {
            let mut work = chat.work.clone();
            // Not the name of a file and not that of a folder either.
            let is_free = |name: &String| {
                let taken = |path: &String| path.split('/').next() == Some(name.as_str());
                !work.keys().any(taken)
            };
            let mut names = (1..).map(|number| format!("Nachricht {number}.txt"));
            let name = names.find(is_free).expect("there is always a next number");
            let content = self.store(|store| store.put(chat, text.as_bytes()))?;
            work.insert(
                name.clone(),
                WorkFile::new(content, text.len() as u64, None),
            );
            step.message = Some(Message::Teacher(format!(
                "{}\n\n[This is only the beginning. The whole message is \"{name}\" in your working folder. Read all \
                 of it.]",
                &text[..end]
            )));
            step.work = Some(work);
        }
        Ok(step)
    }

    async fn work(
        &self,
        mut chat: Chat,
        working: Working<'_>,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<Conversation, Problem> {
        lock(&self.state.pauses).remove(&chat.id);
        if let Err(pause) = self.rounds(&mut chat, &working.stop, on_progress).await {
            lock(&self.state.pauses).insert(chat.id, pause);
        }
        drop(working);
        self.show(&chat)
    }

    /// Works until the model has said its last word.
    async fn rounds(
        &self,
        chat: &mut Chat,
        stop: &CancellationToken,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<(), Pause> {
        let mut is_current = false;
        let mut cut_off = 0;
        for _ in 0..self.limits.rounds {
            self.do_open_calls(chat, stop, on_progress).await?;
            if chat.is_answered() {
                return Ok(());
            }
            if !is_current {
                self.compare_with_folder(chat).await?;
                is_current = true;
            }
            let changed = shorten::drop_pictures(&mut chat.messages, self.limits.picture_bytes);
            if !changed.is_empty() {
                self.store(|store| store.rewrite(chat, &changed))?;
            }
            if shorten::tokens(&chat.messages) > self.limits.tokens && self.can_be_shortened(chat) {
                self.shorten(chat, stop, on_progress).await?;
            }
            match self.ask(chat, None, stop, on_progress).await {
                Ok(round) => {
                    cut_off = 0;
                    let item = (!round.text.is_empty()).then(|| Item::Agent {
                        text: round.text.clone(),
                        sources: round.sources.clone(),
                        search_suggestions: round.search_suggestions.clone(),
                    });
                    self.add(chat, Message::Model(round), item.clone())?;
                    if let Some(item) = item {
                        on_progress(Progress::Item(item));
                    }
                }
                Err(Pause::Ai(ai::Problem::TooLong)) if self.can_be_shortened(chat) => {
                    self.shorten(chat, stop, on_progress).await?;
                }
                Err(Pause::Ai(ai::Problem::CutOff)) if cut_off < MAX_CUT_OFF => {
                    cut_off += 1;
                    self.add(chat, Message::App(CUT_OFF.into()), None)?;
                }
                Err(pause) => return Err(pause),
            }
        }
        self.do_open_calls(chat, stop, on_progress).await?;
        match chat.is_answered() {
            true => Ok(()),
            false => Err(Pause::TooManySteps),
        }
    }

    async fn do_open_calls(
        &self,
        chat: &mut Chat,
        stop: &CancellationToken,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<(), Pause> {
        for call in chat.open_calls() {
            let done = self.use_tool(chat, &call, stop).await?;
            let step = Step {
                message: Some(Message::ToolResult(ToolResult {
                    call: call.id,
                    tool: call.name,
                    text: done.text,
                    pictures: done.pictures,
                })),
                item: done.item.clone(),
                work: done.work,
            };
            self.store(|store| store.add(chat, step))?;
            if let Some(item) = done.item {
                on_progress(Progress::Item(item));
            }
        }
        Ok(())
    }

    /// Asks for the next round. `request` replaces the tools: the model shall only write a text, which the teacher does not
    /// see.
    async fn ask(
        &self,
        chat: &mut Chat,
        request: Option<&str>,
        stop: &CancellationToken,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<Round, Pause> {
        let tools = match request {
            None => tools::tools(),
            Some(_) => Vec::new(),
        };
        let mut waits = self.limits.waits.iter();
        let mut failed = false;
        loop {
            // Only for this request. It never becomes a part of the chat.
            if let Some(request) = request {
                chat.messages.push(Message::App(request.into()));
            }
            let asked = {
                let mut on_text = |text: &str| {
                    if request.is_none() {
                        on_progress(Progress::Text(text.into()));
                    }
                };
                let request = Request {
                    chat: chat.key,
                    instructions: INSTRUCTIONS,
                    messages: &chat.messages,
                    tools: &tools,
                    web_search: chat.web_search && request.is_none(),
                };
                self.ai
                    .round(chat.service, &request, &mut on_text, stop)
                    .await
            };
            if request.is_some() {
                chat.messages.pop();
            }
            let problem = match asked {
                Ok(round) => return Ok(round),
                Err(problem) => problem,
            };
            on_progress(Progress::TextLost);
            let wait = match problem {
                ai::Problem::SearchUnavailable if chat.web_search => {
                    self.store(|store| store.turn_search_off(chat))?;
                    self.add(chat, Message::App(SEARCH_OFF.into()), Some(Item::SearchOff))?;
                    on_progress(Progress::Item(Item::SearchOff));
                    continue;
                }
                ai::Problem::Unreachable | ai::Problem::Overloaded | ai::Problem::RateLimited => {
                    waits.next()
                }
                // Something nobody expected. Once more can help, more often would only cost money.
                ai::Problem::Failed if !failed => {
                    failed = true;
                    waits.next()
                }
                _ => None,
            };
            let wait = *wait.ok_or(problem)?;
            on_progress(Progress::Waiting(problem));
            unless_stopped(stop, tokio::time::sleep(wait)).await?;
        }
    }

    fn can_be_shortened(&self, chat: &Chat) -> bool {
        shorten::removable(&chat.messages) >= self.limits.worth_removing
    }

    async fn shorten(
        &self,
        chat: &mut Chat,
        stop: &CancellationToken,
        on_progress: &mut OnProgress<'_>,
    ) -> Result<(), Pause> {
        let notes = self.ask(chat, Some(shorten::NOTES_REQUEST), stop, on_progress);
        let notes = match notes.await {
            Ok(round) => Some(round.text),
            // Then it has to work without them. The conversation and the files are safe in any case.
            Err(Pause::Ai(ai::Problem::TooLong | ai::Problem::CutOff)) => None,
            Err(pause) => return Err(pause),
        };
        let messages = shorten::shortened(chat, notes.as_deref());
        self.store(|store| store.replace_context(chat, messages, &Item::Shortened))?;
        on_progress(Progress::Item(Item::Shortened));
        Ok(())
    }

    /// Takes over what the teacher changed in the files of the working folder, and tells the model.
    async fn compare_with_folder(&self, chat: &mut Chat) -> Result<(), Pause> {
        let mut work = chat.work.clone();
        let mut notes = Vec::new();
        for (path, file) in &chat.work {
            let Some(base) = &file.base else { continue };
            let opened = match self.open(chat, path).await {
                Ok(opened) => opened,
                Err(Problem::Missing(_) | Problem::NotAllowed(_)) => {
                    if file.is_saved() {
                        work.remove(path);
                        notes.push(format!("{path} is no longer in the teacher's folders."));
                    } else if let Some(file) = work.get_mut(path) {
                        file.base = None;
                        notes.push(format!(
                            "{path} is no longer in the teacher's folders. Your unsaved version is still here."
                        ));
                    }
                    continue;
                }
                // Something with this one file or its folder. Opening and saving look at it again.
                Err(
                    Problem::Open(_)
                    | Problem::TooLarge(_)
                    | Problem::FolderUnreadable(_)
                    | Problem::Failed,
                ) => continue,
                Err(problem) => return Err(problem.into()),
            };
            if opened.version == *base {
                continue;
            }
            if opened.version == file.content {
                // The app ended just after saving it.
                if let Some(file) = work.get_mut(path) {
                    file.base = Some(opened.version);
                }
            } else if file.is_saved() {
                let content = self.store(|store| store.put(chat, &opened.file.bytes))?;
                let size = opened.file.bytes.len() as u64;
                work.insert(
                    path.clone(),
                    WorkFile::new(content.clone(), size, Some(content)),
                );
                notes.push(format!(
                    "{path} was changed outside this chat. Your working folder has the new version. Read it again before \
                     you change it."
                ));
            } else {
                notes.push(format!(
                    "{path} was changed outside this chat, and you have an unsaved version of it. Open it again and \
                     put your changes into the new version."
                ));
            }
        }
        if work != chat.work || !notes.is_empty() {
            let step = Step {
                message: (!notes.is_empty()).then(|| Message::App(notes.join("\n"))),
                item: None,
                work: Some(work),
            };
            self.store(|store| store.add(chat, step))?;
        }
        Ok(())
    }

    /// Opens a file of the chat's class.
    async fn open(&self, chat: &Chat, path: &str) -> Result<crate::files::Opened, Problem> {
        let (class, path) = (chat.class, path.to_owned());
        self.files
            .with(move |files: &mut Files| files.open_file(class, &path))
            .await
    }
}

/// Does the work unless the teacher stops it before or meanwhile.
async fn unless_stopped<T>(
    stop: &CancellationToken,
    work: impl Future<Output = T>,
) -> Result<T, Pause> {
    tokio::select! {
        biased;
        () = stop.cancelled() => Err(Pause::Stopped),
        done = work => Ok(done),
    }
}
