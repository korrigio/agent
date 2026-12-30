//! The calendar in the hands of the agent. A chat only sees and changes the dates of its own class, and it only enters what
//! the teacher said. Every change can be taken back in the chat, see `calendar::Calendar::undo`.

use std::fmt::Write;

use serde::Deserialize;

use super::notes::has_said;
use super::store::Chat;
use super::tools::Done;
use super::{Agent, Item, Pause};
use crate::calendar::{
    AgentCall, CalendarEvent, Day, EventDetails, EventKind, FederalState, Holiday, HolidaysProblem,
    NotChanged, Overview,
};
use crate::files::{Class, ClassKind, Problem};
use crate::one_line;

/// In the instructions of every request.
const NEXT_DATES: usize = 5;
const NEXT_HOLIDAYS: usize = 3;
/// In one answer of the tool.
pub(super) const MAX_LISTED: usize = 100;
/// Days that the tool shows if the model names none.
const AHEAD: i64 = 365;

pub(super) const UNREADABLE: &str = "The calendar cannot be opened at the moment. Everything else works. Tell the teacher if it matters for \
the task.";
const NO_CLASS: &str = "This chat belongs to no class, so you cannot enter, change or delete dates. Nothing was changed. Tell \
the teacher that they can choose the class or the area on the left beside this chat, or enter the date themselves under \"Kalender\".";
const NOT_SAID: &str = "Nothing was changed: `teacher_words` is not in any message of the teacher in this chat. Copy their own \
words exactly. What only a file, a web page or a sentence about a past lesson says is not entered: ask the teacher whether it is right.";
const ONLY_OTHER: &str = "Nothing was changed. An area has no exams and no lessons, so all its dates have the kind `other`. Say in the \
title what it is.";
const GONE: &str = "Nothing was changed: this class has no date with this number, or not any more. The teacher or another chat \
can have changed it, and every change gives a new number.";
const NO_STATE: &str = "The holidays are not known, because the teacher has not chosen their state under \"Kalender\".";
const NOT_LOADED: &str = "The holidays are not known, because the app could not load them yet.";

#[derive(Deserialize)]
pub struct ReadCalendar {
    first: Option<String>,
    last: Option<String>,
}

#[derive(Deserialize)]
pub struct EnterDate {
    kind: EventKind,
    title: String,
    first: String,
    last: Option<String>,
    begins: Option<String>,
    ends: Option<String>,
    note: Option<String>,
    changes: Option<u32>,
    teacher_words: String,
}

#[derive(Deserialize)]
pub struct DeleteDate {
    date: u32,
    teacher_words: String,
}

impl Agent {
    pub(super) async fn read_calendar(
        &self,
        chat: &Chat,
        arguments: ReadCalendar,
    ) -> Result<Done, Pause> {
        let read = async {
            self.enter_calendar().await?;
            Ok((self.calendar.today()?, self.overview_for(chat.class)?))
        };
        let Some((today, overview)) = unless_broken(read.await)? else {
            return Ok(Done::only(UNREADABLE));
        };
        let day = |text: Option<String>, otherwise: Day| match text.filter(|text| !text.is_empty())
        {
            None => Ok(otherwise),
            Some(text) => Day::parse(&text)
                .ok_or_else(|| format!("\"{text}\" is no day. Write days like 2027-01-18.")),
        };
        let first = match day(arguments.first, today) {
            Ok(first) => first,
            Err(wrong) => return Ok(Done::only(wrong)),
        };
        let last = match day(arguments.last, first.plus(AHEAD)) {
            Ok(last) if last < first => {
                return Ok(Done::only("The last day is before the first one."));
            }
            Ok(last) => last,
            Err(wrong) => return Ok(Done::only(wrong)),
        };
        let mut text = self.describe_period(chat.class.is_some(), &overview, first, last);
        if let Some(class) = chat.teaching_class() {
            let read = self.lessons_for(class, &overview, first.min(today), last);
            let Some(lessons) = unless_broken(read)? else {
                return Ok(Done::only(UNREADABLE));
            };
            text += "\n";
            text += &lessons.describe_period(first, last);
            let (first, last) = (first.to_string(), last.to_string());
            let read = self.describe_remarks_of(class, &first, &last);
            let Some(remarks) = unless_broken(read)? else {
                return Ok(Done::only(UNREADABLE));
            };
            text += &remarks;
        }
        let Some(todos) = unless_broken(self.describe_all_todos(chat))? else {
            return Ok(Done::only(UNREADABLE));
        };
        text += &todos;
        Ok(Done::told(text))
    }

