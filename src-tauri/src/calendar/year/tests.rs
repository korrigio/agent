//! The plan of a school year: how the lessons are counted, how the class goes through its sequences, and what nobody changes.

use super::super::EventDetails;
use super::super::changes::AS_FORMAT_7;
use super::super::timetable::tests::{add, calendar, classes, free, monday};
use super::super::timetable::{LessonChange, WeeklyDetails, Weeks};
use super::*;

const STATE: Option<FederalState> = Some(FederalState::BY);

fn day(text: &str) -> Day {
    Day::parse(text).unwrap()
}

fn at(day_of: &str, clock: &str) -> Now {
    Now {
        day: day(day_of),
        clock: clock.into(),
    }
}

fn details(title: &str, lessons: u16) -> SequenceDetails {
    SequenceDetails {
        title: title.into(),
        lessons,
        section: String::new(),
        note: String::new(),
    }
}

fn added(title: &str, lessons: u16) -> YearChange {
    YearChange::Add {
        details: details(title, lessons),
    }
}

fn plan_of(calendar: &Calendar, class: u32, now: &Now) -> YearPlan {
    calendar.year_plan(class, now.day, STATE, now).unwrap()
}

/// What the teacher of class 1 does with the plan that they see.
fn change(calendar: &Calendar, now: &Now, wanted: YearChange) -> Result<(), Problem> {
    let seen = plan_of(calendar, 1, now).number;
    calendar.change_year(1, now.day, STATE, now, seen, wanted)
}

/// The title, the state, the lessons that are over and all of them, and the first and last day.
fn shown(calendar: &Calendar, now: &Now) -> Vec<String> {
    let plan = plan_of(calendar, 1, now).sequences.into_iter();
    let text = |one: PlannedSequence| {
        let (first, last) = (one.first.unwrap_or_default(), one.last.unwrap_or_default());
        let SequenceDetails { title, lessons, .. } = one.details;
        format!(
            "{title} {:?} {}/{lessons} {first} {last}",
            one.state, one.had
        )
    };
    plan.map(text).collect()
}

/// The lessons that come and those that are needed.
fn balance(calendar: &Calendar, now: &Now) -> Option<(u16, u16, bool)> {
    let balance = plan_of(calendar, 1, now).balance?;
    Some((balance.coming, balance.needed, balance.is_estimate))
}

fn event(kind: EventKind, first: &str, last: &str, times: Option<(&str, &str)>) -> EventDetails {
    EventDetails {
        class: Some(1),
        kind,
        title: "Globus".into(),
        first: first.into(),
        last: last.into(),
        begins: times.map(|times| times.0.into()),
        ends: times.map(|times| times.1.into()),
        note: String::new(),
    }
}

/// A calendar in which class 1 has a lesson on every Monday, apart from the holidays at Christmas and in summer.
fn mondays() -> (tempfile::TempDir, Calendar) {
    let (data, calendar) = calendar();
    add(&calendar, &monday());
    free(&calendar, "Sommerferien", None, "2026-08-01", "2026-09-14");
    free(
        &calendar,
        "Weihnachtsferien",
        None,
        "2026-12-24",
        "2027-01-08",
    );
    free(&calendar, "Sommerferien", None, "2027-08-02", "2027-09-13");
    (data, calendar)
}

/// Lessons of a timetable program, one on each of these days.
fn program(calendar: &Calendar, class: u32, days: &[&str]) {
    let stored = calendar.with(|store| {
        let query = "INSERT OR REPLACE INTO kinds VALUES (?, 'class', ?)";
        store.execute(query, params![format!("K{class}"), class])?;
        for day in days {
            let query = "INSERT INTO lessons (kind, key, day, begins, ends, room, cancelled) VALUES (?, ?, ?, '10:00', '10:45', '', 0)";
            store.execute(query, params![format!("K{class}"), day, day])?;
        }
        Ok(())
    });
    stored.unwrap();
}

#[test]
fn counts_without_holidays_cancelled_lessons_and_exams() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    // From 11 January to 26 July there are 29 Mondays.
    assert_eq!(balance(&calendar, &now), Some((29, 0, false)));
    let weekly = calendar.week(STATE, now.day).unwrap().weekly[0].id;
    let cancel = calendar.change_lesson(weekly, "2027-01-18", Some(LessonChange::Cancelled));
    cancel.unwrap();
    assert_eq!(balance(&calendar, &now).unwrap().0, 28);
    free(&calendar, "Fasching", None, "2027-02-08", "2027-02-12");
    assert_eq!(balance(&calendar, &now).unwrap().0, 27);
    // Holidays of another kind of schools take nothing out.
    let only = Some("berufliche Schulen");
    free(&calendar, "Anderswo", only, "2027-02-15", "2027-02-19");
    assert_eq!(balance(&calendar, &now).unwrap().0, 27);
    for (kind, day, times, left) in [
        (EventKind::NoLessons, "2027-03-01", None, 26),
        (EventKind::Exam, "2027-03-08", None, 25),
        (EventKind::Exam, "2027-03-15", Some(("08:00", "08:45")), 24),
        // After the lesson.
        (EventKind::Exam, "2027-04-05", Some(("10:00", "10:45")), 24),
        (EventKind::Other, "2027-04-12", None, 24),
    ] {
        calendar.write(None, event(kind, day, day, times)).unwrap();
        assert_eq!(balance(&calendar, &now).unwrap().0, left, "{kind:?} {day}");
    }
    // That of another class says nothing about this one.
    let other = EventDetails {
        class: Some(2),
        ..event(EventKind::Exam, "2027-04-19", "2027-04-19", None)
    };
    calendar.write(None, other).unwrap();
    assert_eq!(balance(&calendar, &now).unwrap().0, 24);
    assert_eq!(plan_of(&calendar, 1, &now).exams.len(), 3);

    // One that is going on still comes, and afterwards it is over.
    change(&calendar, &now, YearChange::Rate { rate: None }).unwrap();
    assert_eq!(
        balance(&calendar, &at("2027-01-11", "08:44")).unwrap().0,
        24
    );
    assert_eq!(
        balance(&calendar, &at("2027-01-11", "08:45")).unwrap().0,
        23
    );

    let plan = plan_of(&calendar, 1, &now);
    assert_eq!(
        (plan.first.as_str(), plan.last.as_str()),
        ("2026-09-15", "2027-07-30")
    );
    assert!(plan.until_summer && plan.knows_holidays && !plan.has_gap);
}

