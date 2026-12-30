//! The agent: a chat in which the model works with the teacher's files until its answer is finished.
//!
//! Every step is stored before the next one begins. A chat that stops for any reason, also a crash, goes on from
//! there: calls of tools without a result are done again, which every tool allows.
//!
//! Several chats work at the same time. Each one works on its own, and the window only watches: `shared.rs` has what all
//! of them use together.

mod added;
mod commons;
mod curricula;
mod earlier;
mod events;
mod handover;
mod lesson;
mod lessons;
mod name;
mod news;
mod next;
mod notes;
mod passages;
mod pdfs;
mod places;
mod proposal;
mod reach;
mod report;
mod save;
mod search;
mod shared;
mod shorten;
mod show;
mod store;
mod templates;
mod texts;
mod tidy;
mod todos;
mod tools;
mod upcoming;
mod year;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;

use crate::ai::{self, Ai, Choice, Message, Request, Round, Source, ToolResult};
use crate::calendar::{Calendar, CalendarEvent, Part, Todo};
use crate::files::{
    Class, ClassKind, FileService, Files, Opened, Problem, Version, teaches, version_of,
};
use crate::official::Official;
use crate::pages::Pages;
use crate::settings::{Settings, SettingsFile, Wording};
use crate::workspace::{self, Workspace};
pub use added::{Added, Chosen, Refusal, Refused, SentFile, WaitingFile};
pub use commons::Commons;
pub(crate) use curricula::MAX_BYTES as MAX_CURRICULUM_BYTES;
pub use curricula::{
    ClassCurricula, Curriculum, CurriculumProblem, ENDINGS as CURRICULUM_ENDINGS, Level,
};
pub use handover::{ChatOrigin, HandedOver, Receiver, Taken};
pub use lesson::{ENDING as LESSON_ENDING, LessonProblem, file_name as lesson_name};
pub use news::News;
pub use next::NextMessage;
pub(crate) use notes::words;
pub use notes::{Note, Place, Section, SuggestedNote};
pub(crate) use passages::is_divided;
pub use pdfs::PdfOfDocument;
pub use places::MarkedPlace;
pub use report::{FeedbackAnswer, SuggestedFeedback};
pub use search::{FoundChat, FoundMessage};
pub use shared::State;
use shared::Working;
pub(crate) use show::address;
pub use show::{Comparison, Content, Document, Drawing, DrawnPage, Unshown};
pub(crate) use store::FORMAT as CHATS_FORMAT;
use store::{Chat, Contents, Enclosed, Step, WorkFile, short_name};
pub use templates::{ENDINGS as TEMPLATE_ENDINGS, Template, TemplateKind, TemplateProblem};
use tools::BelongsTo;
pub use upcoming::{
    ChosenFile, Mark, MarkedDates, MarkedWeek, Preparation, Readiness, SavedFile, Situation,
    Upcoming,
};
pub use year::{ChangedSequence, SavedYear, SchoolYear, SequenceBefore, YearDifference};

/// For a class. Always complete: the model has to know how to plan before its first answer, and also after a long chat was shortened.
/// What it needs only for making documents is in `workspace/office/` and is read before the first file.
const INSTRUCTIONS: &str = concat!(
    include_str!("instructions.md"),
    "\n",
    include_str!("class.md"),
    "\n",
    include_str!("teaching.md")
);
/// For an area: what holds everywhere, and how to help with this work instead of how to plan teaching.
const INSTRUCTIONS_FOR_AREA: &str = concat!(
    include_str!("instructions.md"),
    "\n",
    include_str!("area.md")
);

/// For a chat without a class: how to teach, and what it reaches of all classes and areas.
const INSTRUCTIONS_WITHOUT_CLASS: &str = concat!(
    include_str!("instructions.md"),
    "\n",
    include_str!("class.md"),
    "\n",
    include_str!("teaching.md"),
    "\n",
    include_str!("general.md")
);

/// A longer text of the teacher becomes a file in the working folder, so that it never has to be shortened.
const MAX_MESSAGE_CHARS: usize = 20_000;

/// The agent's own answers stay up to this length after shortening, the newest first. Older ones are only left in the notes.
const MAX_ANSWERS: usize = 100_000;

/// How often in a row the model may write more than fits into one answer.
const MAX_CUT_OFF: u32 = 2;

const CUT_OFF: &str = "Your last answer was too long and is lost. Work in smaller steps: write long programs \
and texts in several parts.";
const SEARCH_OFF: &str = "Web search is not available with the teacher's account. Go on without it, and say so \
where it matters. Do not guess what you would have looked up.";
const WITHOUT_CLASS: &str =
    "It belongs to no class and no area, see \"This chat belongs to no class\".";