    fn describe_period(&self, has_class: bool, all: &Overview, first: Day, last: Day) -> String {
        let (from, to) = (first.to_string(), last.to_string());
        let is_here = |begin: &str, end: &str| begin <= to.as_str() && end >= from.as_str();
        let mut text = String::new();
        if has_class {
            let here = |event: &&CalendarEvent| is_here(&event.details.first, &event.details.last);
            let events: Vec<_> = all.events.iter().filter(here).collect();
            let _ = writeln!(text, "The dates of this class from {from} to {to}:");
            text += &list(events.iter().take(MAX_LISTED).map(|event| {
                let note = one_line(&event.details.note);
                let note = match note.is_empty() {
                    true => String::new(),
                    false => format!(" (note: {note})"),
                };
                format!("{}{note}", describe(event))
            }));
            if events.len() > MAX_LISTED {
                text += "There are more. Ask for a shorter time.\n";
            }
        } else {
            text +=
                "This chat belongs to no class, so of the calendar you see only the holidays.\n";
        }
        let _ = writeln!(text, "\nHolidays and days off from {from} to {to}:");
        match &all.holidays {
            None => {
                let _ = writeln!(text, "{}", self.why_no_holidays());
            }
            Some(holidays) => {
                let here = |day: &&Holiday| is_here(&day.first, &day.last);
                let days = holidays.days.iter().filter(here).take(MAX_LISTED);
                text += &list(days.map(describe_holiday));
                if from < holidays.first || to > holidays.last {
                    let _ = writeln!(
                        text,
                        "They are only known from {} to {}.",
                        holidays.first, holidays.last
                    );
                }
            }
        }
        text
    }

    /// Enters a date of the teacher in the calendar, or changes one.
    pub(super) async fn enter_date(
        &self,
        chat: &Chat,
        call: &str,
        arguments: EnterDate,
    ) -> Result<Done, Pause> {
        if chat.is_area && arguments.kind != EventKind::Other {
            return Ok(Done::only(ONLY_OTHER));
        }
        let details = EventDetails {
            class: chat.class,
            kind: arguments.kind,
            title: arguments.title,
            last: (arguments.last)
                .filter(|last| !last.is_empty())
                .unwrap_or_else(|| arguments.first.clone()),
            first: arguments.first,
            begins: arguments.begins,
            ends: arguments.ends,
            note: arguments.note.unwrap_or_default(),
        };
        let details = match details.checked() {
            Ok(details) => details,
            Err(wrong) => return Ok(Done::only(format!("Nothing was changed. {wrong}"))),
        };
        let said = &arguments.teacher_words;
        self.change_event(chat, call, said, arguments.changes, Some(details))
            .await
    }

    pub(super) async fn delete_date(
        &self,
        chat: &Chat,
        call: &str,
        arguments: DeleteDate,
    ) -> Result<Done, Pause> {
        let said = &arguments.teacher_words;
        self.change_event(chat, call, said, Some(arguments.date), None)
            .await
    }

    async fn change_event(
        &self,
        chat: &Chat,
        call: &str,
        teacher_words: &str,
        replaces: Option<u32>,
        details: Option<EventDetails>,
    ) -> Result<Done, Pause> {
        let Some(class) = chat.class else {
            return Ok(Done::only(NO_CLASS));
        };
        if !has_said(&chat.messages, &[], teacher_words) {
            return Ok(Done::only(NOT_SAID));
        }
        let changed = async {
            self.enter_calendar().await?;
            let by = AgentCall {
                chat: &chat.key.to_string(),
                call,
                class,
            };
            self.calendar.change(&by, replaces, details)
        };
        let Some(changed) = unless_broken(changed.await)? else {
            return Ok(Done::only(format!("Nothing was changed. {UNREADABLE}")));
        };
        Ok(match changed {
            Ok(change) => {
                let text = match &change.after {
                    Some(after) => format!("Done. It is in the calendar now:\n{}", describe(after)),
                    None => "Done. This date is not in the calendar any more.".into(),
                };
                Done {
                    item: Some(Item::EventChange {
                        change: change.id,
                        before: change.before.map(Box::new),
                        after: change.after.map(Box::new),
                    }),
                    ..Done::only(text)
                }
            }
            Err(NotChanged::Known(known)) => Done::only(format!(
                "Nothing was changed, because it is in the calendar like this already:\n{}",
                describe(&known)
            )),
            Err(NotChanged::Gone(now)) => Done::only(format!(
                "{GONE} These are its dates now:\n{}",
                list(now.iter().take(MAX_LISTED).map(describe))
            )),
        })
    }