#[test]
fn a_link_that_ends_early_is_continued_with_the_usual_lessons() {
    let (_data, calendar) = calendar();
    // Two lessons in one week and three in the next one, for four weeks. The holidays are known.
    free(&calendar, "Ostern", None, "2027-03-22", "2027-04-02");
    program(
        &calendar,
        1,
        &[
            "2027-01-11",
            "2027-01-13",
            "2027-01-18",
            "2027-01-20",
            "2027-01-22",
            "2027-01-25",
            "2027-01-27",
            "2027-02-01",
            "2027-02-03",
            "2027-02-05",
        ],
    );
    let now = at("2027-01-11", "07:00");
    let plan = plan_of(&calendar, 1, &now);
    assert_eq!((plan.usual, plan.rate, plan.has_gap), (Some(5), None, true));
    // The timetable is known for the whole week of its last lesson.
    assert_eq!(plan.known_until.as_deref(), Some("2027-02-07"));
    // From 8 February to 30 July there are 25 weeks, two of them are holidays: 23 weeks with two and a half lessons.
    assert_eq!(balance(&calendar, &now), Some((10 + 57, 0, true)));

    // What the teacher says counts more, but only where the timetable ends.
    change(&calendar, &now, YearChange::Rate { rate: Some(4) }).unwrap();
    assert_eq!(balance(&calendar, &now), Some((10 + 46, 0, true)));
    // An exam takes out one of these lessons too, wherever they are assumed to be.
    let exam = event(EventKind::Exam, "2027-05-10", "2027-05-10", None);
    calendar.write(None, exam).unwrap();
    assert_eq!(balance(&calendar, &now).unwrap().0, 10 + 45);
    // A day off costs a part of a lesson, some hours cost nothing.
    let hours = event(
        EventKind::NoLessons,
        "2027-05-18",
        "2027-05-18",
        Some(("10:00", "12:00")),
    );
    calendar.write(None, hours).unwrap();
    assert_eq!(balance(&calendar, &now).unwrap().0, 10 + 45);
    let week = event(EventKind::NoLessons, "2027-05-24", "2027-05-28", None);
    calendar.write(None, week).unwrap();
    assert_eq!(balance(&calendar, &now).unwrap().0, 10 + 43);
    change(&calendar, &now, YearChange::Rate { rate: None }).unwrap();
    assert_eq!(plan_of(&calendar, 1, &now).usual, Some(5));
}

/// What the average says when some weeks are special.
#[test]
fn only_ordinary_weeks_say_how_many_lessons_are_usual() {
    let (_data, calendar) = calendar();
    // Two lessons a week, one of them is cancelled, and only one in the week with a holiday.
    program(
        &calendar,
        1,
        &[
            "2027-01-11",
            "2027-01-13",
            "2027-01-18",
            "2027-01-20",
            "2027-01-27",
        ],
    );
    let change_store = |query: &str| {
        let changed = calendar.with(|store| Ok(store.execute(query, [])?));
        assert_eq!(changed, Ok(1), "{query}");
    };
    change_store("UPDATE lessons SET cancelled = 1 WHERE day = '2027-01-20'");
    let now = at("2027-01-11", "07:00");
    let usual = || plan_of(&calendar, 1, &now).usual;
    // Five lessons in three weeks.
    assert_eq!(usual(), Some(3));
    free(&calendar, "Feiertag", None, "2027-01-25", "2027-01-25");
    assert_eq!(usual(), Some(4));
    // A week without any lesson counts when the holidays are known, and otherwise it could be a holiday.
    program(&calendar, 1, &["2027-02-08", "2027-02-10"]);
    assert_eq!(usual(), Some(3));
    change_store("DELETE FROM states");
    assert_eq!(usual(), Some(4));
}

#[test]
fn a_timetable_that_begins_late_is_estimated_before() {
    let (_data, calendar) = calendar();
    free(&calendar, "Sommer", None, "2026-08-01", "2026-09-14");
    let days: Vec<String> = (0..26)
        .map(|week| day("2027-02-01").plus(7 * week).to_string())
        .collect();
    let days: Vec<&str> = days.iter().map(String::as_str).collect();
    program(&calendar, 1, &days);
    // On a Sunday. From 5 October to 29 January there are 17 weeks, and the timetable has 26 lessons after that.
    let early = at("2026-10-04", "07:00");
    assert_eq!(balance(&calendar, &early), Some((17 + 26, 0, true)));
    let plan = plan_of(&calendar, 1, &early);
    assert!(plan.has_gap && plan.known_until.is_none());
    // Whatever the teacher says, the timetable still has its own number.
    change(&calendar, &early, YearChange::Rate { rate: Some(6) }).unwrap();
    let plan = plan_of(&calendar, 1, &early);
    assert_eq!((plan.usual, plan.counted), (Some(6), Some(2)));
    // Later nothing is missing any more.
    let later = at("2027-02-01", "07:00");
    assert_eq!(balance(&calendar, &later), Some((26, 0, false)));
    assert!(!plan_of(&calendar, 1, &later).has_gap);
    // Nor on the Saturday before.
    let weekend = at("2027-01-30", "07:00");
    assert!(!plan_of(&calendar, 1, &weekend).has_gap);
    // A timetable that begins after the holidays in summer misses nothing either.
    program(&calendar, 1, &["2026-09-16"]);
    let summer = at("2026-08-20", "07:00");
    assert!(!plan_of(&calendar, 1, &summer).has_gap);
}

