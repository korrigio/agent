//! Puts all files of an answer into the folder, or none of them. Each change is broken down into steps on one
//! file. A step never overwrites anything: what was there before lies beside the file until the whole
//! answer is recorded, and is compared with the version that the change is based on.
//!
//! `take_back` reverses an answer after a refusal in the middle and after a crash. It decides only by what
//! is on the disk, so it can itself be interrupted at any point.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::classes::{Class, is_there, paths};
use super::history::{
    Answer, AnswerKind, AnswerState, Event, Place, Transition, version_of, version_of_file,
};
use super::{Files, Problem, disk, names};

impl Transition {
    pub fn new(
        event: Event,
        document: Option<u32>,
        from: Option<Place>,
        to: Option<Place>,
    ) -> Self {
        Self {
            event,
            document,
            from,
            to,
            same: None,
            copied: false,
            made_folders: Vec::new(),
            left_folders: Vec::new(),
        }
    }

    /// The document only gets another name or folder.
    pub fn only_moves(&self) -> bool {
        let versions = [&self.from, &self.to].map(|place| place.as_ref().map(|it| &it.version));
        versions[0].is_some() && versions[0] == versions[1]
    }

    /// The name that has to be free, if the document gets a new one.
    pub fn new_path(&self) -> Option<&Path> {
        let to = &self.to.as_ref()?.path;
        let stays = self.from.as_ref().is_some_and(|from| from.path == *to);
        (!stays).then_some(to)
    }

    fn steps(&self) -> Vec<Step<'_>> {
        match (&self.from, &self.to) {
            (None, None) => vec![],
            (None, Some(new)) => vec![Step::Create { new }],
            (Some(old), None) => vec![Step::Remove { old }],
            (Some(old), Some(new)) if self.copied => {
                vec![Step::Create { new }, Step::Remove { old }]
            }
            (Some(old), Some(new)) => {
                let mut steps = vec![];
                if old.version != new.version {
                    let version = &new.version;
                    steps.push(Step::Replace { old, version });
                }
                if old.path != new.path {
                    steps.push(Step::Move {
                        from: &old.path,
                        to: new,
                    });
                }
                steps
            }
        }
    }
}

