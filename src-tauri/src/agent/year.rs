//! "Mein Schuljahr" in the hands of the agent, on its page and as a Word file. The agent only suggests a plan, and stores it when
//! the teacher has agreed. The app counts the lessons, see `calendar/year.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;

use super::events::{unless_broken, with_weekday};
use super::notes::same_name;
use super::proposal::{Proposal, Stage};
use super::shared::PYTHON;
use super::store::Chat;
use super::templates::finished;
use super::tools::Done;
use super::{Agent, Item, Pause};
use crate::calendar::{
    AgentCall, Balance, Day, NewSequence, NewYear, Occasion, PlannedSequence, SequenceDetails,
    SequenceState, YearChange, YearPlan,
};
use crate::files::{Change, Files, Problem, Version};
use crate::workspace::{File, Limits};

const UNREADABLE: &str = "The calendar with the plan for the school year cannot be opened at the moment. Everything else works. Tell \
the teacher if it matters for the task.";
const NO_CLASS: &str = "This chat belongs to no class, so it has no plan for a school year. Nothing was done. Tell the teacher to \
choose the class on the left beside this chat.";
const NO_RATE: &str = "The teacher sees no new suggestion: the app does not know how many lessons this class has in a week, so it \
cannot count. Ask the teacher, and call again with `lessons_per_week`.";
const TOO_MANY: &str = "The teacher sees no new suggestion: with the sequences that are finished, these are too many for one plan. \
Put some together.";
const NOTHING_NEW: &str = "There is nothing to suggest: the plan is already like this.";
const NO_SUGGESTION: &str = "Nothing was stored: there is no suggestion for the school year in this chat that waits. Make one with \
suggest_year_plan.";
const NOT_AGREED: &str = "Nothing was stored: `teacher_words` is in no message that the teacher wrote after your last suggestion. \
Ask them whether the plan is right like this, and wait for the answer.";
const CHANGED: &str = "Nothing was stored, because the teacher or another chat has changed the plan since your suggestion. Look at it \
with read_year_plan, make a new suggestion and ask the teacher again.";

/// The columns of the table in the Word file, with their widths in millimetres.
const COLUMNS: [(&str, u32); 5] = [
    ("Zeitraum", 32),
    ("Unterrichtssequenz", 46),
    ("Stunden", 18),
    ("Lehrplan", 38),
    ("Bemerkung", 40),
];

/// Around the page, in millimetres.
const MARGIN: u32 = 18;

/// Everything for the page "Mein Schuljahr".
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SchoolYear {
    pub plan: YearPlan,
    /// The first days of the school years that the teacher can look at: this one, the next one, and those with a plan.
    pub years: Vec<String>,
    /// Other classes with teaching sequences for this school year, which can be taken over.
    pub others: Vec<u32>,
    /// The next lesson of the class, if the timetable knows one. Nothing for another school year.
    pub next: Option<Occasion>,
}

/// What became of the Word file that the teacher wanted.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SavedYear {
    Saved {
        path: String,
    },
    /// Another file has the name. Only the teacher can say that this version of it is replaced.
    Taken {
        path: String,
        version: Version,
    },
}

/// A plan that the agent suggests, as the teacher sees it in the chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct YearSuggestion {
    /// The first day of its school year.
    pub year: String,
    /// The number of the plan that it replaces.
    pub replaces: Option<u32>,
    /// Lessons in two weeks, if the teacher has said it in this chat.
    pub rate: Option<u8>,
    /// Those that would come after what is finished, in their order.
    pub sequences: Vec<SuggestedSequence>,
    /// Those that would go.
    pub gone: Vec<SequenceDetails>,
    /// So many lessons would stay free.
    pub free: u16,
    pub is_estimate: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedSequence {
    pub details: SequenceDetails,
    pub is_over: bool,
    pub before: Option<BeforeSuggestion>,
}

/// A sequence in the present plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeforeSuggestion {
    pub lessons: u16,
    /// It stands at another place among those that stay.
    pub is_moved: bool,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Which {
    #[default]
    This,
    Next,
}

#[derive(Deserialize)]
pub struct ReadYearPlan {
    #[serde(default)]
    school_year: Which,
}