/// For the chat and for documents. What the teacher has chosen comes before it.
const WORDING: &str = "This is for your messages and for every document. When the teacher wants another form in this \
chat, use that one. Existing texts and quotes keep their wording when you work on such a file. Do not talk about this \
on your own.";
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
    /// After so long a search in the files reads no more of them for now.
    pub reading: Duration,
    /// For one Python program.
    pub python: workspace::Limits,
    /// All pictures of one request, as they are sent.
    pub picture_bytes: usize,
    /// Between the end of the work in a chat and the message of the computer about it.
    pub before_news: Duration,
    /// Between two messages of the computer.
    pub after_news: Duration,
}

/// How long a chat may get with its model, in tokens.
#[derive(Clone, Copy)]
struct Room {
    tokens: u64,
    /// The agent's own answers that stay, in characters.
    answers: usize,
    /// Shortening has to remove at least so much.
    worth_removing: u64,
}

impl Limits {
    /// The limits of the app, or less if the model reads less. A quarter stays free for its answer.
    fn room(&self, context: Option<u32>) -> Room {
        let fits = context.map_or(u64::MAX, |context| u64::from(context) / 4 * 3);
        let tokens = self.tokens.min(fits);
        Room {
            tokens,
            // As many characters as tokens: about a third of the room.
            answers: usize::try_from(fits).map_or(MAX_ANSWERS, |fits| fits.min(MAX_ANSWERS)),
            worth_removing: self.worth_removing.min(tokens / 4),
        }
    }
}

impl Room {
    fn can_be_shortened(self, chat: &Chat) -> bool {
        shorten::removable(&chat.messages) >= self.worth_removing
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            waits: [2, 10, 30, 60].map(Duration::from_secs),
            rounds: 100,
            tokens: 200_000,
            worth_removing: 50_000,
            reading: Duration::from_secs(300),
            python: workspace::Limits {
                time: Duration::from_secs(120),
                ..workspace::Limits::default()
            },
            picture_bytes: 12 * 1024 * 1024,
            before_news: Duration::from_secs(2),
            after_news: Duration::from_secs(20),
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
        /// What the teacher has marked in documents and writes about.
        #[serde(default)]
        places: Vec<MarkedPlace>,
        /// What the teacher has added to the message.
        #[serde(default)]
        files: Vec<SentFile>,
        /// The chat in another class whose content the teacher uses here again.
        #[serde(default)]
        origin: Option<ChatOrigin>,
    },
    Agent {
        text: String,
        sources: Vec<Source>,
        /// HTML from Google that has to be shown unchanged with the text.
        search_suggestions: Option<String>,
    },
    Listed,
    Opened {
        /// Files of the class.
        files: Vec<String>,
        /// Files that the teacher has added to the chat. The window has nowhere to show them.
        #[serde(default)]
        added: Vec<String>,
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
    /// The agent has searched in the texts of the files of the class.
    SearchedFiles {
        words: String,
    },
    /// The agent has searched in the other chats of its class.
    SearchedChats {
        words: String,
    },
    /// The agent has read what was said in the chat with this name.
    ReadChat {
        name: String,
    },
    /// The agent has compared the files of the class to find copies.
    Compared,
    /// A better order for the folders, which waits until the teacher agrees.
    Planned(tidy::Plan),
    /// The last plan was carried out: so many files got another place or name, and so many copies were removed.
    TidiedUp {
        moved: u32,
        removed: u32,
    },
    SearchedPictures {
        words: String,
    },
    FetchedPicture {
        title: String,
    },
    /// The agent has stored this line in its memory.
    Remembered {
        text: String,
    },
    /// These lines are out of date, and the agent has deleted them.
    Forgotten {
        texts: Vec<String>,
    },
    /// What the agent would like to remember, which waits until the teacher agrees.
    SuggestedNotes {
        notes: Vec<SuggestedNote>,
    },
    /// The last suggestion is in the memory now.
    StoredNotes,
    /// The agent has changed the calendar with one call. Each date in `before` was replaced by the one at the same place in `after`, or is
    /// gone if there is none. The others in `after` are new.
    EventChange {
        /// With this number it can be taken back.
        change: u32,
        before: Vec<CalendarEvent>,
        after: Vec<CalendarEvent>,
    },
    /// The agent has changed what the teacher has to do, with one call. Those only in `after` are new, and those only in `before` are
    /// gone. One that was changed is in both, at the same place, and has another number.
    TodoChange {
        /// With this number it can be taken back.
        change: u32,
        before: Vec<Todo>,
        after: Vec<Todo>,
    },
    /// The agent has changed the plan of this class for a school year.
    ChangedYear {
        /// With this number it can be taken back.
        change: u32,
        class: u32,
        difference: YearDifference,
    },
    /// Only in chats from before version 1.4: a plan that waited until the teacher agreed.
    SuggestedYear(YearDifference),
    /// Only there too: it became the plan.
    StoredYear,
    /// The agent makes a document in the look of this template.
    UsedTemplate {
        name: String,
    },
    /// Without words the agent has read the table of contents.
    SearchedCurriculum {
        title: String,
        words: String,
    },
    ReadCurriculum {
        title: String,
        first: u32,
        last: u32,
        /// A curriculum from a text file only has parts.
        is_paged: bool,
    },
    /// A message to Felix, which only a click of the teacher sends. There is at most one in a chat.
    SuggestedFeedback(SuggestedFeedback),
    /// The service does not search the web in this chat.
    SearchOff {
        /// Because Google's free plan has no search. A chat from before the app kept this does not say it.
        #[serde(default)]
        free: bool,
    },
    Shortened,
    /// From here on the agent works with another model or another thoroughness, because the teacher wanted it.
    Changed(Choice),
}

/// What the window learns about the chat that is open.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Progress {
    /// The whole chat as it is now: at first, and whenever the agent begins or ends to work.
    Now(Conversation),
    /// The next piece of the answer that is just being written.
    Text(String),
    /// The text so far does not count: the round failed or was stopped.
    TextLost,
    Item(Item),
    /// What the agent waits for from now on. Nothing if it goes on.
    Waiting(Option<Waiting>),
    /// The message that waits for the end of the work from now on. Nothing if the window took it. When it goes out, the whole chat
    /// is told.
    Next(Option<NextMessage>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Waiting {
    /// The AI service has a problem that should pass. The agent tries again.
    Service,
    /// Other chats use the memory that the next program needs.
    Turn,
    /// The app reads files of the class that it does not know yet, to search in them.
    Reading,
}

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

/// A chat as the window shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    /// What the agent works with. For the next message the teacher can choose something else.
    pub choice: Choice,
    pub items: Vec<Item>,
    /// Nothing if the agent does not work in it.
    pub live: Option<Live>,
    /// Nothing if the agent has finished or is working.
    pub pause: Option<Pause>,
    /// Goes out when the agent has finished, or belongs into the message field again.
    pub next: Option<NextMessage>,
}

/// What is not stored yet of a chat in which the agent works.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    /// The beginning of the answer that is just being written.
    pub text: String,
    pub waiting: Option<Waiting>,
}

