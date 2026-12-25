//! Saves files from the working folder into the teacher's folders, after the agent has looked at their pages.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::Path;

use tokio_util::sync::CancellationToken;

use super::store::{Chat, WorkFile};
use super::tools::{Done, Move, Save, check, explain};
use super::{Agent, Item, Pause};
use crate::files::{Change, Problem};
use crate::pages::{PAGES_AT_ONCE, PagesError};
use crate::workspace::File;

/// Longer is no description.
const MAX_DESCRIPTION: usize = 200;

/// Kinds of files with pages that the agent can make.
const DOCUMENTS: &[&str] = &["docx", "pptx", "ppsx", "odt", "pdf"];

/// One file of the working folder and the path it gets.
struct Planned<'a> {
    path: String,
    to: String,
    file: &'a WorkFile,
}

/// Whether the agent knows what a document looks like.
enum Look {
    Known,
    /// The pages of this document cannot be shown.
    Impossible,
    /// What the model has to do before.
    Missing(String),
}

impl Agent {
    pub(super) async fn save(
        &self,
        chat: &Chat,
        arguments: Save,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let description: String = arguments
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let description: String = description.chars().take(MAX_DESCRIPTION).collect();
        if description.is_empty() {
            return Ok(Done::only("The description is missing. Nothing was saved."));
        }
        let planned = match plan(chat, arguments.files, arguments.moves) {
            Ok(planned) => planned,
            Err(refusal) => return Ok(Done::only(refusal)),
        };
        let mut work = chat.work.clone();
        for one in planned.iter().filter(|one| !one.file.added) {
            work.remove(&one.path);
        }
        for one in &planned {
            let base = Some(one.file.content.clone());
            work.insert(
                one.to.clone(),
                WorkFile {
                    base,
                    added: false,
                    ..one.file.clone()
                },
            );
        }
        if let Err(refusal) = check(&work) {
            return Ok(Done::only(format!("Nothing was saved: {refusal}")));
        }
        let mut unchecked = Vec::new();
        let mut refusals = Vec::new();
        for one in planned.iter().filter(|one| !one.file.is_saved()) {
            match self.look_known(chat, one, stop).await? {
                Look::Known => {}
                Look::Impossible => unchecked.push(one.to.clone()),
                Look::Missing(what) => refusals.push(format!("{}: {what}", one.path)),
            }
        }
        if !refusals.is_empty() {
            return Ok(Done::only(format!(
                "Nothing was saved.\n{}",
                refusals.join("\n")
            )));
        }

        let mut changes = Vec::new();
        for one in &planned {
            if self.is_in_folder(chat, one).await? {
                continue;
            }
            let bytes = || self.content(chat, &one.file.content);
            changes.push(match (&one.file.base, one.path == one.to) {
                (None, _) => Change::Create {
                    path: one.to.clone(),
                    bytes: bytes()?,
                },
                (Some(base), true) => Change::Edit {
                    path: one.to.clone(),
                    based_on: base.clone(),
                    bytes: bytes()?,
                },
                (Some(base), false) => Change::Move {
                    from: one.path.clone(),
                    to: one.to.clone(),
                    based_on: base.clone(),
                    bytes: if one.file.is_saved() {
                        None
                    } else {
                        Some(bytes()?)
                    },
                },
            });
        }
        if stop.is_cancelled() {
            return Err(Pause::Stopped);
        }
        if !changes.is_empty() {
            let for_history = description.clone();
            let class = chat.class.ok_or(Problem::Unknown)?;
            let saved = self.files.with(move |files| {
                let answer = files.prepare(class, &for_history, changes)?;
                files.save(class, answer).inspect_err(|_| {
                    // The finished files stay in the working folder, and saving again prepares the same answer. One that is only
                    // partly taken back does not wait; the file service settles it.
                    let _ = files.discard(class, answer);
                })
            });
            // Not stopped in the middle: otherwise nobody would know that the files are there.
            if let Err(problem) = saved.await {
                return Ok(Done::only(explain(problem)?));
            }
        }

        let saved = (planned.iter()).map(|one| (one.to.clone(), one.file.content.clone()));
        let old_pdfs = match chat.class {
            Some(class) => self.outdated_pdfs(class, saved.collect()).await,
            None => String::new(),
        };
        let files: Vec<String> = planned.into_iter().map(|one| one.to).collect();
        let mut text = format!("Saved in the teacher's folders: {}.", files.join(", "));
        text += &old_pdfs;
        if !unchecked.is_empty() {
            text += &format!(
                " The pages of {} could not be shown. Tell the teacher that nobody has checked the layout.",
                unchecked.join(", ")
            );
        }
        Ok(Done {
            item: Some(Item::Saved {
                description,
                files,
                unchecked,
            }),
            work: Some(work),
            ..Done::only(text)
        })
    }

