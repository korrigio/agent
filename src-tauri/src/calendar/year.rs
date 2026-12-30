//! "Mein Schuljahr": the plan of a class for a whole school year. It has teaching sequences in their order, each with a number of
//! lessons.
//!
//! Only numbers of lessons are stored, and the moments at which the teacher said that something is finished. When a sequence
//! takes place is calculated each time from the lessons of the year, so holidays, cancelled lessons and exams change the result
//! at once and never the plan.
//!
//! A plan gets a new number with every change, like a date. Whoever names an old one has not seen the change and is refused.

use std::ops::Range;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;
use time::Weekday;

use super::changes::{self, Change, Recorded};
use super::prepared::{Now, Part};
use super::timetable::{self, Free, Lesson, LessonState};
use super::{
    AgentCall, Calendar, CalendarEvent, Day, EventKind, FederalState, Holiday, Holidays, MAX_TITLE,
};
use super::{events_of, time};
use crate::files::Problem;
use crate::one_line;

/// The window knows these limits too, see `src/SequenceForm.tsx` and `src/YearPage.tsx`.
const MAX_SEQUENCES: usize = 40;
const MAX_LESSONS: u16 = 200;
/// Characters.
const MAX_SECTION: usize = 200;
const MAX_NOTE: usize = 300;
/// Lessons in two weeks.
const MAX_RATE: u8 = 40;
/// School days in two weeks. Each of them brings a part of the lessons of these weeks.
const SCHOOL_DAYS: u32 = 10;
/// Days after 31 July on which holidays can begin that are the ones in summer.
const LATE_SUMMER: i64 = 14;

/// What a store of format 5 does not have.
pub(super) const TABLES: &str = "
BEGIN;
-- \"year\" is the first day of the school year. Lessons count from \"begins\", which is a day or a day with a time. \"rate\" is how many
-- lessons the class has in two weeks, if the teacher has said it.
CREATE TABLE plans (
    id INTEGER PRIMARY KEY AUTOINCREMENT, class INTEGER NOT NULL, year TEXT NOT NULL, begins TEXT NOT NULL, rate INTEGER,
    UNIQUE (class, year)
);
-- \"ended\" is when the teacher said that it is finished, and \"taken\" how many lessons it took, if the app knows it.
CREATE TABLE sequences (
    plan INTEGER NOT NULL, position INTEGER NOT NULL, title TEXT NOT NULL, lessons INTEGER NOT NULL, section TEXT NOT NULL,
    note TEXT NOT NULL, ended TEXT, taken INTEGER, PRIMARY KEY (plan, position)
);
-- The calls with which the agent has stored a plan. Since format 8 `plan_changes` has them, see `changes.rs`.
CREATE TABLE plan_calls (chat TEXT NOT NULL, call TEXT NOT NULL, PRIMARY KEY (chat, call));
PRAGMA user_version = 6;
COMMIT;
";

/// What the teacher or the agent says about a teaching sequence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceDetails {
    pub title: String,
    pub lessons: u16,
    /// Where it is in the curriculum. Can be empty, like the note.
    pub section: String,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SequenceState {
    /// The teacher has said so.
    Finished,
    /// Its lessons are over, and the teacher has said nothing.
    Past,
    Current,
    Coming,
}

/// A sequence with what the app has calculated about it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlannedSequence {
    /// With the number of lessons that it really took, if it is finished.
    pub details: SequenceDetails,
    pub state: SequenceState,
    /// So many of its lessons are over.
    pub had: u16,
    /// The days of its first and its last lesson, as far as there are lessons for it.
    pub first: Option<String>,
    pub last: Option<String>,
    /// For so many of its lessons the school year has no room.
    pub missing: u16,
    /// The timetable does not know all of these lessons.
    pub is_estimate: bool,
}

/// Whether everything fits.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    /// Lessons that still come in this school year, without those in which an exam is written.
    pub coming: u16,
    /// Lessons that the sequences still need.
    pub needed: u16,
    /// Some of those that come are not in the timetable, or the holidays are not known.
    pub is_estimate: bool,
}

/// The school year of a class with its plan, as the app sees it now.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct YearPlan {
    /// The first day of the school year, by which it is named.
    pub year: String,
    /// Nothing as long as there is no plan.
    pub number: Option<u32>,
    pub sequences: Vec<PlannedSequence>,
    /// Nothing if the app does not know how many lessons the class has in a week.
    pub balance: Option<Balance>,
    /// Lessons in two weeks: what the teacher has said, and what the app calculates with.
    pub rate: Option<u8>,
    pub usual: Option<u8>,
    /// What the timetable itself says about it, whatever the teacher has said.
    pub counted: Option<u8>,
    /// The timetable does not know all weeks with school that still come. There the app calculates with `usual`.
    pub has_gap: bool,
    /// The last day that the timetable knows, if it ends before the school year.
    pub known_until: Option<String>,
    /// The first and the last school day.
    pub first: String,
    pub last: String,
    /// The holidays in summer come after the last one.
    pub until_summer: bool,
    pub knows_holidays: bool,
    /// Those of all schools in this school year.
    pub holidays: Vec<Holiday>,
    pub exams: Vec<CalendarEvent>,
    /// The days of the lessons that still come.
    #[serde(skip)]
    pub coming: Vec<String>,
}