/// A chat in the list of all chats.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatEntry {
    pub id: u32,
    pub class: Option<u32>,
    pub name: String,
    /// When something happened in it for the last time, in seconds since 1970. Nothing for an old chat.
    pub at: Option<u32>,
    pub state: ChatState,
    /// The agent has stopped, and the teacher has not seen it yet.
    pub is_new: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ChatState {
    Working,
    /// The answer ends with a question to the teacher.
    Asks,
    Paused,
    Finished,
}

/// Opens the chats in this folder once, which makes or converts them, and says how many there are.
pub(crate) fn try_open_chats(data: &Path, classes: &[Class]) -> Result<usize, Problem> {
    store::Store::open(data, classes)?.checked_count()
}

/// What a new chat is for, besides its first message.
#[derive(Clone, Debug, Default, Deserialize, Type)]
pub struct Background {
    /// These lessons or this exam of its class.
    pub prepares: Vec<Part>,
    /// It continues a chat of another class.
    pub origin: Option<ChatOrigin>,
}

/// The rest of the work after a message of the teacher was stored. Dropping it is like a crash: the chat can go on later.
pub type Work = Pin<Box<dyn Future<Output = ()> + Send>>;

pub struct Agent {
    pub ai: Arc<Ai>,
    pub files: Arc<FileService>,
    pub workspace: Workspace,
    pub pages: Pages,
    pub commons: Commons,
    pub calendar: Calendar,
    /// The sites of the states with their curricula.
    pub official: Official,
    /// The app's own folder.
    pub data: PathBuf,
    pub limits: Limits,
    pub state: State,
}

impl Agent {
    /// All classes. The window learns them only from here, so the chats are open, and those of an older version converted,
    /// before a class can be changed.
    pub async fn classes(&self) -> Result<Vec<Class>, Problem> {
        let classes = self.files.with(|files| files.classes()).await?;
        if let Err(problem) = self.open_store(&classes) {
            // The classes and their files can be used all the same. The list of the chats says it again.
            eprintln!("the chats cannot be opened: {problem:?}");
        }
        if let Err(problem) = self.calendar.open(&classes) {
            // Everything else works without it. Its page says it again.
            eprintln!("the calendar cannot be opened: {problem:?}");
        }
        Ok(classes)
    }