#[derive(Deserialize)]
pub struct SuggestYearPlan {
    #[serde(default)]
    school_year: Which,
    sequences: Vec<SequenceArguments>,
    lessons_per_week: Option<f64>,
}

#[derive(Deserialize)]
struct SequenceArguments {
    title: String,
    lessons: u16,
    section: Option<String>,
    note: Option<String>,
    #[serde(default)]
    is_over: bool,
}

#[derive(Deserialize)]
pub struct StoreYearPlan {
    teacher_words: String,
}

impl Which {
    /// A day of this school year.
    fn day(self, today: Day) -> Day {
        match self {
            Self::This => today,
            Self::Next => next_year(today),
        }
    }
}

fn next_year(today: Day) -> Day {
    today.school_year().1.plus(1)
}

impl SuggestYearPlan {
    fn checked(self) -> Result<NewYear, String> {
        let rate = match self.lessons_per_week {
            None => None,
            Some(number) => {
                // Half a lesson is one in every second week. What is not possible is refused with the rest.
                let rate = number * 2.0;
                if rate.fract() != 0.0 {
                    return Err(format!(
                        "{number} lessons in a week are not possible. Use whole or half numbers."
                    ));
                }
                Some(rate.clamp(0.0, f64::from(u8::MAX)) as u8)
            }
        };
        let sequences = self.sequences.into_iter().map(|one| NewSequence {
            details: SequenceDetails {
                title: one.title,
                lessons: one.lessons,
                section: one.section.unwrap_or_default(),
                note: one.note.unwrap_or_default(),
            },
            is_over: one.is_over,
        });
        let sequences = sequences.collect();
        NewYear { sequences, rate }.checked()
    }
}

impl YearSuggestion {
    /// What is different from the present plan. `free` comes from the app's own count.
    fn new(present: &YearPlan, new: NewYear, free: u16, is_estimate: bool) -> Self {
        let open: Vec<&SequenceDetails> = (present.sequences.iter())
            .filter(|one| one.state != SequenceState::Finished)
            .map(|one| &one.details)
            .collect();
        // Which one of the present plan each new one is. The same title can be there twice.
        let mut used = BTreeSet::new();
        let known: Vec<Option<usize>> = (new.sequences.iter())
            .map(|one| {
                let mut same = open.iter().enumerate().filter(|(place, old)| {
                    !used.contains(place) && same_name(&old.title, &one.details.title)
                });
                let place = same.next().map(|(place, _)| place);
                used.extend(place);
                place
            })
            .collect();
        let sorted: Vec<usize> = used.iter().copied().collect();
        let mut stays = sorted.iter();
        let sequences = new.sequences.into_iter().zip(known).map(|(one, place)| {
            let before = place.map(|place| BeforeSuggestion {
                lessons: open[place].lessons,
                is_moved: stays.next() != Some(&place),
            });
            SuggestedSequence {
                details: one.details,
                is_over: one.is_over,
                before,
            }
        });
        let sequences = sequences.collect();
        let gone = open.iter().enumerate();
        let gone = gone.filter(|(place, _)| !used.contains(place));
        Self {
            year: present.year.clone(),
            replaces: present.number,
            rate: new.rate,
            sequences,
            gone: gone.map(|(_, one)| (*one).clone()).collect(),
            free,
            is_estimate,
        }
    }

    /// Whether the plan would be different.
    fn is_new(&self, present: &YearPlan) -> bool {
        let open = present.sequences.iter();
        let open = open.filter(|one| one.state != SequenceState::Finished);
        let is_same = open
            .map(|one| &one.details)
            .eq(self.sequences.iter().map(|one| &one.details));
        !is_same
            || self.sequences.iter().any(|one| one.is_over)
            || self.rate.is_some_and(|rate| Some(rate) != present.rate)
    }

    fn plan(&self) -> NewYear {
        let sequences = self.sequences.iter().map(|one| NewSequence {
            details: one.details.clone(),
            is_over: one.is_over,
        });
        NewYear {
            sequences: sequences.collect(),
            rate: self.rate,
        }
    }
}

