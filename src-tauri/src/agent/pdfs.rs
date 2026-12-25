//! PDFs of documents: saved beside them for the teacher or by the agent, or opened for printing. They are the ones that the panel
//! shows, so their pages look the same.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;

use super::show::Unshown;
use super::store::Chat;
use super::tools::{Done, MAX_OPENED, explain};
use super::{Agent, Item, Pause, shared, unless_stopped};
use crate::files::{Files, ForeignPdf, NewPdf, Opened, Problem, SavedPdfs, Version};
use crate::pages::{PagesError, ending_of, has_pages};

#[derive(Deserialize)]
pub struct MakePdfs {
    documents: BTreeSet<String>,
}

/// What became of the PDF that the teacher wanted.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum PdfOfDocument {
    /// It lies beside the document, with this path.
    Saved(String),
    /// Another one is in the way. Only the teacher can say that it is replaced.
    Foreign(ForeignPdf),
    /// The document cannot be converted.
    Nothing(Unshown),
}

/// Whether the app can make a PDF of a file with this name.
fn can_be_pdf(name: &str) -> bool {
    has_pages(name) && ending_of(name) != "pdf"
}

impl Agent {
    /// Saves the PDF of a document beside it. `replaces` is the version of a foreign one that the teacher wants to have replaced.
    pub async fn save_pdf(
        &self,
        class: u32,
        path: String,
        replaces: Option<Version>,
    ) -> Result<PdfOfDocument, Problem> {
        if !can_be_pdf(&path) {
            return Ok(PdfOfDocument::Nothing(Unshown::UnknownKind));
        }
        let opened = self.document(class, path).await?;
        let bytes = match self.converted(&opened.file).await {
            Ok(pdf) => pdf.content().await?,
            Err(error) => return Ok(PdfOfDocument::Nothing(error.into())),
        };
        let new = NewPdf {
            document: opened.path,
            made_from: opened.version,
            bytes,
            replaces,
        };
        let save = move |files: &mut Files| files.save_pdfs(class, vec![new]);
        Ok(match self.files.with(save).await? {
            SavedPdfs::Saved(mut paths) => PdfOfDocument::Saved(paths.remove(0)),
            SavedPdfs::Foreign(mut foreign) => PdfOfDocument::Foreign(foreign.remove(0)),
        })
    }

    /// Where the PDF of a document is that the teacher can print from their own program. Nothing appears in their folder.
    pub async fn pdf_to_print(
        &self,
        class: u32,
        path: String,
    ) -> Result<Result<PathBuf, Unshown>, Problem> {
        if ending_of(&path) == "pdf" {
            let locate = move |files: &mut Files| files.locate(class, &path);
            return self.files.with(locate).await.map(Ok);
        }
        let opened = self.document(class, path).await?;
        let name = Path::new(&opened.file.name).with_extension("pdf");
        Ok(match self.converted(&opened.file).await {
            Ok(pdf) => Ok(self.pages.lay_out(&pdf, &name.to_string_lossy()).await?),
            Err(error) => Err(error.into()),
        })
    }

    async fn document(&self, class: u32, path: String) -> Result<Opened, Problem> {
        let open = move |files: &mut Files| files.open_file(class, &path);
        self.files.with(open).await
    }

    /// Makes PDFs of documents as they are in the teacher's folders, all of them or none.
    pub(super) async fn make_pdfs(
        &self,
        chat: &Chat,
        arguments: MakePdfs,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let documents = arguments.documents;
        if documents.is_empty() || documents.len() > MAX_OPENED {
            return Ok(Done::only(format!(
                "Name 1 to {MAX_OPENED} documents in one call. Nothing was saved."
            )));
        }
        let mut pdfs = Vec::new();
        let mut refusals = Vec::new();
        for path in documents {
            if !can_be_pdf(&path) {
                refusals.push(format!("{path}: no PDF can be made of this kind of file."));
                continue;
            }
            let opened = match self.open(chat, &path).await {
                Ok(opened) => opened,
                Err(problem) => {
                    refusals.push(explain(problem)?);
                    continue;
                }
            };
            if (chat.work.get(&opened.path)).is_some_and(|own| !own.is_saved()) {
                refusals.push(format!(
                    "{path}: your working folder has a version that is not saved. Save it first."
                ));
                continue;
            }
            let _memory = self.memory(chat.id, shared::PAGES, stop).await?;
            let convert = self.pages.pdf(&opened.file, self.pages.limits);
            match unless_stopped(stop, convert).await? {
                Ok(pdf) => pdfs.push(NewPdf {
                    document: opened.path,
                    made_from: opened.version,
                    bytes: pdf.content().await.map_err(Problem::from)?,
                    replaces: None,
                }),
                Err(error) => {
                    if let PagesError::App(reason) = &error {
                        eprintln!("a PDF could not be made: {reason}");
                    }
                    refusals.push(format!("{path}: {error}."));
                }
            }
        }
        if !refusals.is_empty() {
            let refusals = refusals.join("\n");
            return Ok(Done::only(format!("Nothing was saved.\n{refusals}")));
        }
        if stop.is_cancelled() {
            return Err(Pause::Stopped);
        }
        let class = chat.class.ok_or(Problem::Unknown)?;
        // Not stopped in the middle: otherwise nobody would know that the files are there.
        let saved = self.files.with(move |files| files.save_pdfs(class, pdfs));
        let files = match saved.await {
            Ok(SavedPdfs::Saved(files)) => files,
            Ok(SavedPdfs::Foreign(foreign)) => {
                let paths: Vec<_> = foreign.into_iter().map(|pdf| pdf.path).collect();
                return Ok(Done::only(format!(
                    "Nothing was saved. The app has not made {} from these documents, or somebody has changed it since, so it \
                     is not replaced. The teacher can do that: when they open the document beside the chat and click \"Als PDF \
                     speichern\", the app asks them. Tell them so.",
                    paths.join(", ")
                )));
            }
            Err(Problem::NameTaken(paths)) => {
                return Ok(Done::only(format!(
                    "Nothing was saved. {} is not free: a folder has this name, or it would be the PDF of two of these \
                     documents. Ask the teacher what they want.",
                    paths.join(", ")
                )));
            }
            Err(problem) => return Ok(Done::only(explain(problem)?)),
        };
        let description = match files.len() {
            1 => "PDF erstellt.".into(),
            count => format!("{count} PDFs erstellt."),
        };
        Ok(Done {
            item: Some(Item::Saved {
                description,
                files: files.clone(),
                unchecked: Vec::new(),
            }),
            ..Done::only(format!(
                "Saved in the teacher's folders: {}.",
                files.join(", ")
            ))
        })
    }

    /// What the agent learns about PDFs that are out of date because it has just saved these files. Empty if there are none.
    pub(super) async fn outdated_pdfs(&self, class: u32, saved: Vec<(String, Version)>) -> String {
        let find = move |files: &mut Files| {
            let saved = saved.iter().filter(|(path, _)| can_be_pdf(path));
            let old = saved.filter_map(|(path, version)| files.outdated_pdf(class, path, version));
            Ok(old.collect::<Vec<_>>())
        };
        // What was saved is saved, whatever is wrong here.
        match self.files.with(find).await.unwrap_or_default() {
            old if old.is_empty() => String::new(),
            old => format!(
                " Out of date now: {}, which the app made from the version before. Offer the teacher to renew it, and call \
                 make_pdfs only when they want that.",
                old.join(", ")
            ),
        }
    }
}
