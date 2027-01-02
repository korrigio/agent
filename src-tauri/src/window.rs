//! What the window can ask for. It names files only by their path in a class. Where a folder is, it can show but not say.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::ipc::{Channel, IpcResponse};
use tauri::{Manager, State};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

use crate::agent::{
    Added, Agent, Background, CURRICULUM_ENDINGS, ChatEntry, ClassCurricula, Comparison,
    CurriculumProblem, Document, Drawing, FeedbackAnswer, FoundChat, HandedOver, LESSON_ENDING,
    LessonProblem, Level, MarkedDates, MarkedPlace, MarkedWeek, NextMessage, PdfOfDocument, Place,
    Preparation, Progress, Receiver, SavedYear, SchoolYear, Section, Situation, TEMPLATE_ENDINGS,
    Taken, Template, TemplateProblem, Unshown, Upcoming, lesson_name,
};
use crate::ai::{self, Account, Accounts, Ai, Choice};
use crate::backup::{
    self, BackupProblem, BackupSize, Backups, FoundBackup, RestoreEnd, SavedBackup,
};
use crate::calendar::{
    Day, EventDetails, FederalState, HolidaysProblem, KindChoice, LessonChange, Letter, Occasion,
    Part, Remark, TimetableProblem, TimetableSource, TodoDetails, Todos, WeeklyDetails, WholeYear,
    YearChange,
};
use crate::copying::Copying;
use crate::feedback::{self, Feedback, FeedbackProblem};
use crate::files::{
    Class, ClassKind, Colour, Entry, FileService, Listing, MissingFolder, Problem, Version,
    find_missing,
};
use crate::intake::{self, Drag, Drops, FileSource};
use crate::messages::Clicks;
use crate::official::OfficialList;
use crate::settings::{Settings, SettingsFile};
use crate::speech::{
    Dictation, DictationProblem, Download, LoadProblem, Reading, ReadingChange, ReadingProblem,
    Sentence, Speech,
};
use crate::title_row::{self, WindowChange, WindowShape};
use crate::updates::{NewVersion, UpdateProblem, Updates};

type Service<'a> = State<'a, Arc<FileService>>;
type TheAgent<'a> = State<'a, Arc<Agent>>;

/// Files that a click opens in their program. Everything else is shown in the file manager instead, because
/// the agent can create files of any kind, and a click must not start a program. The window gets them as `DOCUMENT_ENDINGS`,
/// so that its buttons say what a click does.
pub(crate) const DOCUMENTS: &[&str] = &[
    "docx", "doc", "odt", "rtf", "pptx", "ppt", "ppsx", "pps", "odp", "xlsx", "xls", "ods", "csv",
    "pdf", "txt", "md", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "mp3",
    "wav", "m4a", "ogg", "mp4", "mov", "webm", "ggb",
];

/// The file in the resources with the licences, made by `notices/generate.py`.
pub(crate) const LICENCES: &str = "Lizenzen.txt";

/// Lets the teacher choose a folder. Returns nothing when they cancel.
async fn choose_folder(window: tauri::Window) -> Result<Option<PathBuf>, Problem> {
    let choose = |dialog: Dialog| dialog.set_title("Ordner auswählen").blocking_pick_folder();
    ask(window, choose).await
}

type Dialog = FileDialogBuilder<tauri::Wry>;

/// Lets the teacher choose a place on the computer.
async fn ask(
    window: tauri::Window,
    choose: impl FnOnce(Dialog) -> Option<FilePath> + Send + 'static,
) -> Result<Option<PathBuf>, Problem> {
    let choose = move || choose(window.dialog().file().set_parent(&window));
    let chosen = tauri::async_runtime::spawn_blocking(choose).await;
    let Some(chosen) = chosen.map_err(|_| Problem::Failed)? else {
        return Ok(None);
    };
    chosen.into_path().map(Some).map_err(|error| {
        eprintln!("the dialog did not return a place: {error}");
        Problem::Failed
    })
}

/// The agent answers, because its chats have to be converted before a class can be changed.
#[tauri::command]
pub async fn list_classes(agent: TheAgent<'_>) -> Result<Vec<Class>, Problem> {
    agent.classes().await
}

/// Makes a class or an area with a folder that the teacher chooses. Returns nothing when they cancel.
#[tauri::command]
pub async fn create_class(
    window: tauri::Window,
    files: Service<'_>,
    kind: ClassKind,
) -> Result<Option<Class>, Problem> {
    let Some(folder) = choose_folder(window).await? else {
        return Ok(None);
    };
    files
        .with(move |files| files.create_class(&folder, kind).map(Some))
        .await
}

/// The folder in the teacher's documents in which the app makes those for classes and areas. `src/FolderAdvice.tsx` names it.
const PLACE_FOR_FOLDERS: &str = "Korrigio Agent";

/// Makes a class or an area with this name and a new, empty folder for it.
#[tauri::command]
pub async fn create_class_with_folder(
    app: tauri::AppHandle,
    files: Service<'_>,
    kind: ClassKind,
    name: String,
) -> Result<Class, Problem> {
    let documents = app.path().document_dir().map_err(|error| {
        eprintln!("the folder for documents is not known: {error}");
        Problem::NoNewFolder
    })?;
    let place = documents.join(PLACE_FOR_FOLDERS);
    files
        .with(move |files| files.create_class_with_folder(&place, &name, kind))
        .await
}

#[tauri::command]
pub async fn rename_class(files: Service<'_>, class: u32, name: String) -> Result<(), Problem> {
    files
        .with(move |files| files.rename_class(class, &name))
        .await
}

#[tauri::command]
pub async fn colour_class(files: Service<'_>, class: u32, colour: Colour) -> Result<(), Problem> {
    files
        .with(move |files| files.colour_class(class, colour))
        .await
}

/// Forgets the class, its dates and what the agent remembers about it. Its files stay where they are, and its chats go on without a
/// class.
#[tauri::command]
pub async fn remove_class(agent: TheAgent<'_>, class: u32) -> Result<(), Problem> {
    agent.remove_class(class).await
}

/// Adds a folder that the teacher chooses to the class. Nothing happens when they cancel.
#[tauri::command]
pub async fn link_folder(
    window: tauri::Window,
    files: Service<'_>,
    class: u32,
) -> Result<(), Problem> {
    let Some(folder) = choose_folder(window).await? else {
        return Ok(());
    };
    files
        .with(move |files| files.link_folder(class, &folder))
        .await
}

/// Lets another class use a folder of this one as well.
#[tauri::command]
pub async fn share_folder(
    files: Service<'_>,
    class: u32,
    name: String,
    with: u32,
) -> Result<(), Problem> {
    files
        .with(move |files| files.share_folder(class, &name, with))
        .await
}

/// Makes a new folder for both classes and returns its path in the first one.
#[tauri::command]
pub async fn make_shared_folder(
    files: Service<'_>,
    class: u32,
    with: u32,
) -> Result<String, Problem> {
    files
        .with(move |files| files.make_shared_folder(class, with))
        .await
}