/// 1 August is seldom a Monday, so the first week of a school year reaches into the one before.
#[test]
fn a_timetable_says_nothing_about_the_school_years_beside_its_own() {
    let (_data, calendar) = calendar();
    let next = (day("2027-08-01"), day("2028-07-31"));
    calendar
        .with(|store| super::super::timetable::tests::add_in(store, &monday(), next))
        .unwrap();
    for (text, is_known) in [
        ("2027-01-11", false),
        // In the week in which the next school year begins.
        ("2027-07-26", false),
        ("2027-09-20", true),
        ("2028-09-20", false),
    ] {
        let plan = plan_of(&calendar, 1, &at(text, "07:00"));
        assert_eq!(plan.balance.is_some(), is_known, "{text}");
        assert_eq!(
            (plan.has_gap, plan.known_until),
            (!is_known, None),
            "{text}"
        );
    }
}

/// Lessons of the program stay for the school year before, and those by hand for ever.
#[test]
fn what_is_left_of_another_school_year_does_not_hide_the_timetable() {
    let known = |calendar: &Calendar, now: &str| {
        let plan = plan_of(calendar, 1, &at(now, "07:00"));
        (plan.has_gap, plan.known_until, plan.usual)
    };
    // The program knew the last year, and now the lessons are entered by hand.
    let (_data, calendar) = mondays();
    program(&calendar, 1, &["2025-10-06", "2026-07-20"]);
    assert_eq!(known(&calendar, "2027-01-11"), (false, None, Some(2)));
    // The other way round.
    let (_data, calendar) = mondays();
    let days: Vec<String> = (0..46)
        .map(|week| day("2027-09-14").plus(7 * week).to_string())
        .collect();
    let days: Vec<&str> = days.iter().map(String::as_str).collect();
    program(&calendar, 1, &days);
    let until = Some("2028-07-30".to_owned());
    assert_eq!(known(&calendar, "2027-09-20"), (true, until, Some(2)));
    // Between two school years that are known, there can be one that is not.
    let (_data, calendar) = self::calendar();
    for (first, last) in [("2025-08-01", "2026-07-31"), ("2027-08-01", "2028-07-31")] {
        let year = (day(first), day(last));
        let added =
            calendar.with(|store| super::super::timetable::tests::add_in(store, &monday(), year));
        added.unwrap();
    }
    assert_eq!(known(&calendar, "2027-01-11"), (true, None, None));
    assert_eq!(known(&calendar, "2027-09-20"), (false, None, Some(2)));
    let (_data, calendar) = self::calendar();
    program(&calendar, 1, &["2025-10-06", "2027-10-04"]);
    assert_eq!(known(&calendar, "2027-01-11"), (true, None, None));
    // The program knows this class only in the last year, and another one in this year.
    let (_data, calendar) = mondays();
    program(&calendar, 1, &["2025-10-06"]);
    program(&calendar, 2, &["2026-09-21", "2026-12-14"]);
    assert_eq!(known(&calendar, "2026-11-02"), (false, None, Some(2)));
}

/// How far the timetable is known, for a part of a school year that it may not know.
#[test]
fn each_school_year_says_only_for_itself_how_far_it_is_known() {
    let (_data, calendar) = calendar();
    // The other class still has a lesson in July, and this one begins in September.
    program(&calendar, 1, &["2025-10-06", "2026-09-21", "2028-10-02"]);
    program(&calendar, 2, &["2026-07-20", "2027-07-19"]);
    let until = |first: &str, last: &str| {
        let known = calendar.lessons_of(1, STATE, day(first), day(last));
        known.unwrap().known_until.unwrap()
    };
    assert_eq!(until("2026-09-01", "2027-07-31"), "2027-07-19");
    // In the last year this class had a lesson too, so its timetable goes to the last lesson of all.
    assert_eq!(until("2025-09-01", "2026-07-31"), "2026-07-20");
    // Between them the last one before counts, and before all of them the first one.
    assert_eq!(until("2027-08-01", "2028-07-31"), "2027-07-19");
    assert_eq!(until("2024-08-01", "2025-07-31"), "2026-07-20");
    // Without this class a school year says nothing.
    let days = |class| calendar.with(|store| super::super::import::known(store, class));
    let (first, second) = ("2025-10-06".into(), "2026-09-21".into());
    let (third, day) = ("2028-10-02".to_string(), "2028-10-02".to_string());
    assert_eq!(
        days(1).unwrap(),
        [
            (first, "2026-07-20".into()),
            (second, "2027-07-19".into()),
            (third, day)
        ]
    );
    assert_eq!(days(2).unwrap().len(), 2);
}

#[test]
fn works_without_a_timetable_and_without_holidays() {
    let (_data, calendar) = calendar();
    let now = at("2027-01-11", "07:00");
    let plan = plan_of(&calendar, 1, &now);
    assert_eq!((plan.balance, plan.usual, plan.number), (None, None, None));
    assert!(plan.has_gap && !plan.knows_holidays && plan.known_until.is_none());
    assert!(!plan.until_summer && plan.counted.is_none());

    change(&calendar, &now, added("Globus", 10)).unwrap();
    assert_eq!(balance(&calendar, &now), None);
    change(&calendar, &now, YearChange::Rate { rate: Some(5) }).unwrap();
    // 145 school days are left, the day of the first change included, and each of them brings half a lesson.
    let (coming, needed, is_estimate) = balance(&calendar, &now).unwrap();
    assert_eq!((coming, needed, is_estimate), (72, 10, true));
    // The timetable of another school year says nothing about this one.
    let next = at("2027-09-20", "07:00");
    add(&calendar, &monday());
    assert_eq!(plan_of(&calendar, 1, &next).balance, None);
    // By hand it is known to the end, but not the holidays.
    let plan = plan_of(&calendar, 1, &now);
    assert!(!plan.has_gap);
    assert!(plan.balance.unwrap().is_estimate);
}

#[test]
fn alternating_weeks_are_counted_as_they_are() {
    let (_data, calendar) = mondays();
    let in_a = WeeklyDetails {
        weekday: 2,
        weeks: Weeks::A,
        ..monday()
    };
    calendar
        .set_letter(day("2027-01-11"), super::super::Letter::A)
        .unwrap();
    add(&calendar, &in_a);
    // 15 of the 29 weeks are A weeks.
    let now = at("2027-01-11", "07:00");
    assert_eq!(balance(&calendar, &now), Some((29 + 15, 0, false)));
}

