//! From where the teacher adds files to a message: the dialog of the system, the clipboard, or by dragging them into the
//! window. Their paths stay here. The window only says that it wants them.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use arboard::{Clipboard, Error, ImageData};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::ipc::Channel;
use tauri::{DragDropEvent, Window};
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::agent::Chosen;
use crate::files::Problem;
use crate::photo;

#[derive(Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FileSource {
    Dialog,
    Clipboard,
    /// What was dropped last.
    Drop,
}

/// What happens with files that somebody drags over the window.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Drag {
    Over,
    Left,
    /// The window can ask for them now.
    Dropped,
}

#[derive(Default)]
pub struct Drops(Mutex<LastDrop>);

#[derive(Default)]
struct LastDrop {
    watcher: Option<Channel<Drag>>,
    paths: Vec<PathBuf>,
}

impl Drops {
    pub fn watch(&self, watcher: Channel<Drag>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .watcher = Some(watcher);
    }

    pub fn handle(&self, event: &DragDropEvent) {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let drag = match event {
            // Something else than files, for example a text.
            DragDropEvent::Enter { paths, .. } if paths.is_empty() => return,
            DragDropEvent::Enter { .. } => Drag::Over,
            DragDropEvent::Leave => Drag::Left,
            DragDropEvent::Drop { paths, .. } if paths.is_empty() => Drag::Left,
            DragDropEvent::Drop { paths, .. } => {
                last.paths = paths.clone();
                Drag::Dropped
            }
            _ => return,
        };
        if let Some(watcher) = &last.watcher
            && let Err(error) = watcher.send(drag)
        {
            eprintln!("the window did not learn about files over it: {error}");
        }
    }

    fn take(&self) -> Vec<Chosen> {
        as_files(self.take_paths())
    }

    /// The one file that was dropped last, or nothing if it was taken already.
    pub fn take_one(&self) -> Result<Option<PathBuf>, Several> {
        let mut paths = self.take_paths();
        match paths.len() {
            0 | 1 => Ok(paths.pop()),
            _ => Err(Several),
        }
    }

    /// What was dropped last, once.
    fn take_paths(&self) -> Vec<PathBuf> {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut last.paths)
    }
}

/// More than one file was dropped where only one is wanted.
pub struct Several;

fn as_files(paths: Vec<PathBuf>) -> Vec<Chosen> {
    paths.into_iter().map(Chosen::File).collect()
}

/// What the teacher wants to add. Nothing if they have cancelled or if there is nothing.
pub async fn take(
    source: FileSource,
    window: Window,
    drops: &Drops,
) -> Result<Vec<Chosen>, Problem> {
    from(source, drops, move || choose(&window)).await
}

/// Only one picture. What was dropped or pasted can still be something else.
pub async fn take_picture(
    source: FileSource,
    window: Window,
    drops: &Drops,
) -> Result<Option<Chosen>, Problem> {
    let taken = from(source, drops, move || choose_picture(&window)).await?;
    Ok(taken.into_iter().next())
}

async fn from(
    source: FileSource,
    drops: &Drops,
    dialog: impl FnOnce() -> Result<Vec<Chosen>, Problem> + Send + 'static,
) -> Result<Vec<Chosen>, Problem> {
    let blocking: Box<dyn FnOnce() -> Result<Vec<Chosen>, Problem> + Send> = match source {
        FileSource::Drop => return Ok(drops.take()),
        FileSource::Dialog => Box::new(dialog),
        FileSource::Clipboard => Box::new(paste),
    };
    // On Linux, reading what the app itself has copied would wait for ever on the thread of the window.
    let taken = tauri::async_runtime::spawn_blocking(blocking).await;
    taken.map_err(|error| {
        eprintln!("files could not be added: {error}");
        Problem::Failed
    })?
}

fn choose(window: &Window) -> Result<Vec<Chosen>, Problem> {
    let dialog = window.dialog().file().set_title("Dateien hinzufügen");
    let chosen = dialog.set_parent(window).blocking_pick_files();
    chosen_files(chosen.unwrap_or_default())
}