/// The folders of all classes that are not where they were.
#[tauri::command]
pub async fn missing_folders(files: Service<'_>) -> Result<Vec<MissingFolder>, Problem> {
    let classes = files.with(|files| files.classes()).await?;
    let missing = tauri::async_runtime::spawn_blocking(move || find_missing(&classes)).await;
    missing.map_err(|_| Problem::Failed)
}

/// The teacher chooses where this folder is now, and the histories of its files go on. Nothing happens when they cancel.
#[tauri::command]
pub async fn find_folder(
    window: tauri::Window,
    files: Service<'_>,
    class: u32,
    name: String,
) -> Result<(), Problem> {
    let Some(folder) = choose_folder(window).await? else {
        return Ok(());
    };
    files
        .with(move |files| files.find_folder(class, &name, &folder))
        .await
}

/// Takes a folder out of the class. Its files stay where they are.
#[tauri::command]
pub async fn unlink_folder(agent: TheAgent<'_>, class: u32, name: String) -> Result<(), Problem> {
    agent.unlink_folder(class, name).await
}

#[tauri::command]
pub async fn list_files(files: Service<'_>, class: u32) -> Result<Listing, Problem> {
    files.with(move |files| files.list(class)).await
}

/// All versions of a document, the newest first.
#[tauri::command]
pub async fn show_history(
    files: Service<'_>,
    class: u32,
    document: u32,
) -> Result<Vec<Entry>, Problem> {
    files
        .with(move |files| files.entries(class, document))
        .await
}

#[tauri::command]
pub async fn restore_version(files: Service<'_>, class: u32, entry: u32) -> Result<(), Problem> {
    files.with(move |files| files.restore(class, entry)).await
}

#[tauri::command]
pub async fn undo_change(files: Service<'_>, class: u32, answer: u32) -> Result<(), Problem> {
    files.with(move |files| files.undo(class, answer)).await
}

/// `name` is for the log.
fn open_in_program(file: &Path, name: &str) -> Result<(), Problem> {
    let opened = tauri_plugin_opener::open_path(dunce::simplified(file), None::<&str>);
    opened.map_err(|error| {
        eprintln!("{name} could not be opened: {error}");
        Problem::NoProgram
    })
}

/// Opens a document in its program, or shows any other file in the file manager.
#[tauri::command]
pub async fn open_file(files: Service<'_>, class: u32, path: String) -> Result<(), Problem> {
    files
        .with(move |files| {
            let file = files.locate(class, &path)?;
            let file = dunce::simplified(&file);
            if is_document(file) {
                return open_in_program(file, &path);
            }
            tauri_plugin_opener::reveal_item_in_dir(file).map_err(|error| {
                eprintln!("{path} could not be shown: {error}");
                Problem::Failed
            })
        })
        .await
}

/// Saves a document as a PDF beside it. `replaces` is the version of another PDF there that the teacher wants to have replaced.
#[tauri::command]
pub async fn save_pdf(
    agent: TheAgent<'_>,
    class: u32,
    path: String,
    replaces: Option<Version>,
) -> Result<PdfOfDocument, Problem> {
    agent.save_pdf(class, path, replaces).await
}

/// Opens the PDF of a document in the teacher's program for PDFs, where they can print it. Windows has no dialog of its own for
/// a finished PDF, and so it is the same on every system. Returns why the document cannot be converted.
#[tauri::command]
pub async fn open_to_print(
    agent: TheAgent<'_>,
    class: u32,
    path: String,
) -> Result<Option<Unshown>, Problem> {
    let file = match agent.pdf_to_print(class, path).await? {
        Ok(file) => file,
        Err(reason) => return Ok(Some(reason)),
    };
    open_in_program(&file, "a PDF to be printed").map(|()| None)
}

/// Reads a document or a picture for the panel beside the chat. Nothing if the teacher has gone on to another one before it was
/// ready.
#[tauri::command]
pub async fn show_document(
    agent: TheAgent<'_>,
    class: u32,
    path: String,
) -> Result<Option<Document>, Problem> {
    agent.show_document(class, path).await
}

/// The pages of the shown document that a change of the agent has made different. Nothing if the teacher has gone on before it
/// was ready.
#[tauri::command]
pub async fn compare_change(
    agent: TheAgent<'_>,
    class: u32,
    path: String,
    answer: u32,
) -> Result<Option<Comparison>, Problem> {
    agent.compare_change(class, path, answer).await
}

/// Pictures of at most five pages of the shown document or of the compared versions, counted from 1. Nothing if this version is not shown any more.
#[tauri::command]
pub async fn draw_pages(
    agent: TheAgent<'_>,
    version: String,
    first: u32,
    last: u32,
) -> Result<Option<Drawing>, Problem> {
    Ok(agent.draw_pages(&version, first, last).await)
}

/// Changes with the file, so that the window learns when it has to show it again.
#[tauri::command]
pub async fn file_stamp(agent: TheAgent<'_>, class: u32, path: String) -> Result<String, Problem> {
    agent.file_stamp(class, path).await
}

/// The panel shows no document any more.
#[tauri::command]
pub async fn leave_document(agent: TheAgent<'_>) -> Result<(), Problem> {
    agent.leave_document();
    Ok(())
}

fn licences_file(app: &tauri::AppHandle) -> Result<PathBuf, Problem> {
    let resources = app.path().resource_dir().map_err(|error| {
        eprintln!("the app does not find its files: {error}");
        Problem::Failed
    })?;
    Ok(resources.join(LICENCES))
}

/// Opens the file with the licences of everything the app contains.
#[tauri::command]
pub async fn open_licences(app: tauri::AppHandle) -> Result<(), Problem> {
    open_in_program(&licences_file(&app)?, LICENCES)
}

/// What the page about the app cannot know by itself.
#[derive(Serialize, Type)]
pub struct AboutApp {
    version: &'static str,
    /// How many parts of others the file with the licences names. Nothing if it cannot be read.
    parts: Option<u32>,
}

#[tauri::command]
pub async fn about_app(app: tauri::AppHandle) -> Result<AboutApp, Problem> {
    let count = move || {
        let text = std::fs::read_to_string(licences_file(&app).ok()?);
        let text = text.inspect_err(|error| eprintln!("the licences cannot be read: {error}"));
        text.ok().map(|text| count_parts(&text))
    };
    let parts = tauri::async_runtime::spawn_blocking(count).await;
    let parts = parts.inspect_err(|error| eprintln!("the licences cannot be counted: {error}"));
    Ok(AboutApp {
        version: env!("CARGO_PKG_VERSION"),
        parts: parts.ok().flatten(),
    })
}

/// Every part has one line with its source. The texts of the licences come after all parts.
fn count_parts(licences: &str) -> u32 {
    let parts = licences.lines().take_while(|line| *line != "Texte");
    let sources = parts.filter(|line| line.starts_with("  Quelle: "));
    sources.map(|_| 1).sum()
}