    /// Forgets a class, its dates and lessons and what the agent remembers about it. Its files stay where they are, and its chats go on
    /// without a class.
    pub async fn remove_class(&self, class: u32) -> Result<(), Problem> {
        self.check_idle(class)?;
        self.files
            .with(move |files| files.remove_class(class))
            .await?;
        if let Err(problem) = self.forget_class(class) {
            // The next start does it.
            eprintln!("the chats of the removed class {class} still belong to it: {problem:?}");
        }
        if let Err(problem) = self.calendar.forget_class(class) {
            eprintln!(
                "the dates and lessons of the removed class {class} are still there: {problem:?}"
            );
        }
        Ok(())
    }

    /// Takes a folder out of a class. Its files stay where they are.
    pub async fn unlink_folder(&self, class: u32, name: String) -> Result<(), Problem> {
        self.check_idle(class)?;
        self.files
            .with(move |files| files.unlink_folder(class, &name))
            .await
    }

    /// Begins a chat with a message of the teacher.
    pub async fn begin(
        self: &Arc<Self>,
        class: Option<u32>,
        choice: Choice,
        text: &str,
        places: Vec<MarkedPlace>,
        files: &[u32],
        background: Background,
    ) -> Result<(u32, Work), Problem> {
        let Background { prepares, origin } = background;
        match class {
            // Later it is only logged that the chat does not prepare anything.
            Some(class) if !prepares.is_empty() || origin.is_some() => {
                self.check_teaching(class).await?;
            }
            Some(class) => self.check_known(class).await?,
            None => drop(self.enter().await?),
        }
        let mut chat = Chat::new(class, choice);
        // Its first message does not have to say what it is about, but the name of the first chat does.
        let origin = origin.map(ChatOrigin::checked);
        let known = origin.as_ref().map(|origin| origin.chat.clone());
        let known = known.filter(|name| !name.is_empty());
        let step = self.teacher_message(&chat, text, places, files, origin)?;
        let name = known.clone().unwrap_or_else(|| short_name(text));
        self.store(|store| store.create(&mut chat, step, &name, known.is_some()))?;
        self.remove_files(files);
        if !prepares.is_empty()
            && let Err(problem) = self.prepare(chat.id, &prepares, true).await
        {
            // The chat goes on without it, and the teacher can choose the lesson again beside its name.
            eprintln!(
                "chat {} does not know what it prepares: {problem:?}",
                chat.id
            );
        }
        let working = self.start(chat.id)?;
        Ok((chat.id, Box::pin(self.clone().work(chat, working))))
    }

    /// Adds a message of the teacher to a chat. From then on the agent works with this choice. While it still works on something
    /// else, the message waits, and there is nothing more to do here.
    pub async fn send(
        self: &Arc<Self>,
        chat: u32,
        choice: Choice,
        text: &str,
        places: Vec<MarkedPlace>,
        files: &[u32],
    ) -> Result<Work, Problem> {
        self.enter().await?;
        let message = NextMessage {
            text: text.into(),
            choice,
            places,
            files: self.describe_waiting(files)?,
            is_returned: false,
            problem: None,
        };
        message.check_size()?;
        match self.start_or_wait(chat, &message)? {
            Some(working) => self.go_on(working, |agent| agent.store_message(chat, message)),
            None => Ok(Box::pin(async {})),
        }
    }

    fn store_message(&self, chat: u32, message: NextMessage) -> Result<Chat, Problem> {
        let files = message.file_ids();
        let NextMessage {
            text,
            choice,
            places,
            ..
        } = message;
        let mut chat = self.store(|store| store.chat(chat))?;
        let mut step = self.teacher_message(&chat, &text, places, &files, None)?;
        // The services refuse a chat with an open call.
        for call in chat.open_calls() {
            let message = Message::ToolResult(ToolResult {
                call: call.id,
                tool: call.name,
                text: NOT_DONE.into(),
                pictures: Vec::new(),
                problem: Some("nicht ausgeführt".into()),
            });
            self.add(&mut chat, message, None)?;
        }
        step.choice = Some(choice).filter(|choice| *choice != chat.choice);
        self.record(&mut chat, step)?;
        self.remove_files(&files);
        Ok(chat)
    }

    /// Goes on with a chat that was paused, from now on with this choice.
    pub async fn resume(self: &Arc<Self>, chat: u32, choice: Choice) -> Result<Work, Problem> {
        self.enter().await?;
        let working = self.start(chat)?;
        self.go_on(working, |agent| agent.chosen(chat, choice))
    }