    /// What every request says: the next dates and lessons of the class of this chat, what the teacher has to do for it, what the chat prepares, the lesson before
    /// that, how the last lessons went, where the class is in the plan of its school year, and the next holidays. Nothing about other classes.
    /// An area has only dates and to-dos, and a chat without a class only the to-dos that belong to neither.
    pub(super) async fn next_events(&self, chat: &Chat) -> Result<String, Problem> {
        let class = chat.class;
        let read = async {
            self.enter_calendar().await?;
            Ok((self.calendar.today()?, self.overview_for(class)?))
        };
        let Some((today, all)) = unless_broken(read.await)? else {
            return Ok(UNREADABLE.into());
        };
        let (day, today) = (today, today.to_string());
        let mut text = String::new();
        if class.is_some() {
            let coming = |event: &&CalendarEvent| event.details.last >= today;
            let events: Vec<_> = all.events.iter().filter(coming).collect();
            text += "The next dates of this class:\n";
            text += &list(events.iter().take(NEXT_DATES).copied().map(describe));
            if events.len() > NEXT_DATES {
                text += "`read_calendar` shows the later ones.\n";
            }
            text += "\n";
        }
        let Some(todos) = unless_broken(self.describe_next_todos(chat))? else {
            return Ok(UNREADABLE.into());
        };
        text += &todos;
        text += "\n";
        if let Some(class) = chat.teaching_class() {
            // Every exam that is known, however far away it is.
            let read = self.lessons_for(class, &all, day, day);
            let Some(lessons) = unless_broken(read)? else {
                return Ok(UNREADABLE.into());
            };
            text += &lessons.describe_next();
            let read = self.describe_prepared(class, chat).await;
            let Some(prepared) = unless_broken(read)? else {
                return Ok(UNREADABLE.into());
            };
            text += &prepared;
            let Some(year) = unless_broken(self.describe_year(class))? else {
                return Ok(UNREADABLE.into());
            };
            text += "\n";
            text += &year;
            text += "\n";
        }
        text += "The next holidays and days off:\n";
        match &all.holidays {
            None => text += self.why_no_holidays(),
            Some(holidays) => {
                let days = &holidays.days;
                let coming = days.iter().filter(|day| day.last >= today);
                // Christmas is in the holidays anyway.
                let is_inside = |day: &Holiday| {
                    let around = |other: &Holiday| {
                        other.is_school
                            && other.only.is_none()
                            && other.first <= day.first
                            && other.last >= day.last
                    };
                    !day.is_school && days.iter().any(around)
                };
                let coming = coming.filter(|day| !is_inside(day));
                text += &list(coming.take(NEXT_HOLIDAYS).map(describe_holiday));
            }
        }
        Ok(text)
    }

    fn why_no_holidays(&self) -> &'static str {
        match self.settings().state {
            None => NO_STATE,
            Some(_) => NOT_LOADED,
        }
    }

    /// The dates of this class and the holidays. Nothing of another class, and no dates without one.
    pub(super) fn overview_for(&self, class: Option<u32>) -> Result<Overview, Problem> {
        let mut all = self.calendar.overview(self.settings().state)?;
        all.events
            .retain(|event| class.is_some() && event.details.class == class);
        Ok(all)
    }

    /// Every way to the calendar begins here. Afterwards it is open.
    pub(super) async fn enter_calendar(&self) -> Result<Vec<Class>, Problem> {
        let classes = self.files.with(|files| files.classes()).await?;
        self.calendar.open(&classes)?;
        Ok(classes)
    }

    /// Stores a date of the teacher, in place of another one or as a new one.
    pub async fn write_event(
        &self,
        replaces: Option<u32>,
        details: EventDetails,
    ) -> Result<(), Problem> {
        let classes = self.enter_calendar().await?;
        if let Some(id) = details.class {
            let class = classes.iter().find(|class| class.id == id);
            let class = class.ok_or(Problem::Unknown)?;
            if class.kind == ClassKind::Area && details.kind != EventKind::Other {
                return Err(Problem::EventInvalid);
            }
        }
        self.calendar.write(replaces, details)
    }

    pub async fn delete_event(&self, id: u32) -> Result<(), Problem> {
        self.enter_calendar().await?;
        self.calendar.delete(id)
    }

    /// Loads the holidays of this state, unless they are there and new enough.
    pub async fn renew_holidays(&self, state: FederalState) -> Result<(), HolidaysProblem> {
        self.enter_calendar().await?;
        self.calendar.renew_holidays(state).await
    }

    /// Whether this change of the agent can still be taken back.
    pub async fn can_undo_event(&self, change: u32) -> Result<bool, Problem> {
        self.enter_calendar().await?;
        self.calendar.can_undo(change)
    }

    /// Takes back this change of the agent. Returns false if the calendar is not as the agent left it any more.
    pub async fn undo_event(&self, change: u32) -> Result<bool, Problem> {
        self.enter_calendar().await?;
        self.calendar.undo(change)
    }
}

