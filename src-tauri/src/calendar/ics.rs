//! Reads the lessons in a calendar file (RFC 5545), as programs for timetables write it behind a link.
//!
//! The package `calcard` reads the lines and calculates the days of one rule. What it gets wrong when a file has several series
//! is done here: the end of a rule in another time zone, and what is different for a single day.
//!
//! Everything in such a file is untrusted. Of its texts only the title, the names of classes and the room are kept.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use calcard::common::PartialDateTime;
use calcard::common::timezone::Tz;
use calcard::icalendar::timezone::TzResolver;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarFrequency,
    ICalendarParameterName, ICalendarPeriod, ICalendarProperty, ICalendarRecurrenceRule,
    ICalendarStatus, ICalendarValue,
};
use calcard::{Entry, Parser};
use chrono::{DateTime, Datelike, NaiveDateTime, TimeDelta, TimeZone, Timelike};

use super::kinds::kind_of;
use super::timetable::MAX_ROOM;
use super::{Day, short};
use crate::files::version_of;

/// Bytes. A school year of a teacher has less than one million.
pub(super) const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
/// Of one rule, from its first day on. A lesson on every day needs more than 50 years for them.
const MAX_STEPS: usize = 20_000;
const MAX_LESSONS: usize = 10_000;
const PATIENCE: Duration = Duration::from_secs(10);

/// Where the schools of all states are.
const HERE: &str = "Europe/Berlin";

/// A lesson in the file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    pub kind: String,
    /// The same as long as the program behind the link does not give the lesson another number.
    pub key: String,
    pub day: String,
    pub begins: String,
    pub ends: String,
    pub room: String,
    pub is_cancelled: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Answer {
    /// In the order of their times, and only one of a kind at the same time.
    pub lessons: Vec<Found>,
    /// So many entries go over whole days or into the next day and are no lessons.
    pub others: u32,
    /// An entry could not be read, so nobody knows whether something that is missing here takes place.
    pub is_incomplete: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Unread {
    /// Something else, damaged, or cut off.
    NotACalendar,
    TooLarge,
}

/// All lessons from the first of these days to the last one.
pub(super) fn read(bytes: &[u8], period: (Day, Day)) -> Result<Answer, Unread> {
    if bytes.len() > MAX_BYTES {
        return Err(Unread::TooLarge);
    }
    #[cfg(test)]
    assert_ne!(bytes, tests::PANIC, "as if the package had a mistake");
    let begun = Instant::now();
    // Older programs write ISO 8859-1, in which every byte is the sign with this number.
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    };
    let after = midnight(period.1.plus(1));
    let period = (period.0.to_string(), period.1.to_string());
    let mut lessons: BTreeMap<(String, String, String), Found> = BTreeMap::new();
    let (mut others, mut is_incomplete) = (0, false);
    for calendar in calendars(&text)? {
        let zones = calendar.build_tz_resolver();
        let (all, has_unreadable) = series(&calendar, &zones);
        is_incomplete |= has_unreadable;
        for series in all.into_values() {
            if begun.elapsed() > PATIENCE {
                return Err(Unread::TooLarge);
            }
            let (events, has_unreadable) = series.lessons(after);
            is_incomplete |= has_unreadable;
            for (event, times) in events {
                let mut is_other = false;
                for (original, begin, end) in times {
                    let day = begin.format("%Y-%m-%d").to_string();
                    if day < period.0 || day > period.1 {
                        continue;
                    }
                    if event.is_all_day || begin.date() != end.date() {
                        is_other = true;
                        continue;
                    }
                    let time = |time: NaiveDateTime| time.format("%H:%M").to_string();
                    let found = Found {
                        kind: event.kind.clone(),
                        key: key(event.uid, original),
                        day,
                        begins: time(begin),
                        ends: time(end),
                        room: event.room.clone(),
                        is_cancelled: event.is_cancelled,
                    };
                    let place = (found.day.clone(), found.begins.clone(), found.kind.clone());
                    // What takes place counts more than what is cancelled at the same time.
                    match lessons.get(&place) {
                        Some(known) if !known.is_cancelled || found.is_cancelled => {}
                        _ => drop(lessons.insert(place, found)),
                    }
                }
                others += u32::from(is_other);
                if lessons.len() > MAX_LESSONS {
                    return Err(Unread::TooLarge);
                }
            }
        }
    }
    Ok(Answer {
        lessons: lessons.into_values().collect(),
        others,
        is_incomplete,
    })
}

fn midnight(day: Day) -> NaiveDateTime {
    let text = format!("{day}T00:00:00");
    text.parse().expect("every day has a midnight")
}

