//! What the start page and the calendar show about lessons and exams, which chat prepares what, and how the lessons went. A chat only gets what
//! belongs to its own class.

use std::collections::HashMap;
use std::fmt::Write;

use serde::Serialize;
use specta::Type;

use super::Agent;
use super::events::{list, unless_broken, when, with_weekday};
use super::notes::{Place, Section};
use super::store::Chat;
use crate::calendar::{
    CalendarEvent, ChosenPath, Day, FederalState, LessonOfSequence, Look, Now, Occasion, Over,
    Overview, Part, Planned, Remark, Week,
};
use crate::files::{Files, Problem, Whereabouts};

/// In the instructions of every request.
const PREPARED: usize = 10;
/// Files or chats of one lesson.
const NAMES: usize = 10;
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
    /// The other dates that are near.
    pub dates: Vec<CalendarEvent>,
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
    /// What the teacher has chosen for it, each file once.
    pub chosen: Vec<ChosenFile>,
    /// What the chats have saved in the class and is still there, the newest first, without what is chosen.
    pub files: Vec<SavedFile>,
}

/// A file of the class that the teacher has chosen for a lesson or an exam.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChosenFile {
    /// Where it is now, as far as the app knows.
    pub path: String,
    pub whereabouts: Whereabouts,
}

/// How far a lesson or an exam is prepared.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Readiness {
    /// It has no chat and no file, and the teacher has not ticked it.
    Nothing,
    Begun,
    Finished,
    /// It is over, and something was there for it.
    Past,
}

/// What the calendar shows beside a lesson or an exam that needs a preparation or had one.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    /// The single lessons, or the one exam.
    pub parts: Vec<Part>,
    pub readiness: Readiness,
}

/// A week with what is prepared for its lessons.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MarkedWeek {
    #[serde(flatten)]
    pub week: Week,
    pub marks: Vec<Mark>,
}

/// All dates and holidays with what is prepared for the exams.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MarkedDates {
    #[serde(flatten)]
    pub overview: Overview,
    pub marks: Vec<Mark>,
    /// Lessons are known, so the week has something to show.
    pub has_timetable: bool,
}