/// What the teacher does on the page.
impl Agent {
    /// The school year that begins on this day, or the present one.
    pub async fn year(&self, class: u32, year: Option<&str>) -> Result<SchoolYear, Problem> {
        self.check_class(class).await?;
        let (state, now) = (self.settings().state, self.calendar.now()?);
        let day = match year {
            Some(year) => Day::parse(year).ok_or(Problem::Unknown)?,
            None => now.day,
        };
        let (mut others, own) = self.calendar.planned_years(class, day)?;
        others.retain(|other| *other != class);
        let now_and_next = [now.day.school_year().0, next_year(now.day)];
        let years = now_and_next.map(|day| day.to_string()).into_iter();
        let years: BTreeSet<String> = years.chain(own).collect();
        let next = match day.school_year() == now.day.school_year() {
            true => self.calendar.occasions(class, "", state, &now)?,
            false => Vec::new(),
        };
        let end = day.school_year().1.to_string();
        let mut next = next.into_iter().map(|one| one.occasion);
        Ok(SchoolYear {
            plan: self.calendar.year_plan(class, day, state, &now)?,
            years: years.into_iter().collect(),
            others,
            next: next.find(|one| one.title.is_none() && one.first <= end),
        })
    }

    /// Changes the plan. `seen` is the number of the one that the teacher has seen.
    pub async fn change_year(
        &self,
        class: u32,
        year: &str,
        seen: Option<u32>,
        change: YearChange,
    ) -> Result<(), Problem> {
        self.check_class(class).await?;
        let day = Day::parse(year).ok_or(Problem::Unknown)?;
        let (state, now) = (self.settings().state, self.calendar.now()?);
        self.calendar
            .change_year(class, day, state, &now, seen, change)
    }

    /// Saves the plan as a Word file in the first folder of the class. `replaces` is the version of a file with this name that the
    /// teacher wants to have replaced.
    pub async fn save_year(
        &self,
        class: u32,
        year: &str,
        replaces: Option<Version>,
    ) -> Result<SavedYear, Problem> {
        self.enter().await?;
        let plan = self.year(class, Some(year)).await?.plan;
        let known = self.files.with(move |files| files.class(class)).await?;
        let folder = known.folders.first().ok_or(Problem::Unknown)?;
        let subject = self.store(|store| store.subject(Some(class)))?;
        let today = self.calendar.today()?;
        let name = name_of(&plan.year);
        let path = format!(
            "{}/Stoffverteilungsplan {}.docx",
            folder.name,
            name.replace('/', "-")
        );

        let document = document(&plan, &known.name, subject.as_deref(), today);
        let given = File {
            name: "plan.json".into(),
            bytes: document.to_string().into(),
        };
        let wanted = "plan.docx";
        let code = "import office\noffice.run('docx_create', 'plan.json', 'plan.docx')";
        let ran = {
            let _memory = self.memory_for_teacher(PYTHON).await;
            self.workspace.run(code, &[given], Limits::default()).await
        };
        let made = finished(ran)?.and_then(|ran| {
            let mut files = ran.files.into_iter();
            let file = files.find(|file| file.name == wanted);
            file.ok_or_else(|| "there is no result".into())
        });
        let bytes = match made {
            Ok(file) => file.bytes,
            Err(reason) => {
                eprintln!("the plan of a school year could not be written: {reason}");
                return Err(Problem::Failed);
            }
        };

        let save = move |files: &mut Files| {
            let there = match files.version(class, &path) {
                Ok(version) => Some(version),
                Err(Problem::Missing(_)) => None,
                Err(problem) => return Err(problem),
            };
            let change = match (there, replaces) {
                (Some(version), None) => return Ok(SavedYear::Taken { path, version }),
                (_, Some(based_on)) => Change::Edit {
                    path: path.clone(),
                    based_on,
                    bytes,
                },
                (None, None) => Change::Create {
                    path: path.clone(),
                    bytes,
                },
            };
            let description = format!("Stoffverteilungsplan {name} gespeichert");
            let answer = files.prepare(class, &description, vec![change])?;
            files.save(class, answer).inspect_err(|_| {
                // The plan is still there, and the teacher can save it again.
                let _ = files.discard(class, answer);
            })?;
            Ok(SavedYear::Saved { path })
        };
        self.files.with(save).await
    }
}