/// A school year with the plans of all classes, as the calendar shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WholeYear {
    /// The first day of the school year, by which it is named, and the last one.
    pub year: String,
    pub last: String,
    /// Those of all schools in this school year, as far as they are known.
    pub holidays: Vec<Holiday>,
    /// They are known for all of it.
    pub knows_holidays: bool,
    /// Only the classes that have teaching sequences.
    pub plans: Vec<PlanOfClass>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanOfClass {
    pub class: u32,
    pub sequences: Vec<PlannedSequence>,
}

/// To which sequence a lesson belongs that still comes.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LessonOfSequence {
    pub title: String,
    /// Which of its lessons it is, counted from 1. A double lesson has two.
    pub first: u16,
    pub last: u16,
    /// So many lessons the sequence has.
    pub lessons: u16,
}

/// What the teacher changes by hand. Positions count from 0.
#[derive(Clone, Debug, PartialEq, Deserialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum YearChange {
    /// At the end.
    Add {
        details: SequenceDetails,
    },
    Edit {
        position: u32,
        details: SequenceDetails,
    },
    /// To another place among those that are not finished.
    Move {
        position: u32,
        to: u32,
    },
    Remove {
        position: u32,
    },
    /// This one and those before it are over. The next lesson begins the next one.
    Finish {
        position: u32,
    },
    /// Takes back that the last finished one is finished.
    Reopen,
    /// One that has begun still needs so many lessons from now on.
    StillNeeds {
        position: u32,
        lessons: u16,
    },
    /// How many lessons the class has in two weeks, or that the app shall find it out.
    Rate {
        rate: Option<u8>,
    },
    /// Takes the sequences of another class, without what is only true there.
    TakeOver {
        class: u32,
    },
    /// Deletes the plan.
    Discard,
}

/// What the agent wants for everything that is not finished yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewYear {
    pub sequences: Vec<NewSequence>,
    pub rate: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewSequence {
    pub details: SequenceDetails,
    /// The class has already done it. Only the first ones can be over.
    pub is_over: bool,
}

/// A plan as it is stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Plan {
    /// Nothing until it is stored.
    number: Option<u32>,
    begins: String,
    rate: Option<u8>,
    sequences: Vec<Sequence>,
}

/// A plan as it was before a change of the agent or after it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordedPlan {
    pub class: u32,
    /// The first day of its school year.
    pub year: String,
    plan: Plan,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Sequence {
    details: SequenceDetails,
    ended: Option<String>,
    taken: Option<u16>,
}

/// A lesson that counts for the plan.
#[derive(Clone, Debug, PartialEq)]
struct Slot {
    /// Nothing if the timetable does not know it.
    part: Option<Part>,
    day: String,
    /// An estimated one has no time and lasts the whole day.
    begins: String,
    ends: String,
}

/// The lessons of a class in one school year, in their order.
struct Lessons {
    year: (Day, Day),
    slots: Vec<Slot>,
    usual: Option<u8>,
    counted: Option<u8>,
    known_until: Option<String>,
    /// The timetable does not know all weeks that still come.
    has_gap: bool,
    free: Free,
    exams: Vec<CalendarEvent>,
}

/// Where the class is in its plan.
struct Following {
    /// So many sequences at the beginning are finished.
    done: usize,
    /// The first lesson that counts for the others.
    start: usize,
    /// So many lessons since then are over, and so many have begun.
    over: usize,
    begun: usize,
}

impl Change<RecordedPlan> {
    /// What this change was about: a plan always stands after it.
    pub fn outcome(&self) -> &RecordedPlan {
        &self.after[0]
    }

    /// What was not finished before the change, and what the agent has put in its place.
    pub fn unfinished(&self) -> (Vec<SequenceDetails>, Vec<NewSequence>) {
        let before = self.before.first().map(|before| &before.plan);
        let done = before.map_or(0, Plan::done);
        let before = before.iter().flat_map(|plan| &plan.sequences[done..]);
        let after = &self.outcome().plan;
        let over = after.done();
        let new = after.sequences.iter().enumerate().skip(done);
        let new = new.map(|(place, one)| NewSequence {
            details: one.details.clone(),
            is_over: place < over,
        });
        (
            before.map(|one| one.details.clone()).collect(),
            new.collect(),
        )
    }

    /// How many lessons in two weeks the plan counts with since this change, if that is new.
    pub fn new_rate(&self) -> Option<u8> {
        let before = self.before.first().and_then(|before| before.plan.rate);
        self.outcome()
            .plan
            .rate
            .filter(|rate| Some(*rate) != before)
    }
}

impl SequenceDetails {
    /// The same without needless spaces, or what is wrong with it as the model reads it.
    pub fn checked(self) -> Result<Self, String> {
        let text = |name: &str, text: &str, limit: usize| {
            let text = one_line(text);
            match text.chars().count() {
                length if length > limit => Err(format!(
                    "A {name} has at most {limit} characters, this one has {length}."
                )),
                _ => Ok(text),
            }
        };
        let title = text("title", &self.title, MAX_TITLE)?;
        if title.is_empty() {
            return Err("Every sequence needs a title.".into());
        }
        if !(1..=MAX_LESSONS).contains(&self.lessons) {
            return Err(format!("\"{title}\" needs 1 to {MAX_LESSONS} lessons."));
        }
        Ok(Self {
            section: text("section", &self.section, MAX_SECTION)?,
            note: text("note", &self.note, MAX_NOTE)?,
            title,
            ..self
        })
    }
}