#[tauri::command]
pub async fn read_settings(file: State<'_, SettingsFile>) -> Result<Settings, Problem> {
    file.read()
}

/// Stores all settings. Only the window changes them, one change after the other.
#[tauri::command]
pub async fn write_settings(
    file: State<'_, SettingsFile>,
    settings: Settings,
) -> Result<(), Problem> {
    file.write(&settings)
}

fn is_document(file: &Path) -> bool {
    let ending = file.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| DOCUMENTS.contains(&ending.to_lowercase().as_str()))
}

#[tauri::command]
pub async fn ai_accounts(ai: State<'_, Arc<Ai>>) -> Result<Accounts, ai::Problem> {
    Ok(ai.accounts().await)
}

/// Opens the browser for the sign-in and waits until it is finished. The window also gets the address, because
/// on Linux nobody learns whether a browser has opened.
#[tauri::command]
pub async fn sign_in_chatgpt(
    ai: State<'_, Arc<Ai>>,
    address: Channel<String>,
) -> Result<(), ai::Problem> {
    let show = |url: &str| {
        if let Err(error) = address.send(url.to_owned()) {
            eprintln!("the window did not get the address of the sign-in: {error}");
        }
        // Without a browser the teacher copies the address.
        let _ = open_in_browser(url);
    };
    ai.sign_in(show).await
}

/// The same with Grok, where the teacher agrees to a code. The window shows it, so that they can compare it with the page.
#[tauri::command]
pub async fn sign_in_grok(
    ai: State<'_, Arc<Ai>>,
    code: Channel<ai::SignInCode>,
) -> Result<(), ai::Problem> {
    let show = |shown: ai::SignInCode| {
        // Without a browser the teacher copies the address.
        let _ = open_in_browser(&shown.address);
        if let Err(error) = code.send(shown) {
            eprintln!("the window did not get the code of the sign-in: {error}");
        }
    };
    ai.sign_in_grok(show).await
}

#[tauri::command]
pub async fn cancel_connecting(ai: State<'_, Arc<Ai>>) -> Result<(), ai::Problem> {
    ai.cancel_connecting();
    Ok(())
}

#[tauri::command]
pub async fn connect_gemini(ai: State<'_, Arc<Ai>>, key: String) -> Result<Account, ai::Problem> {
    ai.connect_gemini(&key).await
}

/// The names of the models on a server of the teacher.
#[tauri::command]
pub async fn own_models(
    ai: State<'_, Arc<Ai>>,
    server: ai::OwnServer,
) -> Result<Vec<String>, ai::Problem> {
    ai.own_models(&server).await
}

/// Can take minutes, until the server has loaded the model. `cancel_connecting` ends it.
#[tauri::command]
pub async fn connect_own(
    ai: State<'_, Arc<Ai>>,
    server: ai::OwnServer,
    model: String,
    context: u32,
) -> Result<(), ai::Problem> {
    ai.connect_own(&server, &model, context).await
}

/// Returns false if the sign-in could not be ended at the service as well.
#[tauri::command]
pub async fn disconnect_ai(
    ai: State<'_, Arc<Ai>>,
    service: ai::Service,
) -> Result<bool, ai::Problem> {
    ai.disconnect(service).await
}

/// The web pages that the window can open. ChatGPT shows on its page about the usage also which apps may use the plan.
#[derive(Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Page {
    ChatGptUsage,
    GeminiUsage,
    GeminiKeys,
    /// What OpenAI does with the teacher's content, in its own words.
    OpenAiPrivacy,
    /// The same of Google.
    GeminiTerms,
    /// The same of the provider of Grok.
    GrokPrivacy,
    /// Where the teacher switches off that Grok learns from their content.
    Grok,
    Korrigio,
    /// Where everybody can read the code of this app.
    SourceCode,
    /// Where the holidays come from.
    OpenHolidays,
    /// Where this state has its curricula.
    Curricula(FederalState),
}

#[tauri::command]
pub async fn open_page(page: Page) -> Result<(), ai::Problem> {
    open_in_browser(match page {
        Page::ChatGptUsage => "https://chatgpt.com/settings/usage",
        Page::GeminiUsage => "https://aistudio.google.com/usage",
        Page::GeminiKeys => "https://aistudio.google.com/apikey",
        Page::OpenAiPrivacy => "https://openai.com/de-DE/policies/eu-privacy-policy/",
        Page::GeminiTerms => "https://aistudio.google.com/docs/terms",
        Page::GrokPrivacy => "https://x.ai/legal/privacy-policy",
        Page::Grok => "https://grok.com",
        Page::Korrigio => "https://korrigio.de",
        Page::SourceCode => "https://github.com/korrigio/agent",
        Page::OpenHolidays => "https://www.openholidaysapi.org",
        Page::Curricula(state) => curricula_of(state),
    })
}

/// The official page with the curricula of all school types. Looked at on 2026-12-26.
fn curricula_of(state: FederalState) -> &'static str {
    use FederalState::*;
    match state {
        BB => "https://bildungsserver.berlin-brandenburg.de/unterricht/rahmenlehrplaene",
        BE => {
            "https://www.berlin.de/sen/bildung/unterricht/faecher-rahmenlehrplaene/rahmenlehrplaene/"
        }
        BW => "https://www.bildungsplaene-bw.de/",
        BY => "https://www.lehrplanplus.bayern.de/",
        HB => "https://www.lis.bremen.de/schulqualitaet/bildungsplaene-21942",
        HE => "https://kultus.hessen.de/unterricht/kerncurricula-und-lehrplaene",
        HH => {
            "https://www.hamburg.de/politik-und-verwaltung/behoerden/bsfb/veroeffentlichungen/bildungsplaene"
        }
        MV => "https://www.bildung-mv.de/unterricht/rahmenplaene/",
        NI => "https://cuvo.nibis.de/cuvo.php",
        NW => "https://lehrplannavigator.nrw.de/",
        RP => "https://bildung.rlp.de/lehrplaene",
        SH => "https://fachportal.lernnetz.de/sh/fachanforderungen.html",
        SL => {
            "https://www.saarland.de/mbk/DE/portale/bildungsserver/schulen-und-bildungswege/lehrplaene"
        }
        SN => "https://www.schulportal.sachsen.de/lplandb/",
        ST => "https://lisa.sachsen-anhalt.de/schulqualitaet/lehrplaene-rahmenrichtlinien",
        TH => "https://www.schulportal-thueringen.de/lehrplaene",
    }
}

/// Opens the address of a source. The window only offers addresses that the AI service named as sources, and those from which the app
/// has loaded a curriculum.
#[tauri::command]
pub async fn open_link(address: String) -> Result<(), ai::Problem> {
    open_in_browser(&address)
}

