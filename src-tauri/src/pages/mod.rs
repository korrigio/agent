//! Turns documents into pictures of their pages, so that the agent can look at them. This happens outside the
//! closed workspace: the supplied converter makes a PDF, and the app started a second time draws its pages. The PDFs of the
//! last documents are kept, so that further pages come at once.
//! Documents are untrusted, so both run as their own process with limits.

mod compare;
mod convert;
mod draw;
mod kept;
mod limited;

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fmt, io};

use tokio::sync::OnceCell;

use crate::files::version_of;
use crate::workspace::File;
use kept::{Kept, Key};

pub use compare::{Area, Difference, Side};
pub(crate) use compare::{Look, differences};
pub use convert::{Converter, find_libre_office};
pub(crate) use draw::draw_pages_if_requested;
pub use draw::{Drawn, PageSize};
pub use kept::Pdf;
pub use limited::{Ended, Limits, Stopped, run};

/// More pictures than this at once would be too much for one request to an AI service.
pub const PAGES_AT_ONCE: usize = 20;

pub struct Pages {
    app: PathBuf,
    converter: PathBuf,
    libre_office: Option<PathBuf>,
    pub(crate) limits: Limits,
    kept: Kept,
    /// The folder with the converter's list of all fonts, made at the first use.
    font_list: OnceCell<PathBuf>,
}

#[derive(Debug)]
pub struct Seen {
    /// All pages of the document, not only the ones in `pictures`.
    pub total: usize,
    pub pictures: Vec<PagePicture>,
    /// Which program turned the document into a PDF. Nothing for a PDF.
    pub converted_by: Option<Converter>,
}

pub struct PagePicture {
    /// Counted from 1.
    pub page: usize,
    pub jpeg: Vec<u8>,
    /// Something on the page could not be drawn, for example a damaged picture.
    pub incomplete: bool,
}

/// Without the picture itself, which would fill any message.
impl fmt::Debug for PagePicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            page,
            jpeg,
            incomplete,
        } = self;
        write!(
            f,
            "page {page}: {} bytes, incomplete: {incomplete}",
            jpeg.len()
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PagesError {
    #[error("this kind of file cannot be turned into pictures")]
    UnknownFormat,
    #[error("the document is protected with a password")]
    Locked,
    #[error("the document is damaged or cannot be converted")]
    Damaged,
    #[error("the document took too long")]
    TimeOver,
    #[error("the document needs too much memory")]
    TooMuchMemory,
    #[error("the document has only {total} pages")]
    NoSuchPage { total: usize },
    #[error("the app could not look at the document: {0}")]
    App(String),
}

impl Pdf {
    /// What the teacher gets as a file.
    pub async fn content(&self) -> io::Result<Vec<u8>> {
        Ok(convert::without_own_name(
            tokio::fs::read(&self.file).await?,
        ))
    }
}

impl From<io::Error> for PagesError {
    fn from(error: io::Error) -> Self {
        Self::App(error.to_string())
    }
}

impl From<Stopped> for PagesError {
    fn from(stopped: Stopped) -> Self {
        match stopped {
            Stopped::TimeOver => Self::TimeOver,
            Stopped::TooMuchMemory => Self::TooMuchMemory,
            Stopped::App(reason) => Self::App(reason),
        }
    }
}

impl Pages {
    /// `app` is the app's own program, `converter` the supplied folder with `x2t`. Without `libre_office` there is
    /// no second try. `folder` is only for this and is emptied at the first use.
    pub fn new(app: &Path, converter: &Path, libre_office: Option<PathBuf>, folder: &Path) -> Self {
        Self {
            // Windows can hand out paths that begin with \\?\, which not every program understands.
            app: dunce::simplified(app).into(),
            converter: dunce::simplified(converter).into(),
            libre_office,
            limits: Limits::default(),
            kept: Kept::new(dunce::simplified(folder).into()),
            font_list: OnceCell::new(),
        }
    }

    /// The limits for each of the programs that work on a document.
    pub fn with_limits(self, limits: Limits) -> Self {
        Self { limits, ..self }
    }

    /// Pictures of the wanted pages, counted from 1. Pages after the last one are left out, and so is everything
    /// after the first `PAGES_AT_ONCE`.
    pub async fn look(
        &self,
        document: &File,
        wanted: RangeInclusive<usize>,
    ) -> Result<Seen, PagesError> {
        let pdf = self.pdf(document, self.limits).await?;
        let drawn = self.draw(&pdf, wanted, self.limits).await?;
        Ok(Seen {
            total: drawn.sizes.len(),
            pictures: drawn.pictures,
            converted_by: pdf.converted_by,
        })
    }

    /// Puts a PDF with this name into the app's own folder, for a program of the teacher. It stays until the app is started
    /// again. The one from before can still be open, so each one gets a folder of its own.
    pub async fn lay_out(&self, pdf: &Pdf, name: &str) -> io::Result<PathBuf> {
        let content = pdf.content().await?;
        let folder = tempfile::tempdir_in(self.kept.folder().await?)?;
        tokio::fs::write(folder.path().join(name), content).await?;
        Ok(folder.keep().join(name))
    }

    /// The document as a PDF, if it was looked at not long ago.
    pub fn kept(&self, document: &File) -> Option<Arc<Pdf>> {
        self.kept.get(&key_of(document))
    }

    /// This version of a document as a PDF, if it was looked at not long ago. Its name says how it is read.
    pub fn kept_version(&self, version: &str, name: &str) -> Option<Arc<Pdf>> {
        self.kept.get(&(version.into(), ending_of(name)))
    }

    /// The document as a PDF, which is kept for the next time. `limits` are those of the converter.
    pub async fn pdf(&self, document: &File, limits: Limits) -> Result<Arc<Pdf>, PagesError> {
        let key = key_of(document);
        if let Some(known) = self.kept.get(&key) {
            return Ok(known);
        }
        let format = &key.1;
        if !has_pages(&document.name) {
            return Err(PagesError::UnknownFormat);
        }
        let folder = self.kept.folder().await?;
        // The converter sees only this folder's plain names, never the name of the document.
        let work = tempfile::tempdir_in(folder)?;
        let source = work.path().join(format!("document.{format}"));
        tokio::fs::write(&source, &document.bytes).await?;
        let (made, converted_by) = match format.as_str() {
            "pdf" => (source, None),
            _ => {
                let (pdf, converter) = self.convert(&source, work.path(), limits).await?;
                (pdf, Some(converter))
            }
        };
        let file = tempfile::Builder::new()
            .suffix(".pdf")
            .tempfile_in(folder)?
            .into_temp_path();
        tokio::fs::rename(&made, &file).await?;
        Ok(self.kept.add(Pdf {
            size: tokio::fs::metadata(&file).await?.len(),
            key,
            file,
            converted_by,
        }))
    }
}

/// Whether the app can make pictures of the pages of a file with this name.
pub fn has_pages(name: &str) -> bool {
    let formats = ["pdf", "docx", "pptx", "ppsx", "odt", "doc", "ppt"];
    formats.contains(&ending_of(name).as_str())
}

/// In small letters, and empty if there is none.
pub(crate) fn ending_of(name: &str) -> String {
    let ending = Path::new(name).extension();
    let ending = ending.and_then(|ending| ending.to_str());
    ending.unwrap_or_default().to_lowercase()
}

fn key_of(document: &File) -> Key {
    (version_of(&document.bytes), ending_of(&document.name))
}