#[test]
fn the_class_goes_through_its_plan_by_itself() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    for (title, lessons) in [("A", 2), ("B", 3), ("C", 30)] {
        change(&calendar, &now, added(title, lessons)).unwrap();
    }
    assert_eq!(
        shown(&calendar, &now),
        [
            "A Current 0/2 2027-01-11 2027-01-18",
            "B Coming 0/3 2027-01-25 2027-02-08",
            "C Coming 0/30 2027-02-15 2027-07-26",
        ]
    );
    assert_eq!(balance(&calendar, &now), Some((29, 35, false)));
    assert_eq!(plan_of(&calendar, 1, &now).sequences[2].missing, 6);

    // After its last lesson the next one is the current one, and nobody was asked.
    let later = at("2027-01-18", "09:00");
    assert_eq!(
        shown(&calendar, &later)[..2],
        [
            "A Past 2/2 2027-01-11 2027-01-18",
            "B Current 0/3 2027-01-25 2027-02-08",
        ]
    );
    // The line stays the same as long as everything goes as planned.
    assert_eq!(balance(&calendar, &later), Some((27, 33, false)));

    // It is not over yet, although the app has gone on: from now on it needs two lessons more.
    let more = YearChange::StillNeeds {
        position: 0,
        lessons: 2,
    };
    change(&calendar, &later, more).unwrap();
    assert_eq!(
        shown(&calendar, &later)[0],
        "A Current 2/4 2027-01-11 2027-02-01"
    );
    // The current one can need fewer than planned as well.
    let one = YearChange::StillNeeds {
        position: 0,
        lessons: 1,
    };
    change(&calendar, &later, one).unwrap();
    assert_eq!(
        shown(&calendar, &later)[0],
        "A Current 2/3 2027-01-11 2027-01-25"
    );
    // Three lessons into the second one, the first one needs two more.
    let far = at("2027-02-15", "09:00");
    assert_eq!(
        shown(&calendar, &far)[1],
        "B Past 3/3 2027-02-01 2027-02-15"
    );
    let two = YearChange::StillNeeds {
        position: 0,
        lessons: 2,
    };
    change(&calendar, &far, two).unwrap();
    assert_eq!(
        shown(&calendar, &far)[0],
        "A Current 6/8 2027-01-11 2027-03-01"
    );
    // One that has not begun needs what is planned.
    let coming = YearChange::StillNeeds {
        position: 2,
        lessons: 2,
    };
    assert_eq!(change(&calendar, &far, coming), Err(Problem::PlanInvalid));
}

#[test]
fn a_lesson_that_comes_knows_its_place_in_the_plan() {
    let (_data, calendar) = mondays();
    let second = WeeklyDetails {
        begins: "08:45".into(),
        ends: "09:30".into(),
        ..monday()
    };
    add(&calendar, &second);
    let now = at("2027-01-11", "07:00");
    let place = |now: &Now, on: &str, ids: &[u32]| {
        let part = |id: &u32| Part::Weekly {
            id: *id,
            day: on.into(),
        };
        let parts: Vec<Part> = ids.iter().map(part).collect();
        let found = calendar
            .sequence_of(1, &parts, day(on), STATE, now)
            .unwrap();
        found.map(|one| (one.title, one.first, one.last, one.lessons))
    };
    assert_eq!(place(&now, "2027-01-18", &[1, 2]), None);
    change(&calendar, &now, added("A", 3)).unwrap();
    change(&calendar, &now, added("B", 5)).unwrap();
    let a = |first, last| Some(("A".to_owned(), first, last, 3));
    let b = |first, last| Some(("B".to_owned(), first, last, 5));
    assert_eq!(place(&now, "2027-01-11", &[1, 2]), a(1, 2));
    // The second half already belongs to the next one.
    assert_eq!(place(&now, "2027-01-18", &[1, 2]), a(3, 3));
    assert_eq!(place(&now, "2027-01-18", &[2]), b(1, 1));
    assert_eq!(place(&now, "2027-01-25", &[1, 2]), b(2, 3));
    // The plan has nothing for it.
    assert_eq!(place(&now, "2027-02-08", &[1, 2]), None);
    // What was before the last thing that is finished belongs to nothing that is still open.
    let later = at("2027-01-11", "12:00");
    change(&calendar, &later, YearChange::Finish { position: 0 }).unwrap();
    assert_eq!(place(&later, "2027-01-11", &[1, 2]), None);
    assert_eq!(place(&later, "2027-01-18", &[1, 2]), b(1, 2));
}