impl NewYear {
    /// The same without needless spaces, or what is wrong with it as the model reads it.
    pub fn checked(self) -> Result<Self, String> {
        if self.sequences.is_empty() || self.sequences.len() > MAX_SEQUENCES {
            return Err(format!("A plan has 1 to {MAX_SEQUENCES} sequences."));
        }
        if !is_rate(self.rate) {
            return Err(format!(
                "A class has half a lesson to {} lessons in a week.",
                MAX_RATE / 2
            ));
        }
        let check = |one: NewSequence| {
            Ok(NewSequence {
                details: one.details.checked()?,
                ..one
            })
        };
        let sequences = self.sequences.into_iter().map(check);
        let sequences: Vec<NewSequence> = sequences.collect::<Result<_, String>>()?;
        if !sequences.is_sorted_by_key(|one| !one.is_over) {
            return Err("Only the first sequences can be over already.".into());
        }
        Ok(Self { sequences, ..self })
    }
}

fn is_rate(rate: Option<u8>) -> bool {
    rate.is_none_or(|rate| (1..=MAX_RATE).contains(&rate))
}

impl Sequence {
    fn new(details: SequenceDetails) -> Self {
        Self {
            details,
            ended: None,
            taken: None,
        }
    }

    fn length(&self) -> usize {
        self.taken.unwrap_or(self.details.lessons).into()
    }
}

impl Slot {
    /// Whether it begins after this moment, which is a day or a day with a time.
    fn is_after(&self, moment: &str) -> bool {
        format!("{} {}", self.day, self.begins).as_str() > moment
    }

    fn is_over(&self, now: &Now) -> bool {
        (&self.day, &self.ends) <= (&now.day.to_string(), &now.clock)
    }
}

fn moment(now: &Now) -> String {
    format!("{} {}", now.day, now.clock)
}

/// The lessons that the timetable does not know, on these days: the usual number, spread evenly over the school days.
fn estimated(
    rate: u8,
    (first, last): (Day, Day),
    free: &Free,
    class: u32,
) -> impl Iterator<Item = Slot> {
    let mut parts = 0;
    let days = (0..=first.days_until(last)).map(move |days| first.plus(days));
    let days = days.filter(move |day| is_school_day(free, day, class));
    days.flat_map(move |day| {
        parts += u32::from(rate);
        let complete = parts / SCHOOL_DAYS;
        parts %= SCHOOL_DAYS;
        (0..complete).map(move |_| Slot {
            part: None,
            day: day.to_string(),
            begins: String::new(),
            ends: "24:00".into(),
        })
    })
}

impl Lessons {
    fn read(
        store: &Connection,
        class: u32,
        year: (Day, Day),
        state: Option<FederalState>,
        rate: Option<u8>,
        today: Day,
    ) -> Result<Self, Problem> {
        let (first, last) = year;
        let all = timetable::of_class(store, class, state, first, last)?;
        let free = Free::read(store, state)?;
        let mut exams = events_of(store, class)?;
        let (from, to) = (first.to_string(), last.to_string());
        exams.retain(|event| {
            let details = &event.details;
            details.kind == EventKind::Exam && details.last >= from && details.first <= to
        });
        let days = [&all.known_from, &all.known_until].map(|day| Day::parse(day.as_ref()?));
        let known = match days {
            // Before it is rounded: the first week of another school year can begin in this one.
            [Some(from), Some(until)] if from <= last && until >= first => {
                // A timetable is given for whole weeks, also when the class has no lesson at their ends.
                Some((from.monday().max(first), until.monday().plus(6).min(last)))
            }
            _ => None,
        };
        let counted = known.and_then(|known| usual_rate(&all.lessons, known, &free, class));
        let usual = rate.or(counted);

        let held = all.lessons.into_iter().filter(|lesson| {
            let is_known = known.is_some_and(|(from, until)| {
                lesson.day >= from.to_string() && lesson.day <= until.to_string()
            });
            let is_exam = exams.iter().any(|exam| {
                let details = &exam.details;
                details.overlaps(class, &lesson.day, &lesson.begins, &lesson.ends)
            });
            is_known && !is_exam && lesson.state != LessonState::Cancelled
        });
        let mut slots: Vec<Slot> = held
            .map(|lesson| Slot {
                part: Some(Part::from(&lesson.origin)),
                day: lesson.day,
                begins: lesson.begins,
                ends: lesson.ends,
            })
            .collect();
        let mut gaps = match known {
            Some((from, until)) => vec![(first, from.plus(-1)), (until.plus(1), last)],
            None => vec![year],
        };
        gaps.retain(|(begin, end)| begin <= end);
        // The weeks before a timetable are often only the holidays in summer, and then nothing is missing.
        let has_gap = gaps.iter().any(|(begin, end)| {
            let begin = (*begin).max(today);
            (0..=begin.days_until(*end)).any(|days| is_school_day(&free, &begin.plus(days), class))
        });
        for (begin, end) in gaps {
            let Some(rate) = usual else { continue };
            let mut more: Vec<Slot> = estimated(rate, (begin, end), &free, class).collect();
            for exam in &exams {
                let day = &exam.details.first;
                if *day < begin.to_string() || *day > end.to_string() || more.is_empty() {
                    continue;
                }
                let next = more.iter().position(|slot| slot.day >= *day);
                more.remove(next.unwrap_or(more.len() - 1));
            }
            slots.extend(more);
        }
        slots.sort_by(|one, other| (&one.day, &one.begins).cmp(&(&other.day, &other.begins)));
        Ok(Self {
            year,
            slots,
            usual,
            counted,
            known_until: known
                .filter(|(_, until)| *until < last)
                .map(|(_, until)| until.to_string()),
            has_gap,
            free,
            exams,
        })
    }