fn choose_picture(window: &Window) -> Result<Vec<Chosen>, Problem> {
    let dialog = window.dialog().file().set_title("Bild auswählen");
    let dialog = dialog.add_filter("Bilder", &photo::endings());
    let chosen = dialog.set_parent(window).blocking_pick_file();
    chosen_files(chosen.into_iter().collect())
}

fn chosen_files(paths: Vec<FilePath>) -> Result<Vec<Chosen>, Problem> {
    let paths: Result<Vec<_>, _> = paths.into_iter().map(|path| path.into_path()).collect();
    paths.map(as_files).map_err(|error| {
        eprintln!("the dialog did not return a file: {error}");
        Problem::Failed
    })
}

/// Files that were copied in the file manager, or a picture.
fn paste() -> Result<Vec<Chosen>, Problem> {
    let mut clipboard = Clipboard::new().map_err(unreadable)?;
    if let Some(paths) = there(clipboard.get().file_list())?
        && !paths.is_empty()
    {
        return Ok(as_files(paths));
    }
    let picture = there(clipboard.get_image())?;
    let picture = picture.map(|picture: ImageData| Chosen::Pixels {
        width: picture.width,
        height: picture.height,
        pixels: picture.bytes.into_owned(),
    });
    Ok(picture.into_iter().collect())
}

/// Nothing if the clipboard has nothing of this kind.
fn there<T>(read: Result<T, Error>) -> Result<Option<T>, Problem> {
    match read {
        Ok(content) => Ok(Some(content)),
        Err(Error::ContentNotAvailable) => Ok(None),
        Err(error) => Err(unreadable(error)),
    }
}

fn unreadable(error: Error) -> Problem {
    eprintln!("the clipboard cannot be read: {error}");
    Problem::NoClipboard
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use tauri::PhysicalPosition;

    use super::*;

    #[test]
    fn an_empty_clipboard_is_no_problem_and_a_broken_one_is() {
        assert_eq!(there(Ok(1)), Ok(Some(1)));
        assert_eq!(there::<()>(Err(Error::ContentNotAvailable)), Ok(None));
        for error in [Error::ConversionFailure, Error::ClipboardOccupied] {
            assert_eq!(there::<()>(Err(error)), Err(Problem::NoClipboard));
        }
    }

    #[test]
    fn tells_the_window_about_files_and_gives_them_once() {
        let drops = Drops::default();
        let told = Arc::new(Mutex::new(Vec::new()));
        drops.watch(Channel::new({
            let told = told.clone();
            move |step| {
                told.lock().unwrap().push(step.deserialize::<String>()?);
                Ok(())
            }
        }));
        let position = PhysicalPosition::new(0.0, 0.0);
        let two = || vec![PathBuf::from("a.docx"), PathBuf::from("b.jpg")];
        let enter = |paths| drops.handle(&DragDropEvent::Enter { paths, position });
        let drop = |paths| drops.handle(&DragDropEvent::Drop { paths, position });
        enter(two());
        drops.handle(&DragDropEvent::Over { position });
        drops.handle(&DragDropEvent::Leave);
        enter(two());
        drop(two());
        // Something else than files, for example a text. The files still wait.
        enter(vec![]);
        drop(vec![]);
        let told = told.lock().unwrap();
        assert_eq!(*told, ["over", "left", "over", "dropped", "left"]);
        assert_eq!(drops.take().len(), 2);
        assert_eq!(drops.take().len(), 0);
    }

    #[test]
    fn one_file_is_wanted_and_not_several() {
        let drops = Drops::default();
        let position = PhysicalPosition::new(0.0, 0.0);
        let drop = |names: &[&str]| {
            let paths = names.iter().map(PathBuf::from).collect();
            drops.handle(&DragDropEvent::Drop { paths, position });
        };
        assert!(matches!(drops.take_one(), Ok(None)));
        drop(&["a.zip", "b.zip"]);
        assert!(drops.take_one().is_err());
        assert!(matches!(drops.take_one(), Ok(None)), "they are gone");
        drop(&["a.zip"]);
        assert!(matches!(drops.take_one(), Ok(Some(path)) if path == Path::new("a.zip")));
    }
}