enum Step<'a> {
    Create { new: &'a Place },
    Replace { old: &'a Place, version: &'a str },
    Remove { old: &'a Place },
    Move { from: &'a Path, to: &'a Place },
}

/// The names beside a file that is being changed. OneDrive and Nextcloud do not synchronise them.
struct Helpers {
    /// The new content while it is written. Only this one can be incomplete.
    part: PathBuf,
    /// The complete new content, or the file itself on its way to another spelling of its name.
    new: PathBuf,
    /// What had the name before.
    old: PathBuf,
}

impl Helpers {
    fn beside(path: &Path, answer: &Answer, position: usize) -> Self {
        let name =
            |role| path.with_file_name(format!(".~korrigio-{}-{position}-{role}.tmp", answer.key));
        Self {
            part: name("part"),
            new: name("new"),
            old: name("old"),
        }
    }
}

impl Files {
    pub(super) fn apply(&mut self, class: &Class, mut answer: Answer) -> Result<(), Problem> {
        let saved = self.check(class, &answer).and_then(|()| {
            for transition in &mut answer.plan {
                transition.made_folders = missing_folders(transition.new_path())?;
            }
            self.history.start_saving(answer.id, &answer.plan)?;
            let run = self
                .run(class, &answer)
                .and_then(|()| self.history.record(&answer));
            run.map_err(|problem| match self.take_back(&answer) {
                Ok(()) => problem,
                Err(cause) => {
                    eprintln!("answer {} could not be taken back: {cause:?}", answer.id);
                    Problem::Unfinished
                }
            })
        });
        match saved {
            Ok(()) => {
                // The answer is saved. What cannot be tidied now is tidied before the next operation.
                if let Err(problem) = self.tidy(&answer) {
                    eprintln!("answer {} could not be tidied up: {problem:?}", answer.id);
                }
                Ok(())
            }
            Err(Problem::Unfinished) => Err(Problem::Unfinished),
            Err(problem) => {
                if answer.kind != AnswerKind::Agent {
                    self.history.drop_answer(answer.id)?;
                }
                Err(problem)
            }
        }
    }

    /// Looks at all files before the first one is written.
    fn check(&mut self, class: &Class, answer: &Answer) -> Result<(), Problem> {
        check_folders(class, paths(&answer.plan))?;
        let mut open = Vec::new();
        let mut changed = Vec::new();
        let mut missing = Vec::new();
        let mut taken = Vec::new();
        for transition in &answer.plan {
            if let Some(Place { path, version }) = &transition.from {
                if !disk::exists(path)? {
                    missing.extend(class.relative(path));
                } else if disk::is_open(path).map_err(|cause| problem_with(class, path, cause))? {
                    open.extend(class.relative(path));
                } else {
                    let failed = |cause| problem_with(class, path, cause);
                    if transition.only_moves() && !transition.copied {
                        // Its content is in the folder the whole time and is not stored.
                        if version_of_file(path).map_err(failed)? != *version {
                            changed.extend(class.relative(path));
                        }
                    } else {
                        let bytes = fs::read(path).map_err(failed)?;
                        match version_of(&bytes) == *version {
                            true => drop(self.history.store(&bytes)?),
                            false => changed.extend(class.relative(path)),
                        }
                    }
                    if let Some(mut document) = self.history.document_at(path)? {
                        self.observe(class, &mut document, super::Care::Exact)?;
                    }
                }
            }
            if let Some(Place { path, version }) = &transition.same {
                if !disk::exists(path)? {
                    missing.extend(class.relative(path));
                } else if version_of_file(path).map_err(|it| problem_with(class, path, it))?
                    != *version
                {
                    changed.extend(class.relative(path));
                }
            }
            if let Some(path) = transition.new_path() {
                let old = transition.from.as_ref().map(|old| old.path.as_path());
                if disk::is_taken(path, old)? {
                    taken.extend(class.relative(path));
                }
            }
        }
        // Open files come first: closing one can change it.
        for (files, problem) in [
            (open, Problem::Open as fn(_) -> _),
            (missing, Problem::Missing),
            (changed, Problem::Changed),
            (taken, Problem::NameTaken),
        ] {
            if !files.is_empty() {
                return Err(problem(files));
            }
        }
        Ok(())
    }

    fn run(&self, class: &Class, answer: &Answer) -> Result<(), Problem> {
        for (position, transition) in answer.plan.iter().enumerate() {
            for folder in &transition.made_folders {
                disk::point();
                match fs::create_dir(folder) {
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                    result => result?,
                }
            }
            for step in transition.steps() {
                self.run_step(class, &step, answer, position)?;
            }
        }
        Ok(())
    }

    fn run_step(
        &self,
        class: &Class,
        step: &Step,
        answer: &Answer,
        position: usize,
    ) -> Result<(), Problem> {
        match step {
            Step::Create { new } => {
                let helpers = Helpers::beside(&new.path, answer, position);
                self.write_new(class, &helpers, &new.path, &new.version, false)?;
                disk::place(&helpers.new, &new.path)
                    .map_err(|cause| problem_with(class, &new.path, cause))
            }
            Step::Replace { old, version } => {
                let helpers = Helpers::beside(&old.path, answer, position);
                self.write_new(class, &helpers, &old.path, version, true)?;
                let open = disk::is_open(&old.path);
                if open.map_err(|cause| problem_with(class, &old.path, cause))? {
                    return Err(Problem::Open(
                        class.relative(&old.path).into_iter().collect(),
                    ));
                }
                disk::swap(&helpers.new, &old.path, &helpers.old)
                    .map_err(|cause| problem_with(class, &old.path, cause))?;
                self.confirm(class, &helpers.old, &old.version, &old.path)
            }
            Step::Remove { old } => {
                let helpers = Helpers::beside(&old.path, answer, position);
                disk::move_new(&old.path, &helpers.old)
                    .map_err(|cause| problem_with(class, &old.path, cause))?;
                self.confirm(class, &helpers.old, &old.version, &old.path)
            }
            Step::Move { from, to } => {
                let moved = if is_other_spelling(from, &to.path) {
                    let aside = Helpers::beside(from, answer, position).new;
                    disk::move_new(from, &aside).and_then(|()| disk::move_new(&aside, &to.path))
                } else {
                    disk::move_new(from, &to.path)
                };
                moved.map_err(|cause| {
                    let taken = cause.kind() == ErrorKind::AlreadyExists;
                    problem_with(class, if taken { &to.path } else { from }, cause)
                })?;
                self.confirm(class, &to.path, &to.version, from)
            }
        }
    }

    fn write_new(
        &self,
        class: &Class,
        helpers: &Helpers,
        path: &Path,
        version: &str,
        replaces: bool,
    ) -> Result<(), Problem> {
        let content = self.history.content(version)?;
        disk::write(&helpers.part, &content, replaces.then_some(path))
            .and_then(|()| disk::move_new(&helpers.part, &helpers.new))
            .map_err(|cause| problem_with(class, path, cause))
    }

    /// Refuses if the teacher saved the file in the last moment. `path` is the name it had for them.
    fn confirm(
        &self,
        class: &Class,
        moved: &Path,
        version: &str,
        path: &Path,
    ) -> Result<(), Problem> {
        if version_of_file(moved)? == version {
            return Ok(());
        }
        let path = class.relative(path);
        Err(Problem::Changed(path.into_iter().collect()))
    }

    /// Finishes or takes back what was interrupted, in all classes. Returns the files for which that is not possible yet.
    pub(super) fn settle(&mut self) -> Result<HashSet<PathBuf>, Problem> {
        let mut unfinished = HashSet::new();
        for answer in self.history.unsettled_answers()? {
            // A drive can be unplugged. The answer is settled when all of its folders are back.
            let gone = |folder: &&PathBuf| !is_there(folder);
            let gone: Vec<_> = answer.folders.iter().filter(gone).collect();
            if !gone.is_empty() {
                if answer.state == AnswerState::Saving {
                    let is_gone = |path: &&Path| gone.iter().any(|folder| path.starts_with(folder));
                    let left = paths(&answer.plan).filter(|path| !is_gone(path));
                    unfinished.extend(left.map(Path::to_owned));
                }
                continue;
            }
            let settled = match answer.state {
                AnswerState::Saving => self.take_back(&answer),
                _ => self.tidy(&answer),
            };
            if let Err(problem) = settled {
                eprintln!("answer {} is still unsettled: {problem:?}", answer.id);
                if answer.state == AnswerState::Saving {
                    unfinished.extend(paths(&answer.plan).map(Path::to_owned));
                }
            }
        }
        Ok(unfinished)
    }

    /// Like `settle`, for operations that change files of this class. What is unfinished elsewhere is not in their way.
    pub(super) fn settle_class(&mut self, class: &Class) -> Result<(), Problem> {
        let unfinished = self.settle()?;
        match unfinished
            .iter()
            .all(|path| class.folder_of(path).is_none())
        {
            true => Ok(()),
            false => Err(Problem::Unfinished),
        }
    }

    /// Reverses the steps of an answer that is not recorded, the last one first.
    fn take_back(&mut self, answer: &Answer) -> Result<(), Problem> {
        for (position, transition) in answer.plan.iter().enumerate().rev() {
            for step in transition.steps().iter().rev() {
                self.take_back_step(step, answer, position)?;
            }
            remove_empty(&transition.made_folders);
        }
        if answer.kind == AnswerKind::Agent {
            self.history.set_state(answer.id, AnswerState::Waiting)
        } else {
            self.history.drop_answer(answer.id)
        }
    }

    fn take_back_step(
        &mut self,
        step: &Step,
        answer: &Answer,
        position: usize,
    ) -> Result<(), Problem> {
        match step {
            Step::Create { new } => {
                let helpers = Helpers::beside(&new.path, answer, position);
                remove_part(&helpers)?;
                if disk::exists(&helpers.new)? {
                    self.remove_kept(&helpers.new, &new.path, &new.version)?;
                } else if has_version(&new.path, &new.version)? {
                    disk::move_new(&new.path, &helpers.old)?;
                }
                if has_version(&helpers.old, &new.version)? {
                    disk::remove(&helpers.old)?;
                }
                self.give_back(&helpers.old, &new.path, &new.version)
            }
            Step::Replace { old, version } => {
                let helpers = Helpers::beside(&old.path, answer, position);
                remove_part(&helpers)?;
                if !disk::exists(&helpers.old)?
                    && disk::exists(&helpers.new)?
                    && !has_version(&helpers.new, version)?
                {
                    // The files had just been exchanged.
                    disk::move_new(&helpers.new, &helpers.old)?;
                }
                if disk::exists(&helpers.old)?
                    && !disk::exists(&helpers.new)?
                    && has_version(&old.path, version)?
                {
                    disk::move_new(&old.path, &helpers.new)?;
                }
                if disk::exists(&helpers.new)?
                    && !has_version(&helpers.new, version)?
                    && !disk::exists(&old.path)?
                {
                    // The teacher saved once more just before the last renaming. That is the newest version.
                    disk::move_new(&helpers.new, &old.path)?;
                }
                self.give_back(&helpers.old, &old.path, version)?;
                self.remove_kept(&helpers.new, &old.path, version)
            }
            Step::Remove { old } => {
                let helpers = Helpers::beside(&old.path, answer, position);
                self.give_back(&helpers.old, &old.path, "")
            }
            Step::Move { from, to } if is_other_spelling(from, &to.path) => {
                let aside = Helpers::beside(from, answer, position).new;
                if !disk::exists(&aside)? && disk::exists(&to.path)? && !disk::has_name(from)? {
                    disk::move_new(&to.path, &aside)?;
                }
                // Its content is not stored yet, so nothing is accounted for.
                self.give_back(&aside, from, "")
            }
            Step::Move { from, to } => {
                if disk::exists(&to.path)? && !disk::exists(from)? {
                    disk::move_new(&to.path, from)?;
                }
                Ok(())
            }
        }
    }

    /// Gives a file its name back. If the teacher has put another one there, that one stays and this one can
    /// be restored from the history.
    fn give_back(&mut self, old: &Path, path: &Path, accounted: &str) -> Result<(), Problem> {
        if !disk::exists(old)? {
            return Ok(());
        }
        if disk::exists(path)? {
            return self.remove_kept(old, path, accounted);
        }
        Ok(disk::move_new(old, path)?)
    }

    /// Deletes a helper file. Unless it has the version that the answer accounts for, the teacher can restore
    /// its content from the history of the document afterwards.
    fn remove_kept(&mut self, helper: &Path, path: &Path, accounted: &str) -> Result<(), Problem> {
        if !disk::exists(helper)? {
            return Ok(());
        }
        if version_of_file(helper)? != accounted {
            // An entry does not mean that the content is stored.
            let version = self.history.store(&fs::read(helper)?)?;
            if !self.history.knows(path, &version)? {
                self.history.keep(path, &version)?;
            }
        }
        Ok(disk::remove(helper)?)
    }

    /// Deletes what the recorded answer replaced.
    fn tidy(&mut self, answer: &Answer) -> Result<(), Problem> {
        for (position, transition) in answer.plan.iter().enumerate() {
            for step in transition.steps() {
                if let Step::Replace { old, .. } | Step::Remove { old } = step {
                    let helpers = Helpers::beside(&old.path, answer, position);
                    self.remove_kept(&helpers.old, &old.path, &old.version)?;
                }
            }
        }
        let left = answer.plan.iter().flat_map(|one| &one.left_folders);
        // Lower folders come before the ones that contain them.
        for folder in left.collect::<BTreeSet<_>>().into_iter().rev() {
            disk::remove_left(folder);
        }
        self.history.set_state(answer.id, AnswerState::Saved)
    }
}

/// Refuses if a linked folder with one of these paths cannot be reached. Otherwise its files would count as deleted, and
/// saving would make the folder new.
pub(super) fn check_folders<'a>(
    class: &Class,
    paths: impl Iterator<Item = &'a Path>,
) -> Result<(), Problem> {
    let touched = class.touched(paths).into_iter();
    let gone = touched.filter(|folder| !is_there(&folder.path));
    let gone: Vec<_> = gone.map(|folder| folder.name.clone()).collect();
    match gone.is_empty() {
        true => Ok(()),
        false => Err(Problem::FolderUnreadable(gone)),
    }
}