/// A file that is cut off is refused as a whole, because lessons that are missing in it would count as cancelled.
fn calendars(text: &str) -> Result<Vec<ICalendar>, Unread> {
    let last = text.trim_end().rsplit(['\n', '\r']).next();
    if !last.is_some_and(|last| last.trim().eq_ignore_ascii_case("END:VCALENDAR")) {
        return Err(Unread::NotACalendar);
    }
    let mut parser = Parser::new(text);
    let mut calendars = Vec::new();
    loop {
        match parser.entry() {
            Entry::ICalendar(calendar)
                if calendar.components.first().is_some_and(|first| {
                    first.component_type == ICalendarComponentType::VCalendar
                }) =>
            {
                calendars.push(calendar);
            }
            Entry::Eof => break,
            Entry::TooManyComponents => return Err(Unread::TooLarge),
            Entry::InvalidLine(line) if line.trim().is_empty() => {}
            _ => return Err(Unread::NotACalendar),
        }
    }
    let is_event = |part: &&ICalendarComponent| part.component_type.is_event();
    let entries = calendars.iter().flat_map(|one| &one.components);
    match entries.filter(is_event).count() {
        _ if calendars.is_empty() => Err(Unread::NotACalendar),
        count if count > MAX_ENTRIES => Err(Unread::TooLarge),
        _ => Ok(calendars),
    }
}

/// Not the number itself, which can contain anything.
fn key(uid: Option<&str>, original: Option<NaiveDateTime>) -> String {
    let Some(uid) = uid else {
        return String::new();
    };
    let original = original.map(|time| time.to_string()).unwrap_or_default();
    version_of(format!("{original}\n{uid}").as_bytes())
}

/// A moment of an entry: a day alone, or with a time.
#[derive(Clone, Copy, PartialEq)]
struct Moment {
    /// On the clock of its own zone. A day alone begins at midnight.
    there: NaiveDateTime,
    zone: Tz,
    has_time: bool,
}

impl Moment {
    fn of(value: &PartialDateTime, zone: Tz) -> Option<Self> {
        let read = value.to_date_time()?;
        Some(Self {
            there: read.date_time,
            zone: read.tz().unwrap_or(zone),
            has_time: value.has_time(),
        })
    }

    /// What the clock says here. A time that the change of the clocks leaves out or has twice stays as it is written.
    fn here(self) -> NaiveDateTime {
        match self.has_time {
            true => on_clock(self.there, self.zone, here()),
            false => self.there,
        }
    }
}

fn here() -> Tz {
    HERE.parse().expect("the package knows this zone")
}

/// Brings a time from the clock of one zone to that of another one. Without a zone it is the same everywhere.
fn on_clock(time: NaiveDateTime, from: Tz, to: Tz) -> NaiveDateTime {
    if from.is_floating() || to.is_floating() {
        return time;
    }
    let moment: Option<DateTime<Tz>> = from.from_local_datetime(&time).single();
    moment.map_or(time, |moment| moment.with_timezone(&to).naive_local())
}

/// One entry of the file.
struct Event<'x> {
    uid: Option<&'x str>,
    kind: String,
    room: String,
    is_cancelled: bool,
    is_all_day: bool,
    begin: Moment,
    length: TimeDelta,
    rule: Option<&'x ICalendarRecurrenceRule>,
    /// Further days, each with a length of its own or without one.
    more: Vec<(Moment, Option<TimeDelta>)>,
    without: Vec<Moment>,
    /// It takes the place of this day of its series.
    instead: Option<Moment>,
    /// And of all days after it.
    is_for_later: bool,
}

/// Its original time if it belongs to a series, its begin and its end, on the clock here.
type Times = (Option<NaiveDateTime>, NaiveDateTime, NaiveDateTime);

/// Entries with their times, and whether one of them could not be read.
type Lessons<'x> = (Vec<(&'x Event<'x>, Vec<Times>)>, bool);

/// All entries with the same number.
#[derive(Default)]
struct Series<'x> {
    whole: Vec<Event<'x>>,
    single: Vec<Event<'x>>,
}

/// Also returns whether there is an entry that cannot be read. That is no reason to refuse the others.
fn series<'x>(
    calendar: &'x ICalendar,
    zones: &TzResolver<&'x str>,
) -> (BTreeMap<String, Series<'x>>, bool) {
    let mut all: BTreeMap<String, Series> = BTreeMap::new();
    let mut has_unreadable = false;
    let entries = calendar.components.iter().enumerate();
    for (number, part) in entries.filter(|(_, part)| part.component_type.is_event()) {
        let Some(event) = Event::of(part, zones) else {
            has_unreadable = true;
            continue;
        };
        let of = match event.uid {
            Some(uid) => format!("u{uid}"),
            None => format!("n{number}"),
        };
        let series = all.entry(of).or_default();
        match event.instead {
            Some(_) => series.single.push(event),
            None => series.whole.push(event),
        }
    }
    (all, has_unreadable)
}