/// Tells the list of all chats, now and after every change.
#[tauri::command]
pub async fn watch_chats(
    agent: TheAgent<'_>,
    list: Channel<Vec<ChatEntry>>,
) -> Result<(), Problem> {
    agent.watch_chats(pass_on(list)).await
}

/// Searches the names of all chats and what was said in them.
#[tauri::command]
pub async fn search_chats(agent: TheAgent<'_>, words: String) -> Result<Vec<FoundChat>, Problem> {
    agent.search(words).await
}

/// Tells the whole chat and then every step in it, until another chat is opened.
#[tauri::command]
pub async fn open_chat(
    agent: TheAgent<'_>,
    chat: u32,
    progress: Channel<Progress>,
) -> Result<(), Problem> {
    agent.open_chat(chat, pass_on(progress)).await
}

/// The window can be gone, and the agent works on without it.
fn pass_on<T: IpcResponse + Send + 'static>(channel: Channel<T>) -> impl Fn(T) + Send + 'static {
    move |step| {
        if let Err(error) = channel.send(step) {
            eprintln!("the window did not learn about a step: {error}");
        }
    }
}

/// Takes photos and files for a message with which the files `beside` already wait. They are read at once, and those that
/// are of no use are refused.
#[tauri::command]
pub async fn add_files(
    window: tauri::Window,
    drops: State<'_, Drops>,
    agent: TheAgent<'_>,
    source: FileSource,
    beside: Vec<u32>,
) -> Result<Added, Problem> {
    let chosen = intake::take(source, window, &drops).await?;
    Ok(agent.add_files(chosen, &beside).await)
}

/// Forgets files that waited for a message.
#[tauri::command]
pub async fn remove_files(agent: TheAgent<'_>, files: Vec<u32>) -> Result<(), Problem> {
    agent.remove_files(&files);
    Ok(())
}

/// Copies an answer for other programs, as HTML and as plain text.
#[tauri::command]
pub async fn copy_answer(
    copying: State<'_, Copying>,
    html: String,
    text: String,
) -> Result<(), Problem> {
    copying.copy(html, text).await
}

/// Prepares what the teacher takes along from a chat into another class or gives to a colleague: copies of these files, which wait like added ones, and a summary
/// of the goal and the concept. The new chat begins only with its first message.
#[tauri::command]
pub async fn hand_over(
    agent: TheAgent<'_>,
    chat: u32,
    files: Vec<String>,
    receiver: Receiver,
) -> Result<HandedOver, Problem> {
    agent.hand_over(chat, &files, receiver).await
}

/// Saves what waits for a colleague into one file where the teacher wants it, and returns where it is. Nothing when they cancel. The
/// files go on waiting.
#[tauri::command]
pub async fn save_lesson(
    window: tauri::Window,
    agent: TheAgent<'_>,
    title: String,
    summary: String,
    files: Vec<u32>,
) -> Result<Option<String>, Problem> {
    let name = lesson_name(&title);
    let choose = move |dialog: Dialog| {
        let dialog = dialog.set_title("Für Kollegen speichern");
        of_lessons(dialog.set_file_name(name)).blocking_save_file()
    };
    let Some(place) = ask(window, choose).await? else {
        return Ok(None);
    };
    agent
        .save_lesson(place, &title, &summary, &files)
        .await
        .map(Some)
}

fn of_lessons(dialog: Dialog) -> Dialog {
    dialog.add_filter("ZIP-Datei", &[LESSON_ENDING])
}

/// Reads the file of a colleague that the teacher chooses or has dropped. Its documents wait for the first message of a new chat.
/// Nothing when the teacher cancels.
#[tauri::command]
pub async fn open_lesson(
    window: tauri::Window,
    drops: State<'_, Drops>,
    agent: TheAgent<'_>,
    is_dropped: bool,
) -> Result<Option<Taken>, LessonProblem> {
    let choose =
        |dialog: Dialog| of_lessons(dialog.set_title("ZIP-Datei auswählen")).blocking_pick_file();
    let file = match is_dropped {
        true => drops.take_one().map_err(|_| LessonProblem::Several)?,
        false => ask(window, choose).await?,
    };
    match file {
        Some(file) => agent.open_lesson(file).await.map(Some),
        None => Ok(None),
    }
}

/// Tells from now on when files are dragged over the window or dropped.
#[tauri::command]
pub async fn watch_drops(drops: State<'_, Drops>, drag: Channel<Drag>) -> Result<(), Problem> {
    drops.watch(drag);
    Ok(())
}

/// Tells from now on when the teacher clicks a message of the computer: the chat that it is about, or nothing for several.
#[tauri::command]
pub async fn watch_messages(
    clicks: State<'_, Clicks>,
    chat: Channel<Option<u32>>,
) -> Result<(), Problem> {
    clicks.watch(chat);
    Ok(())
}

/// Begins a chat, with or without a class, and returns its number. The agent works on its own from then on.
#[tauri::command]
pub async fn begin_chat(
    agent: TheAgent<'_>,
    class: Option<u32>,
    choice: Choice,
    text: String,
    places: Vec<MarkedPlace>,
    files: Vec<u32>,
    background: Background,
) -> Result<u32, Problem> {
    let begun = agent.begin(class, choice, &text, places, &files, background);
    let (chat, work) = begun.await?;
    tauri::async_runtime::spawn(work);
    Ok(chat)
}

/// Returns as soon as the message is stored or waits for the end of the work in the chat. From then on the chat works with this
/// choice.
#[tauri::command]
pub async fn send_message(
    agent: TheAgent<'_>,
    chat: u32,
    choice: Choice,
    text: String,
    places: Vec<MarkedPlace>,
    files: Vec<u32>,
) -> Result<(), Problem> {
    let work = agent.send(chat, choice, &text, places, &files).await?;
    tauri::async_runtime::spawn(work);
    Ok(())
}

/// Goes on after a pause, from then on with this choice.
#[tauri::command]
pub async fn continue_chat(agent: TheAgent<'_>, chat: u32, choice: Choice) -> Result<(), Problem> {
    tauri::async_runtime::spawn(agent.resume(chat, choice).await?);
    Ok(())
}

#[tauri::command]
pub async fn stop_chat(agent: TheAgent<'_>, chat: u32) -> Result<(), Problem> {
    agent.stop(chat);
    Ok(())
}

/// Lets the message that waits for the end of the work go out at once, for which the agent stops. Says whether one still
/// waited.
#[tauri::command]
pub async fn send_next_now(agent: TheAgent<'_>, chat: u32) -> Result<bool, Problem> {
    Ok(agent.send_next_now(chat))
}

/// Takes back the message that waits for the end of the work, unless it has just gone out. The window keeps or forgets its files.
#[tauri::command]
pub async fn take_next(agent: TheAgent<'_>, chat: u32) -> Result<Option<NextMessage>, Problem> {
    Ok(agent.take_next(chat))
}

