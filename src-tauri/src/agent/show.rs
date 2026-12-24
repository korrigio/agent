//! The document that the teacher looks at beside a chat. The window shows one at a time. The programs for it use the same
//! memory as those of the agent, but as little of it as possible, so that the agent does not wait for the teacher.

use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use specta::Type;
use tokio_util::sync::CancellationToken;

use super::Agent;
use super::shared::{PAGES, TEACHER};
use crate::files::{Problem, Version};
use crate::pages::{Limits, PageSize, PagesError, Pdf, ending_of, has_pages};
use crate::workspace::File;

/// Pages for the window in one call. More of them would keep the memory for too long.
const DRAWN_AT_ONCE: u32 = 5;

/// They take less than a second. A document that never ends shall not keep the agent waiting for a whole minute.
const DRAWING_TIME: Duration = Duration::from_secs(15);

/// Larger pictures would make the window slow. Photos from a phone have less than 20 MB.
const MAX_PICTURE_BYTES: usize = 40 * 1024 * 1024;

/// Kinds of pictures that every window can show.
const PICTURES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
];

/// A file of the class as the window shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct Document {
    /// Size and time of the file before it was read. With another one there is something new to show.
    pub stamp: String,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Content {
    /// The window asks for the pictures of the pages, see `draw_pages`.
    Pages {
        version: Version,
        /// Width and height of every page.
        sizes: Vec<PageSize>,
    },
    /// The address with the whole picture in it.
    Picture(String),
    Nothing(Unshown),
}

/// Pages of the shown document.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Drawing {
    Pages(Vec<DrawnPage>),
    Nothing(Unshown),
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DrawnPage {
    /// Counted from 1.
    pub page: u32,
    /// The address with the whole picture in it.
    pub picture: String,
    /// Something on the page could not be drawn.
    pub incomplete: bool,
}

/// Why something cannot be shown. Its own program may still open it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Unshown {
    UnknownKind,
    Locked,
    Damaged,
    /// It would need too much time or memory.
    TooLarge,
    /// Nothing is wrong with the file.
    AppFault,
}

impl From<PagesError> for Unshown {
    fn from(error: PagesError) -> Self {
        match error {
            PagesError::UnknownFormat => Self::UnknownKind,
            PagesError::Locked => Self::Locked,
            PagesError::Damaged | PagesError::NoSuchPage { .. } => Self::Damaged,
            PagesError::TimeOver | PagesError::TooMuchMemory => Self::TooLarge,
            PagesError::App(reason) => {
                eprintln!("a document could not be shown: {reason}");
                Self::AppFault
            }
        }
    }
}

/// What the teacher looks at.
#[derive(Default)]
pub struct Viewed {
    /// The class and the path. Nothing if no document is open.
    file: Option<(u32, String)>,
    /// Ends the work for this file when the teacher goes on to another one.
    left: CancellationToken,
    pdf: Option<(Version, Arc<Pdf>)>,
}

