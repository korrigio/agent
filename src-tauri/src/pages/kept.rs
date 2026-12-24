//! Keeps the PDFs of the documents that were looked at last. The converter needs seconds for a document, and drawing a page
//! of its PDF takes only a moment, so nobody waits twice for the same document.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tempfile::TempPath;
use tokio::sync::OnceCell;

use super::Converter;
use crate::files::Version;

/// All kept PDFs together. Those of long presentations have 1 to 14 MB.
const MAX_BYTES: u64 = 200 * 1024 * 1024;

/// A document as it was looked at: its content, and the ending that says how it is read.
pub(super) type Key = (Version, String);

/// The document as a PDF. The file goes when nobody needs it any more.
#[derive(Debug)]
pub struct Pdf {
    pub(super) key: Key,
    pub(super) file: TempPath,
    pub(super) size: u64,
    pub(super) converted_by: Option<Converter>,
}

pub(super) struct Kept {
    /// In the app's own folder. Only this run of the app uses what is in it.
    folder: PathBuf,
    /// What an earlier run left there is gone.
    is_emptied: OnceCell<()>,
    /// The one that was used last is at the end.
    documents: Mutex<Vec<Arc<Pdf>>>,
}

impl Kept {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            is_emptied: OnceCell::new(),
            documents: Mutex::default(),
        }
    }

    /// The folder for the PDFs and everything that is made on the way to them. What an earlier run of the app left there is
    /// removed first: the system ends the app without tidying up.
    pub async fn folder(&self) -> std::io::Result<&Path> {
        let empty = || async {
            if let Err(error) = tokio::fs::remove_dir_all(&self.folder).await
                && error.kind() != std::io::ErrorKind::NotFound
            {
                // It only takes up space until the next start: new files never have an old name.
                eprintln!("old pages could not be removed: {error}");
            }
            tokio::fs::create_dir_all(&self.folder).await
        };
        self.is_emptied.get_or_try_init(empty).await?;
        Ok(&self.folder)
    }

    pub fn get(&self, key: &Key) -> Option<Arc<Pdf>> {
        let mut documents = self.documents();
        let place = documents.iter().position(|known| known.key == *key)?;
        let known = documents.remove(place);
        // Somebody can have tidied up the app's folder.
        if !known.file.exists() {
            return None;
        }
        documents.push(known.clone());
        Some(known)
    }

    pub fn add(&self, pdf: Pdf) -> Arc<Pdf> {
        let pdf = Arc::new(pdf);
        let mut documents = self.documents();
        // Two can have made the same one at the same time.
        documents.retain(|known| known.key != pdf.key);
        documents.push(pdf.clone());
        let mut size: u64 = documents.iter().map(|known| known.size).sum();
        while size > MAX_BYTES && documents.len() > 1 {
            size -= documents.remove(0).size;
        }
        pdf
    }

    fn documents(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Pdf>>> {
        self.documents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf(folder: &Path, name: &str, size: u64) -> Pdf {
        let file = tempfile::NamedTempFile::new_in(folder).unwrap();
        Pdf {
            key: (name.into(), "pdf".into()),
            file: file.into_temp_path(),
            size,
            converted_by: None,
        }
    }

    #[test]
    fn drops_what_was_used_longest_ago_but_nothing_that_is_in_use() {
        let folder = tempfile::tempdir().unwrap();
        let kept = Kept::new(folder.path().into());
        let has = |name: &str| kept.get(&(name.into(), "pdf".into())).is_some();
        let half = MAX_BYTES / 2;
        let first = kept.add(pdf(folder.path(), "a", half));
        let second = kept.add(pdf(folder.path(), "b", half)).file.to_path_buf();
        assert!(has("b") && has("a"));
        kept.add(pdf(folder.path(), "c", half));
        assert!(has("a") && has("c") && !has("b"));
        assert!(!second.exists());

        // One that is too large for all others is still kept, and `first` can be read to its end.
        kept.add(pdf(folder.path(), "d", 2 * MAX_BYTES));
        assert!(has("d") && !has("a") && !has("c"));
        assert!(first.file.exists());
        let file = first.file.to_path_buf();
        drop(first);
        assert!(!file.exists());

        // Without its file it has to be made again.
        std::fs::remove_file(&*kept.get(&("d".into(), "pdf".into())).unwrap().file).unwrap();
        assert!(!has("d"));
        kept.add(pdf(folder.path(), "d", 1));

        // The same document again takes the place of the first one.
        kept.add(pdf(folder.path(), "d", 1));
        assert_eq!(kept.documents().len(), 1);
    }

    #[tokio::test]
    async fn begins_with_an_empty_folder() {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join("pages");
        for _ in 0..2 {
            let kept = Kept::new(folder.clone());
            assert_eq!(kept.folder().await.unwrap(), folder);
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
            std::fs::write(folder.join("rest.pdf"), "").unwrap();
            // Only once in each run.
            kept.folder().await.unwrap();
            assert!(folder.join("rest.pdf").exists());
        }
    }
}
