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
use crate::files::{FileChange, Files, Problem, Version, version_of};
use crate::pages::{
    Difference, Limits, Look, PageSize, PagesError, Pdf, differences, ending_of, has_pages,
};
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
#[serde(rename_all = "camelCase")]
pub struct Document {
    /// Size and time of the file and of the PDF beside it, before it was read. With another one there is something new to show.
    pub stamp: String,
    pub content: Content,
    /// What the agent has changed in it last. Only for a file with pages.
    pub change: Option<FileChange>,
    /// The app made the PDF beside it from an earlier version.
    pub has_old_pdf: bool,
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

/// What a change of the agent has made different in a document.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Comparison {
    /// The window asks for the pictures of both versions, see `draw_pages`.
    Pages {
        before: Version,
        after: Version,
        differences: Vec<Difference>,
        /// Pages of the new version that look the same, but on which something could not be drawn.
        uncertain: Vec<u32>,
    },
    Nothing(Unshown),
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
    /// Both versions, if the teacher compares them.
    compared: Vec<(Version, Arc<Pdf>)>,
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
        let (mut change, mut has_old_pdf) = (None, false);
        let content = if kind.is_none() && !has_pages(&path) {
            Content::Nothing(Unshown::UnknownKind)
        } else {
            let file = path.clone();
            let read = self.files.with(move |files| files.open_file(class, &file));
            match (read.await, kind) {
                (Err(Problem::TooLarge(_)), _) => Content::Nothing(Unshown::TooLarge),
                (Err(problem), _) => return Err(problem),
                (Ok(opened), Some((_, media_type))) => picture(media_type, &opened.file.bytes),
                (Ok(opened), None) => {
                    let version = opened.version.clone();
                    let find = move |files: &mut Files| {
                        let change = files.change_of(class, &path, &version)?;
                        let old_pdf = files.outdated_pdf(class, &path, &version);
                        Ok((change, old_pdf.is_some()))
                    };
                    match self.pages_of(opened.version, &opened.file, left).await {
                        Ok(pages) => {
                            (change, has_old_pdf) = self.files.with(find).await?;
                            pages
                        }
                        Err(error) => Content::Nothing(error.into()),
                    }
                }
            }
        };
        Ok(Document {
            stamp,
            content,
            change,
            has_old_pdf,
        })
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
    pub(super) async fn converted(&self, document: &File) -> Result<Arc<Pdf>, PagesError> {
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

    /// Compares the shown document before and after a change of the agent. Nothing if the teacher has gone on before it was
    /// ready.
    pub async fn compare_change(
        &self,
        class: u32,
        path: String,
        answer: u32,
    ) -> Result<Option<Comparison>, Problem> {
        let left = {
            let viewed = self.viewed();
            if viewed.file != Some((class, path.clone())) {
                return Ok(None);
            }
            viewed.left.clone()
        };
        tokio::select! {
            biased;
            () = left.cancelled() => Ok(None),
            compared = self.compared(class, path, answer, &left) => compared.map(Some),
        }
    }

    async fn compared(
        &self,
        class: u32,
        path: String,
        answer: u32,
        left: &CancellationToken,
    ) -> Result<Comparison, Problem> {
        let read = move |files: &mut Files| files.compared(class, &path, answer);
        let versions = self.files.with(read).await?;
        let compare = async {
            let (mut pdfs, mut looks) = (Vec::new(), Vec::new());
            for file in &versions {
                let pdf = self.converted(file).await?;
                looks.push(self.looks(&pdf).await?);
                pdfs.push((version_of(&file.bytes), pdf));
            }
            // Long documents take a moment, and nothing else may wait for it.
            let compare = move || differences(&looks[0], &looks[1]);
            let compared = tokio::task::spawn_blocking(compare).await;
            let (differences, uncertain) =
                compared.map_err(|error| PagesError::App(error.to_string()))?;
            Ok::<_, PagesError>((pdfs, differences, uncertain))
        };
        Ok(match compare.await {
            Ok((pdfs, differences, uncertain)) => {
                let [before, after] = [0, 1].map(|at| pdfs[at].0.clone());
                let mut viewed = self.viewed();
                // Otherwise they belong to another file by now.
                if !left.is_cancelled() {
                    viewed.compared = pdfs;
                }
                Comparison::Pages {
                    before,
                    after,
                    differences,
                    uncertain,
                }
            }
            Err(error) => Comparison::Nothing(error.into()),
        })
    }

    /// What all pages look like. Between two runs, others can use the memory.
    async fn looks(&self, pdf: &Pdf) -> Result<Vec<Look>, PagesError> {
        let mut looks = Vec::new();
        loop {
            let _memory = self.memory_for_teacher(TEACHER).await;
            let run = self
                .pages
                .looks(pdf, looks.len() + 1, self.for_teacher())
                .await?;
            let (more, total) = run;
            if more.is_empty() {
                return Err(PagesError::App("pages are missing".into()));
            }
            looks.extend(more);
            if looks.len() >= total {
                return Ok(looks);
            }
        }
    }

    /// Pictures of pages of the shown document or of the compared versions, counted from 1. Nothing if this version is not
    /// shown any more.
    pub async fn draw_pages(&self, version: &str, first: u32, last: u32) -> Option<Drawing> {
        let (pdf, left) = {
            let viewed = self.viewed();
            let mut shown = viewed.pdf.iter().chain(&viewed.compared);
            let (_, pdf) = shown.find(|(shown, _)| shown == version)?;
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
    pub(super) fn for_teacher(&self) -> Limits {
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

pub(super) fn address(media_type: &str, bytes: &[u8]) -> String {
    format!("data:{media_type};base64,{}", STANDARD.encode(bytes))
}
