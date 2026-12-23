//! The file service for everybody in the app: opened at the first call, one call after the other.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use super::{Files, Problem};

pub struct FileService {
    /// The app's own folder.
    data: PathBuf,
    files: Mutex<Option<Files>>,
}

impl FileService {
    pub fn new(data: PathBuf) -> Self {
        Self {
            data,
            files: Mutex::default(),
        }
    }

    /// Works with the files on a thread that may block. The work runs to its end, also if nobody waits for it any more.
    pub async fn with<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&mut Files) -> Result<T, Problem> + Send + 'static,
    ) -> Result<T, Problem> {
        let service = self.clone();
        let work = move || {
            // Each operation settles what an earlier one left behind, also after a panic.
            let mut files = service.files.lock().unwrap_or_else(PoisonError::into_inner);
            let files = match &mut *files {
                Some(files) => files,
                closed => closed.insert(Files::open(&service.data)?),
            };
            work(files)
        };
        tokio::task::spawn_blocking(work).await.map_err(|error| {
            eprintln!("an operation was interrupted: {error}");
            Problem::Failed
        })?
    }
}