/// 2026/27 for the school year that begins on 2026-08-01.
fn name_of(year: &str) -> String {
    let begin: u32 = year[..4].parse().unwrap_or_default();
    format!("{begin}/{:02}", (begin + 1) % 100)
}

/// 18.01.2027
fn in_german(day: &str) -> String {
    let parts: Vec<&str> = day.split('-').rev().collect();
    parts.join(".")
}

/// The weeks and days of a sequence as the Word file says them.
fn period(one: &PlannedSequence) -> String {
    let (Some(first), Some(last)) = (&one.first, &one.last) else {
        return "–".into();
    };
    let week = |day: &str| Day::parse(day).map_or(0, Day::week);
    let weeks = match (week(first), week(last)) {
        (one, other) if one == other => format!("KW {one}"),
        (one, other) => format!("KW {one} bis {other}"),
    };
    let about = match one.is_estimate {
        true => "ungefähr ",
        false => "",
    };
    // Without the year.
    let short = |day: &str| {
        in_german(day)
            .trim_end_matches(|sign| sign != '.')
            .to_owned()
    };
    match first == last {
        true => format!("{weeks}\n{about}{}", short(first)),
        false => format!("{weeks}\n{about}{} bis {}", short(first), short(last)),
    }
}

/// What `workspace/office/docx_create.py` writes.
fn document(plan: &YearPlan, class: &str, subject: Option<&str>, today: Day) -> serde_json::Value {
    let about = match subject {
        Some(subject) => format!("Klasse: {class}, Fach: {subject}"),
        None => format!("Klasse: {class}"),
    };
    let mut lines = vec![about, format!("Stand: {}", in_german(&today.to_string()))];
    if let Some(balance) = &plan.balance {
        let about = match balance.is_estimate {
            true => "ungefähr ",
            false => "",
        };
        let count = |lessons: u16| match lessons {
            1 => format!("{about}1 Stunde"),
            more => format!("{about}{more} Stunden"),
        };
        lines.push(match balance.coming.checked_sub(balance.needed) {
            Some(free) => format!("Frei für Wiederholung und Ausfall: {}", count(free)),
            None => format!("Es fehlen: {}", count(balance.needed - balance.coming)),
        });
    }
    if !plan.knows_holidays {
        lines.push("Die Ferien sind nicht berücksichtigt.".into());
    }
    let rows = plan.sequences.iter().map(|one| {
        let SequenceDetails {
            title,
            lessons,
            section,
            note,
        } = &one.details;
        [
            period(one),
            title.clone(),
            lessons.to_string(),
            section.clone(),
            note.clone(),
        ]
    });
    let rows: Vec<_> = rows.collect();
    let days = |first: &str, last: &str| match first == last {
        true => in_german(first),
        false => format!("{} bis {}", in_german(first), in_german(last)),
    };
    let exams = plan.exams.iter().map(|exam| {
        let details = &exam.details;
        format!("{}: {}", days(&details.first, &details.last), details.title)
    });
    let holidays = plan.holidays.iter().filter(|day| day.is_school);
    let holidays = holidays.map(|day| format!("{}: {}", days(&day.first, &day.last), day.name));
    let paragraph = |text: &String| json!({ "type": "paragraph", "text": text });
    let mut blocks = vec![json!({
        "type": "heading", "level": 1, "text": format!("Stoffverteilungsplan {}", name_of(&plan.year)),
    })];
    blocks.extend(lines.iter().map(paragraph));
    blocks.push(json!({
        "type": "table", "header": COLUMNS.map(|(name, _)| name), "widths_mm": COLUMNS.map(|(_, width)| width),
        "repeat_header": true, "rows": rows,
    }));
    for (heading, items) in [
        ("Prüfungen", exams.collect::<Vec<_>>()),
        ("Ferien", holidays.collect()),
    ] {
        if !items.is_empty() {
            blocks.push(json!({ "type": "heading", "level": 2, "text": heading }));
            blocks.push(json!({ "type": "bullet_list", "items": items }));
        }
    }
    json!({
        "page": {
            "width_mm": 210, "height_mm": 297,
            "margins_mm": { "top": MARGIN, "bottom": MARGIN, "left": MARGIN, "right": MARGIN },
        },
        "blocks": blocks,
    })
}

