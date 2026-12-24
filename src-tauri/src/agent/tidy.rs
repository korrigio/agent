//! Helps the teacher to keep their folders in order. The agent makes a plan for the whole class, the teacher reads it in the
//! chat, and only when they have agreed, the app carries it out as one change that can be undone.
//!
//! The plan waits in the file service as an answer, which compares every file again before it changes the first one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;
use unicode_normalization::UnicodeNormalization;

use super::notes::has_words;
use super::store::{Chat, Store, Work, WorkFile};
use super::tools::{Done, EARLIER, explain};
use super::{Agent, Item, Pause};
use crate::files::{Change, Files, MAX_FILE_BYTES, Problem, Tidied, Version};

/// From format 4 to 5 of the chats: the classes in which the agent has offered to tidy up, and the chat in which it did.
pub const TABLE: &str = "CREATE TABLE tidying (class INTEGER PRIMARY KEY, chat INTEGER NOT NULL);";

/// So many paths of a problem are enough to understand it.
const MAX_NAMED: usize = 20;

/// What the teacher reads in the history.
const DESCRIPTION: &str = "Ordner aufgeräumt";

/// What a chat knows about its class after the offer.
pub const OFFERED: &str = "\n\nThe teacher has already been offered to tidy these folders. Do not offer it again. When they \
ask for it, do it.";
const MAY_OFFER: &str = "You may offer it now: one sentence at the end of your next message.";
const ALREADY_OFFERED: &str =
    "Do not offer it: the teacher has already been asked. When they ask for it themselves, do it.";
const NO_PLAN: &str =
    "Nothing was done: there is no plan in this chat that waits. Make one with plan_tidying.";
const NOT_AGREED: &str = "Nothing was done: `teacher_words` is in no message that the teacher wrote after your last plan. Ask \
them whether you shall carry it out, and wait for the answer.";

/// A plan as the teacher sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// The answer that waits in the file service.
    pub answer: u32,
    pub moves: Vec<PlannedMove>,
    pub copies: Vec<PlannedRemoval>,
    /// Folders that do not exist yet.
    pub new_folders: Vec<String>,
    /// What the agent wants the teacher to look at.
    pub unsure: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannedMove {
    pub from: String,
    pub to: String,
}

/// A copy that goes, and the file with the same content that stays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlannedRemoval {
    pub path: String,
    pub same_as: String,
}

#[derive(Deserialize)]
pub struct PlanTidying {
    #[serde(default)]
    folders: Vec<Target>,
    #[serde(default)]
    remove_copies: Vec<String>,
    #[serde(default)]
    unsure: Vec<String>,
}

/// A folder and what goes into it.
#[derive(Deserialize)]
struct Target {
    folder: String,
    items: Vec<TargetItem>,
}

#[derive(Deserialize)]
struct TargetItem {
    path: String,
    name: Option<String>,
}

#[derive(Deserialize)]
pub struct TidyUp {
    teacher_words: String,
}

/// The files of a class by content. Only those of the same size are compared.
struct Compared {
    /// Groups of files with the same content.
    copies: Vec<(Version, Vec<String>)>,
    /// What could not be compared, as the model reads it.
    left_out: Vec<String>,
}

impl Store {
    /// The chat in which the agent has offered to tidy up this class.
    pub fn offered_by(&self, class: u32) -> Result<Option<u32>, Problem> {
        let query = "SELECT chat FROM tidying WHERE class = ?";
        let chat = (self.database).query_row(query, [class], |row| row.get(0));
        Ok(chat.optional()?)
    }

    /// Notes the offer, unless there was one before.
    fn offer(&self, class: u32, chat: u32) -> Result<(), Problem> {
        let query = "INSERT OR IGNORE INTO tidying (class, chat) VALUES (?, ?)";
        self.database.execute(query, params![class, chat])?;
        Ok(())
    }
}

/// The last plan of a chat and what happened after it.
struct LastPlan {
    plan: Plan,
    /// What the teacher wrote since then.
    said: Vec<String>,
    carried_out: bool,
}

/// The items stay complete when a chat is shortened.
fn last_plan(items: Vec<Item>) -> Option<LastPlan> {
    let mut said = Vec::new();
    let mut carried_out = false;
    for item in items.into_iter().rev() {
        match item {
            Item::Teacher { text, .. } => said.push(text),
            Item::TidiedUp { .. } => carried_out = true,
            Item::Planned(plan) => {
                return Some(LastPlan {
                    plan,
                    said,
                    carried_out,
                });
            }
            _ => {}
        }
    }
    None
}