    /// Works in a chat as soon as it is prepared. If that fails, it stays as it was before.
    fn go_on(
        self: &Arc<Self>,
        working: Working,
        prepare: impl FnOnce(&Self) -> Result<Chat, Problem>,
    ) -> Result<Work, Problem> {
        match prepare(self) {
            Ok(chat) => Ok(Box::pin(self.clone().work(chat, working))),
            Err(problem) => {
                working.undone();
                Err(problem)
            }
        }
    }

    /// The chat, which from now on works with this choice.
    fn chosen(&self, chat: u32, choice: Choice) -> Result<Chat, Problem> {
        let mut chat = self.store(|store| store.chat(chat))?;
        if choice != chat.choice {
            // Without a message, so that open calls stay the last thing that the model said.
            let step = Step {
                choice: Some(choice),
                ..Step::default()
            };
            self.record(&mut chat, step)?;
        }
        Ok(chat)
    }

    /// Gives a chat without a class one. From then on the agent reaches the folders of this class.
    pub async fn assign(&self, chat: u32, class: u32) -> Result<(), Problem> {
        self.check_known(class).await?;
        self.assign_idle(chat, class)
    }

    async fn check_known(&self, class: u32) -> Result<(), Problem> {
        let mut classes = self.enter().await?.into_iter();
        match classes.any(|known| known.id == class) {
            true => Ok(()),
            false => Err(Problem::Unknown),
        }
    }

    /// This is a class and no area. Unlike `check_class` it does not need the calendar.
    async fn check_teaching(&self, class: u32) -> Result<(), Problem> {
        teaches(&self.enter().await?, class)
    }

    /// Every way to a chat begins here. Afterwards the store is open.
    async fn enter(&self) -> Result<Vec<Class>, Problem> {
        let classes = self.files.with(|files| files.classes()).await?;
        self.open_store(&classes)?;
        Ok(classes)
    }

    fn add(&self, chat: &mut Chat, message: Message, item: Option<Item>) -> Result<(), Problem> {
        let step = Step {
            message: Some(message),
            item,
            ..Step::default()
        };
        self.record(chat, step)
    }

    /// Stores a content of the chat's working folder.
    fn put(&self, chat: &Chat, bytes: &[u8]) -> Result<Version, Problem> {
        Contents::of(&self.data, &chat.key).put(bytes)
    }

    fn content(&self, chat: &Chat, version: &str) -> Result<Vec<u8>, Problem> {
        Contents::of(&self.data, &chat.key).read(version)
    }

    /// The message for the model. A very long text is a file of which the message has the beginning. What the teacher has
    /// marked and added is explained when the work begins.
    fn teacher_message(
        &self,
        chat: &Chat,
        text: &str,
        places: Vec<MarkedPlace>,
        files: &[u32],
        origin: Option<ChatOrigin>,
    ) -> Result<Step, Problem> {
        if chat.class.is_none() && !places.is_empty() {
            return Err(Problem::Unknown);
        }
        let files = self.waiting_files(files)?;
        let mut contents: Vec<&[u8]> = files.iter().map(|file| file.bytes()).collect();
        let mut work = chat.work.clone();
        let sent = added::put_into(&mut work, &files);
        let mut message = Message::Teacher(text.into());
        if let Some((end, _)) = text.char_indices().nth(MAX_MESSAGE_CHARS) {
            // Not the name of a file and not that of a folder either.
            let is_free = |name: &String| {
                let taken = |path: &String| path.split('/').next() == Some(name.as_str());
                !work.keys().any(taken)
            };
            let mut names = (1..).map(|number| format!("Nachricht {number}.txt"));
            let name = names.find(is_free).expect("there is always a next number");
            contents.push(text.as_bytes());
            let content = version_of(text.as_bytes());
            work.insert(
                name.clone(),
                WorkFile::new(content, text.len() as u64, None),
            );
            let beginning = format!(
                "{}\n\n[This is only the beginning. The whole message is \"{name}\" in your working folder. Read all \
                 of it.]",
                &text[..end]
            );
            message = Message::Teacher(beginning.into());
        }
        if !contents.is_empty() && (tools::check(&work).is_err() || !added::has_room(&work)) {
            return Err(Problem::ChatFull);
        }
        for content in &contents {
            self.put(chat, content)?;
        }
        Ok(Step {
            message: Some(message),
            item: Some(Item::Teacher {
                text: text.into(),
                places: places::checked(places),
                files: sent,
                origin,
            }),
            work: (!contents.is_empty()).then_some(work),
            choice: None,
        })
    }

