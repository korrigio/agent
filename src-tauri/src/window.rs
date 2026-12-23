//! What the window can ask for. It only knows paths inside the folder, never where the folder is.

use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use specta::Type;
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::agent::{Agent, Conversation, Progress};
use crate::ai::{self, Account, Accounts, Ai};
use crate::files::{Entry, FileService, Files, Folder, Problem};

type Service<'a> = State<'a, Arc<FileService>>;

/// Files that a click opens in their program. Everything else is shown in the file manager instead, because
/// the agent can create files of any kind, and a click must not start a program.
const DOCUMENTS: &[&str] = &[
    "docx", "doc", "odt", "rtf", "pptx", "ppt", "ppsx", "pps", "odp", "xlsx", "xls", "ods", "csv",
    "pdf", "txt", "md", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "mp3",
    "wav", "m4a", "ogg", "mp4", "mov", "webm", "ggb",
];

/// The file in the resources with the licences, made by `notices/generate.py`.
pub(crate) const LICENCES: &str = "Lizenzen.txt";

/// Lets the teacher choose a folder. Returns nothing when they cancel.
#[tauri::command]
pub async fn choose_folder(
    window: tauri::Window,
    files: Service<'_>,
    agent: State<'_, Agent>,
) -> Result<Option<Folder>, Problem> {
    let choose = move || {
        let dialog = window.dialog().file().set_title("Ordner auswählen");
        dialog.set_parent(&window).blocking_pick_folder()
    };
    let chosen = tauri::async_runtime::spawn_blocking(choose).await;
    let Some(chosen) = chosen.map_err(|_| Problem::Failed)? else {
        return Ok(None);
    };
    let folder = chosen.into_path().map_err(|_| Problem::FolderUnreadable)?;
    // The window does not offer it then.
    if agent.is_working() {
        return Err(Problem::Failed);
    }
    let choose = move |files: &mut Files| {
        files.choose(&folder)?;
        files.list()
    };
    files.with(choose).await
}

/// The files of the chosen folder. Returns nothing if none was chosen yet.
#[tauri::command]
pub async fn list_files(files: Service<'_>) -> Result<Option<Folder>, Problem> {
    files.with(Files::list).await
}

/// All versions of a document, the newest first.
#[tauri::command]
pub async fn show_history(files: Service<'_>, document: u32) -> Result<Vec<Entry>, Problem> {
    files.with(move |files| files.entries(document)).await
}

#[tauri::command]
pub async fn restore_version(files: Service<'_>, entry: u32) -> Result<(), Problem> {
    files.with(move |files| files.restore(entry)).await
}

#[tauri::command]
pub async fn undo_change(files: Service<'_>, answer: u32) -> Result<(), Problem> {
    files.with(move |files| files.undo(answer)).await
}

/// Opens a document in its program, or shows any other file in the file manager.
#[tauri::command]
pub async fn open_file(files: Service<'_>, path: String) -> Result<(), Problem> {
    files
        .with(move |files| {
            let file = files.locate(&path)?;
            let file = dunce::simplified(&file);
            let opened = if is_document(file) {
                tauri_plugin_opener::open_path(file, None::<&str>)
            } else {
                tauri_plugin_opener::reveal_item_in_dir(file)
            };
            opened.map_err(|error| {
                eprintln!("{path} could not be opened: {error}");
                Problem::NoProgram
            })
        })
        .await
}

/// Opens the file with the licences of everything the app contains.
#[tauri::command]
pub async fn open_licences(app: tauri::AppHandle) -> Result<(), Problem> {
    let resources = app.path().resource_dir().map_err(|error| {
        eprintln!("the app does not find its files: {error}");
        Problem::Failed
    })?;
    let file = resources.join(LICENCES);
    let opened = tauri_plugin_opener::open_path(dunce::simplified(&file), None::<&str>);
    opened.map_err(|error| {
        eprintln!("the licences could not be opened: {error}");
        Problem::NoProgram
    })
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

#[tauri::command]
pub async fn cancel_sign_in(ai: State<'_, Arc<Ai>>) -> Result<(), ai::Problem> {
    ai.cancel_sign_in();
    Ok(())
}

#[tauri::command]
pub async fn connect_gemini(ai: State<'_, Arc<Ai>>, key: String) -> Result<Account, ai::Problem> {
    ai.connect_gemini(&key).await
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
}

#[tauri::command]
pub async fn open_page(page: Page) -> Result<(), ai::Problem> {
    open_in_browser(match page {
        Page::ChatGptUsage => "https://chatgpt.com/settings/usage",
        Page::GeminiUsage => "https://aistudio.google.com/usage",
        Page::GeminiKeys => "https://aistudio.google.com/apikey",
    })
}

/// Opens the address of a source. The window only offers addresses that the AI service named as sources.
#[tauri::command]
pub async fn open_link(address: String) -> Result<(), ai::Problem> {
    open_in_browser(&address)
}

/// The chat of the chosen folder. Returns nothing if there is none yet.
#[tauri::command]
pub async fn show_chat(agent: State<'_, Agent>) -> Result<Option<Conversation>, Problem> {
    agent.conversation().await
}

/// Sends a message and returns when the agent has finished or is paused.
#[tauri::command]
pub async fn send_message(
    agent: State<'_, Agent>,
    text: String,
    service: ai::Service,
    progress: Channel<Progress>,
) -> Result<Conversation, Problem> {
    agent.send(&text, service, &mut pass_on(&progress)).await
}

/// Goes on after a pause and returns like `send_message`.
#[tauri::command]
pub async fn continue_chat(
    agent: State<'_, Agent>,
    progress: Channel<Progress>,
) -> Result<Conversation, Problem> {
    agent.resume(&mut pass_on(&progress)).await
}

/// The window can be gone, and the agent works on without it.
fn pass_on(progress: &Channel<Progress>) -> impl FnMut(Progress) + Send + '_ {
    |step| {
        if let Err(error) = progress.send(step) {
            eprintln!("the window did not learn about a step: {error}");
        }
    }
}

#[tauri::command]
pub async fn stop_agent(agent: State<'_, Agent>) -> Result<(), Problem> {
    agent.stop();
    Ok(())
}

/// Ends the chat of the folder. The next message begins a new one.
#[tauri::command]
pub async fn new_chat(agent: State<'_, Agent>) -> Result<(), Problem> {
    agent.close().await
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

#[cfg(test)]
mod tests {
    use super::*;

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