/// What the agent does.
impl Agent {
    /// What every request says about the plan for the present school year.
    pub(super) fn describe_year(&self, class: u32) -> Result<String, Problem> {
        let (state, now) = (self.settings().state, self.calendar.now()?);
        let plan = self.calendar.year_plan(class, now.day, state, &now)?;
        if plan.sequences.is_empty() {
            return Ok("This class has no plan for this school year.\n".into());
        }
        let mut text = String::from("The plan for this school year (\"Mein Schuljahr\"): ");
        let is_open = |one: &&PlannedSequence| {
            matches!(one.state, SequenceState::Current | SequenceState::Coming)
        };
        let mut open = plan.sequences.iter().filter(is_open);
        match open.next() {
            Some(now) => {
                let _ = write!(text, "now {}", describe(now));
            }
            None => text += "all sequences are over",
        }
        if let Some(next) = open.next() {
            let _ = write!(text, "; after it {}", describe(next));
        }
        text += ".\n";
        Ok(text + &describe_balance(&plan))
    }

    pub(super) async fn read_year_plan(
        &self,
        chat: &Chat,
        arguments: ReadYearPlan,
    ) -> Result<Done, Pause> {
        let Some(class) = chat.class else {
            return Ok(Done::only(NO_CLASS));
        };
        let read = async {
            self.enter_calendar().await?;
            let (state, now) = (self.settings().state, self.calendar.now()?);
            let day = arguments.school_year.day(now.day);
            self.calendar.year_plan(class, day, state, &now)
        };
        Ok(match unless_broken(read.await)? {
            Some(plan) => Done::told(describe_plan(&plan)),
            None => Done::only(UNREADABLE),
        })
    }

    /// Shows the teacher a plan. The app adds up, and what does not fit is refused.
    pub(super) async fn suggest_year_plan(
        &self,
        chat: &Chat,
        arguments: SuggestYearPlan,
    ) -> Result<Done, Pause> {
        let Some(class) = chat.class else {
            return Ok(Done::only(NO_CLASS));
        };
        let which = arguments.school_year;
        let new = match arguments.checked() {
            Ok(new) => new,
            Err(wrong) => {
                return Ok(Done::only(format!(
                    "The teacher sees no new suggestion. {wrong}"
                )));
            }
        };
        let tried = async {
            self.enter_calendar().await?;
            let (state, now) = (self.settings().state, self.calendar.now()?);
            let day = which.day(now.day);
            let present = self.calendar.year_plan(class, day, state, &now)?;
            match self.calendar.try_year(class, day, state, &now, &new) {
                Ok(tried) => Ok(Some((present, tried))),
                Err(Problem::PlanInvalid) => Ok(None),
                Err(problem) => Err(problem),
            }
        };
        let Some(tried) = unless_broken(tried.await)? else {
            return Ok(Done::only(UNREADABLE));
        };
        let Some((present, tried)) = tried else {
            return Ok(Done::only(TOO_MANY));
        };
        let Some(balance) = tried.balance else {
            return Ok(Done::only(NO_RATE));
        };
        let Balance { coming, needed, .. } = balance;
        let Some(free) = coming.checked_sub(needed) else {
            return Ok(Done::only(format!(
                "The teacher sees no new suggestion, because it does not fit: from now on these sequences need {needed} lessons, and \
                 only {coming} come. That is {} too many. Lessons in which an exam is written are not among those that come. \
                 Shorten, put together or leave out, and keep some lessons free.",
                needed - coming
            )));
        };
        let suggestion = YearSuggestion::new(&present, new, free, balance.is_estimate);
        if !suggestion.is_new(&present) {
            return Ok(Done::only(NOTHING_NEW));
        }
        Ok(Done {
            item: Some(Item::SuggestedYear(suggestion)),
            ..Done::only(format!(
                "The teacher sees the whole suggestion in the chat now, with what is different from the present plan. Do not repeat \
                 it. From now on {coming} lessons come, the sequences need {needed} of them, and {free} stay free. Say in a few \
                 sentences what you have thought and how many stay free for what, and ask whether you shall store it like this. \
                 Nothing is stored yet."
            ))
        })
    }