    /// The first and the last day of the school year on which there is school.
    fn school_days(&self, class: u32) -> (Day, Day) {
        let (first, last) = self.year;
        let is_school = |day: &Day| is_school_day(&self.free, day, class);
        let days = 0..=first.days_until(last);
        let begin = days.clone().map(|days| first.plus(days)).find(is_school);
        let end = days.map(|days| last.plus(-days)).find(is_school);
        (begin.unwrap_or(first), end.unwrap_or(last))
    }
}

fn is_school_day(free: &Free, day: &Day, class: u32) -> bool {
    let is_weekend = matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday);
    !is_weekend && !free.is_free_day(&day.to_string(), class)
}

/// How many lessons a class has in two weeks, on the average of the weeks that the timetable knows. Weeks with a free day say
/// nothing about it. Without the holidays, those without any lesson are taken for free ones.
fn usual_rate(
    lessons: &[Lesson],
    (from, until): (Day, Day),
    free: &Free,
    class: u32,
) -> Option<u8> {
    let (mut weeks, mut count) = (0, 0);
    let mut monday = from.monday();
    while monday.plus(4) <= until {
        let days: [String; 7] = std::array::from_fn(|day| monday.plus(day as i64).to_string());
        let here = lessons.iter().filter(|lesson| days.contains(&lesson.day));
        let here = here.count();
        let is_whole = monday >= from && !days[..5].iter().any(|day| free.is_free_day(day, class));
        if is_whole && (here > 0 || free.holidays.is_some()) {
            weeks += 1;
            count += here;
        }
        monday = monday.plus(7);
    }
    let rate = (2 * count + weeks / 2).checked_div(weeks)?;
    let rate = u8::try_from(rate).unwrap_or(MAX_RATE).min(MAX_RATE);
    (rate > 0).then_some(rate)
}

