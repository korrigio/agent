//! What all chats share: the store, which of them work, who watches, and the memory for programs.
//!
//! Everything but the memory is behind one lock, which is only held for a moment. So the window learns each step exactly
//! once and in the right order, also when it opens a chat in the middle of an answer.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{Notify, Semaphore, SemaphorePermit};
use tokio_util::sync::CancellationToken;

use super::added::WaitingFiles;
use super::show::Viewed;
use super::store::{Chat, Ending, Step, Store, short_name};
use super::texts::Texts;
use super::{
    Agent, ChatEntry, ChatState, Conversation, FeedbackAnswer, Item, Live, News, NextMessage,
    Pause, Progress, Waiting, unless_stopped,
};
use crate::ai::Message;
use crate::backup::BackupProblem;
use crate::files::{Class, Problem};

/// Programs of all chats together may use so many gigabytes, which leaves enough of a laptop with 8 for everything else.
/// They run for seconds, while the model thinks for minutes, so nobody waits long.
const MEMORY: usize = 2;

/// The gigabytes that a Python program can use, see `workspace/deno-arguments.json`.
pub const PYTHON: u32 = 1;

/// The gigabytes that a program for pages can use, see `pages::Limits`.
pub const PAGES: u32 = 2;

/// The gigabytes for what the teacher looks at, so that a Python program fits beside it.
pub const TEACHER: u32 = 1;

type Watcher<T> = Box<dyn Fn(T) + Send>;

pub struct State {
    shared: Mutex<Shared>,
    /// First come, first served, so that a program for pages is not kept waiting by many small ones.
    memory: Semaphore,
    /// The document that the teacher looks at.
    pub(super) viewed: Mutex<Viewed>,
    pub(super) waiting: Mutex<WaitingFiles>,
    /// The texts of the files, which nobody but a search needs. So the window and the chats never wait for them.
    pub(super) texts: Arc<Texts>,
    /// Something was added to `ended`.
    pub(super) has_ended: Notify,
}