/// The teacher has seen how the work in the open chat ended.
#[tauri::command]
pub async fn see_chat(agent: TheAgent<'_>, chat: u32) -> Result<(), Problem> {
    agent.see(chat)
}

#[tauri::command]
pub async fn rename_chat(agent: TheAgent<'_>, chat: u32, name: String) -> Result<(), Problem> {
    agent.rename(chat, &name)
}

/// Deletes the chat. The files in the folders of the class stay.
#[tauri::command]
pub async fn delete_chat(agent: TheAgent<'_>, chat: u32) -> Result<(), Problem> {
    agent.delete(chat)
}

/// Gives a chat without a class one.
#[tauri::command]
pub async fn assign_chat(agent: TheAgent<'_>, chat: u32, class: u32) -> Result<(), Problem> {
    agent.assign(chat, class).await
}

/// What the chats of this class know, or everything.
#[tauri::command]
pub async fn read_notes(agent: TheAgent<'_>, class: Option<u32>) -> Result<Vec<Section>, Problem> {
    agent.notes(class).await
}

/// Stores a line of the teacher among them, in place of another one or as a new one.
#[tauri::command]
pub async fn write_note(
    agent: TheAgent<'_>,
    place: Place,
    replaces: Option<u32>,
    text: String,
) -> Result<(), Problem> {
    agent.write_note(&place, replaces, &text).await
}

#[tauri::command]
pub async fn delete_note(agent: TheAgent<'_>, note: u32) -> Result<(), Problem> {
    agent.delete_note(note).await
}

/// Says which subject a class has, and so which notes about a subject its chats get.
#[tauri::command]
pub async fn set_subject(agent: TheAgent<'_>, class: u32, name: String) -> Result<(), Problem> {
    agent.set_subject(class, &name).await
}

/// The worksheets and presentations that show how new ones shall look.
#[tauri::command]
pub async fn read_templates(agent: TheAgent<'_>) -> Result<Vec<Template>, Problem> {
    agent.templates().await
}

/// Keeps a copy of a file that the teacher chooses as a template and returns it. Nothing when they cancel.
#[tauri::command]
pub async fn add_template(
    window: tauri::Window,
    agent: TheAgent<'_>,
) -> Result<Option<Template>, TemplateProblem> {
    let choose = |dialog: Dialog| {
        let dialog = dialog.set_title("Vorlage auswählen");
        dialog
            .add_filter("Word und PowerPoint", TEMPLATE_ENDINGS)
            .blocking_pick_file()
    };
    match ask(window, choose).await? {
        Some(file) => agent.add_template(file).await.map(Some),
        None => Ok(None),
    }
}

/// Stores a name, which can get a number behind it, and what the template is for.
#[tauri::command]
pub async fn change_template(
    agent: TheAgent<'_>,
    template: u32,
    name: String,
    purpose: String,
) -> Result<(), Problem> {
    agent.change_template(template, name, purpose).await
}

#[tauri::command]
pub async fn delete_template(agent: TheAgent<'_>, template: u32) -> Result<(), Problem> {
    agent.delete_template(template).await
}

/// What kind of class this is, which curriculum counts for it, and all that the app has.
#[tauri::command]
pub async fn read_curricula(agent: TheAgent<'_>, class: u32) -> Result<ClassCurricula, Problem> {
    agent.curricula(class).await
}

/// Stores the type of the school and the year. Both can be missing.
#[tauri::command]
pub async fn describe_class(
    agent: TheAgent<'_>,
    class: u32,
    school: String,
    year: Option<u8>,
) -> Result<(), Problem> {
    agent.describe_class(class, &school, year).await
}

/// Keeps a copy of a file, which from now on is the curriculum of this class, and returns its number. Nothing when the teacher
/// cancels.
#[tauri::command]
pub async fn add_curriculum(
    window: tauri::Window,
    drops: State<'_, Drops>,
    agent: TheAgent<'_>,
    class: u32,
    level: Level,
    is_dropped: bool,
) -> Result<Option<u32>, CurriculumProblem> {
    let choose = |dialog: Dialog| {
        let dialog = dialog.set_title("Lehrplan auswählen");
        dialog
            .add_filter("PDF, Word und Text", CURRICULUM_ENDINGS)
            .blocking_pick_file()
    };
    let file = match is_dropped {
        true => drops.take_one().map_err(|_| CurriculumProblem::Several)?,
        false => ask(window, choose).await?,
    };
    match file {
        Some(file) => agent.add_curriculum(class, level, file).await.map(Some),
        None => Ok(None),
    }
}

/// Reads the official list of the state and says which documents fit this class.
#[tauri::command]
pub async fn find_official_curricula(
    agent: TheAgent<'_>,
    class: u32,
    level: Level,
) -> Result<OfficialList, CurriculumProblem> {
    agent.find_official_curricula(class, level).await
}

/// Loads a document of this list, which from now on is the curriculum of the class, and returns its number.
#[tauri::command]
pub async fn add_official_curriculum(
    agent: TheAgent<'_>,
    class: u32,
    level: Level,
    list: u32,
    document: u32,
) -> Result<u32, CurriculumProblem> {
    agent
        .add_official_curriculum(class, level, list, document)
        .await
}

/// From now on this curriculum counts for the class, or none.
#[tauri::command]
pub async fn use_curriculum(
    agent: TheAgent<'_>,
    class: u32,
    level: Level,
    curriculum: Option<u32>,
) -> Result<(), Problem> {
    agent.use_curriculum(class, level, curriculum).await
}

/// Year and curriculum of this class are still right in the new school year.
#[tauri::command]
pub async fn confirm_curricula(agent: TheAgent<'_>, class: u32) -> Result<(), Problem> {
    agent.confirm_curricula(class).await
}

#[tauri::command]
pub async fn change_curriculum(
    agent: TheAgent<'_>,
    curriculum: u32,
    title: String,
    subject: String,
) -> Result<(), Problem> {
    agent.change_curriculum(curriculum, &title, &subject).await
}

/// Deletes the app's copy. No class uses it any more.
#[tauri::command]
pub async fn delete_curriculum(agent: TheAgent<'_>, curriculum: u32) -> Result<(), Problem> {
    agent.delete_curriculum(curriculum).await
}

/// All dates, and the holidays of this state.
#[tauri::command]
pub async fn read_calendar(
    agent: TheAgent<'_>,
    state: Option<FederalState>,
) -> Result<MarkedDates, Problem> {
    agent.calendar(state).await
}

/// Stores a date of the teacher, in place of another one or as a new one.
#[tauri::command]
pub async fn write_event(
    agent: TheAgent<'_>,
    replaces: Option<u32>,
    details: EventDetails,
) -> Result<(), Problem> {
    agent.write_event(replaces, details).await
}

#[tauri::command]
pub async fn delete_event(agent: TheAgent<'_>, event: u32) -> Result<(), Problem> {
    agent.delete_event(event).await
}

