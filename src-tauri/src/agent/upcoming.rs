//! What the start page shows about lessons and exams, which chat prepares what, and how the lessons went. A chat only gets what
//! belongs to its own class.

use std::collections::HashMap;
use std::fmt::Write;

use serde::Serialize;
use specta::Type;

use super::Agent;
use super::events::{list, unless_broken, when, with_weekday};
use super::store::Chat;
use crate::calendar::{Occasion, Over, Part, Planned, Remark};
use crate::files::{Files, Problem};

/// In the instructions of every request.
const PREPARED: usize = 10;
const REMARKS: usize = 5;

/// Everything about lessons and exams for the start page.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Upcoming {
    /// A day like 2027-01-18.
    pub today: String,
    /// Those of today, and then those of the next day on which a lesson takes place.
    pub lessons: Vec<Preparation>,
    pub exams: Vec<Preparation>,
    /// The last lesson of each class, as long as the next one has not begun.
    pub over: Vec<Over>,
}

/// A lesson or an exam with what there is for it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Preparation {
    pub occasion: Occasion,
    /// The chats that prepare it.
    pub chats: Vec<u32>,
    /// What they have saved in the class and is still there, the newest first.
    pub files: Vec<SavedFile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SavedFile {
    pub path: String,
    /// The newest chat that has saved it.
    pub chat: u32,
}

impl Agent {
    pub async fn upcoming(&self) -> Result<Upcoming, Problem> {
        self.enter().await?;
        self.enter_calendar().await?;
        let now = self.calendar.now()?;
        let coming = self.calendar.coming(self.settings().state, &now)?;
        Ok(Upcoming {
            today: now.day.to_string(),
            lessons: self.with_chats(coming.lessons).await?,
            exams: self.with_chats(coming.exams).await?,
            over: coming.over,
        })
    }

    /// The lessons and exams that this chat can prepare, and those that it prepares.
    pub async fn occasions(&self, chat: u32) -> Result<Vec<Preparation>, Problem> {
        self.enter().await?;
        self.enter_calendar().await?;
        let head = self.store(|store| store.head(chat))?;
        let class = head.class.ok_or(Problem::Unknown)?;
        let (state, now) = (self.settings().state, self.calendar.now()?);
        let known = self
            .calendar
            .occasions(class, &head.key.to_string(), state, &now)?;
        self.with_chats(known).await
    }

    /// Finds the chats and their files. A chat that is gone or belongs to another class by now does not count.
    async fn with_chats(&self, planned: Vec<Planned>) -> Result<Vec<Preparation>, Problem> {
        let heads = self.store(|store| store.heads())?.into_iter();
        let heads: HashMap<String, (u32, Option<u32>)> = heads
            .map(|head| (head.key.to_string(), (head.id, head.class)))
            .collect();
        let mut all = Vec::new();
        for Planned { occasion, chats } in planned {
            let chats = chats.iter().filter_map(|key| heads.get(key));
            let chats = chats.filter(|(_, class)| *class == occasion.class);
            let chats: Vec<u32> = chats.map(|(chat, _)| *chat).collect();
            let files = match occasion.class {
                Some(class) if !chats.is_empty() => self.files_of(class, &chats).await?,
                _ => Vec::new(),
            };
            all.push(Preparation {
                occasion,
                chats,
                files,
            });
        }
        Ok(all)
    }

    /// What these chats have saved. A file that cannot be reached now is left out, because only the page is asked for.
    async fn files_of(&self, class: u32, chats: &[u32]) -> Result<Vec<SavedFile>, Problem> {
        let mut saved = self.store(|store| store.saved(chats))?;
        let find = move |files: &mut Files| {
            saved.retain(|file| files.locate(class, &file.path).is_ok());
            Ok(saved)
        };
        self.files.with(find).await
    }

    /// From now on this chat prepares these lessons or exams of its class, or it does not any more.
    pub async fn prepare(&self, chat: u32, parts: &[Part], is_wanted: bool) -> Result<(), Problem> {
        self.enter().await?;
        self.enter_calendar().await?;
        let head = self.store(|store| store.head(chat))?;
        let class = head.class.ok_or(Problem::Unknown)?;
        self.calendar
            .prepare(class, parts, &head.key.to_string(), is_wanted)
    }