/// Not too many paths of a long list.
fn some_of(paths: &[String]) -> String {
    let named = paths.iter().take(MAX_NAMED).cloned().collect::<Vec<_>>();
    match paths.len() - named.len() {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

/// A problem that the model can solve, with not too many paths. What only the teacher can solve pauses the chat.
fn explain_some(problem: Problem) -> Result<String, Pause> {
    let some = |paths: Vec<String>| vec![some_of(&paths)];
    explain(match problem {
        Problem::NameTaken(paths) => Problem::NameTaken(some(paths)),
        Problem::NotAllowed(paths) => Problem::NotAllowed(some(paths)),
        Problem::TooLarge(paths) => Problem::TooLarge(some(paths)),
        Problem::Missing(paths) => Problem::Missing(some(paths)),
        problem => problem,
    })
}

/// macOS often stores "ü" as "u" and two dots, and the model does not write it like that.
fn composed(path: &str) -> String {
    path.nfc().collect()
}

/// Where each file goes that the model has named itself or with a folder, or why that is not clear.
fn expand(
    files: &[String],
    targets: Vec<Target>,
    removed: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, String> {
    // By the path that the model has named: the new path, and whether it was used.
    let mut named: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut wrong = Vec::new();
    for Target { folder, items } in targets {
        let folder = folder.trim_end_matches('/');
        for TargetItem { path, name } in items {
            let path = composed(path.trim_end_matches('/'));
            let name = match name.filter(|name| !name.is_empty()) {
                Some(name) => name,
                None => path.rsplit('/').next().unwrap_or(&path).to_owned(),
            };
            let to = format!("{folder}/{name}");
            if removed.contains(&path) || named.insert(path.clone(), (to, false)).is_some() {
                wrong.push(path);
            }
        }
    }
    if !wrong.is_empty() {
        return Err(format!(
            "You named these more than once: {}.",
            some_of(&wrong)
        ));
    }
    let mut moves = BTreeMap::new();
    for file in files {
        let path = composed(file);
        if removed.contains(&path) {
            continue;
        }
        // The file itself, or else the lowest folder above it.
        let ends = path.rmatch_indices('/').map(|(position, _)| position);
        for end in std::iter::once(path.len()).chain(ends) {
            if let Some((to, used)) = named.get_mut(&path[..end]) {
                *used = true;
                moves.insert(file.clone(), format!("{to}{}", &path[end..]));
                break;
            }
        }
    }
    let unused = named.into_iter().filter(|(_, (_, used))| !used);
    let unused: Vec<String> = unused.map(|(path, _)| path).collect();
    match unused.is_empty() {
        true => Ok(moves),
        false => Err(format!(
            "There is no file for these: {}. Take the paths exactly as list_files shows them.",
            some_of(&unused)
        )),
    }
}

/// The working folder after its files have moved in the teacher's folders. An unsaved file that has a new name already goes
/// aside, as when a file is opened again.
fn follow(work: &Work, plan: &Plan) -> Work {
    let mut left = work.clone();
    for copy in &plan.copies {
        // An unsaved version of a copy is a new file now.
        if let Some(file) = left.remove(&copy.path)
            && !file.is_saved()
        {
            left.insert(copy.path.clone(), WorkFile { base: None, ..file });
        }
    }
    let moved = plan.moves.iter().filter_map(|one| {
        let file = left.remove(&one.from)?;
        Some((one.to.clone(), file))
    });
    for (to, file) in moved.collect::<Vec<_>>() {
        if let Some(own) = left.insert(to.clone(), file)
            && !own.is_saved()
        {
            left.insert(format!("{EARLIER}/{to}"), WorkFile { base: None, ..own });
        }
    }
    left
}

impl Agent {
    /// Says once in each class that the agent may offer to tidy up. Asked again in the same chat, it says so again: the app
    /// can have ended before the agent got the answer.
    pub(super) fn offer_tidying(&self, chat: &Chat) -> Result<Done, Pause> {
        let class = chat.class.ok_or(Problem::Unknown)?;
        let by = self.store(|store| {
            store.offer(class, chat.id)?;
            store.offered_by(class)
        })?;
        Ok(Done::only(match by == Some(chat.id) {
            true => MAY_OFFER,
            false => ALREADY_OFFERED,
        }))
    }

    pub(super) async fn find_copies(
        &self,
        chat: &Chat,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let (sizes, left_out) = self.sizes(chat).await?;
        let compared = self.compare(chat, &sizes, left_out, stop).await?;
        let mut text = match compared.copies.len() {
            0 => "No two files have the same content.\n".into(),
            count => format!("{count} groups of files with exactly the same content:\n"),
        };
        for (_, paths) in &compared.copies {
            let _ = writeln!(text, "- {}", paths.join(" = "));
        }
        if !compared.left_out.is_empty() {
            let _ = writeln!(text, "Not compared:\n{}", compared.left_out.join("\n"));
        }
        Ok(Done {
            item: Some(Item::Compared),
            ..Done::only(text)
        })
    }

    /// All files of the class with their sizes, and what is not among them.
    async fn sizes(&self, chat: &Chat) -> Result<(Vec<(String, u64)>, Vec<String>), Pause> {
        let id = chat.class.ok_or(Problem::Unknown)?;
        let look = move |files: &mut Files| Ok((files.class(id)?, files.sizes(id)?));
        let (class, (sizes, found)) = self.files.with(look).await?;
        if found.missing.len() == class.folders.len() {
            return Err(Problem::FolderUnreadable(found.missing).into());
        }
        let mut left_out: Vec<String> = (found.missing.iter())
            .map(|folder| format!("the folder {folder}/, which cannot be reached now"))
            .collect();
        if found.truncated {
            left_out.push("a part of the files, because there are too many".into());
        }
        if found.unreadable {
            left_out.push("some folders or files that cannot be read".into());
        }
        Ok((sizes, left_out))
    }

    async fn compare(
        &self,
        chat: &Chat,
        sizes: &[(String, u64)],
        mut left_out: Vec<String>,
        stop: &CancellationToken,
    ) -> Result<Compared, Pause> {
        let mut by_size: HashMap<u64, Vec<&String>> = HashMap::new();
        for (path, size) in sizes.iter().filter(|(_, size)| *size > 0) {
            by_size.entry(*size).or_default().push(path);
        }
        let mut by_content: BTreeMap<Version, Vec<String>> = BTreeMap::new();
        for (size, paths) in by_size.into_iter().filter(|(_, paths)| paths.len() > 1) {
            // The history could not keep them.
            if size > MAX_FILE_BYTES {
                let paths = paths.into_iter().cloned().collect::<Vec<_>>();
                left_out.push(format!("larger than 256 MB: {}", some_of(&paths)));
                continue;
            }
            for path in paths {
                match self.version(chat, path, stop).await {
                    Ok(version) => by_content.entry(version).or_default().push(path.clone()),
                    Err(Pause::Files(
                        Problem::Open(_)
                        | Problem::Missing(_)
                        | Problem::NotAllowed(_)
                        | Problem::FolderUnreadable(_)
                        | Problem::Failed,
                    )) => left_out.push(format!("open, gone or not readable: {path}")),
                    Err(pause) => return Err(pause),
                }
            }
        }
        let mut copies: Vec<_> = by_content.into_iter().collect();
        copies.retain(|(_, paths)| paths.len() > 1);
        for (_, paths) in &mut copies {
            paths.sort();
        }
        copies.sort_by(|(_, one), (_, other)| one.cmp(other));
        Ok(Compared { copies, left_out })
    }

    /// What a file contains now. Every file is a call of its own, so that nobody else has to wait for all of them.
    async fn version(
        &self,
        chat: &Chat,
        path: &str,
        stop: &CancellationToken,
    ) -> Result<Version, Pause> {
        if stop.is_cancelled() {
            return Err(Pause::Stopped);
        }
        let class = chat.class.ok_or(Problem::Unknown)?;
        let path = path.to_owned();
        let read = move |files: &mut Files| files.version(class, &path);
        Ok(self.files.with(read).await?)
    }

    pub(super) async fn plan_tidying(
        &self,
        chat: &Chat,
        arguments: PlanTidying,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let class = chat.class.ok_or(Problem::Unknown)?;
        let nothing = |why: String| Ok(Done::only(format!("There is no new plan. {why}")));
        let (sizes, left_out) = self.sizes(chat).await?;
        let files: Vec<String> = sizes.iter().map(|(path, _)| path.clone()).collect();
        let removed: BTreeSet<_> = (arguments.remove_copies.iter())
            .map(|path| composed(path))
            .collect();
        let moves = match expand(&files, arguments.folders, &removed) {
            Ok(moves) => moves,
            Err(why) => return nothing(why),
        };

        let mut changes = Vec::new();
        if !removed.is_empty() {
            let mut left = removed.clone();
            let compared = self.compare(chat, &sizes, left_out, stop).await?;
            for (version, paths) in compared.copies {
                let (gone, stay): (Vec<_>, Vec<_>) =
                    (paths.into_iter()).partition(|path| removed.contains(&composed(path)));
                let Some(same_as) = stay.first() else {
                    continue;
                };
                for path in gone {
                    left.remove(&composed(&path));
                    changes.push(Change::Remove {
                        path,
                        based_on: version.clone(),
                        same_as: same_as.clone(),
                    });
                }
            }
            if !left.is_empty() {
                let not_compared = match compared.left_out.is_empty() {
                    true => String::new(),
                    false => format!(" Not compared: {}.", compared.left_out.join("; ")),
                };
                return nothing(format!(
                    "For these there is no file with exactly the same content that stays: {}. Similar files belong in \
                     `unsure`.{not_compared}",
                    some_of(&left.into_iter().collect::<Vec<_>>())
                ));
            }
        }
        for (from, to) in moves {
            if from == to {
                continue;
            }
            let based_on = match self.version(chat, &from, stop).await {
                Ok(version) => version,
                Err(Pause::Files(problem)) => return nothing(explain_some(problem)?),
                Err(pause) => return Err(pause),
            };
            changes.push(Change::Move {
                from,
                to,
                based_on,
                bytes: None,
            });
        }

        let before = self.store(|store| store.items(chat.id))?;
        let before = last_plan(before).map(|last| last.plan.answer);
        let prepare = move |files: &mut Files| {
            let answer = files.prepare(class, DESCRIPTION, changes)?;
            let changes = files.waiting_changes(class, answer)?;
            if changes.is_empty() {
                files.discard(class, answer)?;
                return Ok(None);
            }
            if let Some(before) = before {
                match files.discard(class, before) {
                    // It was carried out, or this call is done again.
                    Err(Problem::Unknown) => {}
                    given_up => given_up?,
                }
            }
            Ok(Some((answer, changes)))
        };
        let (answer, changes) = match self.files.with(prepare).await {
            Ok(Some(prepared)) => prepared,
            Ok(None) => return nothing("Everything is already where you want it.".into()),
            Err(Problem::NameTaken(paths)) => {
                return nothing(format!(
                    "These names exist already: {}. A name that only becomes free through the same plan cannot be used \
                     either. Take others.",
                    some_of(&paths)
                ));
            }
            Err(problem) => return nothing(explain_some(problem)?),
        };
        // The teacher knows about tidying now.
        self.store(|store| store.offer(class, chat.id))?;
        let plan = shown(answer, changes, arguments.unsure);
        let text = format!(
            "The teacher sees the whole plan in the chat now: {} files get another place or name, {} copies are removed, {} \
             new folders. Do not repeat it. Say in a few sentences what the new order is, and ask whether you shall do it. \
             Nothing has changed yet.",
            plan.moves.len(),
            plan.copies.len(),
            plan.new_folders.len()
        );
        Ok(Done {
            item: Some(Item::Planned(plan)),
            ..Done::only(text)
        })
    }

    pub(super) async fn tidy_up(&self, chat: &Chat, arguments: TidyUp) -> Result<Done, Pause> {
        let class = chat.class.ok_or(Problem::Unknown)?;
        let items = self.store(|store| store.items(chat.id))?;
        let Some(last) = last_plan(items).filter(|last| !last.carried_out) else {
            return Ok(Done::only(NO_PLAN));
        };
        let mut said = last.said.iter();
        if !said.any(|text| has_words(text, &arguments.teacher_words)) {
            return Ok(Done::only(NOT_AGREED));
        }
        let plan = last.plan;
        let answer = plan.answer;
        // Not stopped in the middle, like every saving.
        let saved = self.files.with(move |files| files.save_once(class, answer));
        match saved.await {
            Ok(()) => {}
            Err(Problem::Unknown) => return Ok(Done::only(NO_PLAN)),
            Err(Problem::Changed(paths) | Problem::Missing(paths) | Problem::NameTaken(paths)) => {
                return Ok(Done::only(format!(
                    "Nothing was done: since your plan, something has changed with {}. Look at the files again, make a new \
                     plan and ask the teacher again.",
                    some_of(&paths)
                )));
            }
            Err(problem) => return Ok(Done::only(explain_some(problem)?)),
        }
        let (moved, removed) = (plan.moves.len(), plan.copies.len());
        let work = follow(&chat.work, &plan);
        Ok(Done {
            item: Some(Item::TidiedUp {
                moved: moved as u32,
                removed: removed as u32,
            }),
            work: (work != chat.work).then_some(work),
            ..Done::only(format!(
                "Done: {moved} files have their new place or name, {removed} copies are removed. Folders that became empty \
                 are gone. The teacher can undo all of it with one click."
            ))
        })
    }
}

/// The plan as it was really prepared: the system can know a folder under a name that is written a little differently.
fn shown(answer: u32, changes: Vec<Tidied>, unsure: Vec<String>) -> Plan {
    let mut plan = Plan {
        answer,
        moves: Vec::new(),
        copies: Vec::new(),
        new_folders: Vec::new(),
        unsure,
    };
    let mut new_folders = BTreeSet::new();
    for one in changes {
        new_folders.extend(one.new_folders);
        match (one.to, one.same_as) {
            (Some(to), _) => plan.moves.push(PlannedMove { from: one.from, to }),
            (None, Some(same_as)) => plan.copies.push(PlannedRemoval {
                path: one.from,
                same_as,
            }),
            (None, None) => unreachable!("only copies are removed"),
        }
    }
    plan.new_folders = new_folders.into_iter().collect();
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(folder: &str, items: &[(&str, &str)]) -> Target {
        let items = items.iter().map(|(path, name)| TargetItem {
            path: (*path).into(),
            name: Some((*name).into()),
        });
        Target {
            folder: folder.into(),
            items: items.collect(),
        }
    }

    fn expanded(targets: Vec<Target>, removed: &[&str]) -> Result<Vec<(String, String)>, String> {
        let files = [
            "8b/Alt/a",
            "8b/Alt/Tief/b",
            "8b/Alt/Tief/c",
            "8b/Alter",
            "8b/u\u{308}",
        ];
        let files = files.map(String::from);
        let removed = removed.iter().map(|path| (*path).to_owned()).collect();
        Ok(expand(&files, targets, &removed)?.into_iter().collect())
    }

    #[test]
    fn a_folder_takes_its_files_along_unless_they_are_named_themselves() {
        let pair = |from: &str, to: &str| (from.to_owned(), to.to_owned());
        let targets = vec![
            target("8b/Neu/", &[("8b/Alt/", ""), ("8b/Alt/Tief", "Unten")]),
            target("8b", &[("8b/Alt/Tief/c", "C"), ("8b/ü", "Übung")]),
        ];
        let expected = [
            pair("8b/Alt/Tief/b", "8b/Neu/Unten/b"),
            pair("8b/Alt/Tief/c", "8b/C"),
            pair("8b/Alt/a", "8b/Neu/Alt/a"),
            pair("8b/u\u{308}", "8b/Übung"),
        ];
        assert_eq!(expanded(targets, &[]).unwrap(), expected);
        // A copy that is removed does not move with its folder.
        let moves = expanded(
            vec![target("8b/Neu", &[("8b/Alt/Tief", "")])],
            &["8b/Alt/Tief/b"],
        );
        assert_eq!(moves.unwrap(), [pair("8b/Alt/Tief/c", "8b/Neu/Tief/c")]);
    }

    #[test]
    fn refuses_what_is_not_clear() {
        let twice = vec![
            target("8b/x", &[("8b/Alt/a", "")]),
            target("8b/y", &[("8b/Alt/a", "")]),
        ];
        assert!(
            expanded(twice, &[])
                .unwrap_err()
                .contains("more than once: 8b/Alt/a")
        );
        let removed = vec![target("8b/x", &[("8b/Alt/a", "")])];
        assert!(expanded(removed, &["8b/Alt/a"]).is_err());
        let unknown = vec![target("8b/x", &[("8b/Al", ""), ("8b/Alter", "")])];
        let refused = expanded(unknown, &[]).unwrap_err();
        assert!(refused.contains("no file for these: 8b/Al."), "{refused}");
    }

    #[test]
    fn the_working_folder_follows_and_loses_nothing() {
        let file = |content: &str, base: Option<&str>| {
            WorkFile::new(content.into(), 1, base.map(Into::into))
        };
        let work = Work::from([
            ("8b/a".into(), file("changed", Some("a"))),
            ("8b/Neu/a".into(), file("own", None)),
            ("8b/copy".into(), file("k", Some("k"))),
            ("8b/copy 2".into(), file("k2", Some("k"))),
        ]);
        let removal = |path: &str| PlannedRemoval {
            path: path.into(),
            same_as: "8b/k".into(),
        };
        let plan = Plan {
            answer: 1,
            moves: vec![PlannedMove {
                from: "8b/a".into(),
                to: "8b/Neu/a".into(),
            }],
            copies: vec![removal("8b/copy"), removal("8b/copy 2")],
            new_folders: vec![],
            unsure: vec![],
        };
        let expected = Work::from([
            ("8b/Neu/a".into(), file("changed", Some("a"))),
            ("vorher/8b/Neu/a".into(), file("own", None)),
            ("8b/copy 2".into(), file("k2", None)),
        ]);
        assert_eq!(follow(&work, &plan), expected);
        assert_eq!(follow(&expected, &plan), expected, "twice is harmless");
    }
}