    /// Stores the last suggestion, once the teacher has agreed.
    pub(super) async fn store_year_plan(
        &self,
        chat: &Chat,
        call: &str,
        arguments: StoreYearPlan,
    ) -> Result<Done, Pause> {
        let Some(class) = chat.class else {
            return Ok(Done::only(NO_CLASS));
        };
        let items = self.store(|store| store.items(chat.id))?;
        let last = Proposal::last(items, |item| match item {
            Item::SuggestedYear(suggestion) => Some(Stage::Shown(suggestion)),
            Item::StoredYear => Some(Stage::Done),
            _ => None,
        });
        let Some(last) = last.filter(|last| !last.is_done) else {
            return Ok(Done::only(NO_SUGGESTION));
        };
        if !last.is_agreed(&arguments.teacher_words) {
            return Ok(Done::only(NOT_AGREED));
        }
        let suggestion = last.what;
        let stored = async {
            self.enter_calendar().await?;
            let (state, now) = (self.settings().state, self.calendar.now()?);
            let day = Day::parse(&suggestion.year).ok_or(Problem::Failed)?;
            let by = AgentCall {
                chat: &chat.key.to_string(),
                call,
                class,
            };
            let seen = suggestion.replaces;
            let new = suggestion.plan();
            let is_stored = self
                .calendar
                .store_year(&by, day, state, &now, seen, &new)?;
            match is_stored {
                true => Ok(Some(self.calendar.year_plan(class, day, state, &now)?)),
                false => Ok(None),
            }
        };
        let Some(stored) = unless_broken(stored.await)? else {
            return Ok(Done::only(format!("Nothing was stored. {UNREADABLE}")));
        };
        Ok(match stored {
            Some(plan) => Done {
                item: Some(Item::StoredYear),
                ..Done::only(format!("Stored.\n{}", describe_plan(&plan)))
            },
            None => Done::only(CHANGED),
        })
    }
}

/// A sequence in one line, as the model reads it.
fn describe(one: &PlannedSequence) -> String {
    let SequenceDetails {
        title,
        lessons,
        section,
        note,
    } = &one.details;
    let mut text = format!("{title:?}, ");
    let _ = match one.state {
        SequenceState::Finished => write!(text, "finished, took {lessons} lessons"),
        SequenceState::Past => write!(text, "its {lessons} lessons are over"),
        SequenceState::Current => write!(text, "{} of {lessons} lessons are over", one.had),
        SequenceState::Coming => write!(text, "{lessons} lessons"),
    };
    if let (Some(first), Some(last)) = (&one.first, &one.last) {
        let about = match one.is_estimate {
            true => "about ",
            false => "",
        };
        let _ = write!(text, ", {about}{first} to {last}");
    }
    if one.missing > 0 {
        let _ = write!(text, ", no room for {} of them", one.missing);
    }
    for (name, words) in [("curriculum", section), ("note", note)] {
        if !words.is_empty() {
            let _ = write!(text, ", {name}: {words:?}");
        }
    }
    text
}

/// How many lessons there are and whether everything fits. The app has counted.
fn describe_balance(plan: &YearPlan) -> String {
    let until = match plan.until_summer {
        true => "until the summer holidays",
        false => "until the end of July",
    };
    let Some(balance) = &plan.balance else {
        return "How many lessons are left is not known: the timetable does not know all weeks, and the teacher has not said how many \
                lessons the class has in a week.\n"
            .into();
    };
    let Balance {
        coming,
        needed,
        is_estimate,
    } = *balance;
    let mut text = format!(
        "From now on {coming} lessons come {until}, without those in which an exam is written. The sequences still need {needed}: "
    );
    let _ = match coming.checked_sub(needed) {
        Some(free) => writeln!(text, "{free} stay free."),
        None => writeln!(text, "{} are missing.", needed - coming),
    };
    if is_estimate {
        text += "These numbers are an estimate";
        if let Some(usual) = plan.usual.filter(|_| plan.has_gap) {
            let known = match &plan.known_until {
                Some(day) => format!("the timetable is only known until {day}"),
                None => "the timetable does not know all weeks".into(),
            };
            let _ = write!(
                text,
                ": {known}, and for the others the app counts with {} lessons a week",
                per_week(usual)
            );
        }
        text += ".";
        if !plan.knows_holidays {
            text += " The holidays are not known, so lessons in them are counted too.";
        }
        text += "\n";
    }
    text
}