#[test]
fn what_is_finished_stays_and_the_next_one_begins() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    for (title, lessons) in [("A", 5), ("B", 3), ("C", 2)] {
        change(&calendar, &now, added(title, lessons)).unwrap();
    }
    // During the third lesson. It belongs to what is finished.
    let done = at("2027-01-25", "08:20");
    change(&calendar, &done, YearChange::Finish { position: 0 }).unwrap();
    assert_eq!(
        shown(&calendar, &done),
        [
            "A Finished 3/3 2027-01-11 2027-01-25",
            "B Current 0/3 2027-02-01 2027-02-15",
            "C Coming 0/2 2027-02-22 2027-03-01",
        ]
    );
    // It is taken back completely, with the number that was planned.
    change(&calendar, &done, YearChange::Reopen).unwrap();
    assert_eq!(
        shown(&calendar, &done)[0],
        "A Current 2/5 2027-01-11 2027-02-08"
    );
    change(&calendar, &done, YearChange::Finish { position: 0 }).unwrap();

    // The app has gone on to the third one. The teacher finishes the second one, and the third one begins with the next lesson.
    let later = at("2027-02-22", "09:00");
    assert_eq!(
        shown(&calendar, &later)[2],
        "C Current 1/2 2027-02-22 2027-03-01"
    );
    change(&calendar, &later, YearChange::Finish { position: 1 }).unwrap();
    assert_eq!(
        shown(&calendar, &later),
        [
            "A Finished 3/3 2027-01-11 2027-01-25",
            "B Finished 4/4 2027-02-01 2027-02-22",
            "C Current 0/2 2027-03-01 2027-03-08",
        ]
    );
    // Another name leaves the numbers as they are, and another number counts from now on.
    let renamed = YearChange::Edit {
        position: 1,
        details: details("B neu", 4),
    };
    change(&calendar, &later, renamed).unwrap();
    assert_eq!(
        shown(&calendar, &later)[1],
        "B neu Finished 4/4 2027-02-01 2027-02-22"
    );
    change(&calendar, &later, YearChange::Reopen).unwrap();
    assert!(shown(&calendar, &later)[1].starts_with("B neu Past 3/3"));
    change(&calendar, &later, YearChange::Finish { position: 1 }).unwrap();
    let corrected = YearChange::Edit {
        position: 1,
        details: details("B", 2),
    };
    change(&calendar, &later, corrected).unwrap();
    assert_eq!(
        shown(&calendar, &later)[1],
        "B Finished 2/2 2027-02-15 2027-02-22"
    );
    // What is finished has its place, and it cannot be finished again.
    for refused in [
        YearChange::Finish { position: 1 },
        YearChange::Move { position: 1, to: 2 },
        YearChange::Move { position: 2, to: 0 },
        YearChange::StillNeeds {
            position: 0,
            lessons: 1,
        },
    ] {
        assert_eq!(
            change(&calendar, &later, refused),
            Err(Problem::PlanInvalid)
        );
    }
    // Without the last finished one, the lessons before it still belong to the past.
    change(&calendar, &later, YearChange::Remove { position: 1 }).unwrap();
    assert_eq!(
        shown(&calendar, &later)[1],
        "C Current 0/2 2027-03-01 2027-03-08"
    );
    change(&calendar, &later, YearChange::Remove { position: 0 }).unwrap();
    assert_eq!(
        shown(&calendar, &later),
        ["C Current 0/2 2027-03-01 2027-03-08"]
    );

    // At once with one that the app has not reached.
    change(&calendar, &later, added("D", 4)).unwrap();
    change(&calendar, &later, YearChange::Finish { position: 1 }).unwrap();
    let plan = plan_of(&calendar, 1, &later);
    let states: Vec<_> = plan.sequences.iter().map(|one| one.state).collect();
    assert_eq!(states, [SequenceState::Finished; 2]);
    assert_eq!(plan.balance.unwrap().needed, 0);
}

#[test]
fn the_teacher_changes_everything_by_hand() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    for (title, lessons) in [(" A \n1 ", 2), ("B", 3), ("C", 4)] {
        change(&calendar, &now, added(title, lessons)).unwrap();
    }
    let titles = || -> Vec<String> {
        let all = plan_of(&calendar, 1, &now).sequences.into_iter();
        all.map(|one| format!("{} {}", one.details.title, one.details.lessons))
            .collect()
    };
    assert_eq!(titles(), ["A 1 2", "B 3", "C 4"]);
    change(&calendar, &now, YearChange::Move { position: 2, to: 0 }).unwrap();
    let edited = SequenceDetails {
        section: "2.3 Mechanik, Seite 24".into(),
        note: "Mit Exkursion".into(),
        ..details("B neu", 5)
    };
    let edit = YearChange::Edit {
        position: 2,
        details: edited.clone(),
    };
    change(&calendar, &now, edit).unwrap();
    assert_eq!(titles(), ["C 4", "A 1 2", "B neu 5"]);
    assert_eq!(plan_of(&calendar, 1, &now).sequences[2].details, edited);
    change(&calendar, &now, YearChange::Remove { position: 0 }).unwrap();
    assert_eq!(titles(), ["A 1 2", "B neu 5"]);

    let long = "ä".repeat(301);
    for refused in [
        added(" ", 1),
        added(&"ä".repeat(101), 1),
        added("A", 0),
        added("A", 201),
        YearChange::Add {
            details: SequenceDetails {
                note: long,
                ..details("A", 1)
            },
        },
        YearChange::Add {
            details: SequenceDetails {
                section: "ä".repeat(201),
                ..details("A", 1)
            },
        },
        YearChange::Edit {
            position: 2,
            details: details("A", 1),
        },
        YearChange::Edit {
            position: 0,
            details: details("", 1),
        },
        YearChange::Move { position: 0, to: 2 },
        YearChange::Remove { position: 2 },
        YearChange::Finish { position: 2 },
        YearChange::Reopen,
        YearChange::StillNeeds {
            position: 0,
            lessons: 0,
        },
        YearChange::StillNeeds {
            position: 0,
            lessons: 201,
        },
        YearChange::Rate { rate: Some(0) },
        YearChange::Rate { rate: Some(41) },
        YearChange::TakeOver { class: 2 },
    ] {
        let text = format!("{refused:?}");
        assert_eq!(
            change(&calendar, &now, refused),
            Err(Problem::PlanInvalid),
            "{text}"
        );
    }
    assert_eq!(titles(), ["A 1 2", "B neu 5"]);
    for number in 2..MAX_SEQUENCES {
        change(&calendar, &now, added(&number.to_string(), 1)).unwrap();
    }
    assert_eq!(
        change(&calendar, &now, added("Zu viel", 1)),
        Err(Problem::PlanInvalid)
    );

    change(&calendar, &now, YearChange::Discard).unwrap();
    let plan = plan_of(&calendar, 1, &now);
    assert_eq!((plan.number, plan.sequences.len()), (None, 0));
}

/// Neither the teacher nor another chat overwrites what they have not seen.
#[test]
fn an_old_number_changes_nothing() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    let seen_by = |seen: Option<u32>, wanted: YearChange| {
        calendar.change_year(1, now.day, STATE, &now, seen, wanted)
    };
    seen_by(None, added("A", 2)).unwrap();
    let first = plan_of(&calendar, 1, &now).number;
    assert_eq!(seen_by(None, added("B", 2)), Err(Problem::PlanChanged));
    seen_by(first, added("B", 2)).unwrap();
    for wanted in [
        added("C", 2),
        YearChange::Remove { position: 0 },
        YearChange::Discard,
    ] {
        assert_eq!(seen_by(first, wanted), Err(Problem::PlanChanged));
    }
    let second = plan_of(&calendar, 1, &now);
    assert_eq!(second.sequences.len(), 2);
    seen_by(second.number, YearChange::Discard).unwrap();
    // A plan that is gone does not come back either, and its number is never given again.
    assert_eq!(
        seen_by(second.number, added("C", 2)),
        Err(Problem::PlanChanged)
    );
    seen_by(None, added("C", 2)).unwrap();
    assert!(plan_of(&calendar, 1, &now).number > second.number);
}