/// Nothing if only the calendar is broken, which is no reason to stop the work.
pub(super) fn unless_broken<T>(done: Result<T, Problem>) -> Result<Option<T>, Problem> {
    match done {
        Ok(done) => Ok(Some(done)),
        Err(Problem::CalendarUnavailable) => Ok(None),
        Err(problem) => Err(problem),
    }
}

pub(super) fn list(lines: impl Iterator<Item = String>) -> String {
    let lines: String = lines.map(|line| format!("{line}\n")).collect();
    match lines.is_empty() {
        true => "(none)\n".into(),
        false => lines,
    }
}

/// A date as the model reads it, without its note.
fn describe(event: &CalendarEvent) -> String {
    let details = &event.details;
    let kind = match details.kind {
        EventKind::Exam => "exam",
        EventKind::Other => "other date",
        EventKind::NoLessons => "no lessons",
    };
    let when = when(
        &details.first,
        &details.last,
        &details.begins,
        &details.ends,
    );
    format!("[{}] {when}: {kind} \"{}\"", event.id, details.title)
}

/// The days and times of a date or a lesson as the model reads them.
pub(super) fn when(
    first: &str,
    last: &str,
    begins: &Option<String>,
    ends: &Option<String>,
) -> String {
    let time = |time: &Option<String>| match time {
        Some(time) => format!(", {time}"),
        None => String::new(),
    };
    let begin = format!("{}{}", with_weekday(first), time(begins));
    match (first == last, ends) {
        (true, None) => begin,
        (true, Some(ends)) => format!("{begin} to {ends}"),
        (false, ends) => format!("{begin} to {}{}", with_weekday(last), time(ends)),
    }
}

fn describe_holiday(day: &Holiday) -> String {
    let only = match &day.only {
        Some(only) => format!(" (only for: {only})"),
        None => String::new(),
    };
    let when = match day.first == day.last {
        true => with_weekday(&day.first),
        false => format!(
            "{} to {}",
            with_weekday(&day.first),
            with_weekday(&day.last)
        ),
    };
    format!("{when}: {}{only}", day.name)
}

/// Models are bad at finding the weekday of a day themselves.
pub fn with_weekday(day: &str) -> String {
    match Day::parse(day) {
        Some(parsed) => format!("{}, {day}", parsed.weekday()),
        None => day.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(days: (&str, &str), begins: Option<&str>, ends: Option<&str>) -> CalendarEvent {
        CalendarEvent {
            id: 3,
            details: EventDetails {
                class: Some(1),
                kind: EventKind::Exam,
                title: "Globus".into(),
                first: days.0.into(),
                last: days.1.into(),
                begins: begins.map(str::to_owned),
                ends: ends.map(str::to_owned),
                note: "Kapitel 1.7".into(),
            },
        }
    }

    #[test]
    fn a_date_has_its_weekday_and_its_times() {
        let one = ("2027-01-18", "2027-01-18");
        let several = ("2026-12-31", "2027-01-02");
        for (days, begins, ends, expected) in [
            (one, None, None, "Monday, 2027-01-18"),
            (one, Some("08:00"), None, "Monday, 2027-01-18, 08:00"),
            (
                one,
                Some("08:00"),
                Some("08:45"),
                "Monday, 2027-01-18, 08:00 to 08:45",
            ),
            (
                several,
                None,
                None,
                "Thursday, 2026-12-31 to Saturday, 2027-01-02",
            ),
            (
                several,
                Some("08:00"),
                Some("16:00"),
                "Thursday, 2026-12-31, 08:00 to Saturday, 2027-01-02, 16:00",
            ),
        ] {
            let text = describe(&event(days, begins, ends));
            assert_eq!(text, format!("[3] {expected}: exam \"Globus\""));
        }
    }
}