/// Loads the holidays of the state if there are none yet or if they are old.
#[tauri::command]
pub async fn renew_holidays(
    agent: TheAgent<'_>,
    state: FederalState,
) -> Result<(), HolidaysProblem> {
    agent.renew_holidays(state).await
}

/// Whether a change of the agent in the calendar can still be taken back.
#[tauri::command]
pub async fn can_undo_event(agent: TheAgent<'_>, change: u32) -> Result<bool, Problem> {
    agent.can_undo_event(change).await
}

/// Takes back a change of the agent in the calendar. Returns false if somebody has changed the same date since.
#[tauri::command]
pub async fn undo_event(agent: TheAgent<'_>, change: u32) -> Result<bool, Problem> {
    agent.undo_event(change).await
}

/// Whether a change of the agent in the plan of a school year can still be taken back.
#[tauri::command]
pub async fn can_undo_year(agent: TheAgent<'_>, change: u32) -> Result<bool, Problem> {
    agent.can_undo_year(change).await
}

/// Takes that back. Returns false if somebody has changed the plan since.
#[tauri::command]
pub async fn undo_year(agent: TheAgent<'_>, change: u32) -> Result<bool, Problem> {
    agent.undo_year(change).await
}

/// What the teacher has to do, in all classes and without one.
#[tauri::command]
pub async fn read_todos(agent: TheAgent<'_>) -> Result<Todos, Problem> {
    agent.todos().await
}

/// Stores something that the teacher has to do, in place of another one or as a new one.
#[tauri::command]
pub async fn write_todo(
    agent: TheAgent<'_>,
    replaces: Option<u32>,
    details: TodoDetails,
) -> Result<(), Problem> {
    agent.write_todo(replaces, details).await
}

#[tauri::command]
pub async fn delete_todo(agent: TheAgent<'_>, todo: u32) -> Result<(), Problem> {
    agent.delete_todo(todo).await
}

/// The next lessons of this class, to one of which a to-do can belong.
#[tauri::command]
pub async fn read_lessons_ahead(agent: TheAgent<'_>, class: u32) -> Result<Vec<Occasion>, Problem> {
    agent.lessons_ahead(class).await
}

/// Whether what the agent did with the to-dos in one call can still be taken back.
#[tauri::command]
pub async fn can_undo_todos(agent: TheAgent<'_>, change: u32) -> Result<bool, Problem> {
    agent.can_undo_todos(change).await
}

/// Takes that back. Returns false if somebody has changed one of them since.
#[tauri::command]
pub async fn undo_todos(agent: TheAgent<'_>, change: u32) -> Result<bool, Problem> {
    agent.undo_todos(change).await
}

/// The lessons from Monday to Sunday in the week of this day, without those in the holidays of this state.
#[tauri::command]
pub async fn read_week(
    agent: TheAgent<'_>,
    state: Option<FederalState>,
    day: String,
) -> Result<MarkedWeek, Problem> {
    agent.week(state, &day).await
}

/// Stores a lesson of the normal week, in place of another one or as a new one.
#[tauri::command]
pub async fn write_weekly(
    agent: TheAgent<'_>,
    replaces: Option<u32>,
    details: WeeklyDetails,
) -> Result<(), Problem> {
    agent.write_weekly(replaces, details).await
}

#[tauri::command]
pub async fn delete_weekly(agent: TheAgent<'_>, lesson: u32) -> Result<(), Problem> {
    agent.delete_weekly(lesson).await
}

/// Cancels or moves the lesson of the normal week that would be on this day. Without a change it takes place as always.
#[tauri::command]
pub async fn change_lesson(
    agent: TheAgent<'_>,
    lesson: u32,
    day: String,
    change: Option<LessonChange>,
) -> Result<(), Problem> {
    agent.change_lesson(lesson, &day, change).await
}

/// Says whether the week of this day is week A or B.
#[tauri::command]
pub async fn set_week_letter(
    agent: TheAgent<'_>,
    day: String,
    letter: Letter,
) -> Result<(), Problem> {
    agent.set_letter(&day, letter).await
}

/// The timetable program of the school, without the link itself. Nothing if there is none.
#[tauri::command]
pub async fn timetable_source(agent: TheAgent<'_>) -> Result<Option<TimetableSource>, Problem> {
    agent.timetable_source().await
}

#[tauri::command]
pub async fn connect_timetable(agent: TheAgent<'_>, link: String) -> Result<(), TimetableProblem> {
    agent.connect_timetable(&link).await
}

/// Reads a calendar file that the teacher chooses. Returns false when they cancel.
#[tauri::command]
pub async fn import_timetable(
    window: tauri::Window,
    agent: TheAgent<'_>,
) -> Result<bool, TimetableProblem> {
    let choose = |dialog: Dialog| {
        let dialog = dialog.set_title("Kalender-Datei auswählen");
        dialog
            .add_filter("Kalender", &["ics", "ical"])
            .blocking_pick_file()
    };
    let chosen = ask(window, choose).await;
    let Some(file) = chosen.map_err(|_| TimetableProblem::File)? else {
        return Ok(false);
    };
    agent.import_timetable(file).await.map(|()| true)
}

/// Reads the link again if it is time for that, or in any case if the teacher wants it.
#[tauri::command]
pub async fn renew_timetable(agent: TheAgent<'_>, is_wanted: bool) -> Result<(), TimetableProblem> {
    agent.renew_timetable(is_wanted).await
}

#[tauri::command]
pub async fn remove_timetable(agent: TheAgent<'_>) -> Result<(), TimetableProblem> {
    agent.remove_timetable().await
}

/// Stores to which classes the entries of the timetable program belong.
#[tauri::command]
pub async fn assign_kinds(agent: TheAgent<'_>, choices: Vec<KindChoice>) -> Result<(), Problem> {
    agent.assign_kinds(&choices).await
}

/// The next lessons and exams with what is prepared, and the lessons that are just over.
#[tauri::command]
pub async fn read_upcoming(agent: TheAgent<'_>) -> Result<Upcoming, Problem> {
    agent.upcoming().await
}

/// The lessons and exams that this chat can prepare, and those that it prepares.
#[tauri::command]
pub async fn read_occasions(agent: TheAgent<'_>, chat: u32) -> Result<Vec<Preparation>, Problem> {
    agent.occasions(chat).await
}

/// Where the teacher stands with this exam, or with this lesson, which is on this day.
#[tauri::command]
pub async fn read_situation(
    agent: TheAgent<'_>,
    part: Part,
    day: String,
) -> Result<Situation, Problem> {
    agent.situation(&part, &day).await
}

/// The teacher chooses a file of the class for these lessons or this exam, or takes it off again.
#[tauri::command]
pub async fn choose_file(
    agent: TheAgent<'_>,
    class: u32,
    parts: Vec<Part>,
    path: String,
    is_wanted: bool,
) -> Result<(), Problem> {
    agent.choose_file(class, &parts, path, is_wanted).await
}