/// The count, or the largest number that there is room for.
fn saturated(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

impl Plan {
    /// Whether the app would have stored it like this.
    fn is_right(&self) -> bool {
        let is_moment = |text: &str| {
            let (day, clock) = text.split_once(' ').unwrap_or((text, "00:00"));
            Day::parse(day).is_some()
                && time(Some(clock.into())).is_ok_and(|it| it.as_deref() == Some(clock))
        };
        let is_right = |one: &Sequence| {
            one.details.clone().checked().as_ref() == Ok(&one.details)
                && one.ended.as_deref().is_none_or(is_moment)
                && one
                    .taken
                    .is_none_or(|taken| (1..=MAX_LESSONS).contains(&taken))
        };
        is_moment(&self.begins)
            && is_rate(self.rate)
            && self.sequences.len() <= MAX_SEQUENCES
            && self.sequences.iter().all(is_right)
    }

    /// Lessons count from now on, or from the first day of a school year that has not begun.
    fn new((first, _): (Day, Day), now: &Now) -> Self {
        Self {
            number: None,
            begins: match now.day < first {
                true => first.to_string(),
                false => moment(now),
            },
            rate: None,
            sequences: Vec::new(),
        }
    }

    /// So many sequences at the beginning are finished: those up to the last one of which the teacher has said it.
    fn done(&self) -> usize {
        let last = self.sequences.iter().rposition(|one| one.ended.is_some());
        last.map_or(0, |last| last + 1)
    }

    fn follow(&self, slots: &[Slot], now: &Now) -> Following {
        let done = self.done();
        let last = done
            .checked_sub(1)
            .and_then(|last| self.sequences.get(last));
        let since = last
            .and_then(|last| last.ended.as_ref())
            .unwrap_or(&self.begins);
        let start = slots.partition_point(|slot| !slot.is_after(since));
        let open = &slots[start..];
        let now_text = moment(now);
        Following {
            done,
            start,
            over: open.iter().filter(|slot| slot.is_over(now)).count(),
            begun: open.iter().filter(|slot| !slot.is_after(&now_text)).count(),
        }
    }

    /// The lessons that the sequences between these two places need.
    fn lengths(&self, places: Range<usize>) -> usize {
        self.sequences[places].iter().map(Sequence::length).sum()
    }

    fn finish(&mut self, position: usize, lessons: &Lessons, now: &Now) -> Result<(), Problem> {
        let at = self.follow(&lessons.slots, now);
        if position < at.done || position >= self.sequences.len() {
            return Err(Problem::PlanInvalid);
        }
        let taken = at.begun.saturating_sub(self.lengths(at.done..position));
        let one = &mut self.sequences[position];
        // Nothing was counted if the app did not know its lessons, or if it was over before there was a plan.
        one.taken = (taken > 0).then(|| saturated(taken).min(MAX_LESSONS));
        one.ended = Some(moment(now));
        Ok(())
    }

    fn still_needs(
        &mut self,
        position: usize,
        needed: u16,
        lessons: &Lessons,
        now: &Now,
    ) -> Result<(), Problem> {
        let at = self.follow(&lessons.slots, now);
        if position < at.done || position >= self.sequences.len() {
            return Err(Problem::PlanInvalid);
        }
        let before = self.lengths(at.done..position);
        if now.day < lessons.year.0 || before > at.over || needed == 0 {
            return Err(Problem::PlanInvalid);
        }
        let all = saturated(at.over - before).saturating_add(needed);
        if all > MAX_LESSONS {
            return Err(Problem::PlanInvalid);
        }
        self.sequences[position].details.lessons = all;
        Ok(())
    }

    /// Takes a sequence out. When its end was the last thing that the teacher said, it still counts for what comes after it.
    fn remove(&mut self, position: usize) {
        let gone = self.sequences.remove(position);
        if gone.ended.is_none() || self.done() > position {
            return;
        }
        match position.checked_sub(1) {
            Some(before) => self.sequences[before].ended = gone.ended,
            None => self.begins = gone.ended.unwrap_or_default(),
        }
    }

    /// The same plan with everything that is not finished as the agent wants it.
    fn renewed(&self, new: &NewYear, lessons: &Lessons, now: &Now) -> Result<Self, Problem> {
        let mut plan = self.clone();
        plan.rate = new.rate.or(plan.rate);
        let done = plan.done();
        plan.sequences.truncate(done);
        let sequences = new.sequences.iter().map(|one| one.details.clone());
        plan.sequences.extend(sequences.map(Sequence::new));
        if plan.sequences.len() > MAX_SEQUENCES {
            return Err(Problem::PlanInvalid);
        }
        let over = new.sequences.iter().filter(|one| one.is_over).count();
        if over > 0 {
            plan.finish(done + over - 1, lessons, now)?;
        }
        Ok(plan)
    }

    /// The lessons of each sequence, as places among all lessons of the year. They can go beyond the last one.
    fn places(&self, at: &Following) -> Vec<Range<usize>> {
        let mut places = Vec::new();
        // Before the moment that counts, the app only knows how many lessons each one took.
        let mut end = at.start;
        for one in self.sequences[..at.done].iter().rev() {
            let begin = end.saturating_sub(one.length());
            places.push(begin..end);
            end = begin;
        }
        places.reverse();
        let mut begin = at.start;
        for one in &self.sequences[at.done..] {
            places.push(begin..begin + one.length());
            begin += one.length();
        }
        places
    }

    fn show(&self, class: u32, lessons: &Lessons, now: &Now) -> YearPlan {
        let Lessons { year, slots, .. } = lessons;
        let at = self.follow(slots, now);
        let mut has_current = now.day < year.0;
        let sequences = self.sequences.iter().zip(self.places(&at)).enumerate();
        let sequences = sequences.map(|(position, (one, place))| {
            let there = &slots[place.start.min(slots.len())..place.end.min(slots.len())];
            let had = (at.start + at.over).saturating_sub(place.start);
            let had = had.min(place.len());
            let state = match position < at.done {
                true => SequenceState::Finished,
                false if had == place.len() => SequenceState::Past,
                false if !has_current => SequenceState::Current,
                false => SequenceState::Coming,
            };
            has_current |= state == SequenceState::Current;
            PlannedSequence {
                details: SequenceDetails {
                    lessons: saturated(one.length()),
                    ..one.details.clone()
                },
                state,
                had: match state {
                    SequenceState::Finished => saturated(one.length()),
                    _ => saturated(had),
                },
                first: there.first().map(|slot| slot.day.clone()),
                last: there.last().map(|slot| slot.day.clone()),
                missing: match state {
                    SequenceState::Finished => 0,
                    _ => saturated(place.len() - there.len()),
                },
                is_estimate: there.iter().any(|slot| slot.part.is_none()),
            }
        });
        let sequences = sequences.collect();
        let open = self.lengths(at.done..self.sequences.len());
        let coming = &slots[at.start + at.over..];
        let holidays = lessons.free.holidays.as_ref();
        let can_count = !lessons.has_gap || lessons.usual.is_some();
        let (first, last) = lessons.school_days(class);
        let (from, to) = (year.0.to_string(), year.1.to_string());
        let late = year.1.plus(LATE_SUMMER).to_string();
        YearPlan {
            year: from.clone(),
            number: self.number,
            sequences,
            balance: can_count.then(|| Balance {
                coming: saturated(coming.len()),
                needed: saturated(open.saturating_sub(at.over)),
                is_estimate: holidays.is_none() || coming.iter().any(|slot| slot.part.is_none()),
            }),
            rate: self.rate,
            usual: lessons.usual,
            has_gap: lessons.has_gap,
            known_until: lessons.known_until.clone(),
            counted: lessons.counted,
            first: first.to_string(),
            last: last.to_string(),
            until_summer: holidays.is_some_and(|known| known.is_summer(&late, &to)),
            knows_holidays: holidays.is_some(),
            holidays: holidays
                .map(|known| known.general_between(&from, &to))
                .unwrap_or_default(),
            exams: lessons.exams.clone(),
            coming: coming.iter().map(|slot| slot.day.clone()).collect(),
        }
    }

    fn change(
        &mut self,
        change: YearChange,
        lessons: &Lessons,
        now: &Now,
        of_class: impl FnOnce(u32) -> Result<Option<Self>, Problem>,
    ) -> Result<(), Problem> {
        let invalid = || Problem::PlanInvalid;
        let count = self.sequences.len();
        let place = |position: u32| {
            let place = usize::try_from(position).ok();
            place.filter(|place| *place < count).ok_or_else(invalid)
        };
        let checked = |details: SequenceDetails| details.checked().map_err(|_| invalid());
        match change {
            YearChange::Add { details } => {
                if count >= MAX_SEQUENCES {
                    return Err(invalid());
                }
                self.sequences.push(Sequence::new(checked(details)?));
            }
            YearChange::Edit { position, details } => {
                let one = &mut self.sequences[place(position)?];
                let details = checked(details)?;
                // The window shows how many a finished one took. Only another number replaces that.
                if usize::from(details.lessons) == one.length() {
                    let lessons = one.details.lessons;
                    one.details = SequenceDetails { lessons, ..details };
                } else {
                    (one.details, one.taken) = (details, None);
                }
            }
            YearChange::Move { position, to } => {
                let (from, to) = (place(position)?, place(to)?);
                if from.min(to) < self.done() {
                    return Err(invalid());
                }
                let one = self.sequences.remove(from);
                self.sequences.insert(to, one);
            }
            YearChange::Remove { position } => self.remove(place(position)?),
            YearChange::Finish { position } => self.finish(place(position)?, lessons, now)?,
            YearChange::Reopen => {
                let last = self.done().checked_sub(1).ok_or_else(invalid)?;
                let one = &mut self.sequences[last];
                (one.ended, one.taken) = (None, None);
            }
            YearChange::StillNeeds {
                position,
                lessons: needed,
            } => self.still_needs(place(position)?, needed, lessons, now)?,
            YearChange::Rate { rate } if is_rate(rate) => self.rate = rate,
            YearChange::TakeOver { class } => {
                let other = of_class(class)?.map(|plan| plan.sequences);
                let other = other.filter(|other| !other.is_empty() && count == 0);
                let other = other.ok_or_else(invalid)?.into_iter();
                self.sequences = other.map(|one| Sequence::new(one.details)).collect();
            }
            YearChange::Rate { .. } => return Err(invalid()),
            // `change_year` has done it already.
            YearChange::Discard => {}
        }
        Ok(())
    }
}

impl Calendar {
    /// The school year of a class that has this day, with its plan if there is one.
    pub fn year_plan(
        &self,
        class: u32,
        day: Day,
        state: Option<FederalState>,
        now: &Now,
    ) -> Result<YearPlan, Problem> {
        let year = day.school_year();
        self.with(|store| {
            let plan = read(store, class, year.0)?;
            let plan = plan.unwrap_or_else(|| Plan::new(year, now));
            let lessons = Lessons::read(store, class, year, state, plan.rate, now.day)?;
            Ok(plan.show(class, &lessons, now))
        })
    }

    /// The school year that has this day with the plans of all classes. Without a day it is the one that the teacher has before them now.
    pub fn whole_year(
        &self,
        day: Option<Day>,
        state: Option<FederalState>,
        now: &Now,
    ) -> Result<WholeYear, Problem> {
        self.with(|store| {
            let holidays = Free::read(store, state)?.holidays;
            let day = day.unwrap_or_else(|| before_us(now.day, holidays.as_ref()));
            let year = day.school_year();
            let (first, last) = (year.0.to_string(), year.1.to_string());
            let mut plans = Vec::new();
            for class in classes_with_plan(store, &first)? {
                let Some(plan) = read(store, class, year.0)? else {
                    continue;
                };
                let lessons = Lessons::read(store, class, year, state, plan.rate, now.day)?;
                let sequences = plan.show(class, &lessons, now).sequences;
                plans.push(PlanOfClass { class, sequences });
            }
            let known = holidays.as_ref();
            Ok(WholeYear {
                holidays: known
                    .map(|known| known.general_between(&first, &last))
                    .unwrap_or_default(),
                knows_holidays: known
                    .is_some_and(|known| known.first <= first && known.last >= last),
                year: first,
                last,
                plans,
            })
        })
    }

    /// The sequence of a class to which these lessons on this day belong, for lessons that still come.
    pub fn sequence_of(
        &self,
        class: u32,
        parts: &[Part],
        day: Day,
        state: Option<FederalState>,
        now: &Now,
    ) -> Result<Option<LessonOfSequence>, Problem> {
        let year = day.school_year();
        self.with(|store| {
            let Some(plan) = read(store, class, year.0)? else {
                return Ok(None);
            };
            let lessons = Lessons::read(store, class, year, state, plan.rate, now.day)?;
            let at = plan.follow(&lessons.slots, now);
            let is_meant = |slot: &Slot| slot.part.as_ref().is_some_and(|it| parts.contains(it));
            let slots = lessons.slots.iter().enumerate().skip(at.start);
            let meant = slots.filter(|(_, slot)| is_meant(slot));
            let meant: Vec<usize> = meant.map(|(place, _)| place).collect();
            let mut open = plan.sequences.iter().zip(plan.places(&at)).skip(at.done);
            let Some((one, place)) = meant
                .first()
                .and_then(|first| open.find(|(_, place)| place.contains(first)))
            else {
                return Ok(None);
            };
            let numbers = meant.iter().filter(|lesson| place.contains(lesson));
            let numbers: Vec<u16> = numbers.map(|it| saturated(it - place.start + 1)).collect();
            Ok(Some(LessonOfSequence {
                title: one.details.title.clone(),
                first: numbers[0],
                last: numbers[numbers.len() - 1],
                lessons: saturated(place.len()),
            }))
        })
    }

    /// The classes that have sequences in this school year, and the first days of all school years for which this class has a plan.
    pub fn planned_years(&self, class: u32, day: Day) -> Result<(Vec<u32>, Vec<String>), Problem> {
        let year = day.school_year().0.to_string();
        self.with(|store| {
            let classes = classes_with_plan(store, &year)?;
            let query = "SELECT year FROM plans WHERE class = ? ORDER BY year";
            let mut query = store.prepare_cached(query)?;
            let years = query.query_map([class], |row| row.get(0))?;
            Ok((classes, years.collect::<Result<_, _>>()?))
        })
    }

    /// Does what the teacher wants with the plan for the school year that has this day. `seen` is the number of the plan that they
    /// have seen. The first change makes a plan.
    pub fn change_year(
        &self,
        class: u32,
        day: Day,
        state: Option<FederalState>,
        now: &Now,
        seen: Option<u32>,
        wanted: YearChange,
    ) -> Result<(), Problem> {
        let year = day.school_year();
        self.with(|store| {
            let change = store.transaction()?;
            let known = read(&change, class, year.0)?;
            if known.as_ref().and_then(|plan| plan.number) != seen {
                return Err(Problem::PlanChanged);
            }
            if wanted == YearChange::Discard {
                remove(&change, class, year.0)?;
                return Ok(change.commit()?);
            }
            let mut plan = known.unwrap_or_else(|| Plan::new(year, now));
            let lessons = Lessons::read(&change, class, year, state, plan.rate, now.day)?;
            let of_class = |class| read(&change, class, year.0);
            plan.change(wanted, &lessons, now, of_class)?;
            write(&change, class, year.0, &plan, None)?;
            Ok(change.commit()?)
        })
    }

    /// What the plan would be like with this wish of the agent. Nothing is stored. The number stays that of the present plan.
    pub fn try_year(
        &self,
        class: u32,
        day: Day,
        state: Option<FederalState>,
        now: &Now,
        new: &NewYear,
    ) -> Result<YearPlan, Problem> {
        let year = day.school_year();
        self.with(|store| {
            let known = read(store, class, year.0)?;
            let (plan, lessons) = renew(store, class, year, state, now, known, new)?;
            Ok(plan.show(class, &lessons, now))
        })
    }

    /// What this call has done with a plan, if it was done already.
    pub fn planned_by(&self, by: &AgentCall) -> Result<Option<Change<RecordedPlan>>, Problem> {
        self.with(|store| changes::done(store, by))
    }

    /// Stores what the agent wants in the plan of this class, which had the number `seen`. Returns nothing if somebody has changed it
    /// since. The caller has asked `planned_by` before.
    pub fn store_year(
        &self,
        by: &AgentCall,
        (class, day): (u32, Day),
        state: Option<FederalState>,
        now: &Now,
        seen: Option<u32>,
        new: &NewYear,
    ) -> Result<Option<Change<RecordedPlan>>, Problem> {
        let year = day.school_year();
        self.with(|store| {
            let store = store.transaction()?;
            let known = read(&store, class, year.0)?;
            if known.as_ref().and_then(|plan| plan.number) != seen {
                return Ok(None);
            }
            let recorded = |plan: Plan| RecordedPlan {
                class,
                year: year.0.to_string(),
                plan,
            };
            let before = known.clone().map(recorded);
            let (mut plan, _) = renew(&store, class, year, state, now, known, new)?;
            plan.number = Some(write(&store, class, year.0, &plan, None)?);
            let before = before.into_iter().collect();
            let change = changes::note(&store, by, before, vec![recorded(plan)])?;
            store.commit()?;
            Ok(Some(change))
        })
    }

    /// Whether the plan is still as the agent left it with this change.
    pub fn can_undo_year(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| Ok(undoable(store, id)?.is_some()))
    }

    /// Brings back the plan from before this change of the agent, or none if there was none. Returns false if somebody has changed
    /// the plan since.
    pub fn undo_year(&self, id: u32) -> Result<bool, Problem> {
        self.with(|store| {
            let store = store.transaction()?;
            let Some((undone, first)) = undoable(&store, id)? else {
                return Ok(false);
            };
            let class = undone.outcome().class;
            match undone.before.first() {
                // With its old number, which still stands for the same content. So the change before this one can be taken back too.
                Some(RecordedPlan { plan, .. }) => {
                    write(&store, class, first, plan, plan.number)?;
                }
                None => remove(&store, class, first)?,
            }
            changes::remove::<RecordedPlan>(&store, id)?;
            store.commit()?;
            Ok(true)
        })
    }
}