pub(super) fn problem_with(class: &Class, path: &Path, cause: io::Error) -> Problem {
    let files = class.relative(path).into_iter().collect();
    match cause.kind() {
        ErrorKind::AlreadyExists => Problem::NameTaken(files),
        ErrorKind::NotFound => Problem::Missing(files),
        _ if disk::is_in_use(&cause) => Problem::Open(files),
        _ => cause.into(),
    }
}

/// Folders above a new name that do not exist yet, the upper ones first.
pub(super) fn missing_folders(path: Option<&Path>) -> Result<Vec<PathBuf>, Problem> {
    let mut missing = Vec::new();
    for folder in path.into_iter().flat_map(|path| path.ancestors().skip(1)) {
        if disk::exists(folder)? {
            break;
        }
        missing.insert(0, folder.into());
    }
    Ok(missing)
}

/// Removes folders in which nothing is left. The system refuses for all others.
fn remove_empty(folders: &[PathBuf]) {
    for folder in folders.iter().rev() {
        disk::point();
        let _ = fs::remove_dir(folder);
    }
}

/// Whether a new name differs from the old one only in capital letters or in how an accent is stored. For some systems both
/// are the same name, so such a file is renamed over a third one, everywhere in the same way.
fn is_other_spelling(from: &Path, to: &Path) -> bool {
    let comparable = |path: &Path| names::comparable(&path.to_string_lossy());
    from.parent() == to.parent() && comparable(from) == comparable(to)
}

fn remove_part(helpers: &Helpers) -> Result<(), Problem> {
    if disk::exists(&helpers.part)? {
        disk::remove(&helpers.part)?;
    }
    Ok(())
}

fn has_version(path: &Path, version: &str) -> Result<bool, Problem> {
    match version_of_file(path) {
        Ok(found) => Ok(found == version),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}