/// From now on this chat prepares these lessons or this exam, or it does not any more.
#[tauri::command]
pub async fn set_prepares(
    agent: TheAgent<'_>,
    chat: u32,
    parts: Vec<Part>,
    is_wanted: bool,
) -> Result<(), Problem> {
    agent.prepare(chat, &parts, is_wanted).await
}

/// The teacher says whether these lessons or this exam are finished.
#[tauri::command]
pub async fn set_finished(
    agent: TheAgent<'_>,
    class: u32,
    parts: Vec<Part>,
    is_finished: bool,
) -> Result<(), Problem> {
    agent.set_finished(class, &parts, is_finished).await
}

/// How the lessons of a class went, the newest first.
#[tauri::command]
pub async fn read_remarks(agent: TheAgent<'_>, class: u32) -> Result<Vec<Remark>, Problem> {
    agent.remarks(class).await
}

/// Stores how a lesson went, in place of what was there about it.
#[tauri::command]
pub async fn write_remark(agent: TheAgent<'_>, remark: Remark) -> Result<(), Problem> {
    agent.write_remark(&remark).await
}

#[tauri::command]
pub async fn delete_remark(agent: TheAgent<'_>, lesson: Part) -> Result<(), Problem> {
    agent.delete_remark(&lesson).await
}

/// The school year of this class that begins on this day, or the present one, with its plan.
#[tauri::command]
pub async fn read_year(
    agent: TheAgent<'_>,
    class: u32,
    year: Option<String>,
) -> Result<SchoolYear, Problem> {
    agent.year(class, year.as_deref()).await
}

/// The school year that begins on this day with the plans of all classes, or the one that the teacher has before them now, and
/// the holidays of this state.
#[tauri::command]
pub async fn read_whole_year(
    agent: TheAgent<'_>,
    state: Option<FederalState>,
    year: Option<String>,
) -> Result<WholeYear, Problem> {
    agent.whole_year(state, year.as_deref()).await
}

/// Changes the plan of a school year. `seen` is the number of the one that the window shows.
#[tauri::command]
pub async fn change_year(
    agent: TheAgent<'_>,
    class: u32,
    year: String,
    seen: Option<u32>,
    change: YearChange,
) -> Result<(), Problem> {
    agent.change_year(class, &year, seen, change).await
}

/// Saves the plan of a school year as a Word file in the class. `replaces` is the version of another file with its name that the
/// teacher wants to have replaced.
#[tauri::command]
pub async fn save_year(
    agent: TheAgent<'_>,
    class: u32,
    year: String,
    replaces: Option<Version>,
) -> Result<SavedYear, Problem> {
    agent.save_year(class, &year, replaces).await
}

/// What the teacher loads once to speak or to have answers read aloud.
#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeechDownload {
    is_ready: bool,
    /// What has to be loaded, in bytes.
    size: u32,
}

#[tauri::command]
pub async fn speech_download(
    speech: State<'_, Arc<Speech>>,
    download: Download,
) -> Result<SpeechDownload, Problem> {
    let model = speech.download(download);
    Ok(SpeechDownload {
        is_ready: model.is_ready(),
        size: bytes(model.size()),
    })
}

/// Returns when it is ready. The window learns how many bytes there are.
#[tauri::command]
pub async fn load_speech_download(
    speech: State<'_, Arc<Speech>>,
    download: Download,
    loaded: Channel<u32>,
) -> Result<(), LoadProblem> {
    let tell = pass_on(loaded);
    let model = speech.download(download);
    model.load(|there| tell(bytes(there))).await
}

#[tauri::command]
pub async fn stop_loading_speech_download(
    speech: State<'_, Arc<Speech>>,
    download: Download,
) -> Result<(), Problem> {
    Ok(speech.download(download).stop_loading().await?)
}

#[tauri::command]
pub async fn remove_speech_download(
    speech: State<'_, Arc<Speech>>,
    download: Download,
) -> Result<(), Problem> {
    Ok(speech.remove(download).await?)
}

/// The window has no larger whole numbers, and the model is far smaller.
fn bytes(count: u64) -> u32 {
    count.try_into().unwrap_or(u32::MAX)
}

/// Opens the microphone. The text comes after `end_dictation`, and nothing of the recording is kept.
#[tauri::command]
pub async fn begin_dictation(
    agent: TheAgent<'_>,
    speech: State<'_, Arc<Speech>>,
    dictation: Channel<Dictation>,
) -> Result<(), DictationProblem> {
    let tell = Arc::new(pass_on(dictation));
    let speech = Arc::clone(&speech);
    speech.begin(Arc::clone(&agent), move |step| tell(step))
}

/// The teacher has finished speaking.
#[tauri::command]
pub async fn end_dictation(speech: State<'_, Arc<Speech>>) -> Result<(), Problem> {
    speech.end();
    Ok(())
}

/// Closes a microphone that the window has forgotten, because its page was loaded again.
#[tauri::command]
pub async fn discard_dictation(speech: State<'_, Arc<Speech>>) -> Result<(), Problem> {
    speech.discard();
    Ok(())
}

/// Reads the sentences of an answer aloud. Another reading ends.
#[tauri::command]
pub async fn read_aloud(
    agent: TheAgent<'_>,
    speech: State<'_, Arc<Speech>>,
    sentences: Vec<Sentence>,
    speed: u16,
    reading: Channel<Reading>,
) -> Result<(), ReadingProblem> {
    let (tell, speech) = (pass_on(reading), Arc::clone(&speech));
    speech.read(Arc::clone(&agent), sentences, speed, tell)
}

/// Does nothing when the reading has just ended.
#[tauri::command]
pub async fn change_reading(
    speech: State<'_, Arc<Speech>>,
    change: ReadingChange,
) -> Result<(), Problem> {
    speech.change_reading(change);
    Ok(())
}

#[tauri::command]
pub async fn stop_reading(speech: State<'_, Arc<Speech>>) -> Result<(), Problem> {
    speech.stop_reading();
    Ok(())
}

/// How large a backup would be.
#[tauri::command]
pub async fn backup_size(backups: State<'_, Backups>) -> Result<BackupSize, BackupProblem> {
    backups.size().await
}

/// Saves everything into one file where the teacher wants it. Tells how much is done, in percent, as soon as they have chosen
/// the place. Returns nothing when they cancel.
#[tauri::command]
pub async fn save_backup(
    window: tauri::Window,
    backups: State<'_, Backups>,
    with_versions: bool,
    done: Channel<u32>,
) -> Result<Option<SavedBackup>, BackupProblem> {
    let today = Day::today(&rusqlite::Connection::open_in_memory()?)?;
    let name = format!("Korrigio-Sicherung {today}.{}", backup::ENDING);
    let choose = move |dialog: Dialog| {
        let dialog = dialog.set_title("Sicherung speichern").set_file_name(name);
        of_backups(dialog).blocking_save_file()
    };
    let Some(place) = ask(window, choose).await? else {
        return Ok(None);
    };
    backups
        .save(place, with_versions, each_once(done))
        .await
        .map(Some)
}