#[test]
fn nothing_but_the_teacher_changes_the_plan() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    change(&calendar, &now, added("A", 2)).unwrap();
    change(&calendar, &now, added("B", 27)).unwrap();
    let stored = || {
        calendar
            .with(|store| read(store, 1, day("2026-08-01")))
            .unwrap()
    };
    let before = stored();
    assert_eq!(balance(&calendar, &now), Some((29, 29, false)));
    let weekly = calendar.week(STATE, now.day).unwrap().weekly[0].id;
    calendar
        .change_lesson(weekly, "2027-01-11", Some(LessonChange::Cancelled))
        .unwrap();
    free(&calendar, "Fasching", None, "2027-02-08", "2027-02-12");
    assert_eq!(balance(&calendar, &now), Some((27, 29, false)));
    assert_eq!(
        shown(&calendar, &now)[0],
        "A Current 0/2 2027-01-18 2027-01-25"
    );
    shown(&calendar, &at("2027-07-31", "12:00"));
    calendar.delete_weekly(weekly).unwrap();
    assert_eq!(balance(&calendar, &now), None);
    assert_eq!(stored(), before);
}

#[test]
fn each_class_and_each_school_year_has_its_own_plan() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    let next = day("2027-09-01");
    change(&calendar, &now, added("A", 2)).unwrap();
    change(&calendar, &now, YearChange::Rate { rate: Some(3) }).unwrap();
    change(
        &calendar,
        &at("2027-01-11", "09:00"),
        YearChange::Finish { position: 0 },
    )
    .unwrap();
    let plan_next = calendar.change_year(1, next, STATE, &now, None, added("Nächstes Jahr", 5));
    plan_next.unwrap();
    assert_eq!(plan_of(&calendar, 1, &now).sequences.len(), 1);
    assert_eq!(plan_of(&calendar, 2, &now).number, None);
    // Nothing has begun in a year that comes.
    let shown = calendar.year_plan(1, next, STATE, &now).unwrap();
    assert_eq!(shown.year, "2027-08-01");
    assert_eq!(shown.sequences[0].state, SequenceState::Coming);
    let more = YearChange::StillNeeds {
        position: 0,
        lessons: 2,
    };
    let refused = calendar.change_year(1, next, STATE, &now, shown.number, more);
    assert_eq!(refused, Err(Problem::PlanInvalid));
    let of_first = calendar.planned_years(1, now.day).unwrap();
    assert_eq!(
        of_first,
        (vec![1], vec!["2026-08-01".into(), "2027-08-01".into()])
    );

    // Another class only takes over what is true there as well.
    let take = |seen| {
        calendar.change_year(
            2,
            now.day,
            STATE,
            &now,
            seen,
            YearChange::TakeOver { class: 1 },
        )
    };
    take(None).unwrap();
    let taken = plan_of(&calendar, 2, &now);
    assert_eq!(taken.sequences[0].details, details("A", 2));
    assert_eq!(taken.sequences[0].state, SequenceState::Current);
    assert_eq!(taken.rate, None);
    assert_eq!(take(taken.number), Err(Problem::PlanInvalid));

    calendar.forget_class(1).unwrap();
    assert_eq!(plan_of(&calendar, 1, &now).number, None);
    assert_eq!(
        calendar.planned_years(1, now.day).unwrap(),
        (vec![2], vec![])
    );
    let left = calendar.with(|store| {
        Ok(
            store.query_row("SELECT count(*) FROM sequences", [], |row| {
                row.get::<_, u32>(0)
            })?,
        )
    });
    assert_eq!(left, Ok(1));
}

/// The school year that the calendar shows on this day.
fn whole(calendar: &Calendar, now: &Now) -> WholeYear {
    calendar.whole_year(None, STATE, now).unwrap()
}

#[test]
fn the_calendar_shows_the_plans_of_all_classes_in_one_school_year() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    let nothing = whole(&calendar, &now);
    assert_eq!(nothing.year, "2026-08-01");
    assert_eq!(nothing.last, "2027-07-31");
    assert_eq!(nothing.plans, []);
    assert!(nothing.knows_holidays);
    // Those in the summer after it belong to the next one, and those for other schools to none.
    free(
        &calendar,
        "Anderswo",
        Some("berufliche Schulen"),
        "2027-03-01",
        "2027-03-05",
    );
    let names = |year: WholeYear| -> Vec<String> {
        year.holidays.into_iter().map(|one| one.first).collect()
    };
    assert_eq!(names(whole(&calendar, &now)), ["2026-08-01", "2026-12-24"]);

    change(&calendar, &now, added("Klima", 3)).unwrap();
    // This class has no timetable, so only the number of its lessons is there.
    let details = details("Brüche", 5);
    let add = YearChange::Add { details };
    let other = calendar.change_year(2, now.day, STATE, &now, None, add);
    other.unwrap();
    let plans = whole(&calendar, &now).plans;
    assert_eq!(
        plans.iter().map(|one| one.class).collect::<Vec<_>>(),
        [1, 2]
    );
    // As on the page of the class itself.
    for PlanOfClass { class, sequences } in plans {
        assert_eq!(sequences, plan_of(&calendar, class, &now).sequences);
    }
    assert_eq!(whole(&calendar, &now).plans[1].sequences[0].first, None);

    // A plan belongs to its school year, whichever one is asked for.
    let next = calendar.whole_year(Some(day("2027-08-01")), STATE, &now);
    let next = next.unwrap();
    assert_eq!((next.year.as_str(), next.plans), ("2027-08-01", vec![]));
    let again = calendar.whole_year(Some(day("2027-07-31")), STATE, &at("2027-09-20", "07:00"));
    assert_eq!(again.unwrap().plans.len(), 2);
}

