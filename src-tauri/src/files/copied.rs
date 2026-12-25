//! The history as a part of a backup: how it is copied, and what is checked and settled in one that comes from a file.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use unicode_normalization::is_nfc;

use super::classes::Class;
use super::history::{AnswerKind, AnswerState, History, Place, Transition, from_json};
use super::moved::is_plain;
use super::{Files, Problem, Version, names};
use crate::backup::{self, BackupProblem};

/// Makes a new history in this folder, or converts the one that is there. Nothing in the folders of the teacher is touched.
pub(crate) fn convert(folder: &Path) -> Result<Vec<Class>, Problem> {
    History::open(folder)?.classes()
}

/// In a copy nothing is in the middle of being saved. Its folders have gone on meanwhile, so nothing may be finished or taken
/// back there. Every file is compared by its content once.
pub(crate) fn settle(copy: &Connection) -> rusqlite::Result<()> {
    copy.execute(
        "DELETE FROM answers WHERE state = ? AND kind <> ?",
        params![AnswerState::Saving, AnswerKind::Agent],
    )?;
    let query = "UPDATE answers SET state = ? WHERE state = ?";
    copy.execute(query, [AnswerState::Waiting, AnswerState::Saving])?;
    copy.execute(query, [AnswerState::Saved, AnswerState::Tidying])?;
    copy.execute("UPDATE documents SET size = NULL, modified = NULL", [])?;
    Ok(())
}

/// Whether every path leads only where it says, and every content has the name of a content. Later nobody asks again.
pub(crate) fn check(copy: &Connection) -> Result<(), BackupProblem> {
    let all = |query: &str, is_right: &dyn Fn(&str) -> bool| {
        let mut query = copy.prepare(query)?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            if !is_right(row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?) {
                return Err(BackupProblem::Damaged);
            }
        }
        Ok(())
    };
    let is_name =
        |name: &str| names::parts(name).is_some_and(|parts| parts.len() == 1) && is_nfc(name);
    all("SELECT name FROM folders", &is_name)?;
    all(
        "SELECT path FROM folders UNION ALL SELECT path FROM documents",
        &is_plain,
    )?;
    all(
        "SELECT version FROM documents WHERE version IS NOT NULL
         UNION ALL SELECT version FROM entries WHERE version IS NOT NULL
         UNION ALL SELECT version FROM pdfs UNION ALL SELECT made_from FROM pdfs",
        &is_version,
    )?;
    let mut query = copy.prepare("SELECT folders, plan FROM answers")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let folders: Vec<PathBuf> = from_json(row, 0)?;
        let plan: Vec<Transition> = from_json(row, 1)?;
        let is_plain = |path: &PathBuf| path.to_str().is_some_and(is_plain);
        let is_right = |place: &Place| is_plain(&place.path) && is_version(&place.version);
        let plan = plan.iter().all(|one| {
            let places = [&one.from, &one.to, &one.same].into_iter().flatten();
            let mut folders = one.made_folders.iter().chain(&one.left_folders);
            places.clone().all(is_right) && folders.all(is_plain)
        });
        if !plan || !folders.iter().all(is_plain) {
            return Err(BackupProblem::Damaged);
        }
    }
    Ok(())
}

/// Whether a text can be the SHA-256 of a content.
pub(crate) fn is_version(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|it| matches!(it, b'0'..=b'9' | b'a'..=b'f'))
}

impl Files {
    /// Copies the history into this new file and returns the contents that belong to it. Without older versions these are only
    /// what a waiting answer still has to save, and nothing that was saved can be undone, as after a school year.
    pub(crate) fn copy_to(
        &mut self,
        file: &Path,
        with_versions: bool,
    ) -> Result<Vec<Version>, BackupProblem> {
        self.settle()?;
        backup::copy_database(&self.history.database, file)?;
        let copy = History {
            database: Connection::open(file)?,
            versions: self.history.versions.clone(),
        };
        settle(&copy.database)?;
        if with_versions {
            return Ok(copy.needed_versions()?.into_iter().collect());
        }
        let query = "UPDATE answers SET state = ? WHERE state = ?";
        (copy.database).execute(query, [AnswerState::Expired, AnswerState::Saved])?;
        Ok(copy.waiting_versions()?)
    }

    /// How many bytes all contents have, and how many without the older versions.
    pub(crate) fn content_sizes(&self) -> Result<(u64, u64), Problem> {
        let size = |versions: &mut dyn Iterator<Item = Version>| {
            let found = versions.filter_map(|it| fs::metadata(self.history.versions.join(it)).ok());
            found.map(|file| file.len()).sum()
        };
        Ok((
            size(&mut self.history.needed_versions()?.into_iter()),
            size(&mut self.history.waiting_versions()?.into_iter()),
        ))
    }

    /// Refuses as long as an answer is only partly in a folder. With another history nobody could take it back.
    pub(crate) fn check_settled(&mut self) -> Result<(), Problem> {
        self.settle()?;
        let unsettled = self.history.unsettled_answers()?;
        match unsettled.iter().any(|it| it.state == AnswerState::Saving) {
            true => Err(Problem::Unfinished),
            false => Ok(()),
        }
    }
}