fn of_backups(dialog: Dialog) -> Dialog {
    dialog.add_filter("Sicherung von Korrigio Agent", &[backup::ENDING])
}

/// Tells a number only when it is another one.
fn each_once(done: Channel<u32>) -> impl Fn(u32) + Send + 'static {
    let (tell, last) = (pass_on(done), Cell::new(None));
    move |percent| {
        if last.replace(Some(percent)) != Some(percent) {
            tell(percent);
        }
    }
}

/// Checks a backup that the teacher chooses and makes it ready. Returns nothing when they cancel.
#[tauri::command]
pub async fn open_backup(
    window: tauri::Window,
    backups: State<'_, Backups>,
    done: Channel<u32>,
) -> Result<Option<FoundBackup>, BackupProblem> {
    let choose =
        |dialog: Dialog| of_backups(dialog.set_title("Sicherung auswählen")).blocking_pick_file();
    let Some(file) = ask(window, choose).await? else {
        return Ok(None);
    };
    backups.open(file, each_once(done)).await.map(Some)
}

/// The teacher does not want to restore the backup that was opened last.
#[tauri::command]
pub async fn close_backup(backups: State<'_, Backups>) -> Result<(), BackupProblem> {
    backups.give_up().await
}

/// Puts the backup that was opened last in the place of everything that the app has, and starts the app again.
#[tauri::command]
pub async fn restore_backup(
    app: tauri::AppHandle,
    backups: State<'_, Backups>,
) -> Result<(), BackupProblem> {
    backups.restore(move || app.restart()).await
}

/// A newer version of the app, if there is one.
#[tauri::command]
pub async fn find_update(
    app: tauri::AppHandle,
    updates: State<'_, Updates>,
) -> Result<Option<NewVersion>, UpdateProblem> {
    updates.find(&app).await
}

/// Installs the version that was found and starts the app again. `done` learns how much of it is loaded.
#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    updates: State<'_, Updates>,
    agent: TheAgent<'_>,
    done: Channel<u32>,
) -> Result<(), UpdateProblem> {
    let agent = agent.inner().clone();
    updates.install(app, agent, each_once(done)).await
}

/// How a restore ended when the app was started. Nothing if there was none.
#[tauri::command]
pub async fn restore_end(backups: State<'_, Backups>) -> Result<Option<RestoreEnd>, Problem> {
    Ok(backups.end)
}

/// Opens a web page. Nothing else: an address can also start a program.
pub(crate) fn open_in_browser(url: &str) -> Result<(), ai::Problem> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(ai::Problem::Failed);
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|error| {
        eprintln!("the browser could not be opened: {error}");
        ai::Problem::NoBrowser
    })
}

/// Reads a picture for the message to Felix. Nothing if the teacher has cancelled or there is none. Returns the address with the
/// picture in it.
#[tauri::command]
pub async fn add_feedback_picture(
    window: tauri::Window,
    drops: State<'_, Drops>,
    source: FileSource,
) -> Result<Option<String>, FeedbackProblem> {
    match intake::take_picture(source, window, &drops).await? {
        Some(chosen) => feedback::picture(chosen).await.map(Some),
        None => Ok(None),
    }
}

/// A picture of what the window shows at this moment, for the message to Felix.
#[tauri::command]
pub async fn take_screenshot(window: tauri::WebviewWindow) -> Result<String, FeedbackProblem> {
    feedback::screenshot(&window).await
}

/// Sends the message to Felix.
#[tauri::command]
pub async fn send_feedback(
    sender: State<'_, feedback::Sender>,
    feedback: Feedback,
) -> Result<(), FeedbackProblem> {
    sender.send(&feedback).await
}

/// Sends the message to Felix that the agent has suggested in this chat, as it stands there.
#[tauri::command]
pub async fn send_suggested_feedback(
    agent: TheAgent<'_>,
    sender: State<'_, feedback::Sender>,
    chat: u32,
) -> Result<(), FeedbackProblem> {
    agent.send_suggested_feedback(chat, &sender).await
}

/// Notes that the teacher does not want to send it, or has sent it from the panel.
#[tauri::command]
pub async fn answer_feedback(
    agent: TheAgent<'_>,
    chat: u32,
    answer: FeedbackAnswer,
) -> Result<(), Problem> {
    agent.answer_feedback(chat, answer)
}

/// A click on one of the window's own buttons.
#[tauri::command]
pub async fn change_window(
    window: tauri::WebviewWindow,
    change: WindowChange,
) -> Result<(), Problem> {
    title_row::change(&window, change).map_err(|error| {
        eprintln!("the window could not be changed ({change:?}): {error}");
        Problem::Failed
    })
}

#[tauri::command]
pub async fn window_shape(window: tauri::WebviewWindow) -> Result<WindowShape, Problem> {
    // Asked with every change of the size, so only the window logs it, and once.
    title_row::shape_of(&window).map_err(|_| Problem::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_an_official_page_of_its_own() {
        use FederalState::*;
        let states = [
            BB, BE, BW, BY, HB, HE, HH, MV, NI, NW, RP, SH, SL, SN, ST, TH,
        ];
        let pages: std::collections::HashSet<_> = states.map(curricula_of).into();
        assert_eq!(pages.len(), states.len());
        assert!(pages.iter().all(|page| page.starts_with("https://")));
    }

    #[test]
    fn counts_the_parts_in_the_licences_and_nothing_in_their_texts() {
        let two = "Kopf\nQuelle: a\n\nEins 1\n  Quelle: b\n  Texte: 1, 2\n\nZwei\n  Quelle: c\n  Text: 1\n\nTexte\n=====\n  Quelle: d\n";
        assert_eq!(count_parts(two), 2);
        assert_eq!(count_parts(&two.replace('\n', "\r\n")), 2);
        let supplied = include_str!("../../notices/Lizenzen.txt");
        assert!(count_parts(supplied) > 1000);
    }

    #[test]
    fn opens_only_web_pages() {
        for address in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "/bin/ls",
            "httpx:a",
            "",
        ] {
            assert_eq!(
                open_in_browser(address),
                Err(ai::Problem::Failed),
                "{address}"
            );
        }
    }

    #[test]
    fn a_click_opens_documents_and_never_starts_a_program() {
        for name in ["Plan.docx", "Karte.PDF", "a.b.pptx", "Bild.jpeg"] {
            assert!(is_document(Path::new(name)), "{name}");
        }
        let programs = [
            "a.sh",
            "Plan.docx.exe",
            "a.docm",
            "a.desktop",
            "a.html",
            "a.bat",
            "a.lnk",
        ];
        for name in programs.iter().chain(&["ohne", ".docx", "docx"]) {
            assert!(!is_document(Path::new(name)), "{name}");
        }
    }
}