impl<'x> Event<'x> {
    /// Nothing if its begin, its rule or the day that it replaces cannot be read.
    fn of(part: &'x ICalendarComponent, zones: &TzResolver<&'x str>) -> Option<Self> {
        let zone_of = |entry: &ICalendarEntry| {
            let zone = entry.tz_id().and_then(|name| zones.resolve(name));
            zone.unwrap_or(Tz::Floating)
        };
        let moment = |name: ICalendarProperty| {
            let entry = part.property(&name)?;
            match entry.values.first()? {
                ICalendarValue::PartialDateTime(value) => Moment::of(value, zone_of(entry)),
                _ => None,
            }
        };
        let text = |name: ICalendarProperty| {
            let text = part
                .property(&name)
                .and_then(|it| it.values.first()?.as_text());
            text.unwrap_or_default()
        };
        let begin = moment(ICalendarProperty::Dtstart)?;
        let length = match (
            moment(ICalendarProperty::Dtend),
            part.property(&ICalendarProperty::Duration)
                .and_then(|entry| entry.values.first()),
        ) {
            (Some(end), _) => length(end.here() - begin.here()),
            (None, Some(ICalendarValue::Duration(length))) => {
                self::length(length.to_time_delta().unwrap_or_default())
            }
            _ => TimeDelta::zero(),
        };
        let (kind, is_marked) = kind_of(
            text(ICalendarProperty::Summary),
            text(ICalendarProperty::Description),
        );
        let instead = moment(ICalendarProperty::RecurrenceId);
        let is_for_later = part
            .property(&ICalendarProperty::RecurrenceId)
            .is_some_and(|entry| entry.has_parameter(&ICalendarParameterName::Range));
        if instead.is_none() && part.has_property(&ICalendarProperty::RecurrenceId) {
            return None;
        }
        let rule = match part.property(&ICalendarProperty::Rrule) {
            None => None,
            Some(entry) => match entry.values.first() {
                Some(ICalendarValue::RecurrenceRule(rule)) => Some(&**rule),
                _ => return None,
            },
        };
        Some(Self {
            uid: part.uid(),
            kind,
            room: short(text(ICalendarProperty::Location), MAX_ROOM),
            is_cancelled: is_marked || part.status() == Some(&ICalendarStatus::Cancelled),
            is_all_day: !begin.has_time,
            begin,
            length,
            rule,
            more: moments(part, ICalendarProperty::Rdate, &zone_of),
            without: moments(part, ICalendarProperty::Exdate, &zone_of)
                .into_iter()
                .map(|(moment, _)| moment)
                .collect(),
            instead,
            is_for_later,
        })
    }

    /// The days of the series on the clock here, before anything is different for one of them. Nothing if its rule cannot be
    /// right.
    fn times(&self, after: NaiveDateTime) -> Option<Vec<(NaiveDateTime, TimeDelta)>> {
        let mut times = match self.rule {
            None => vec![(self.begin.here(), self.length)],
            Some(rule) => {
                let days = repeats(self.begin, rule, after)?.into_iter();
                let here = |there| {
                    Moment {
                        there,
                        ..self.begin
                    }
                    .here()
                };
                days.map(|there| (here(there), self.length)).collect()
            }
        };
        let more = self.more.iter();
        times.extend(more.map(|(at, length)| (at.here(), length.unwrap_or(self.length))));
        times.retain(|(time, _)| !self.without.iter().any(|one| is_same(*one, *time)));
        times.sort();
        times.dedup_by_key(|(time, _)| *time);
        Some(times)
    }
}

/// How long an entry lasts. What is longer than a day is no lesson anyway, so nobody has to calculate with millions of years.
fn length(length: TimeDelta) -> TimeDelta {
    length.clamp(TimeDelta::zero(), TimeDelta::days(2))
}

/// A day alone stands for whatever begins on it.
fn is_same(moment: Moment, time: NaiveDateTime) -> bool {
    match moment.has_time {
        true => moment.here() == time,
        false => moment.there.date() == time.date(),
    }
}

/// All moments in properties of this name, which can stand there several times and have lists.
fn moments(
    part: &ICalendarComponent,
    name: ICalendarProperty,
    zone_of: &impl Fn(&ICalendarEntry) -> Tz,
) -> Vec<(Moment, Option<TimeDelta>)> {
    let mut moments = Vec::new();
    for entry in part.properties(&name) {
        let zone = zone_of(entry);
        for value in &entry.values {
            let moment = match value {
                ICalendarValue::PartialDateTime(at) => Moment::of(at, zone).map(|at| (at, None)),
                ICalendarValue::Period(ICalendarPeriod::Range { start, end }) => {
                    Moment::of(start, zone)
                        .zip(Moment::of(end, zone))
                        .map(|(start, end)| (start, Some(length(end.here() - start.here()))))
                }
                ICalendarValue::Period(ICalendarPeriod::Duration { start, duration }) => {
                    Moment::of(start, zone)
                        .map(|start| (start, duration.to_time_delta().map(length)))
                }
                _ => None,
            };
            moments.extend(moment);
        }
    }
    moments
}

