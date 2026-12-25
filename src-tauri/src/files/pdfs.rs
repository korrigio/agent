//! PDFs that the app makes of documents. The PDF of a document lies beside it with the same name.
//!
//! A content is a PDF of the app because the app has made it, wherever the file is now. So nothing has to be corrected when a
//! PDF is undone, restored or moved. As soon as somebody else changes it, it is not one any more.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::Serialize;
use specta::Type;

use super::history::{AnswerKind, Event, History, Place, Transition, Version, version_of_file};
use super::names::comparable;
use super::save::problem_with;
use super::{Files, MAX_FILE_BYTES, Problem, disk};
use crate::pages::ending_of;

/// Makes format 3. The content of a PDF, that of the document from which it was made, and how that was read. A row stays true for
/// ever, and it is short, so none is ever deleted.
pub const TABLE: &str = "
BEGIN;
CREATE TABLE pdfs (
    version TEXT NOT NULL, made_from TEXT NOT NULL, ending TEXT NOT NULL,
    PRIMARY KEY (version, made_from, ending)
);
PRAGMA user_version = 3;
COMMIT;
";

/// A PDF for the place beside its document.
#[derive(Debug)]
pub struct NewPdf {
    /// The path of the document.
    pub document: String,
    /// The content of the document from which the PDF was made.
    pub made_from: Version,
    pub bytes: Vec<u8>,
    /// The PDF that the teacher wants to have replaced, although the app has not made it.
    pub replaces: Option<Version>,
}

/// A PDF beside a document that the app has not made from it, or that was changed since.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct ForeignPdf {
    pub path: String,
    pub version: Version,
}

#[derive(Debug, PartialEq)]
pub enum SavedPdfs {
    /// All of them are beside their documents, with these paths.
    Saved(Vec<String>),
    /// These are in the way. Nothing was saved.
    Foreign(Vec<ForeignPdf>),
}

/// What the PDF beside a document is for this document.
#[derive(Debug, PartialEq)]
enum Relation {
    Current,
    OutOfDate,
    Foreign,
}

/// Where the PDF of a document lies. A PDF has none.
pub(super) fn beside(document: &Path) -> Option<PathBuf> {
    (ending(document) != "pdf").then(|| document.with_extension("pdf"))
}

/// It says how a document is read.
fn ending(document: &Path) -> String {
    ending_of(&document.to_string_lossy())
}

impl Files {
    /// Puts PDFs beside their documents, all of them or none. One that is there and shows the document as it is now stays, and one of
    /// an earlier version is replaced. A foreign one is only replaced as `NewPdf` says, and otherwise nothing is saved.
    pub fn save_pdfs(&mut self, class: u32, pdfs: Vec<NewPdf>) -> Result<SavedPdfs, Problem> {
        let class = self.class(class)?;
        self.settle_class(&class)?;
        let mut plan: Vec<Transition> = Vec::new();
        let (mut saved, mut foreign) = (Vec::<String>::new(), Vec::new());
        let (mut names, mut targets) = (Vec::new(), HashSet::new());
        for new in pdfs {
            let document = self.existing(&class, &new.document)?;
            let not_allowed = || Problem::NotAllowed(vec![new.document.clone()]);
            let target = beside(&document).ok_or_else(not_allowed)?;
            let path = class.relative(&target).ok_or_else(not_allowed)?;
            // As everywhere, new names have to differ on every system.
            if !targets.insert(comparable(&path)) {
                return Err(Problem::NameTaken(vec![path]));
            }
            if new.bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(Problem::TooLarge(vec![path]));
            }
            let there = match disk::exists(&target)? {
                true if !target.is_file() => return Err(Problem::NameTaken(vec![path])),
                true => {
                    let target = self.existing(&class, &path)?;
                    self.check_size(&class, &target)?;
                    let version = version_of_file(&target);
                    let version = version.map_err(|cause| problem_with(&class, &target, cause))?;
                    Some(Place {
                        path: target,
                        version,
                    })
                }
                false => None,
            };
            let ending = ending(&document);
            let relation = match &there {
                Some(there) => {
                    let history = &self.history;
                    Some(history.relation(&there.version, &new.made_from, &ending)?)
                }
                None => None,
            };
            saved.push(path.clone());
            match (relation, &there) {
                (Some(Relation::Current), _) => continue,
                (Some(Relation::Foreign), Some(there))
                    if new.replaces.as_ref() != Some(&there.version) =>
                {
                    let version = there.version.clone();
                    foreign.push(ForeignPdf { path, version });
                    continue;
                }
                _ => {}
            }
            names.extend(
                document
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned()),
            );
            let version = self.history.store(&new.bytes)?;
            // Before the file is there: it is true in any case, also when the app ends in between.
            self.history.made_pdf(&version, &new.made_from, &ending)?;
            let to = Place {
                path: there.as_ref().map_or(target, |there| there.path.clone()),
                version,
            };
            plan.push(Transition {
                same: Some(Place {
                    path: document,
                    version: new.made_from,
                }),
                ..Transition::new(Event::Converted, None, there, Some(to))
            });
        }
        if !foreign.is_empty() {
            return Ok(SavedPdfs::Foreign(foreign));
        }
        if !plan.is_empty() {
            let description = match names.as_slice() {
                [name] => format!("PDF von „{name}“ gespeichert"),
                names => format!("{} PDFs gespeichert", names.len()),
            };
            let answer = self.add_answer(&class, AnswerKind::Pdf, &description, plan, None)?;
            let answer = self.waiting(&class, answer)?;
            self.apply(&class, answer)?;
        }
        Ok(SavedPdfs::Saved(saved))
    }

    /// The PDF that the app made of an earlier version of this document, if it still lies beside it. `version` is what the
    /// document contains now. A PDF that cannot be read never keeps anybody from the document.
    pub fn outdated_pdf(&self, class: u32, path: &str, version: &str) -> Option<String> {
        let find = || {
            let class = self.class(class)?;
            let document = self.existing(&class, path)?;
            let Some(pdf) = beside(&document).filter(|pdf| pdf.is_file()) else {
                return Ok(None);
            };
            let path = class.relative(&pdf).ok_or(Problem::Failed)?;
            let pdf = version_of_file(&self.existing(&class, &path)?)?;
            let relation = (self.history).relation(&pdf, version, &ending(&document))?;
            Ok::<_, Problem>((relation == Relation::OutOfDate).then_some(path))
        };
        find().unwrap_or_else(|problem| {
            eprintln!("the PDF beside {path} could not be compared: {problem:?}");
            None
        })
    }
}

impl History {
    fn made_pdf(&self, version: &str, made_from: &str, ending: &str) -> Result<(), Problem> {
        disk::point();
        let query = "INSERT OR IGNORE INTO pdfs (version, made_from, ending) VALUES (?, ?, ?)";
        self.database
            .execute(query, params![version, made_from, ending])?;
        Ok(())
    }

    /// What this PDF is for a document that has this content and ending.
    fn relation(&self, pdf: &str, document: &str, ending: &str) -> Result<Relation, Problem> {
        let query = "SELECT max(made_from = ?) FROM pdfs WHERE version = ? AND ending = ?";
        let is_current: Option<bool> =
            (self.database).query_row(query, [document, pdf, ending], |row| row.get(0))?;
        Ok(match is_current {
            Some(true) => Relation::Current,
            Some(false) => Relation::OutOfDate,
            None => Relation::Foreign,
        })
    }
}
