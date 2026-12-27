//! A day as the calendar knows it. It has no time and no time zone, so the change of the clocks cannot move it.

use std::fmt;
use std::ops::Range;

use rusqlite::Connection;
use time::{Date, Duration, Month, Weekday};

use crate::files::Problem;

/// The years that a day can have. The window knows them too, see `isDay` in `src/days.ts` and `YEARS` in `src/EventForm.tsx`.
const YEARS: Range<i32> = 2000..2100;

/// In text it is always like 2027-01-18, so texts of days can be compared and sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(Date);

impl Day {
    /// Only this form, only days that exist, and only years that can be meant.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('-').collect();
        let [year, month, day] = parts[..] else {
            return None;
        };
        let is_number = |part: &str| part.bytes().all(|sign| sign.is_ascii_digit());
        if (year.len(), month.len(), day.len()) != (4, 2, 2) || !parts.into_iter().all(is_number) {
            return None;
        }
        let year = year.parse().ok().filter(|year| YEARS.contains(year));
        let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
        let date = Date::from_calendar_date(year?, month, day.parse().ok()?);
        date.ok().map(Self)
    }

    /// Today where the teacher is.
    pub fn today(database: &Connection) -> Result<Self, Problem> {
        let query = "SELECT date('now', 'localtime')";
        let today: String = database.query_row(query, [], |row| row.get(0))?;
        Self::of_clock(&today)
    }

    /// The day that the clock of the computer says. It fails when the clock is set to a year that no day here can have.
    pub(super) fn of_clock(today: &str) -> Result<Self, Problem> {
        Self::parse(today).ok_or_else(|| {
            eprintln!("the clock of the computer says {today}");
            Problem::Failed
        })
    }

    pub fn plus(self, days: i64) -> Self {
        Self(self.0.saturating_add(Duration::days(days)))
    }

    pub fn days_until(self, later: Self) -> i64 {
        (later.0 - self.0).whole_days()
    }

    pub fn weekday(self) -> Weekday {
        self.0.weekday()
    }

    /// The number of its week, as calendars in Germany count them.
    pub fn week(self) -> u8 {
        self.0.iso_week()
    }

    /// The Monday of its week.
    pub fn monday(self) -> Self {
        self.plus(-i64::from(self.weekday().number_days_from_monday()))
    }

    /// The days on which a timetable counts that the teacher enters today: those of the school year. In July it can already be
    /// the one of the next year.
    pub fn timetable_year(self) -> (Self, Self) {
        let (_, after) = self.school_years();
        let (first, last) = self.school_year();
        match self.0.month() {
            Month::July => (first, after),
            _ => (first, last),
        }
    }

    /// The first and the last day of its school year.
    pub fn school_year(self) -> (Self, Self) {
        let begun = self.0.year() - i32::from(self.0.month() < Month::August);
        (
            Self::of(begun, Month::August, 1),
            Self::of(begun + 1, Month::July, 31),
        )
    }

    fn of(year: i32, month: Month, day: u8) -> Self {
        Self(Date::from_calendar_date(year, month, day).expect("every year has it"))
    }

    /// The first and the last day of the school year before this day's, its own and the next one. In Germany every school year
    /// begins on 1 August, whenever the holidays are.
    pub fn school_years(self) -> (Self, Self) {
        let begun = self.0.year() - i32::from(self.0.month() < Month::August);
        (
            Self::of(begun - 1, Month::August, 1),
            Self::of(begun + 2, Month::July, 31),
        )
    }
}

impl fmt::Display for Day {
    fn fmt(&self, text: &mut fmt::Formatter) -> fmt::Result {
        let (year, month, day) = self.0.to_calendar_date();
        write!(text, "{year:04}-{:02}-{day:02}", u8::from(month))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        Day::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn accepts_only_days_that_exist() {
        for text in ["2027-01-18", "2028-02-29", "2000-01-01", "2099-12-31"] {
            assert_eq!(day(text).to_string(), text);
        }
        for text in [
            "",
            "2027-02-29",
            "2027-13-01",
            "2027-00-10",
            "2027-04-31",
            "18.01.2027",
            "2027-1-18",
            "2027-01-18T08:00",
            "+027-01-18",
            "1999-12-31",
            "2100-01-01",
            "0207-01-18",
        ] {
            assert_eq!(Day::parse(text), None, "{text}");
        }
    }

    #[test]
    fn steps_over_the_change_of_the_clocks_and_the_turn_of_the_year() {
        for (from, to) in [
            ("2026-10-24", "2026-10-26"),
            ("2027-03-27", "2027-03-29"),
            ("2026-12-30", "2027-01-01"),
            ("2028-02-28", "2028-03-01"),
        ] {
            assert_eq!(day(from).plus(2), day(to));
            assert_eq!(day(from).days_until(day(to)), 2);
        }
        assert_eq!(day("2027-01-18").weekday(), Weekday::Monday);
        assert_eq!(day("2027-03-28").weekday(), Weekday::Sunday);
    }

    #[test]
    fn a_school_year_begins_in_august() {
        for (today, first, last) in [
            ("2027-07-31", "2025-08-01", "2028-07-31"),
            ("2027-08-01", "2026-08-01", "2029-07-31"),
            ("2026-12-25", "2025-08-01", "2028-07-31"),
            ("2027-01-01", "2025-08-01", "2028-07-31"),
        ] {
            let (from, to) = day(today).school_years();
            assert_eq!((from, to), (day(first), day(last)), "{today}");
            // More days are refused by OpenHolidays.
            assert!(from.days_until(to) <= 1095);
        }
    }
}