#[test]
fn in_the_summer_holidays_the_calendar_shows_the_next_school_year() {
    let (_data, calendar) = calendar();
    let year = |day: &str| whole(&calendar, &at(day, "07:00")).year;
    // Without the holidays only the day counts.
    assert!(!whole(&calendar, &at("2027-07-20", "07:00")).knows_holidays);
    assert_eq!(year("2027-07-31"), "2026-08-01");
    assert_eq!(year("2027-08-01"), "2027-08-01");
    free(&calendar, "Pfingstferien", None, "2027-05-18", "2027-05-29");
    free(&calendar, "Sommerferien", None, "2027-07-19", "2027-08-31");
    assert_eq!(year("2027-05-20"), "2026-08-01");
    assert_eq!(year("2027-07-18"), "2026-08-01");
    for day in ["2027-07-19", "2027-07-31", "2027-08-01", "2027-09-01"] {
        assert_eq!(year(day), "2027-08-01", "{day}");
    }
    // The holidays were only loaded up to July 2028.
    let later = calendar.whole_year(Some(day("2028-08-01")), STATE, &at("2027-09-01", "07:00"));
    assert!(!later.unwrap().knows_holidays);
}

fn new_year(sequences: &[(&str, u16, bool)], rate: Option<u8>) -> NewYear {
    let new = |(title, lessons, is_over): &(&str, u16, bool)| NewSequence {
        details: details(title, *lessons),
        is_over: *is_over,
    };
    NewYear {
        sequences: sequences.iter().map(new).collect(),
        rate,
    }
}

#[test]
fn the_agent_keeps_what_is_finished_and_stores_a_plan_once() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    let store = |call: &str, seen: Option<u32>, new: &NewYear, now: &Now| {
        let by = AgentCall {
            chat: "chat",
            call,
            class: Some(1),
        };
        match calendar.planned_by(&by).unwrap() {
            Some(done) => Some(done),
            None => {
                let stored = calendar.store_year(&by, (1, now.day), STATE, now, seen, new);
                stored.unwrap()
            }
        }
        .is_some()
    };
    // The class has done the first one before there was a plan. Its lessons are not those that still come.
    let first = new_year(
        &[("Alt", 12, true), ("A", 3, false), ("B", 20, false)],
        None,
    );
    let tried = calendar.try_year(1, now.day, STATE, &now, &first).unwrap();
    let expected = Balance {
        coming: 29,
        needed: 23,
        is_estimate: false,
    };
    assert_eq!(tried.balance, Some(expected));
    assert_eq!(plan_of(&calendar, 1, &now).number, None);
    assert!(store("1", None, &first, &now));
    let plan = plan_of(&calendar, 1, &now);
    assert_eq!(plan.balance, Some(expected));
    assert_eq!(
        shown(&calendar, &now)[0],
        "Alt Finished 12/12 2026-10-05 2026-12-21"
    );
    // The same call again, as after a crash, also when the teacher has deleted the plan since.
    assert!(store("1", None, &first, &now));
    assert_eq!(plan_of(&calendar, 1, &now).number, plan.number);
    change(&calendar, &now, YearChange::Discard).unwrap();
    assert!(store("1", None, &first, &now));
    assert_eq!(plan_of(&calendar, 1, &now).number, None);

    assert!(store("2", None, &first, &now));
    let later = at("2027-01-18", "09:00");
    let seen = plan_of(&calendar, 1, &later).number;
    // Without a word about what is over, the lessons since then still belong to the first new one.
    let second = new_year(&[("A", 5, false), ("C", 4, false)], Some(3));
    let tried = calendar
        .try_year(1, later.day, STATE, &later, &second)
        .unwrap();
    assert_eq!(tried.sequences[1].had, 2);
    // Somebody has changed the plan in between.
    change(&calendar, &later, added("D", 1)).unwrap();
    assert!(!store("3", seen, &second, &later));
    assert_eq!(plan_of(&calendar, 1, &later).sequences.len(), 4);
    let seen = plan_of(&calendar, 1, &later).number;
    // The refused call was not used up.
    assert!(store("3", seen, &second, &later));
    assert_eq!(
        shown(&calendar, &later),
        [
            "Alt Finished 12/12 2026-10-05 2026-12-21",
            "A Current 2/5 2027-01-11 2027-02-08",
            "C Coming 0/4 2027-02-15 2027-03-08",
        ]
    );
    assert_eq!(plan_of(&calendar, 1, &later).rate, Some(3));
    // One that is over now counts as if the teacher had clicked it.
    let seen = plan_of(&calendar, 1, &later).number;
    let third = new_year(&[("A", 5, true), ("C", 4, false)], None);
    assert!(store("4", seen, &third, &later));
    assert_eq!(
        shown(&calendar, &later)[1..],
        [
            "A Finished 2/2 2027-01-11 2027-01-18",
            "C Current 0/4 2027-01-25 2027-02-15",
        ]
    );
    assert_eq!(plan_of(&calendar, 1, &later).rate, Some(3));

    // With its chat the calls go too.
    calendar.forget_chat("chat").unwrap();
    let left = calendar.with(|store| {
        Ok(
            store.query_row("SELECT count(*) FROM plan_changes", [], |row| {
                row.get::<_, u32>(0)
            })?,
        )
    });
    assert_eq!(left, Ok(0));
}

