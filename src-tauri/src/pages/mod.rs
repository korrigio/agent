//! Turns documents into pictures of their pages, so that the agent can look at them. This happens outside the
//! closed workspace: the supplied converter makes a PDF, and the app started a second time draws its pages.
//! Documents are untrusted, so both run as their own process with limits.

mod convert;
mod draw;
mod limited;

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::{fmt, io};

use tempfile::TempDir;
use tokio::sync::OnceCell;

use crate::workspace::File;

pub use convert::{Converter, find_libre_office};
pub(crate) use draw::draw_pages_if_requested;
pub use limited::{Ended, Limits, Stopped, run};

/// More pictures than this at once would be too much for one request to an AI service.
pub const PAGES_AT_ONCE: usize = 20;

pub struct Pages {
    app: PathBuf,
    converter: PathBuf,
    libre_office: Option<PathBuf>,
    limits: Limits,
    /// The converter's list of all fonts, made at the first use.
    font_list: OnceCell<TempDir>,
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
    /// no second try.
    pub fn new(app: &Path, converter: &Path, libre_office: Option<PathBuf>) -> Self {
        Self {
            // Windows can hand out paths that begin with \\?\, which not every program understands.
            app: dunce::simplified(app).into(),
            converter: dunce::simplified(converter).into(),
            libre_office,
            limits: Limits::default(),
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
        let format = Path::new(&document.name)
            .extension()
            .and_then(|ending| ending.to_str())
            .map(str::to_lowercase)
            .unwrap_or_default();
        // The converter sees only this folder's plain names, never the name of the document.
        let folder = tempfile::tempdir()?;
        let source = folder.path().join(format!("document.{format}"));
        let (pdf, converted_by) = match format.as_str() {
            "pdf" => {
                tokio::fs::write(&source, &document.bytes).await?;
                (source, None)
            }
            "docx" | "pptx" | "ppsx" | "odt" | "doc" | "ppt" => {
                tokio::fs::write(&source, &document.bytes).await?;
                let (pdf, converter) = self.convert(&source, folder.path()).await?;
                (pdf, Some(converter))
            }
            _ => return Err(PagesError::UnknownFormat),
        };
        let (total, pictures) = self.draw(&pdf, folder.path(), wanted).await?;
        Ok(Seen {
            total,
            pictures,
            converted_by,
        })
    }
}