/// A day of the school year that the teacher has before them. As soon as the holidays in summer have begun, that is the next one.
fn before_us(today: Day, holidays: Option<&Holidays>) -> Day {
    let (_, last) = today.school_year();
    let (now, end) = (today.to_string(), last.to_string());
    match holidays.is_some_and(|known| known.is_summer(&now, &end)) {
        true => last.plus(1),
        false => today,
    }
}

/// The classes that have sequences in the school year with this first day.
fn classes_with_plan(store: &Connection, year: &str) -> Result<Vec<u32>, Problem> {
    let query = "SELECT DISTINCT class FROM plans JOIN sequences ON plan = plans.id WHERE year = ? ORDER BY class";
    let mut query = store.prepare_cached(query)?;
    let classes = query.query_map([year], |row| row.get(0))?;
    Ok(classes.collect::<Result<_, _>>()?)
}

/// The change with the first day of its school year, if the plan still has the number that it got by it.
fn undoable(store: &Connection, id: u32) -> Result<Option<(Change<RecordedPlan>, Day)>, Problem> {
    let Some(change) = changes::find::<RecordedPlan>(store, id)? else {
        return Ok(None);
    };
    let RecordedPlan { class, year, plan } = change.outcome();
    let first = Day::parse(year).ok_or(Problem::CalendarUnavailable)?;
    let now = read(store, *class, first)?;
    let is_same = now.is_some_and(|now| now.number == plan.number);
    Ok(is_same.then_some((change, first)))
}