impl Agent {
    fn viewed(&self) -> MutexGuard<'_, Viewed> {
        let viewed = self.state.viewed.lock();
        viewed.unwrap_or_else(PoisonError::into_inner)
    }

    /// Goes to another file, or to none. What still works for the old one is ended. The same file is only read again, and its
    /// old pages can be drawn until the new ones are there.
    fn view(&self, file: Option<(u32, String)>) -> CancellationToken {
        let mut viewed = self.viewed();
        if viewed.file != file || file.is_none() {
            viewed.left.cancel();
            *viewed = Viewed {
                file,
                ..Viewed::default()
            };
        }
        viewed.left.clone()
    }

    /// Reads a file of the class for the panel beside the chat. Nothing if the teacher has gone on before it was ready.
    pub async fn show_document(
        &self,
        class: u32,
        path: String,
    ) -> Result<Option<Document>, Problem> {
        let left = self.view(Some((class, path.clone())));
        tokio::select! {
            biased;
            () = left.cancelled() => Ok(None),
            shown = self.shown(class, path, &left) => shown.map(Some),
        }
    }

    /// The teacher looks at no document any more.
    pub fn leave_document(&self) {
        self.view(None);
    }

    /// Size and time of a file, see `Document::stamp`.
    pub async fn file_stamp(&self, class: u32, path: String) -> Result<String, Problem> {
        self.files
            .with(move |files| files.stamp(class, &path))
            .await
    }

    async fn shown(
        &self,
        class: u32,
        path: String,
        left: &CancellationToken,
    ) -> Result<Document, Problem> {
        // Before the content is read: a change in between is seen as one afterwards.
        let stamp = self.file_stamp(class, path.clone()).await?;
        let ending = ending_of(&path);
        let kind = PICTURES.iter().find(|(known, _)| *known == ending);
        let content = if kind.is_none() && !has_pages(&path) {
            Content::Nothing(Unshown::UnknownKind)
        } else {
            let read = self.files.with(move |files| files.open_file(class, &path));
            match (read.await, kind) {
                (Err(Problem::TooLarge(_)), _) => Content::Nothing(Unshown::TooLarge),
                (Err(problem), _) => return Err(problem),
                (Ok(opened), Some((_, media_type))) => picture(media_type, &opened.file.bytes),
                (Ok(opened), None) => {
                    let pages = self.pages_of(opened.version, &opened.file, left).await;
                    pages.unwrap_or_else(|error| Content::Nothing(error.into()))
                }
            }
        };
        Ok(Document { stamp, content })
    }

    async fn pages_of(
        &self,
        version: Version,
        document: &File,
        left: &CancellationToken,
    ) -> Result<Content, PagesError> {
        let pdf = self.converted(document).await?;
        let sizes = {
            let _memory = self.memory_for_teacher(TEACHER).await;
            // No pictures yet: the window asks for those that the teacher sees.
            self.pages.sizes(&pdf, self.for_teacher()).await?
        };
        let mut viewed = self.viewed();
        // Otherwise it belongs to another file by now.
        if !left.is_cancelled() {
            viewed.pdf = Some((version.clone(), pdf));
        }
        Ok(Content::Pages { version, sizes })
    }

    /// The document as a PDF. Nearly every one needs less than one gigabyte. Only one that does not is converted with all of
    /// the memory, and waits for it.
    async fn converted(&self, document: &File) -> Result<Arc<Pdf>, PagesError> {
        if let Some(kept) = self.pages.kept(document) {
            return Ok(kept);
        }
        let with = async |gigabytes: u32| {
            let _memory = self.memory_for_teacher(gigabytes).await;
            let limits = self.pages.limits.within(bytes(gigabytes));
            self.pages.pdf(document, limits).await
        };
        match with(TEACHER).await {
            Err(PagesError::TooMuchMemory) => with(PAGES).await,
            converted => converted,
        }
    }

    /// Pictures of pages of the shown document, counted from 1. Nothing if this version is not shown any more.
    pub async fn draw_pages(&self, version: &str, first: u32, last: u32) -> Option<Drawing> {
        let (pdf, left) = {
            let viewed = self.viewed();
            let (_, pdf) = (viewed.pdf.as_ref()).filter(|(shown, _)| shown == version)?;
            (pdf.clone(), viewed.left.clone())
        };
        let last = last.min(first.saturating_add(DRAWN_AT_ONCE - 1));
        let draw = async {
            let _memory = self.memory_for_teacher(TEACHER).await;
            let wanted = first as usize..=last as usize;
            self.pages.draw(&pdf, wanted, self.for_teacher()).await
        };
        let drawn = tokio::select! {
            biased;
            () = left.cancelled() => return None,
            drawn = draw => drawn,
        };
        Some(match drawn {
            Ok(drawn) => {
                let pages = drawn.pictures.into_iter().map(|picture| DrawnPage {
                    page: picture.page as u32,
                    picture: address("image/jpeg", &picture.jpeg),
                    incomplete: picture.incomplete,
                });
                Drawing::Pages(pages.collect())
            }
            Err(error) => Drawing::Nothing(error.into()),
        })
    }

    /// For the programs that draw pages.
    fn for_teacher(&self) -> Limits {
        let limits = self.pages.limits.within(bytes(TEACHER));
        Limits {
            time: limits.time.min(DRAWING_TIME),
            ..limits
        }
    }
}

fn bytes(gigabytes: u32) -> u64 {
    u64::from(gigabytes) * 1024 * 1024 * 1024
}

fn picture(media_type: &str, bytes: &[u8]) -> Content {
    match bytes.len() > MAX_PICTURE_BYTES {
        true => Content::Nothing(Unshown::TooLarge),
        false => Content::Picture(address(media_type, bytes)),
    }
}

fn address(media_type: &str, bytes: &[u8]) -> String {
    format!("data:{media_type};base64,{}", STANDARD.encode(bytes))
}