/// Where the teacher stands with one lesson or exam.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Situation {
    pub preparation: Preparation,
    pub is_over: bool,
    pub remark: Option<Remark>,
    /// The next ones only for a lesson that still comes and takes place: the lesson of the class before it.
    pub before: Option<Before>,
    /// What the agent remembers about the class and its current series, only sections with lines.
    pub notes: Vec<Section>,
    /// The first exam of the class that is not before the lesson.
    pub exam: Option<NextExam>,
    /// Where the lesson is in the plan of the school year.
    pub sequence: Option<LessonOfSequence>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Before {
    pub preparation: Preparation,
    pub remark: Option<Remark>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NextExam {
    pub event: CalendarEvent,
    /// So many lessons take place from now until then.
    pub lessons: u32,
    /// The timetable does not reach so far, so there can be more.
    pub is_minimum: bool,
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
            dates: coming.dates,
            over: coming.over,
        })
    }

    /// The lessons and exams that this chat can prepare, and those that it prepares.
    pub async fn occasions(&self, chat: u32) -> Result<Vec<Preparation>, Problem> {
        self.enter().await?;
        let head = self.store(|store| store.head(chat))?;
        let class = head.class.ok_or(Problem::Unknown)?;
        self.check_class(class).await?;
        let (state, now) = (self.settings().state, self.calendar.now()?);
        let known = self
            .calendar
            .occasions(class, &head.key.to_string(), state, &now)?;
        self.with_chats(known).await
    }

    /// The week of this day for the page of the calendar.
    pub async fn week(
        &self,
        state: Option<FederalState>,
        day: &str,
    ) -> Result<MarkedWeek, Problem> {
        self.enter().await?;
        self.enter_calendar().await?;
        let day = Day::parse(day).ok_or(Problem::Unknown)?;
        Ok(MarkedWeek {
            week: self.calendar.week(state, day)?,
            marks: self.marks(self.calendar.planned_week(state, day)?)?,
        })
    }

    /// Everything for the page of the calendar, with the holidays of this state.
    pub async fn calendar(&self, state: Option<FederalState>) -> Result<MarkedDates, Problem> {
        self.enter().await?;
        self.enter_calendar().await?;
        Ok(MarkedDates {
            overview: self.calendar.overview(state)?,
            marks: self.marks(self.calendar.planned_exams()?)?,
            has_timetable: self.calendar.has_timetable()?,
        })
    }

    /// Looks at no files, so that the calendar is there at once. What needs no preparation gets no mark.
    fn marks(&self, planned: Vec<Planned>) -> Result<Vec<Mark>, Problem> {
        let (known, now) = (self.known_chats()?, self.calendar.now()?);
        let marks = planned.into_iter().filter_map(|one| {
            let has_any = !one.files.is_empty() || !known.of(&one).is_empty();
            let Occasion { is_finished, .. } = one.occasion;
            let readiness = match (one.occasion.is_over(&now), is_finished, has_any) {
                (true, false, false) => return None,
                (true, ..) => Readiness::Past,
                (false, true, _) => Readiness::Finished,
                (false, false, true) => Readiness::Begun,
                (false, false, false) => Readiness::Nothing,
            };
            let is_wanted = one.occasion.class.is_some() && one.occasion.takes_place();
            is_wanted.then_some(Mark {
                parts: one.occasion.parts,
                readiness,
            })
        });
        Ok(marks.collect())
    }

    /// Where the teacher stands with this exam, or with this lesson, which is on this day.
    pub async fn situation(&self, part: &Part, day: &str) -> Result<Situation, Problem> {
        self.enter().await?;
        self.enter_calendar().await?;
        let day = Day::parse(day).ok_or(Problem::Unknown)?;
        let (state, now) = (self.settings().state, self.calendar.now()?);
        let Look {
            planned,
            is_over,
            remark,
            before,
        } = self.calendar.look(part, day, state, &now)?;
        let is_exam = planned.occasion.title.is_some();
        let class = (planned.occasion.class)
            .filter(|_| !is_exam && !is_over && planned.occasion.takes_place());
        let (before, said) = before.filter(|_| class.is_some()).unzip();
        let planned = [Some(planned), before].into_iter().flatten().collect();
        let mut found = self.with_chats(planned).await?.into_iter();
        let preparation = found.next().ok_or(Problem::Failed)?;
        let before = found.next();
        let (notes, exam, sequence) = match class {
            Some(class) => (
                self.standing(class)?,
                self.next_exam(class, day)?,
                self.calendar
                    .sequence_of(class, &preparation.occasion.parts, day, state, &now)?,
            ),
            None => (Vec::new(), None, None),
        };
        Ok(Situation {
            preparation,
            is_over,
            remark,
            before: before.map(|preparation| Before {
                preparation,
                remark: said.flatten(),
            }),
            notes,
            exam,
            sequence,
        })
    }

    /// The notes about a class and about its current series: that with the newest note.
    fn standing(&self, class: u32) -> Result<Vec<Section>, Problem> {
        let mut all = self.store(|store| store.notes(Some(class)))?;
        all.retain(|section| section.place.class().is_some() && !section.notes.is_empty());
        let is_series = |section: &&Section| matches!(section.place, Place::Series { .. });
        let newest = |section: &&Section| section.notes.iter().map(|note| note.id).max();
        let current = all.iter().filter(is_series).max_by_key(newest);
        let current = current.map(|section| section.place.clone());
        all.retain(|section| !is_series(&section) || Some(&section.place) == current.as_ref());
        Ok(all)
    }

    fn known_chats(&self) -> Result<KnownChats, Problem> {
        let heads = self.store(|store| store.heads())?.into_iter();
        let heads = heads.map(|head| (head.key.to_string(), (head.id, head.class)));
        Ok(KnownChats(heads.collect()))
    }

    /// Finds the chats and the files.
    async fn with_chats(&self, planned: Vec<Planned>) -> Result<Vec<Preparation>, Problem> {
        let known = self.known_chats()?;
        let mut all = Vec::new();
        for one in planned {
            let chats = known.of(&one);
            let (chosen, files) = match one.occasion.class {
                Some(class) if !chats.is_empty() || !one.files.is_empty() => {
                    self.files_of(class, &chats, one.files).await?
                }
                _ => Default::default(),
            };
            all.push(Preparation {
                occasion: one.occasion,
                chats,
                chosen,
                files,
            });
        }
        Ok(all)
    }

    /// What was chosen, and what these chats have saved. A saved file that cannot be reached now is left out, because only the
    /// page is asked for.
    async fn files_of(
        &self,
        class: u32,
        chats: &[u32],
        chosen: Vec<ChosenPath>,
    ) -> Result<(Vec<ChosenFile>, Vec<SavedFile>), Problem> {
        let mut saved = self.store(|store| store.saved(chats))?;
        let find = move |files: &mut Files| {
            let mut all: Vec<ChosenFile> = Vec::new();
            for ChosenPath { path, since } in chosen {
                let (path, whereabouts) = files.follow(class, &path, since)?;
                if !all.iter().any(|known| known.path == path) {
                    all.push(ChosenFile { path, whereabouts });
                }
            }
            saved.retain(|file| {
                let is_chosen = all.iter().any(|known| known.path == file.path);
                !is_chosen && files.locate(class, &file.path).is_ok()
            });
            Ok((all, saved))
        };
        self.files.with(find).await
    }

    /// The teacher chooses a file of the class for these lessons or this exam, or takes it off again. The file stays as it is.
    pub async fn choose_file(
        &self,
        class: u32,
        parts: &[Part],
        path: String,
        is_wanted: bool,
    ) -> Result<(), Problem> {
        self.check_class(class).await?;
        if is_wanted {
            let find = move |files: &mut Files| files.follow_from_now(class, &path);
            let (path, since) = self.files.with(find).await?;
            let file = ChosenPath { path, since };
            return self.calendar.choose(class, parts, &file);
        }
        let mut chosen = self.calendar.chosen(class, parts)?;
        // It can have been chosen under several names.
        let find = move |files: &mut Files| {
            let mut own = Vec::new();
            for file in chosen.drain(..) {
                if files.follow(class, &file.path, file.since)?.0 == path {
                    own.push(file);
                }
            }
            Ok(own)
        };
        let own = self.files.with(find).await?;
        self.calendar.leave_out(class, parts, &own)
    }

    /// From now on this chat prepares these lessons or exams of its class, or it does not any more.
    pub async fn prepare(&self, chat: u32, parts: &[Part], is_wanted: bool) -> Result<(), Problem> {
        self.enter().await?;
        let head = self.store(|store| store.head(chat))?;
        let class = head.class.ok_or(Problem::Unknown)?;
        self.check_class(class).await?;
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

    /// What every request says: what this chat prepares with the files that the teacher has chosen for it, the lesson before that, and
    /// how the last lessons went.
    pub(super) async fn describe_prepared(
        &self,
        class: u32,
        chat: &Chat,
    ) -> Result<String, Problem> {
        let now = self.calendar.now()?;
        let state = self.settings().state;
        let key = chat.key.to_string();
        let known = self.calendar.occasions(class, &key, state, &now)?;
        let own = known
            .into_iter()
            .filter(|one| one.chats.contains(&key) && !one.occasion.is_over(&now));
        let own = self.with_chats(own.take(PREPARED).collect()).await?;
        let mut text = String::new();
        if !own.is_empty() {
            let _ = writeln!(text, "The teacher has chosen what this chat prepares:");
            text += &list(own.iter().map(|one| {
                let there = one.chosen.iter();
                let there = there.filter(|file| file.whereabouts == Whereabouts::There);
                let files = names(there.map(|file| file.path.as_str()));
                let files = files
                    .map(|files| format!("; the teacher has chosen these files for it: {files}"));
                describe(&one.occasion) + &files.unwrap_or_default()
            }));
        }
        let lesson = own.iter().find(|one| one.occasion.title.is_none());
        if let Some(Occasion { parts, first, .. }) = lesson.map(|one| &one.occasion)
            && let Some(day) = Day::parse(first)
            && let Some(before) = self.lesson_before(&parts[0], day, state, &now)?
            && let Some(before) = self.with_chats(vec![before]).await?.first()
        {
            text += &self.describe_before(before, chat.id)?;
        }
        let mut remarks = self.calendar.remarks(class)?;
        remarks.truncate(REMARKS);
        if !remarks.is_empty() {
            text += "How the last lessons of this class went, in the words of the teacher:\n";
            text += &describe_remarks(&remarks);
        }
        Ok(text)
    }

    /// Nothing when the lesson has gone since it was read, which is no reason to stop the work.
    fn lesson_before(
        &self,
        part: &Part,
        day: Day,
        state: Option<FederalState>,
        now: &Now,
    ) -> Result<Option<Planned>, Problem> {
        match self.calendar.look(part, day, state, now) {
            Ok(look) => Ok(look.before.map(|(before, _)| before)),
            Err(Problem::LessonGone) => Ok(None),
            Err(problem) => Err(problem),
        }
    }

    /// The lesson before the one that this chat prepares. A chat that was deleted meanwhile is left out.
    fn describe_before(&self, before: &Preparation, chat: u32) -> Result<String, Problem> {
        let mut text = format!("Before that this class has {}", describe(&before.occasion));
        let heads = self.store(|store| store.heads())?.into_iter();
        let others = heads.filter(|head| head.id != chat && before.chats.contains(&head.id));
        let others: Vec<String> = others.map(|head| head.name).collect();
        if before.chats.contains(&chat) {
            text += ", prepared in this chat";
        }
        if let Some(others) = names(others.iter().map(String::as_str)) {
            let _ = write!(text, ", prepared in the chat {others}");
        }
        let chosen = before.chosen.iter();
        let chosen = chosen.filter(|file| file.whereabouts == Whereabouts::There);
        let saved = before.files.iter().map(|file| file.path.as_str());
        if let Some(files) = names(chosen.map(|file| file.path.as_str()).chain(saved)) {
            let _ = write!(text, ", with these files: {files}");
        }
        Ok(text + ".\n")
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

/// The chats that are there, by their keys.
struct KnownChats(HashMap<String, (u32, Option<u32>)>);

impl KnownChats {
    /// Those that prepare this. One that is gone or belongs to another class by now does not count.
    fn of(&self, planned: &Planned) -> Vec<u32> {
        let chats = planned.chats.iter().filter_map(|key| self.0.get(key));
        let own = chats.filter(|(_, class)| *class == planned.occasion.class);
        own.map(|(chat, _)| *chat).collect()
    }
}

/// The first of these names, which come from outside, or nothing without any.
fn names<'a>(all: impl Iterator<Item = &'a str>) -> Option<String> {
    let all: Vec<String> = all.take(NAMES).map(|name| format!("{name:?}")).collect();
    (!all.is_empty()).then(|| all.join(", "))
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
pub(super) fn describe(occasion: &Occasion) -> String {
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