    /// Whether the file is already there with this content under its new path, for example because the app crashed right
    /// after saving.
    async fn is_in_folder(&self, chat: &Chat, one: &Planned<'_>) -> Result<bool, Pause> {
        let has_content = match self.open(chat, &one.to).await {
            Ok(there) => there.version == one.file.content,
            Err(Problem::Missing(_)) => false,
            // Saving says what is wrong.
            Err(problem) => explain(problem).map(|_| false)?,
        };
        // The old name of a new file was never one of the teacher's.
        if one.path == one.to || one.file.base.is_none() || !has_content {
            return Ok(has_content);
        }
        // A move is only done when the old name is gone.
        Ok(matches!(
            self.open(chat, &one.path).await,
            Err(Problem::Missing(_))
        ))
    }

    /// Whether the agent has looked at every page of the document. A page that looks the same as in the teacher's version
    /// does not count, because the agent did not change it.
    async fn look_known(
        &self,
        chat: &Chat,
        one: &Planned<'_>,
        stop: &CancellationToken,
    ) -> Result<Look, Pause> {
        let file = one.file;
        if file.added {
            // It is the teacher's own.
            return Ok(Look::Known);
        }
        // The name it gets decides, not one that it only had in the working folder.
        let ending = Path::new(&one.to).extension().and_then(OsStr::to_str);
        let ending = ending.unwrap_or_default().to_lowercase();
        if !DOCUMENTS.contains(&ending.as_str()) {
            return Ok(Look::Known);
        }
        let not_seen = |pages: usize| -> BTreeSet<usize> {
            (1..=pages)
                .filter(|page| !file.looked_at.contains(page))
                .collect()
        };
        if file.pages.is_some_and(|pages| not_seen(pages).is_empty()) {
            return Ok(Look::Known);
        }
        let document = |version: &str, name: &str| -> Result<File, Pause> {
            Ok(File {
                name: name.into(),
                bytes: self.content(chat, version)?,
            })
        };
        let new = document(&file.content, &one.to)?;
        let new = self.all_pages(chat, &new, stop).await?;
        let old = match &file.base {
            Some(base) => {
                let old = document(base, &one.path)?;
                Some(self.all_pages(chat, &old, stop).await?)
            }
            None => None,
        };
        let new = match (new, &old) {
            (Ok(new), _) => new,
            (Err(PagesError::App(reason)), _) => {
                eprintln!("the pages of a document could not be checked: {reason}");
                return Ok(Look::Impossible);
            }
            // The teacher's own version cannot be shown either, so it is not the agent's fault.
            (Err(_), Some(Err(cause))) if !matches!(cause, PagesError::UnknownFormat) => {
                return Ok(Look::Impossible);
            }
            (Err(error), _) => {
                return Ok(Look::Missing(format!(
                    "{error}. Repair it and look at its pages."
                )));
            }
        };
        let mut missing = not_seen(new.len());
        if let Some(Ok(old)) = old {
            missing.retain(|page| old.get(page) != new.get(page));
        }
        if missing.is_empty() {
            return Ok(Look::Known);
        }
        let missing: Vec<_> = missing.iter().map(usize::to_string).collect();
        Ok(Look::Missing(format!(
            "you have not looked at these pages yet as they are now: {}. Look at them with look_at_pages, correct what is \
             wrong, and save then.",
            missing.join(", ")
        )))
    }

    async fn all_pages(
        &self,
        chat: &Chat,
        document: &File,
        stop: &CancellationToken,
    ) -> Result<Result<BTreeMap<usize, Vec<u8>>, PagesError>, Pause> {
        let mut pages = BTreeMap::new();
        loop {
            let first = pages.len() + 1;
            let wanted = first..=first + PAGES_AT_ONCE - 1;
            let seen = match self.look(chat, document, wanted, stop).await? {
                Ok(seen) => seen,
                Err(error) => return Ok(Err(error)),
            };
            let pictures = seen.pictures.into_iter();
            pages.extend(pictures.map(|picture| (picture.page, picture.jpeg)));
            if pages.len() >= seen.total || pages.len() < first {
                return Ok(Ok(pages));
            }
        }
    }
}

/// Which file goes where, or why that is not possible.
fn plan(chat: &Chat, files: Vec<String>, moves: Vec<Move>) -> Result<Vec<Planned<'_>>, String> {
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    for path in files {
        targets.insert(path.clone(), path);
    }
    for Move { from, to } in moves {
        targets.insert(from, to);
    }
    if targets.is_empty() {
        return Err("Say which files. Nothing was saved.".into());
    }
    let mut planned = Vec::new();
    for (path, to) in targets {
        let Some(file) = chat.work.get(&path) else {
            return Err(format!(
                "{path} is not in your working folder. Open or create it first. Nothing was saved."
            ));
        };
        if to != path && chat.work.contains_key(&to) {
            return Err(format!(
                "{to} already exists in your working folder. Nothing was saved."
            ));
        }
        planned.push(Planned { path, to, file });
    }
    Ok(planned)
}