impl Recorded for RecordedPlan {
    const TABLE: &'static str = "plan_changes";

    fn is_right(Change { before, after, .. }: &Change<Self>) -> bool {
        let is_whole = |one: &Self| {
            one.plan.number.is_some()
                && school_year_from(&one.year).is_some()
                && one.plan.is_right()
        };
        let is_same = |one: &Self| (one.class, &one.year) == (after[0].class, &after[0].year);
        after.len() == 1
            && before.len() <= 1
            && before.iter().all(is_same)
            && before.iter().chain(after).all(is_whole)
    }
}

/// The plan after this wish of the agent, and the lessons with which it was calculated.
fn renew(
    store: &Connection,
    class: u32,
    year: (Day, Day),
    state: Option<FederalState>,
    now: &Now,
    known: Option<Plan>,
    new: &NewYear,
) -> Result<(Plan, Lessons), Problem> {
    let known = known.unwrap_or_else(|| Plan::new(year, now));
    let rate = new.rate.or(known.rate);
    let lessons = Lessons::read(store, class, year, state, rate, now.day)?;
    Ok((known.renewed(new, &lessons, now)?, lessons))
}

fn read(store: &Connection, class: u32, year: Day) -> Result<Option<Plan>, Problem> {
    let query = "SELECT id, begins, rate FROM plans WHERE class = ? AND year = ?";
    let plan = store.query_row(query, params![class, year.to_string()], |row| {
        Ok(Plan {
            number: row.get(0)?,
            begins: row.get(1)?,
            rate: row.get(2)?,
            sequences: Vec::new(),
        })
    });
    let Some(mut plan) = plan.optional()? else {
        return Ok(None);
    };
    let query = "SELECT title, lessons, section, note, ended, taken FROM sequences WHERE plan = ? ORDER BY position";
    let mut query = store.prepare_cached(query)?;
    let sequences = query.query_map([plan.number], |row| {
        Ok(Sequence {
            details: SequenceDetails {
                title: row.get(0)?,
                lessons: row.get(1)?,
                section: row.get(2)?,
                note: row.get(3)?,
            },
            ended: row.get(4)?,
            taken: row.get(5)?,
        })
    })?;
    plan.sequences = sequences.collect::<Result<_, _>>()?;
    Ok(Some(plan))
}