#[test]
fn a_plan_of_the_agent_is_taken_back_until_somebody_changes_it() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "07:00");
    let later = at("2027-01-25", "12:00");
    // Another class has one too, and nothing here touches it.
    let foreign = change_of(&calendar, 2, &now, added("Fremd", 7));
    let store = |call: &str, seen: Option<u32>, new: &NewYear, now: &Now| {
        let by = AgentCall {
            chat: "chat",
            call,
            class: None,
        };
        let stored = calendar.store_year(&by, (1, now.day), STATE, now, seen, new);
        stored.unwrap().unwrap()
    };
    let whole = || {
        calendar
            .with(|store| read(store, 1, day("2026-08-01")))
            .unwrap()
    };
    let undo = |change: &Change<RecordedPlan>| {
        let can = calendar.can_undo_year(change.id).unwrap();
        assert_eq!(calendar.undo_year(change.id), Ok(can));
        can
    };

    // The first plan goes as a whole.
    let first = new_year(&[("A", 2, false), ("B", 9, false)], Some(3));
    let entered = store("1", None, &first, &now);
    assert!(entered.before.is_empty());
    assert_eq!(entered.new_rate(), Some(3));
    assert!(undo(&entered));
    assert_eq!(whole(), None);
    assert!(!undo(&entered), "only once");

    // Several changes in a row, back to the plan as it was, with what was finished and when.
    change(&calendar, &now, added("A", 2)).unwrap();
    change(&calendar, &now, added("B", 9)).unwrap();
    change(&calendar, &later, YearChange::Finish { position: 0 }).unwrap();
    let start = whole().unwrap();
    assert_eq!(start.sequences[0].taken, Some(3));
    let second = new_year(&[("B", 12, false), ("C", 4, false)], Some(4));
    let one = store("2", start.number, &second, &later);
    assert_eq!(one.unfinished().0, [details("B", 9)]);
    let third = new_year(&[("C", 4, true), ("B", 12, false)], None);
    let two = store("3", one.outcome().plan.number, &third, &later);
    assert_eq!(two.new_rate(), None);
    let over: Vec<bool> = two.unfinished().1.iter().map(|one| one.is_over).collect();
    assert_eq!(over, [true, false]);
    assert!(!undo(&one), "the later one comes first");
    assert!(undo(&two));
    assert!(undo(&one));
    assert_eq!(whole(), Some(start.clone()));

    // What the teacher does later stays, also when it is only one word, or nothing at all.
    let one = store("4", start.number, &second, &later);
    let noted = SequenceDetails {
        note: "Buch".into(),
        ..details("C", 4)
    };
    let edit = YearChange::Edit {
        position: 2,
        details: noted,
    };
    change(&calendar, &later, edit).unwrap();
    let edited = whole();
    assert!(!undo(&one));
    assert_eq!(whole(), edited);
    let two = store("5", edited.unwrap().number, &third, &later);
    change(&calendar, &later, YearChange::Discard).unwrap();
    assert!(!undo(&two));
    assert_eq!(whole(), None);
    assert_eq!(plan_of(&calendar, 2, &now), foreign);
}

fn change_of(calendar: &Calendar, class: u32, now: &Now, wanted: YearChange) -> YearPlan {
    let changed = calendar.change_year(class, now.day, STATE, now, None, wanted);
    changed.unwrap();
    plan_of(calendar, class, now)
}

#[test]
fn refuses_a_wish_that_cannot_be_a_plan() {
    let many: Vec<_> = (0..41).map(|_| ("A", 1, false)).collect();
    for (sequences, rate, reason) in [
        (vec![], None, "1 to 40 sequences"),
        (many, None, "1 to 40 sequences"),
        (vec![("A", 0, false)], None, "needs 1 to 200"),
        (vec![(" ", 1, false)], None, "needs a title"),
        (
            vec![("A", 1, false), ("B", 1, true)],
            None,
            "Only the first",
        ),
        (
            vec![("A", 1, false)],
            Some(41),
            "half a lesson to 20 lessons",
        ),
        (
            vec![("A", 1, false)],
            Some(0),
            "half a lesson to 20 lessons",
        ),
    ] {
        let refused = new_year(&sequences, rate).checked().unwrap_err();
        assert!(refused.contains(reason), "{refused}");
    }
    // What is finished has room too.
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "09:00");
    change(&calendar, &now, added("Fertig", 1)).unwrap();
    change(&calendar, &now, YearChange::Finish { position: 0 }).unwrap();
    let full = new_year(&vec![("A", 1, false); 40], None);
    let tried = calendar.try_year(1, now.day, STATE, &now, &full);
    assert_eq!(tried, Err(Problem::PlanInvalid));
}

#[test]
fn a_calendar_without_plans_gets_a_place_for_them() {
    let (data, calendar) = mondays();
    drop(calendar);
    let file = data.path().join("calendar.db");
    let store = Connection::open(&file).unwrap();
    let old = "DROP TABLE plans; DROP TABLE sequences; DROP TABLE plan_calls; DROP TABLE todos; DROP TABLE todo_changes; PRAGMA user_version = 5;";
    store.execute_batch(AS_FORMAT_7).unwrap();
    store.execute_batch(old).unwrap();
    drop(store);
    let store = super::super::open(&file, &classes(&[1, 2])).unwrap();
    check(&store).unwrap();
    let count = |table: &str| -> u32 {
        let query = format!("SELECT count(*) FROM {table}");
        store.query_row(&query, [], |row| row.get(0)).unwrap()
    };
    assert_eq!((count("weekly"), count("plans")), (1, 0));
}

#[test]
fn refuses_a_plan_that_the_app_has_not_written() {
    let (_data, calendar) = mondays();
    let now = at("2027-01-11", "09:00");
    change(&calendar, &now, added("A", 3)).unwrap();
    change(
        &calendar,
        &at("2027-01-18", "09:00"),
        YearChange::Finish { position: 0 },
    )
    .unwrap();
    let try_with = |changed: &str| {
        calendar.with(|store| {
            let trial = store.transaction()?;
            trial.execute_batch(changed)?;
            check(&trial)
        })
    };
    assert_eq!(try_with(""), Ok(()));
    for changed in [
        "UPDATE plans SET year = '2026-08-02'",
        "UPDATE plans SET year = 'bald'",
        "UPDATE plans SET begins = 'bald'",
        "UPDATE plans SET begins = '2027-01-11 9:00'",
        "UPDATE plans SET rate = 0",
        "UPDATE plans SET rate = 41",
        "UPDATE plans SET rate = 4000000",
        "UPDATE sequences SET title = ''",
        "UPDATE sequences SET title = ' a'",
        "UPDATE sequences SET lessons = 0",
        "UPDATE sequences SET lessons = 201",
        "UPDATE sequences SET lessons = -1",
        "UPDATE sequences SET ended = 'gestern'",
        "UPDATE sequences SET taken = 0",
        "UPDATE sequences SET plan = 4711",
    ] {
        assert_eq!(
            try_with(changed),
            Err(Problem::CalendarUnavailable),
            "{changed}"
        );
    }
}
