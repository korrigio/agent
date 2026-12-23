//! What the window can ask for. It only knows paths inside the folder, never where the folder is.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use specta::Type;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::ai::{self, Accounts, Ai};
use crate::files::{Entry, Files, Folder, Problem};

/// Files that a click opens in their program. Everything else is shown in the file manager instead, because
/// the agent can create files of any kind, and a click must not start a program.
const DOCUMENTS: &[&str] = &[
    "docx", "doc", "odt", "rtf", "pptx", "ppt", "ppsx", "pps", "odp", "xlsx", "xls", "ods", "csv",
    "pdf", "txt", "md", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "mp3",
    "wav", "m4a", "ogg", "mp4", "mov", "webm", "ggb",
];

/// The file service, opened at the first call. One call after the other uses it.
#[derive(Default)]
pub struct Service(Mutex<Option<Files>>);

/// Works with the file service outside the window's own thread.
async fn with_files<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&mut Files) -> Result<T, Problem> + Send + 'static,
) -> Result<T, Problem> {
    let work = move || {
        let service = app.state::<Service>();
        // Each operation settles what an earlier one left behind, also after a panic.
        let mut files = service.0.lock().unwrap_or_else(PoisonError::into_inner);
        let files = match &mut *files {
            Some(files) => files,
            closed => {
                let data = app.path().app_local_data_dir().map_err(|error| {
                    eprintln!("there is no folder for the app's data: {error}");
                    Problem::HistoryUnavailable
                })?;
                closed.insert(Files::open(&data)?)
            }
        };
        work(files)
    };
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| {
            eprintln!("an operation was interrupted: {error}");
            Problem::Failed
        })?
}

/// Lets the teacher choose a folder. Returns nothing when they cancel.
#[tauri::command]
pub async fn choose_folder(window: tauri::Window) -> Result<Option<Folder>, Problem> {
    let app = window.app_handle().clone();
    let choose = move || {
        let dialog = window.dialog().file().set_title("Ordner auswählen");
        dialog.set_parent(&window).blocking_pick_folder()
    };
    let chosen = tauri::async_runtime::spawn_blocking(choose).await;
    let Some(chosen) = chosen.map_err(|_| Problem::Failed)? else {
        return Ok(None);
    };
    let folder = chosen.into_path().map_err(|_| Problem::FolderUnreadable)?;
    with_files(app, move |files| {
        files.choose(&folder)?;
        files.list()
    })
    .await
}

/// The files of the chosen folder. Returns nothing if none was chosen yet.
#[tauri::command]
pub async fn list_files(app: AppHandle) -> Result<Option<Folder>, Problem> {
    with_files(app, Files::list).await
}

/// All versions of a document, the newest first.
#[tauri::command]
pub async fn show_history(app: AppHandle, document: u32) -> Result<Vec<Entry>, Problem> {
    with_files(app, move |files| files.entries(document)).await
}

#[tauri::command]
pub async fn restore_version(app: AppHandle, entry: u32) -> Result<(), Problem> {
    with_files(app, move |files| files.restore(entry)).await
}

#[tauri::command]
pub async fn undo_change(app: AppHandle, answer: u32) -> Result<(), Problem> {
    with_files(app, move |files| files.undo(answer)).await
}

/// Opens a document in its program, or shows any other file in the file manager.
#[tauri::command]
pub async fn open_file(app: AppHandle, path: String) -> Result<(), Problem> {
    with_files(app, move |files| {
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

fn is_document(file: &Path) -> bool {
    let ending = file.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| DOCUMENTS.contains(&ending.to_lowercase().as_str()))
}

#[tauri::command]
pub async fn ai_accounts(ai: State<'_, Ai>) -> Result<Accounts, ai::Problem> {
    Ok(ai.accounts().await)
}

/// Opens the browser for the sign-in and waits until it is finished. The window also gets the address, because
/// on Linux nobody learns whether a browser has opened.
#[tauri::command]
pub async fn sign_in_chatgpt(
    ai: State<'_, Ai>,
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
pub async fn cancel_sign_in(ai: State<'_, Ai>) -> Result<(), ai::Problem> {
    ai.cancel_sign_in();
    Ok(())
}

#[tauri::command]
pub async fn connect_gemini(ai: State<'_, Ai>, key: String) -> Result<(), ai::Problem> {
    ai.connect_gemini(&key).await
}

/// Returns false if the sign-in could not be ended at the service as well.
#[tauri::command]
pub async fn disconnect_ai(ai: State<'_, Ai>, service: ai::Service) -> Result<bool, ai::Problem> {
    ai.disconnect(service).await
}

/// The web pages that the window can open.
#[derive(Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Page {
    /// How much of the plan is used, and which apps may use it.
    ChatGptUsage,
    GeminiKeys,
}

#[tauri::command]
pub async fn open_page(page: Page) -> Result<(), ai::Problem> {
    open_in_browser(match page {
        Page::ChatGptUsage => "https://chatgpt.com/settings/usage",
        Page::GeminiKeys => "https://aistudio.google.com/apikey",
    })
}

fn open_in_browser(url: &str) -> Result<(), ai::Problem> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|error| {
        eprintln!("the browser could not be opened: {error}");
        ai::Problem::NoBrowser
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