    /// Tells the model what the teacher has marked and added in the messages that it has not seen yet, and from where the chat comes.
    async fn explain_enclosed(
        &self,
        chat: &mut Chat,
        stop: &CancellationToken,
    ) -> Result<(), Pause> {
        for enclosed in self.store(|store| store.enclosed(chat))? {
            let Enclosed {
                position,
                places,
                files,
                origin,
            } = enclosed;
            let (mut note, mut pictures) = match places.is_empty() {
                true => (String::new(), Vec::new()),
                false => self.describe_places(chat, &places, stop).await?,
            };
            if !files.is_empty() {
                if !note.is_empty() {
                    note += "\n\n";
                }
                let taken: usize = pictures.iter().map(|one| one.sent_bytes()).sum();
                let taken = taken + shorten::unseen_pictures(&chat.messages);
                // The other half is for what the agent looks at before its next answer.
                let room = (self.limits.picture_bytes / 2).saturating_sub(taken);
                self.describe_added(chat, &files, room, &mut note, &mut pictures)?;
            }
            if let Some(origin) = origin {
                note = match note.as_str() {
                    "" => origin.describe(),
                    others => format!("{}\n\n{others}", origin.describe()),
                };
            }
            if let Message::Teacher(said) = &mut chat.messages[position] {
                (said.note, said.pictures) = (note, pictures);
            }
            self.store(|store| store.rewrite(chat, &[position]))?;
        }
        Ok(())
    }

    /// Works on the message of the teacher, and then on what they have written meanwhile.
    async fn work(self: Arc<Self>, mut chat: Chat, mut working: Working) {
        loop {
            let ended = self.work_once(&mut chat, &working).await;
            let Some((going_on, next)) = working.end_or_go_on(ended.err()) else {
                return;
            };
            working = going_on;
            match self.store_message(chat.id, next.clone()) {
                Ok(now) => {
                    chat = now;
                    working.goes_on();
                }
                Err(problem) => return working.gives_back(next, problem),
            }
        }
    }

    async fn work_once(&self, chat: &mut Chat, working: &Working) -> Result<(), Pause> {
        // The name comes beside the work, and nobody waits for it.
        let (id, model) = (chat.id, chat.choice.model);
        let naming = async {
            self.give_name(id, model, &working.stop).await;
            std::future::pending().await
        };
        tokio::select! {
            ended = self.rounds(chat, &working.stop) => ended,
            ended = naming => ended,
        }
    }

    /// Works until the model has said its last word.
    async fn rounds(&self, chat: &mut Chat, stop: &CancellationToken) -> Result<(), Pause> {
        let class = match chat.class {
            Some(id) => Some(self.files.with(move |files| files.class(id)).await?),
            None => None,
        };
        chat.is_area = (class.as_ref()).is_some_and(|class| class.kind == ClassKind::Area);
        let instructions = self.instructions(chat, class.as_ref()).await?;
        let room = self.room(chat).await?;
        let mut is_current = false;
        let mut cut_off = 0;
        for _ in 0..self.limits.rounds {
            self.do_open_calls(chat, stop).await?;
            if chat.is_answered() {
                return Ok(());
            }
            if !is_current {
                self.compare_with_folder(chat).await?;
                self.explain_enclosed(chat, stop).await?;
                is_current = true;
            }
            let changed = shorten::drop_pictures(&mut chat.messages, self.limits.picture_bytes);
            if !changed.is_empty() {
                self.store(|store| store.rewrite(chat, &changed))?;
            }
            if shorten::tokens(&chat.messages) > room.tokens && room.can_be_shortened(chat) {
                self.shorten(chat, &instructions, room, stop).await?;
            }
            match self.ask(chat, &instructions, None, stop).await {
                Ok(round) => {
                    cut_off = 0;
                    let item = (!round.text.is_empty()).then(|| Item::Agent {
                        text: round.text.clone(),
                        sources: round.sources.clone(),
                        search_suggestions: round.search_suggestions.clone(),
                    });
                    self.add(chat, Message::Model(round), item)?;
                }
                Err(Pause::Ai(ai::Problem::TooLong)) if room.can_be_shortened(chat) => {
                    self.shorten(chat, &instructions, room, stop).await?;
                }
                Err(Pause::Ai(ai::Problem::CutOff)) if cut_off < MAX_CUT_OFF => {
                    cut_off += 1;
                    self.add(chat, Message::App(CUT_OFF.into()), None)?;
                }
                Err(pause) => return Err(pause),
            }
        }
        self.do_open_calls(chat, stop).await?;
        match chat.is_answered() {
            true => Ok(()),
            false => Err(Pause::TooManySteps),
        }
    }