fn remove(store: &Connection, class: u32, year: Day) -> Result<(), Problem> {
    let values = params![class, year.to_string()];
    let query =
        "DELETE FROM sequences WHERE plan IN (SELECT id FROM plans WHERE class = ? AND year = ?)";
    store.execute(query, values)?;
    store.execute("DELETE FROM plans WHERE class = ? AND year = ?", values)?;
    Ok(())
}

/// Puts the plan in the place of the one that is there. Without a number it gets a new one, which is returned.
fn write(
    store: &Connection,
    class: u32,
    year: Day,
    plan: &Plan,
    number: Option<u32>,
) -> Result<u32, Problem> {
    remove(store, class, year)?;
    let query =
        "INSERT INTO plans (id, class, year, begins, rate) VALUES (?, ?, ?, ?, ?) RETURNING id";
    let values = params![number, class, year.to_string(), plan.begins, plan.rate];
    let number: u32 = store.query_row(query, values, |row| row.get(0))?;
    for (position, one) in plan.sequences.iter().enumerate() {
        let query =
            "INSERT INTO sequences (plan, position, title, lessons, section, note, ended, taken)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
        let SequenceDetails {
            title,
            lessons,
            section,
            note,
        } = &one.details;
        let position = saturated(position);
        let values = params![
            number, position, title, lessons, section, note, one.ended, one.taken
        ];
        store.execute(query, values)?;
    }
    Ok(number)
}

/// The day, if a school year begins on it.
fn school_year_from(year: &str) -> Option<Day> {
    Day::parse(year).filter(|day| day.school_year().0 == *day)
}

/// Refuses what the app itself would not have stored, because the store can come from a file.
pub(super) fn check(store: &Connection) -> Result<(), Problem> {
    let mut query = store.prepare("SELECT class, year FROM plans")?;
    let plans = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let plans: Vec<(u32, String)> = plans.collect::<Result<_, _>>()?;
    let mut count = 0;
    for (class, year) in plans {
        let plan = school_year_from(&year)
            .map(|first| read(store, class, first))
            .transpose()?;
        let is_whole = plan.flatten().is_some_and(|plan| {
            count += plan.sequences.len();
            plan.is_right()
        });
        if !is_whole {
            eprintln!("a plan of a school year in the calendar is damaged");
            return Err(Problem::CalendarUnavailable);
        }
    }
    let all: u32 = store.query_row("SELECT count(*) FROM sequences", [], |row| row.get(0))?;
    match usize::try_from(all).is_ok_and(|all| all == count) {
        true => Ok(()),
        false => Err(Problem::CalendarUnavailable),
    }
}

pub(super) fn forget(store: &Connection, class: u32) -> Result<(), Problem> {
    let query = "DELETE FROM sequences WHERE plan IN (SELECT id FROM plans WHERE class = ?)";
    store.execute(query, [class])?;
    store.execute("DELETE FROM plans WHERE class = ?", [class])?;
    Ok(())
}

#[cfg(test)]
mod tests;