fn per_week(rate: u8) -> String {
    let half = if rate % 2 == 1 { ".5" } else { "" };
    format!("{}{half}", rate / 2)
}

/// The answer of the tool.
fn describe_plan(plan: &YearPlan) -> String {
    let mut text = format!(
        "The school year {} of this class. The first school day is {}, the last one {}.\n",
        name_of(&plan.year),
        with_weekday(&plan.first),
        with_weekday(&plan.last)
    );
    match plan.sequences.is_empty() {
        true => text += "There is no plan yet.\n",
        false => text += "The plan:\n",
    }
    for (place, one) in plan.sequences.iter().enumerate() {
        let now = match one.state {
            SequenceState::Current => "(now) ",
            _ => "",
        };
        let _ = writeln!(text, "{}. {now}{}", place + 1, describe(one));
    }
    text += &describe_balance(plan);
    let mut months: BTreeMap<&str, u32> = BTreeMap::new();
    for day in &plan.coming {
        *months.entry(&day[..7]).or_default() += 1;
    }
    if !months.is_empty() {
        let months = months
            .iter()
            .map(|(month, count)| format!("{month}: {count}"));
        let months: Vec<_> = months.collect();
        let _ = writeln!(
            text,
            "The lessons that come in each month: {}.",
            months.join(", ")
        );
    }
    text += "`read_calendar` shows the exams, other dates and holidays.\n";
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(title: &str, lessons: u16) -> SequenceDetails {
        SequenceDetails {
            title: title.into(),
            lessons,
            section: String::new(),
            note: String::new(),
        }
    }

    fn present(sequences: &[(&str, u16, SequenceState)]) -> YearPlan {
        let planned = |(title, lessons, state): &(&str, u16, SequenceState)| PlannedSequence {
            details: details(title, *lessons),
            state: *state,
            had: 0,
            first: Some("2026-12-29".into()),
            last: Some("2027-01-18".into()),
            missing: 0,
            is_estimate: true,
        };
        YearPlan {
            year: "2026-08-01".into(),
            number: Some(3),
            sequences: sequences.iter().map(planned).collect(),
            balance: None,
            rate: None,
            usual: None,
            has_gap: false,
            known_until: None,
            counted: None,
            first: "2026-09-15".into(),
            last: "2027-07-30".into(),
            until_summer: false,
            knows_holidays: true,
            holidays: Vec::new(),
            exams: Vec::new(),
            coming: Vec::new(),
        }
    }

    fn suggested(
        present: &YearPlan,
        sequences: &[(&str, u16)],
        rate: Option<u8>,
    ) -> YearSuggestion {
        let new = |(title, lessons): &(&str, u16)| NewSequence {
            details: details(title, *lessons),
            is_over: false,
        };
        let sequences = sequences.iter().map(new).collect();
        YearSuggestion::new(present, NewYear { sequences, rate }, 5, false)
    }

    #[test]
    fn a_suggestion_says_what_would_be_different() {
        use SequenceState::{Coming, Current, Finished, Past};
        let present = present(&[
            ("Alt", 9, Finished),
            ("A", 2, Past),
            ("B", 3, Current),
            ("C", 4, Coming),
            ("D", 5, Coming),
        ]);
        let new = suggested(&present, &[("a", 2), ("D", 5), ("Neu", 1), ("B", 6)], None);
        let differences: Vec<_> = (new.sequences.iter())
            .map(|one| one.before.as_ref().map(|one| (one.lessons, one.is_moved)))
            .collect();
        assert_eq!(
            differences,
            [Some((2, false)), Some((5, true)), None, Some((3, true))]
        );
        assert_eq!(new.gone, [details("C", 4)]);
        assert_eq!((new.replaces, new.free), (Some(3), 5));
        assert!(new.is_new(&present));

        let same = [("A", 2), ("B", 3), ("C", 4), ("D", 5)];
        assert!(!suggested(&present, &same, None).is_new(&present));
        assert!(suggested(&present, &same, Some(4)).is_new(&present));
        // Two with the same title are not one.
        let twice = suggested(&present, &[("A", 2), ("A", 2)], None);
        assert_eq!(twice.sequences[1].before, None);
    }

    #[test]
    fn the_word_file_names_weeks_and_days() {
        let plan = present(&[("A", 2, SequenceState::Coming)]);
        assert_eq!(
            period(&plan.sequences[0]),
            "KW 53 bis 3\nungefähr 29.12. bis 18.01."
        );
        assert_eq!(name_of("2026-08-01"), "2026/27");
        assert_eq!(name_of("2099-08-01"), "2099/00");
        assert_eq!([per_week(5), per_week(4), per_week(1)], ["2.5", "2", "0.5"]);
    }

    #[test]
    fn the_word_file_says_what_is_left_or_missing_and_what_it_does_not_know() {
        let lines = |coming, needed, is_estimate, knows_holidays| {
            let plan = YearPlan {
                balance: Some(Balance {
                    coming,
                    needed,
                    is_estimate,
                }),
                knows_holidays,
                ..present(&[("A", 2, SequenceState::Coming)])
            };
            let blocks = document(&plan, "8b", None, Day::parse("2026-12-28").unwrap());
            let blocks = blocks["blocks"].as_array().unwrap().iter();
            let texts = blocks.filter(|block| block["type"] == "paragraph");
            let texts = texts.map(|block| block["text"].as_str().unwrap().to_owned());
            texts.collect::<Vec<_>>()
        };
        let free = "Frei für Wiederholung und Ausfall:";
        assert_eq!(
            lines(8, 2, false, true),
            [
                "Klasse: 8b",
                "Stand: 28.12.2026",
                &format!("{free} 6 Stunden")
            ]
        );
        assert_eq!(
            lines(3, 2, true, false)[2..],
            [
                format!("{free} ungefähr 1 Stunde"),
                "Die Ferien sind nicht berücksichtigt.".into()
            ]
        );
        assert_eq!(lines(1, 4, false, true)[2..], ["Es fehlen: 3 Stunden"]);
    }

    #[test]
    fn the_agent_reads_how_many_lessons_are_left_and_how_sure_that_is() {
        let text = |plan: YearPlan, needed, is_estimate| {
            describe_balance(&YearPlan {
                balance: Some(Balance {
                    coming: 10,
                    needed,
                    is_estimate,
                }),
                ..plan
            })
        };
        let plan = || present(&[("A", 2, SequenceState::Coming)]);
        let summer = YearPlan {
            until_summer: true,
            ..plan()
        };
        assert!(text(summer, 4, false).contains("until the summer holidays"));
        let known = text(plan(), 4, false);
        assert!(known.contains("until the end of July") && known.contains("6 stay free."));
        assert!(!known.contains("estimate"));
        let unsure = YearPlan {
            knows_holidays: false,
            ..plan()
        };
        let unsure = text(unsure, 13, true);
        for part in [
            "3 are missing.",
            "an estimate.",
            "The holidays are not known",
        ] {
            assert!(unsure.contains(part), "{part}: {unsure}");
        }
        let late = YearPlan {
            has_gap: true,
            usual: Some(5),
            ..plan()
        };
        let short = YearPlan {
            known_until: Some("2027-02-28".into()),
            ..late.clone()
        };
        let late = text(late, 4, true);
        let rest = "and for the others the app counts with 2.5 lessons a week.";
        assert!(late.contains(&format!("does not know all weeks, {rest}")));
        assert!(!late.contains("holidays are not known"));
        let short = text(short, 4, true);
        assert!(short.contains(&format!("only known until 2027-02-28, {rest}")));
    }

    #[test]
    fn the_model_gives_whole_or_half_lessons_per_week() {
        let rate = |number: f64| {
            let sequences = json!([{ "title": "A", "lessons": 2 }]);
            let arguments = json!({ "sequences": sequences, "lessons_per_week": number });
            let arguments: SuggestYearPlan = serde_json::from_value(arguments).unwrap();
            arguments.checked().map(|new| new.rate)
        };
        assert_eq!(rate(2.5), Ok(Some(5)));
        assert_eq!(rate(4.0), Ok(Some(8)));
        for wrong in [0.0, -1.0, 2.3, 20.5, 21.0, 1e9] {
            assert!(rate(wrong).is_err(), "{wrong}");
        }
    }
}