    /// What is the same in every chat, and then what the agent has to know about this one. Nothing from another class, except the name of
    /// one that shares a folder with this one. A chat without a class learns the names of all.
    async fn instructions(&self, chat: &Chat, class: Option<&Class>) -> Result<String, Pause> {
        let about = match class {
            Some(class) => {
                let folders = class.folders.iter();
                let folders =
                    folders.map(|one| format!("`{}/`{}", one.name, tools::describe_sharing(one)));
                let folders: Vec<_> = folders.collect();
                let has_parallel =
                    (class.folders.iter()).any(|one| one.parallel().next().is_some());
                let own = match has_parallel && !chat.is_area {
                    false => String::new(),
                    true => format!(
                        ". What is only for this class goes into `{}/`",
                        class.own_place()?
                    ),
                };
                let offered = match self.store(|store| store.offered_by(class.id))? {
                    Some(_) => tidy::OFFERED,
                    None => "",
                };
                format!(
                    "It belongs to {} with these folders: {}{own}{offered}",
                    tools::named(class.kind, &class.name),
                    folders.join(", ")
                )
            }
            None => {
                let classes = self.files.with(|files| files.classes()).await?;
                format!("{WITHOUT_CLASS} {}", reach::all_names(&classes))
            }
        };
        let state = self.settings().state;
        let (today, notes, curricula, templates) = self.store(|store| {
            let curricula = match chat.teaching_class() {
                Some(class) => store.describe_curricula(class, state)?,
                None => String::new(),
            };
            let templates = store.describe_templates()?;
            Ok((
                store.today()?,
                store.notes(chat.class)?,
                curricula,
                templates,
            ))
        })?;
        let today = events::with_weekday(&today.to_string());
        let notes = notes::describe(&notes);
        let wording = self.wording();
        let events = self.next_events(chat).await?;
        let general = match chat.belongs_to() {
            BelongsTo::Class => INSTRUCTIONS,
            BelongsTo::Area => INSTRUCTIONS_FOR_AREA,
            BelongsTo::Nothing => INSTRUCTIONS_WITHOUT_CLASS,
        };
        Ok(format!(
            "{general}\n# This chat\n\nToday is {today}. {about}\n\n# Groups of people\n\n{wording}\n\n# The calendar when this work began\n\n{events}\n\n# Your notes when this work began\n\n{notes}{curricula}{templates}"
        ))
    }

    /// Without the file the defaults count: it is no reason to stop the work.
    fn settings(&self) -> Settings {
        let settings = SettingsFile::new(&self.data).read();
        settings.unwrap_or_else(|problem| {
            eprintln!("the settings cannot be read: {problem:?}");
            Settings::default()
        })
    }

    /// How the agent names groups of people, as the teacher has set it.
    fn wording(&self) -> String {
        let form = match self.settings().wording {
            Wording::Short => {
                "Name groups of people in German with the short form: \"die Schüler\", \"die Lehrer\", \"dein Partner\". \
                 Write neither \"Schülerinnen und Schüler\" nor signs within a word as in \"Schüler:innen\", and do not \
                 avoid it with words like \"Lernende\" or \"Lehrkräfte\"."
            }
            Wording::Both => {
                "Name groups of people in German with both forms: \"die Schülerinnen und Schüler\", \"die Lehrerinnen \
                 und Lehrer\". Write no signs within a word as in \"Schüler:innen\"."
            }
            Wording::Colon => {
                "Name groups of people in German with a colon: \"die Schüler:innen\", \"die Lehrer:innen\"."
            }
        };
        format!("{form} {WORDING}")
    }

    async fn do_open_calls(&self, chat: &mut Chat, stop: &CancellationToken) -> Result<(), Pause> {
        for call in chat.open_calls() {
            let done = self.use_tool(chat, &call, stop).await?;
            let step = Step {
                message: Some(Message::ToolResult(ToolResult {
                    problem: done.problem(),
                    call: call.id,
                    tool: call.name,
                    text: done.text,
                    pictures: done.pictures,
                })),
                item: done.item,
                work: done.work,
                choice: None,
            };
            self.record(chat, step)?;
        }
        Ok(())
    }