/// The days of a rule before this one, on the clock of its own zone. Nothing if the rule cannot be right or has too many.
fn repeats(
    begin: Moment,
    rule: &ICalendarRecurrenceRule,
    after: NaiveDateTime,
) -> Option<Vec<NaiveDateTime>> {
    // Nothing at a school repeats every hour.
    if rule.freq > ICalendarFrequency::Daily {
        return Some(Vec::new());
    }
    let until = match &rule.until {
        None => after,
        Some(until) => {
            let is_day = !until.has_time();
            let until = Moment::of(until, begin.zone)?;
            let until = match is_day {
                true => until.there + TimeDelta::days(1) - TimeDelta::seconds(1),
                false => on_clock(until.there, until.zone, begin.zone),
            };
            until.min(after)
        }
    };
    if until < begin.there {
        return Some(vec![begin.there]);
    }
    let rule = ICalendarRecurrenceRule {
        until: Some(written(until)),
        ..rule.clone()
    };
    let entry = |name, value| ICalendarEntry {
        name,
        params: Vec::new(),
        values: vec![value],
    };
    let begin = ICalendarValue::PartialDateTime(Box::new(written(begin.there)));
    let rule = ICalendarValue::RecurrenceRule(Box::new(rule));
    // For one series without a zone the package is right.
    let alone = ICalendar {
        components: vec![ICalendarComponent {
            component_type: ICalendarComponentType::VEvent,
            entries: vec![
                entry(ICalendarProperty::Dtstart, begin),
                entry(ICalendarProperty::Rrule, rule),
            ],
            component_ids: Vec::new(),
        }],
    };
    let days = alone.expand_dates(Tz::Floating, MAX_STEPS);
    if !days.errors.is_empty() || days.events.len() >= MAX_STEPS {
        return None;
    }
    let days = days.events.iter().map(|day| day.start.naive_local());
    Some(days.collect())
}

fn written(time: NaiveDateTime) -> PartialDateTime {
    let small = |number: u32| u8::try_from(number).ok();
    PartialDateTime {
        year: u16::try_from(time.year()).ok(),
        month: small(time.month()),
        day: small(time.day()),
        hour: small(time.hour()),
        minute: small(time.minute()),
        second: small(time.second()),
        ..PartialDateTime::default()
    }
}

impl Series<'_> {
    /// Every entry with its times before this moment.
    fn lessons(&self, after: NaiveDateTime) -> Lessons<'_> {
        let mut found: Vec<(&Event, Vec<Times>)> = Vec::new();
        let mut has_unreadable = false;
        let own = |event: &Event| {
            let begin = event.begin.here();
            (begin, begin + event.length)
        };
        // From such a day on, the entry counts for the rest of the series.
        let mut later: Vec<(NaiveDateTime, usize)> = (self.single.iter().enumerate())
            .filter(|(_, event)| event.is_for_later)
            .filter_map(|(index, event)| Some((event.instead?.here(), index)))
            .collect();
        later.sort_unstable();
        let mut of_single: Vec<Vec<Times>> = vec![Vec::new(); self.single.len()];
        for event in &self.whole {
            let Some(days) = event.times(after) else {
                has_unreadable = true;
                continue;
            };
            let is_series = event.rule.is_some() || !event.more.is_empty();
            let mut times = Vec::new();
            for (time, length) in days {
                let is_it = |one: &Event| one.instead.is_some_and(|at| is_same(at, time));
                if let Some(index) = self.single.iter().position(is_it) {
                    let (begin, end) = own(&self.single[index]);
                    of_single[index].push((Some(time), begin, end));
                } else if let Some((from, index)) =
                    later.iter().rev().find(|(from, _)| *from <= time)
                {
                    let new = &self.single[*index];
                    let begin = time + (new.begin.here() - *from);
                    of_single[*index].push((Some(time), begin, begin + new.length));
                } else {
                    times.push((is_series.then_some(time), time, time + length));
                }
            }
            found.push((event, times));
        }
        for (event, mut times) in self.single.iter().zip(of_single) {
            let original = event.instead.map(Moment::here);
            if !times.iter().any(|(time, ..)| *time == original) {
                // Its series is not in the file, or does not have this day.
                let (begin, end) = own(event);
                times.push((original, begin, end));
            }
            found.push((event, times));
        }
        (found, has_unreadable)
    }
}

#[cfg(test)]
mod tests;