    /// The teacher says whether these lessons or this exam are finished.
    pub async fn set_finished(
        &self,
        class: u32,
        parts: &[Part],
        is_finished: bool,
    ) -> Result<(), Problem> {
        self.check_class(class).await?;
        self.calendar.set_finished(class, parts, is_finished)
    }

    /// How the lessons of this class went, the newest first.
    pub async fn remarks(&self, class: u32) -> Result<Vec<Remark>, Problem> {
        self.check_class(class).await?;
        self.calendar.remarks(class)
    }

    pub async fn write_remark(&self, remark: &Remark) -> Result<(), Problem> {
        self.check_class(remark.class).await?;
        self.calendar.write_remark(remark)
    }

    pub async fn delete_remark(&self, lesson: &Part) -> Result<(), Problem> {
        self.enter_calendar().await?;
        self.calendar.delete_remark(lesson)
    }

    /// What the teacher has said about lessons of the class of this chat. Nothing without the calendar, which is no reason to
    /// stop the work.
    pub(super) fn remarks_for(&self, chat: &Chat) -> Result<Vec<Remark>, Problem> {
        let Some(class) = chat.class else {
            return Ok(Vec::new());
        };
        Ok(unless_broken(self.calendar.remarks(class))?.unwrap_or_default())
    }

    /// What every request says: what this chat prepares, and how the last lessons went.
    pub(super) fn describe_prepared(&self, class: u32, chat: &str) -> Result<String, Problem> {
        let now = self.calendar.now()?;
        let state = self.settings().state;
        let known = self.calendar.occasions(class, chat, state, &now)?;
        let own = known
            .into_iter()
            .filter(|one| one.chats.iter().any(|known| known == chat));
        let own = own.map(|one| one.occasion).filter(|one| !one.is_over(&now));
        let own: Vec<String> = own.take(PREPARED).map(|one| describe(&one)).collect();
        let mut text = String::new();
        if !own.is_empty() {
            let _ = writeln!(text, "The teacher has chosen what this chat prepares:");
            text += &list(own.into_iter());
        }
        let mut remarks = self.calendar.remarks(class)?;
        remarks.truncate(REMARKS);
        if !remarks.is_empty() {
            text += "How the last lessons of this class went, in the words of the teacher:\n";
            text += &describe_remarks(&remarks);
        }
        Ok(text)
    }

    /// The answer of the tool: how the lessons from the first to the last day went.
    pub(super) fn describe_remarks_of(
        &self,
        class: u32,
        first: &str,
        last: &str,
    ) -> Result<String, Problem> {
        let mut remarks = self.calendar.remarks(class)?;
        remarks.retain(|remark| remark.day.as_str() >= first && remark.day.as_str() <= last);
        if remarks.is_empty() {
            return Ok(String::new());
        }
        let text = describe_remarks(&remarks);
        Ok(format!(
            "How these lessons went, in the words of the teacher:\n{text}"
        ))
    }
}

/// They come with the newest first and are told in the order in which it happened.
fn describe_remarks(remarks: &[Remark]) -> String {
    list(remarks.iter().rev().map(|remark| {
        let Remark {
            day, begins, text, ..
        } = remark;
        format!("{}, {begins}: {text:?}", with_weekday(day))
    }))
}

/// A lesson or an exam as the model reads it. Its room, which comes from outside, already stands beside the next lessons.
fn describe(occasion: &Occasion) -> String {
    let what = match (&occasion.title, occasion.parts.as_slice()) {
        (Some(title), [Part::Date { id }]) => format!("the exam [{id}] {title:?}"),
        (_, [_]) => "the lesson".into(),
        (_, [_, _]) => "the double lesson".into(),
        (_, parts) => format!("the {} lessons in a row", parts.len()),
    };
    let Occasion {
        first,
        last,
        begins,
        ends,
        ..
    } = occasion;
    let state = match occasion.takes_place() {
        true => "",
        false => " (cancelled)",
    };
    format!("{what} on {}{state}", when(first, last, begins, ends))
}