    /// Asks for the next round. `request` replaces the tools: the model shall only write a text, which the teacher does not
    /// see.
    async fn ask(
        &self,
        chat: &mut Chat,
        instructions: &str,
        request: Option<&str>,
        stop: &CancellationToken,
    ) -> Result<Round, Pause> {
        let tools = match request {
            None => tools::tools(chat.belongs_to()),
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
                        self.tell(chat.id, Progress::Text(text.into()));
                    }
                };
                let request = Request {
                    chat: chat.key,
                    choice: chat.choice,
                    instructions,
                    messages: &chat.messages,
                    tools: &tools,
                    web_search: chat.web_search && request.is_none(),
                };
                self.ai.round(&request, &mut on_text, stop).await
            };
            if request.is_some() {
                chat.messages.pop();
            }
            let problem = match asked {
                Ok(round) => return Ok(round),
                Err(problem) => problem,
            };
            self.tell(chat.id, Progress::TextLost);
            let wait = match problem {
                ai::Problem::SearchUnavailable | ai::Problem::SearchNotInPlan
                    if chat.web_search =>
                {
                    self.store(|store| store.turn_search_off(chat))?;
                    let free = problem == ai::Problem::SearchNotInPlan;
                    let item = Item::SearchOff { free };
                    self.add(chat, Message::App(SEARCH_OFF.into()), Some(item))?;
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
            self.tell(chat.id, Progress::Waiting(Some(Waiting::Service)));
            unless_stopped(stop, tokio::time::sleep(wait)).await?;
            self.tell(chat.id, Progress::Waiting(None));
        }
    }

    async fn room(&self, chat: &Chat) -> Result<Room, Pause> {
        let context = self.ai.context(chat.choice.model).await?;
        Ok(self.limits.room(context))
    }

    async fn shorten(
        &self,
        chat: &mut Chat,
        instructions: &str,
        room: Room,
        stop: &CancellationToken,
    ) -> Result<(), Pause> {
        let notes = self.ask(chat, instructions, Some(shorten::NOTES_REQUEST), stop);
        let notes = match notes.await {
            Ok(round) => Some(round.text),
            // Then it has to work without them. The conversation and the files are safe in any case.
            Err(Pause::Ai(ai::Problem::TooLong | ai::Problem::CutOff)) => None,
            Err(pause) => return Err(pause),
        };
        let messages = shorten::shortened(chat, notes.as_deref(), room.answers);
        Ok(self.replace_context(chat, messages)?)
    }

    /// Takes over what the teacher changed in the files of the working folder, and tells the model.
    async fn compare_with_folder(&self, chat: &mut Chat) -> Result<(), Pause> {
        if chat.class.is_none() {
            return Ok(());
        }
        let mut work = chat.work.clone();
        let mut notes = Vec::new();
        for (path, file) in &chat.work {
            let Some(base) = &file.base else { continue };
            let opened = match self.find(chat, path).await? {
                Found::File(opened) => opened,
                Found::Gone => {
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
                // Opening and saving look at it again.
                Found::Unreadable => continue,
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
                let content = self.put(chat, &opened.file.bytes)?;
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
                work: Some(work),
                ..Step::default()
            };
            self.record(chat, step)?;
        }
        Ok(())
    }

    /// Looks at a file that the chat already knows.
    async fn find(&self, chat: &Chat, path: &str) -> Result<Found, Pause> {
        Ok(Found::of(self.open(chat, path).await)?)
    }

    /// Opens a file of the chat's class.
    async fn open(&self, chat: &Chat, path: &str) -> Result<Opened, Problem> {
        let class = chat.class.ok_or(Problem::Unknown)?;
        let path = path.to_owned();
        self.files
            .with(move |files: &mut Files| files.open_file(class, &path))
            .await
    }
}

/// What has become of a file that a chat knows.
#[derive(Debug)]
enum Found {
    File(Opened),
    Gone,
    /// Something with this one file or its folder, which can pass.
    Unreadable,
}

impl Found {
    /// Every other problem is one of the app or of all files, and the teacher has to know.
    fn of(opened: Result<Opened, Problem>) -> Result<Self, Problem> {
        match opened {
            Ok(opened) => Ok(Self::File(opened)),
            Err(Problem::Missing(_) | Problem::NotAllowed(_)) => Ok(Self::Gone),
            Err(
                Problem::Open(_)
                | Problem::TooLarge(_)
                | Problem::FolderUnreadable(_)
                | Problem::Failed,
            ) => Ok(Self::Unreadable),
            Err(problem) => Err(problem),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_with_a_problem_does_not_stop_the_work() {
        let files = || vec!["a.docx".into()];
        for problem in [Problem::Missing(files()), Problem::NotAllowed(files())] {
            assert!(matches!(Found::of(Err(problem)), Ok(Found::Gone)));
        }
        for problem in [
            Problem::Open(files()),
            Problem::TooLarge(files()),
            Problem::FolderUnreadable(files()),
            Problem::Failed,
        ] {
            assert!(matches!(Found::of(Err(problem)), Ok(Found::Unreadable)));
        }
        for problem in [Problem::HistoryUnavailable, Problem::Unfinished] {
            assert_eq!(Found::of(Err(problem.clone())).unwrap_err(), problem);
        }
    }

    #[test]
    fn a_model_that_reads_little_gets_a_shorter_chat() {
        let rooms = [None, Some(1_000_000), Some(32_000)].map(|context| {
            let room = Limits::default().room(context);
            (room.tokens, room.answers, room.worth_removing)
        });
        assert_eq!(
            rooms,
            [
                (200_000, 100_000, 50_000),
                (200_000, 100_000, 50_000),
                (24_000, 24_000, 6_000)
            ]
        );
    }
}