impl Default for State {
    fn default() -> Self {
        Self {
            shared: Mutex::default(),
            memory: Semaphore::new(MEMORY),
            viewed: Mutex::default(),
            waiting: Mutex::default(),
            texts: Arc::default(),
            has_ended: Notify::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Shared {
    store: Option<Store>,
    running: HashMap<u32, Running>,
    /// Why chats stopped since the app was started.
    pauses: HashMap<u32, Pause>,
    /// What the teacher has written while the agent worked, by chat.
    pub(super) next: HashMap<u32, NextMessage>,
    /// Chats that the teacher did not stop themselves and of which the computer has not told them yet.
    ended: Vec<u32>,
    /// The chat that the window shows.
    open: Option<(u32, Watcher<Progress>)>,
    list: Option<Watcher<Vec<ChatEntry>>>,
}

/// A chat in which the agent works.
struct Running {
    stop: CancellationToken,
    class: Option<u32>,
    live: Live,
}

impl Shared {
    fn store(&mut self) -> Result<&mut Store, Problem> {
        self.store.as_mut().ok_or(Problem::HistoryUnavailable)
    }

    fn idle_store(&mut self, chat: u32) -> Result<&mut Store, Problem> {
        match self.running.contains_key(&chat) {
            true => Err(Problem::AgentWorks),
            false => self.store(),
        }
    }

    pub(super) fn tell(&mut self, chat: u32, step: Progress) {
        if let Some(Running { live, .. }) = self.running.get_mut(&chat) {
            match &step {
                Progress::Text(text) => {
                    live.text += text;
                    live.waiting = None;
                }
                Progress::TextLost | Progress::Item(_) => *live = Live::default(),
                Progress::Waiting(waiting) => live.waiting = *waiting,
                Progress::Now(_) | Progress::Next(_) => {}
            }
        }
        if let Some((open, watcher)) = &self.open
            && *open == chat
        {
            watcher(step);
        }
    }

    /// A file that is just being saved is still finished.
    pub(super) fn stop(&self, chat: u32) {
        if let Some(running) = self.running.get(&chat) {
            running.stop.cancel();
        }
    }

    fn conversation(&mut self, chat: u32) -> Result<Conversation, Problem> {
        let head = self.store()?.head(chat)?;
        let items = self.store()?.items(chat)?;
        let live = self.running.get(&chat).map(|running| running.live.clone());
        let pause = match self.pauses.get(&chat) {
            _ if live.is_some() || head.ending != Ending::Open => None,
            Some(pause) => Some(pause.clone()),
            None => Some(Pause::Interrupted),
        };
        Ok(Conversation {
            choice: head.choice,
            items,
            live,
            pause,
            next: self.next.get(&chat).cloned(),
        })
    }

    /// The agent has begun or ended to work in a chat, or goes on with the next message, or something that was said has changed.
    fn turned(&mut self, chat: u32) {
        if self.open.as_ref().is_some_and(|(open, _)| *open == chat) {
            match self.conversation(chat) {
                Ok(now) => self.tell(chat, Progress::Now(now)),
                Err(problem) => eprintln!("chat {chat} cannot be shown: {problem:?}"),
            }
        }
        self.tell_list();
    }

    fn entries(&mut self) -> Result<Vec<ChatEntry>, Problem> {
        let heads = self.store()?.heads()?.into_iter();
        let entry = |head: super::store::Head| ChatEntry {
            id: head.id,
            class: head.class,
            name: head.name,
            at: head.at,
            state: match head.ending {
                _ if self.running.contains_key(&head.id) => ChatState::Working,
                Ending::Open => ChatState::Paused,
                Ending::Answered => ChatState::Finished,
                Ending::Asks => ChatState::Asks,
            },
            is_new: !head.seen,
        };
        Ok(heads.map(entry).collect())
    }

    fn tell_list(&mut self) {
        if self.list.is_none() {
            return;
        }
        match self.entries() {
            Ok(entries) => {
                if let Some(watcher) = &self.list {
                    watcher(entries);
                }
            }
            Err(problem) => eprintln!("the chats cannot be listed: {problem:?}"),
        }
    }
}

/// The agent works in a chat as long as this exists. However the work ends, also with a panic, the window learns it.
pub struct Working {
    agent: Arc<Agent>,
    chat: u32,
    pub stop: CancellationToken,
    /// Why the chat had stopped before.
    earlier: Option<Pause>,
    /// The teacher learns from the computer how it ended.
    is_news: bool,
    /// The chat is not among the working ones any more.
    has_left: bool,
}

impl Working {
    /// Nothing was done after all, so the chat is as it was before.
    pub fn undone(self) {
        if let Some(pause) = &self.earlier {
            let mut shared = self.agent.shared();
            shared.pauses.insert(self.chat, pause.clone());
        }
    }

    /// The work has ended by itself or was stopped. If a message waits for that, the chat goes on working with it. Both are
    /// decided under one lock, so that no message comes too late to be seen here and too early to begin a work of its own.
    pub fn end_or_go_on(mut self, pause: Option<Pause>) -> Option<(Self, NextMessage)> {
        let agent = self.agent.clone();
        let mut shared = agent.shared();
        let waits = |next: &NextMessage| !next.is_returned;
        if matches!(pause, None | Some(Pause::Stopped))
            && shared.next.get(&self.chat).is_some_and(waits)
            && let Some(next) = shared.next.remove(&self.chat)
        {
            self.earlier = pause;
            // The old one can be used up.
            self.stop = CancellationToken::new();
            if let Some(running) = shared.running.get_mut(&self.chat) {
                running.stop = self.stop.clone();
            }
            return Some((self, next));
        }
        let is_news = pause != Some(Pause::Stopped);
        self.finish(&mut shared, pause, is_news);
        None
    }

    /// The next message is stored, and the agent works on it.
    pub fn goes_on(&self) {
        self.agent.shared().turned(self.chat);
    }

    /// The next message could not be stored, so the work ends after all and the window gets the message back.
    pub fn gives_back(mut self, next: NextMessage, problem: Problem) {
        eprintln!(
            "the next message of chat {} could not be stored: {problem:?}",
            self.chat
        );
        let agent = self.agent.clone();
        let mut shared = agent.shared();
        let next = match shared.next.remove(&self.chat) {
            Some(later) => next.followed_by(later),
            None => next,
        };
        let problem = Some(problem);
        (shared.next).insert(self.chat, NextMessage { problem, ..next });
        let pause = self.earlier.take();
        // Also after stopping: the teacher expects that the agent works on it.
        self.finish(&mut shared, pause, true);
    }

    fn finish(&mut self, shared: &mut Shared, pause: Option<Pause>, is_news: bool) {
        self.is_news = is_news;
        if let Some(pause) = pause {
            shared.pauses.insert(self.chat, pause);
        }
        let marked = shared.store().and_then(|it| it.set_seen(self.chat, false));
        if let Err(problem) = marked {
            eprintln!("chat {} could not be marked as new: {problem:?}", self.chat);
        }
        self.leave(shared);
    }

    fn leave(&mut self, shared: &mut Shared) {
        self.has_left = true;
        shared.running.remove(&self.chat);
        if let Some(next) = shared.next.get_mut(&self.chat) {
            next.is_returned = true;
        }
        // Under the same lock, so that a chat among those that have ended never works.
        if self.is_news {
            shared.ended.push(self.chat);
            self.agent.state.has_ended.notify_one();
        }
        shared.turned(self.chat);
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        if !self.has_left {
            let agent = self.agent.clone();
            self.leave(&mut agent.shared());
        }
    }
}

impl Agent {
    pub(super) fn shared(&self) -> MutexGuard<'_, Shared> {
        let shared = self.state.shared.lock();
        shared.unwrap_or_else(PoisonError::into_inner)
    }

    /// The file service, from which the classes come, has made the app's folder and locked it for this app.
    pub(super) fn open_store(&self, classes: &[Class]) -> Result<(), Problem> {
        let mut shared = self.shared();
        if shared.store.is_none() {
            shared.store = Some(Store::open(&self.data, classes)?);
        }
        Ok(())
    }

    /// Uses the store of the chats. Its steps are short, so they may block.
    pub(super) fn store<T>(
        &self,
        work: impl FnOnce(&mut Store) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        work(self.shared().store()?)
    }

    /// Copies the chats and the calendar as they are at this moment. Nothing is stored in either of them meanwhile. The caller
    /// holds the file service, so that the classes do not change either. Returns the contents of the working folders.
    pub(crate) fn copy_stores(&self, folder: &Path) -> Result<Vec<String>, BackupProblem> {
        let mut shared = self.shared();
        let contents = shared.store()?.copy_to(folder)?;
        self.calendar.copy_to(&folder.join("calendar.db"))?;
        Ok(contents)
    }

    /// Refuses if the agent works in any chat.
    pub(crate) fn check_all_idle(&self) -> Result<(), Problem> {
        match self.shared().running.is_empty() {
            true => Ok(()),
            false => Err(Problem::AgentWorks),
        }
    }

    /// Does what ends the app. Meanwhile nothing is saved, and no chat is at work.
    pub async fn when_idle<T: Send + 'static>(
        self: &Arc<Self>,
        end: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Problem> {
        let agent = self.clone();
        let done = self.files.with(move |files| {
            files.check_settled()?;
            // One can have begun while this waited for the files.
            agent.check_all_idle()?;
            Ok(end())
        });
        done.await
    }

    /// How many chats and dates there are.
    pub(crate) fn count(&self) -> Result<(usize, usize), Problem> {
        let chats = self.store(|store| store.heads())?.len();
        Ok((chats, self.calendar.overview(None)?.events.len()))
    }

    /// Stores a step and tells it to the window.
    pub(super) fn record(&self, chat: &mut Chat, step: Step) -> Result<(), Problem> {
        let mut shared = self.shared();
        let item = step.item.clone();
        let changed = step.choice.map(Item::Changed);
        shared.store()?.add(chat, step)?;
        if let Some(changed) = changed {
            shared.tell(chat.id, Progress::Item(changed));
        }
        if let Some(item) = item {
            let is_seen_elsewhere = matches!(
                item,
                Item::Saved { .. }
                    | Item::TidiedUp { .. }
                    | Item::Remembered { .. }
                    | Item::Forgotten { .. }
                    | Item::StoredNotes
                    | Item::EventChange { .. }
                    | Item::TodoChange { .. }
                    | Item::ChangedYear { .. }
            );
            shared.tell(chat.id, Progress::Item(item));
            if is_seen_elsewhere {
                // The files of the class, the memory, the calendar, what there is to do and the plan of the year are shown beside other chats too.
                shared.tell_list();
            }
        }
        Ok(())
    }

    /// Notes what the teacher has done with the message to Felix that the agent has suggested, and shows it.
    pub fn answer_feedback(&self, chat: u32, answer: FeedbackAnswer) -> Result<(), Problem> {
        let mut shared = self.shared();
        if shared.store()?.answer_feedback(chat, answer)? {
            shared.turned(chat);
        }
        Ok(())
    }

    /// Gives the model shorter messages and tells the teacher about it.
    pub(super) fn replace_context(
        &self,
        chat: &mut Chat,
        messages: Vec<Message>,
    ) -> Result<(), Problem> {
        let mut shared = self.shared();
        shared
            .store()?
            .replace_context(chat, messages, &Item::Shortened)?;
        shared.tell(chat.id, Progress::Item(Item::Shortened));
        Ok(())
    }

    pub(super) fn tell(&self, chat: u32, step: Progress) {
        self.shared().tell(chat, step);
    }

    /// Notes that the agent works in the chat. Only one work at a time in each of them.
    pub(super) fn start(self: &Arc<Self>, chat: u32) -> Result<Working, Problem> {
        self.start_in(&mut self.shared(), chat)
    }

    /// The same for this message of the teacher. If the agent works there already, the message waits, after one that waits
    /// already.
    pub(super) fn start_or_wait(
        self: &Arc<Self>,
        chat: u32,
        message: &NextMessage,
    ) -> Result<Option<Working>, Problem> {
        let mut shared = self.shared();
        let Some(Running { class, .. }) = shared.running.get(&chat) else {
            return self.start_in(&mut shared, chat).map(Some);
        };
        if class.is_none() && !message.places.is_empty() {
            return Err(Problem::Unknown);
        }
        let next = match shared.next.get(&chat) {
            Some(earlier) => earlier.clone().followed_by(message.clone()),
            None => message.clone(),
        };
        next.check_size()?;
        shared.next.insert(chat, next.clone());
        shared.tell(chat, Progress::Next(Some(next)));
        Ok(None)
    }

    fn start_in(self: &Arc<Self>, shared: &mut Shared, chat: u32) -> Result<Working, Problem> {
        let class = shared.idle_store(chat)?.head(chat)?.class;
        let stop = CancellationToken::new();
        let running = Running {
            stop: stop.clone(),
            class,
            live: Live::default(),
        };
        shared.running.insert(chat, running);
        let earlier = shared.pauses.remove(&chat);
        // The teacher has just been there.
        shared.ended.retain(|ended| *ended != chat);
        shared.turned(chat);
        Ok(Working {
            agent: self.clone(),
            chat,
            stop,
            earlier,
            is_news: false,
            has_left: false,
        })
    }

    /// Stops the agent in one chat.
    pub fn stop(&self, chat: u32) {
        self.shared().stop(chat);
    }

    /// Refuses if the agent works in a chat of this class.
    pub(super) fn check_idle(&self, class: u32) -> Result<(), Problem> {
        let shared = self.shared();
        let mut running = shared.running.values();
        match running.any(|running| running.class == Some(class)) {
            true => Err(Problem::AgentWorks),
            false => Ok(()),
        }
    }

    /// Tells the whole chat and then everything that happens in it, until another chat is opened.
    pub async fn open_chat(
        &self,
        chat: u32,
        watcher: impl Fn(Progress) + Send + 'static,
    ) -> Result<(), Problem> {
        self.enter().await?;
        let mut shared = self.shared();
        watcher(Progress::Now(shared.conversation(chat)?));
        shared.open = Some((chat, Box::new(watcher)));
        Ok(())
    }

    /// The teacher has seen how the work in the chat ended. The window says it, because an open chat can be behind another
    /// program.
    pub fn see(&self, chat: u32) -> Result<(), Problem> {
        let mut shared = self.shared();
        if !shared.store()?.head(chat)?.seen {
            shared.store()?.set_seen(chat, true)?;
            shared.tell_list();
        }
        Ok(())
    }

    /// The chats that have ended since the last call and that the teacher has not seen, the newest first.
    pub(super) fn take_news(&self) -> Result<Vec<News>, Problem> {
        let mut shared = self.shared();
        let ended = std::mem::take(&mut shared.ended);
        let mut news = Vec::new();
        for entry in shared.entries()? {
            if ended.contains(&entry.id) && entry.is_new {
                let is_named = shared.store()?.unnamed(entry.id)?.is_none();
                news.push(News {
                    chat: entry.id,
                    name: is_named.then_some(entry.name),
                    state: entry.state,
                });
            }
        }
        Ok(news)
    }

    /// Tells the list of all chats, the newest first, now and after every change.
    pub async fn watch_chats(
        &self,
        watcher: impl Fn(Vec<ChatEntry>) + Send + 'static,
    ) -> Result<(), Problem> {
        self.enter().await?;
        let mut shared = self.shared();
        watcher(shared.entries()?);
        shared.list = Some(Box::new(watcher));
        Ok(())
    }

    /// The name that the teacher gives. Without one the chat keeps the old one.
    pub fn rename(&self, chat: u32, name: &str) -> Result<(), Problem> {
        let name = short_name(name);
        let mut shared = self.shared();
        if !name.is_empty() {
            shared.store()?.rename(chat, &name)?;
            shared.tell_list();
        }
        Ok(())
    }

    /// The name that the model gives.
    pub(super) fn name(&self, chat: u32, name: &str) -> Result<(), Problem> {
        let mut shared = self.shared();
        shared.store()?.name(chat, name)?;
        shared.tell_list();
        Ok(())
    }

    /// Deletes a chat and what the agent kept for it. The teacher's folders stay as they are.
    pub fn delete(&self, chat: u32) -> Result<(), Problem> {
        let mut shared = self.shared();
        let store = shared.idle_store(chat)?;
        let key = store.head(chat)?.key.to_string();
        store.delete(chat)?;
        shared.pauses.remove(&chat);
        let next = shared.next.remove(&chat);
        shared.tell_list();
        drop(shared);
        if let Some(next) = next {
            self.remove_files(&next.file_ids());
        }
        if let Err(problem) = self.calendar.forget_chat(&key) {
            // Nobody can reach what stays there.
            eprintln!("the changes of chat {chat} in the calendar stay: {problem:?}");
        }
        Ok(())
    }

    pub(super) fn assign_idle(&self, chat: u32, class: u32) -> Result<(), Problem> {
        let mut shared = self.shared();
        let store = shared.idle_store(chat)?;
        if store.head(chat)?.class.is_some() {
            return Err(Problem::Failed);
        }
        store.assign(chat, class)?;
        shared.tell_list();
        Ok(())
    }

    pub(super) fn forget_class(&self, class: u32) -> Result<(), Problem> {
        let mut shared = self.shared();
        shared.store()?.forget_class(class)?;
        shared.tell_list();
        Ok(())
    }

    /// Waits until a program with these gigabytes fits beside those of the other chats. It may run as long as the result
    /// exists.
    pub(super) async fn memory(
        &self,
        chat: u32,
        gigabytes: u32,
        stop: &CancellationToken,
    ) -> Result<SemaphorePermit<'_>, Pause> {
        let memory = &self.state.memory;
        if let Ok(free) = memory.try_acquire_many(gigabytes) {
            return Ok(free);
        }
        self.tell(chat, Progress::Waiting(Some(Waiting::Turn)));
        let free = unless_stopped(stop, memory.acquire_many(gigabytes)).await?;
        self.tell(chat, Progress::Waiting(None));
        Ok(free.expect("it is never closed"))
    }

    /// The same for something that the teacher looks at, which belongs to no chat.
    pub(super) async fn memory_for_teacher(&self, gigabytes: u32) -> SemaphorePermit<'_> {
        let free = self.state.memory.acquire_many(gigabytes).await;
        free.expect("it is never closed")
    }

    /// The same for writing down what the teacher says. That needs up to one and a half gigabytes for a few seconds.
    pub(crate) async fn memory_to_write_down(&self) -> SemaphorePermit<'_> {
        self.memory_for_teacher(2).await
    }

    /// The same for reading an answer aloud. The voice needs half a gigabyte while it speaks.
    pub(crate) async fn memory_to_speak(&self) -> SemaphorePermit<'_> {
        self.memory_for_teacher(1).await
    }
}
