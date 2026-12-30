//! The normal week over a school year, with holidays, alternating weeks and what is different for single lessons.

use std::sync::Arc;

use tempfile::TempDir;

use super::super::changes::AS_FORMAT_7;
use super::*;
use crate::calendar::FORMAT;
use crate::files::{Class, ClassKind, Colour};
use crate::key_store::Memory;

fn day(text: &str) -> Day {
    Day::parse(text).unwrap()
}

pub(in crate::calendar) fn classes(ids: &[u32]) -> Vec<Class> {
    let class = |id: &u32| Class {
        id: *id,
        name: format!("Klasse {id}"),
        kind: ClassKind::default(),
        colour: Colour::default(),
        folders: Vec::new(),
    };
    ids.iter().map(class).collect()
}

pub(in crate::calendar) fn calendar() -> (TempDir, Calendar) {
    let data = tempfile::tempdir().unwrap();
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1, 2])).unwrap();
    (data, calendar)
}

/// On Monday from 8:00 to 8:45.
pub(in crate::calendar) fn monday() -> WeeklyDetails {
    WeeklyDetails {
        class: 1,
        weekday: 1,
        number: Some(1),
        begins: "08:00".into(),
        ends: "08:45".into(),
        room: "R 203".into(),
        weeks: Weeks::Every,
    }
}

/// A lesson of the school year 2026/27, whenever the test runs.
pub(in crate::calendar) fn add(calendar: &Calendar, details: &WeeklyDetails) -> u32 {
    let year = (day("2026-08-01"), day("2027-07-31"));
    let added = calendar.with(|store| add_in(store, details, year));
    u32::try_from(added.unwrap()).unwrap()
}

/// The same in any school year.
pub(in crate::calendar) fn add_in(
    store: &Connection,
    details: &WeeklyDetails,
    year: (Day, Day),
) -> Result<i64, Problem> {
    insert(store, details, year)?;
    Ok(store.last_insert_rowid())
}

pub(in crate::calendar) fn free(
    calendar: &Calendar,
    name: &str,
    only: Option<&str>,
    first: &str,
    last: &str,
) {
    let added = calendar.with(|store| {
        let query = "INSERT OR IGNORE INTO states VALUES ('DE-BY', '2026-12-25', '2025-08-01', '2028-07-31')";
        store.execute(query, [])?;
        let query = "INSERT INTO holidays VALUES ('DE-BY', ?, ?, ?, ?, 1)";
        Ok(store.execute(query, params![name, only, first, last])?)
    });
    added.unwrap();
}

/// Lessons with their state, like "2027-01-11 08:00 Held".
fn shown(calendar: &Calendar, first: &str, last: &str) -> Vec<String> {
    let state = Some(FederalState::BY);
    let lessons = calendar.with(|store| lessons(store, state, day(first), day(last)));
    let text = |one: Lesson| format!("{} {} {:?}", one.day, one.begins, one.state);
    lessons.unwrap().into_iter().map(text).collect()
}

fn moved(to: &str) -> Option<LessonChange> {
    Some(LessonChange::Moved {
        day: to.into(),
        begins: "10:00".into(),
        ends: "10:45".into(),
        room: String::new(),
    })
}

#[test]
fn a_lesson_is_there_every_week_of_its_school_year() {
    let (_data, calendar) = calendar();
    add(&calendar, &monday());
    let all = shown(&calendar, "2020-01-01", "2035-01-01");
    assert_eq!(all.len(), 52);
    assert_eq!(all[0], "2026-08-03 08:00 Held");
    assert_eq!(all[51], "2027-07-26 08:00 Held");
    // Over the turn of the year and the change of the clocks it stays on Monday.
    assert_eq!(
        shown(&calendar, "2026-12-28", "2027-01-10"),
        ["2026-12-28 08:00 Held", "2027-01-04 08:00 Held"]
    );
    assert_eq!(
        shown(&calendar, "2027-03-27", "2027-03-30"),
        ["2027-03-29 08:00 Held"]
    );
}

#[test]
fn holidays_take_lessons_out() {
    let (_data, calendar) = calendar();
    add(&calendar, &monday());
    free(
        &calendar,
        "Weihnachtsferien",
        None,
        "2026-12-24",
        "2027-01-08",
    );
    free(
        &calendar,
        "Winterferien",
        Some("allgemeinbildende Schulen"),
        "2027-02-01",
        "2027-02-01",
    );
    free(
        &calendar,
        "Winterferien",
        Some("berufliche Schulen"),
        "2027-02-08",
        "2027-02-08",
    );
    assert_eq!(
        shown(&calendar, "2026-12-14", "2027-02-10"),
        [
            "2026-12-14 08:00 Held",
            "2026-12-21 08:00 Held",
            "2027-01-11 08:00 Held",
            "2027-01-18 08:00 Held",
            "2027-01-25 08:00 Held",
            "2027-02-08 08:00 Held",
        ]
    );
    // Without a state nobody knows the holidays.
    let week = calendar.week(None, day("2026-12-30")).unwrap();
    assert_eq!(week.lessons.len(), 1);
}

#[test]
fn weeks_alternate_also_over_the_turn_of_the_year_and_after_a_swap() {
    let (_data, calendar) = calendar();
    for (weeks, begins) in [(Weeks::A, "08:00"), (Weeks::B, "09:00")] {
        add(
            &calendar,
            &WeeklyDetails {
                weeks,
                begins: begins.into(),
                ends: "09:45".into(),
                ..monday()
            },
        );
    }
    // Any day of the week says it. 2026 has 53 weeks, so the number of the week would not do.
    calendar.set_letter(day("2026-12-16"), Letter::A).unwrap();
    let before = [
        "2026-12-07 09:00 Held",
        "2026-12-14 08:00 Held",
        "2026-12-21 09:00 Held",
        "2026-12-28 08:00 Held",
        "2027-01-04 09:00 Held",
        "2027-01-11 08:00 Held",
    ];
    assert_eq!(shown(&calendar, "2026-12-07", "2027-01-11"), before);

    // After the holidays the school begins with the other one.
    calendar.set_letter(day("2027-01-11"), Letter::B).unwrap();
    assert_eq!(shown(&calendar, "2026-12-07", "2027-01-10"), before[..5]);
    assert_eq!(
        shown(&calendar, "2027-01-11", "2027-01-18"),
        ["2027-01-11 09:00 Held", "2027-01-18 08:00 Held"]
    );
    let letter = |on: &str| calendar.week(None, day(on)).unwrap().letter;
    assert_eq!(letter("2027-01-17"), Some(Letter::B));
    assert_eq!(letter("2027-01-18"), Some(Letter::A));

    // An earlier week counts from there on for all later ones.
    calendar.set_letter(day("2026-12-14"), Letter::B).unwrap();
    assert_eq!(letter("2027-01-11"), Some(Letter::B));
    assert_eq!(letter("2027-01-04"), Some(Letter::A));
}

#[test]
fn a_single_lesson_is_cancelled_or_moved_and_comes_back() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    free(&calendar, "Frei", None, "2027-01-20", "2027-01-20");
    let january = || shown(&calendar, "2027-01-11", "2027-01-25");
    let always = [
        "2027-01-11 08:00 Held",
        "2027-01-18 08:00 Held",
        "2027-01-25 08:00 Held",
    ];
    assert_eq!(january(), always);

    let cancel = Some(LessonChange::Cancelled);
    calendar.change_lesson(id, "2027-01-11", cancel).unwrap();
    // The teacher knows best whether it takes place on a day off.
    calendar
        .change_lesson(id, "2027-01-18", moved("2027-01-20"))
        .unwrap();
    assert_eq!(
        january(),
        [
            "2027-01-11 08:00 Cancelled",
            "2027-01-20 10:00 Moved",
            "2027-01-25 08:00 Held"
        ]
    );
    // It is known by its first day, also in the week to which it was moved.
    calendar
        .change_lesson(id, "2027-01-18", moved("2027-02-02"))
        .unwrap();
    let week = calendar.week(None, day("2027-02-01")).unwrap();
    let there = &week.lessons[1];
    let origin = Origin::Weekly {
        id,
        day: "2027-01-18".into(),
    };
    assert_eq!((&there.origin, &*there.day), (&origin, "2027-02-02"));

    for day in ["2027-01-11", "2027-01-18"] {
        calendar.change_lesson(id, day, None).unwrap();
    }
    assert_eq!(january(), always);

    // On other days there is nothing to change.
    for (id, day) in [
        (id, "2027-01-12"),
        (id, "2027-08-02"),
        (id, "Montag"),
        (id + 1, "2027-01-11"),
    ] {
        let refused = calendar.change_lesson(id, day, Some(LessonChange::Cancelled));
        assert_eq!(refused, Err(Problem::LessonGone), "{day}");
    }
    let refused = calendar.change_lesson(id, "2027-01-11", moved("bald"));
    assert_eq!(refused, Err(Problem::LessonInvalid));
}

#[test]
fn changing_the_normal_week_keeps_what_still_has_its_day() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    calendar
        .change_lesson(id, "2027-01-11", Some(LessonChange::Cancelled))
        .unwrap();
    let later = WeeklyDetails {
        begins: "9:00".into(),
        ends: "9:45".into(),
        room: "  Aula \n 1 ".into(),
        ..monday()
    };
    calendar.write_weekly(Some(id), later).unwrap();
    assert_eq!(
        shown(&calendar, "2027-01-11", "2027-01-18"),
        ["2027-01-11 09:00 Cancelled", "2027-01-18 09:00 Held"]
    );
    let week = calendar.week(None, day("2027-01-11")).unwrap();
    assert_eq!(week.weekly[0].details.room, "Aula 1");

    let tuesday = WeeklyDetails {
        weekday: 2,
        ..monday()
    };
    calendar.write_weekly(Some(id), tuesday).unwrap();
    calendar.write_weekly(Some(id), monday()).unwrap();
    assert_eq!(
        shown(&calendar, "2027-01-11", "2027-01-11"),
        ["2027-01-11 08:00 Held"]
    );

    calendar.delete_weekly(id).unwrap();
    assert_eq!(shown(&calendar, "2026-08-01", "2027-07-31"), [""; 0]);
    assert_eq!(calendar.delete_weekly(id), Err(Problem::LessonGone));
    let gone = calendar.write_weekly(Some(id), monday());
    assert_eq!(gone, Err(Problem::LessonGone));
}

#[test]
fn refuses_what_cannot_be_a_lesson() {
    let (_data, calendar) = calendar();
    let times = |begins: &str, ends: &str| WeeklyDetails {
        begins: begins.into(),
        ends: ends.into(),
        ..monday()
    };
    let weekday = |weekday| WeeklyDetails {
        weekday,
        ..monday()
    };
    let number = |number| WeeklyDetails {
        number: Some(number),
        ..monday()
    };
    let room = "ä".repeat(MAX_ROOM + 1);
    for wrong in [
        times("", "08:45"),
        times("08:00", ""),
        times("08:00", "08:00"),
        times("08:00", "25:00"),
        weekday(0),
        weekday(8),
        number(0),
        number(16),
        WeeklyDetails { room, ..monday() },
    ] {
        let refused = calendar.write_weekly(None, wrong.clone());
        assert_eq!(refused, Err(Problem::LessonInvalid), "{wrong:?}");
    }
    assert_eq!(calendar.week(None, day("2027-01-11")).unwrap().weekly, []);
}

/// What the teacher enters counts for the school year of today, and the first alternating lesson makes this an A week.
#[test]
fn a_new_lesson_counts_from_now_on() {
    let (_data, calendar) = calendar();
    let today = calendar.today().unwrap();
    let every = monday();
    calendar.write_weekly(None, every.clone()).unwrap();
    let week = calendar.week(None, today).unwrap();
    assert_eq!(week.letter, None);
    assert_eq!(week.weekly[0].details, every);
    let weeks = Weeks::B;
    calendar
        .write_weekly(None, WeeklyDetails { weeks, ..every })
        .unwrap();
    let letter = |on| calendar.week(None, on).unwrap().letter;
    assert_eq!(letter(today), Some(Letter::A));
    assert_eq!(letter(today.plus(7)), Some(Letter::B));

    let (first, last) = today.timetable_year();
    let known = calendar.lessons_of(1, None, first, last.plus(400)).unwrap();
    assert_eq!(known.known_until, Some(last.to_string()));
    assert!(known.has_weekly);
    assert!(known.lessons.iter().all(|one| one.day <= last.to_string()));
}

#[test]
fn a_timetable_ends_with_its_school_year() {
    for (today, first, last) in [
        ("2026-08-01", "2026-08-01", "2027-07-31"),
        ("2026-12-25", "2026-08-01", "2027-07-31"),
        ("2027-06-30", "2026-08-01", "2027-07-31"),
        // Many teachers get the next one before the holidays.
        ("2027-07-01", "2026-08-01", "2028-07-31"),
        ("2027-07-31", "2026-08-01", "2028-07-31"),
    ] {
        let year = day(today).timetable_year();
        assert_eq!(year, (day(first), day(last)), "{today}");
    }
}

#[test]
fn each_class_has_its_own_lessons_and_loses_them_with_itself() {
    let (data, calendar) = calendar();
    let id = add(&calendar, &monday());
    add(
        &calendar,
        &WeeklyDetails {
            class: 2,
            weekday: 3,
            ..monday()
        },
    );
    calendar
        .change_lesson(id, "2027-01-11", Some(LessonChange::Cancelled))
        .unwrap();
    let days = |class| {
        let known = calendar.lessons_of(class, None, day("2027-01-11"), day("2027-01-17"));
        let days = known.unwrap().lessons.into_iter().map(|one| one.day);
        days.collect::<Vec<_>>()
    };
    assert_eq!(days(1), ["2027-01-11"]);
    assert_eq!(days(2), ["2027-01-13"]);
    calendar.forget_class(1).unwrap();
    assert_eq!(days(1), [""; 0]);
    let count = |table: &str| {
        let query = format!("SELECT count(*) FROM {table}");
        calendar.with(|store| Ok(store.query_row(&query, [], |row| row.get::<_, u32>(0))?))
    };
    assert_eq!(count("singles"), Ok(0));
    drop(calendar);

    // The app ended before it could forget the other one.
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1])).unwrap();
    assert_eq!(calendar.week(None, day("2027-01-11")).unwrap().weekly, []);
}

#[test]
fn a_calendar_without_lessons_gets_a_place_for_them() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("calendar.db");
    let old = Connection::open(&file).unwrap();
    old.execute_batch(super::super::TABLES).unwrap();
    old.execute_batch(
        "INSERT INTO events VALUES (4, 1, 'exam', 'Globus', '2027-01-18', '2027-01-18', NULL, NULL, '')",
    )
    .unwrap();
    drop(old);
    for _ in 0..2 {
        let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
        calendar.open(&classes(&[1])).unwrap();
        assert_eq!(calendar.overview(None).unwrap().events[0].id, 4);
        add(&calendar, &monday());
    }
    let store = Connection::open(&file).unwrap();
    assert_eq!(format_of(&store), FORMAT);
    let query = "SELECT count(*) FROM weekly";
    let count: u32 = store.query_row(query, [], |row| row.get(0)).unwrap();
    assert_eq!(count, 2);
}

fn format_of(store: &Connection) -> i32 {
    let read = store.pragma_query_value(None, "user_version", |row| row.get(0));
    read.unwrap()
}

/// An older version of the app does not know days without lessons and must not open the store any more.
#[test]
fn a_calendar_of_format_3_gets_the_next_format_and_goes_on() {
    let (data, calendar) = calendar();
    add(&calendar, &monday());
    drop(calendar);
    let store = Connection::open(data.path().join("calendar.db")).unwrap();
    assert_eq!(format_of(&store), FORMAT);
    store.execute_batch(AS_FORMAT_7).unwrap();
    store
        .execute_batch("DROP TABLE chosen; DROP TABLE plans; DROP TABLE sequences; DROP TABLE plan_calls; DROP TABLE todos; DROP TABLE todo_changes; PRAGMA user_version = 3;")
        .unwrap();
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1, 2])).unwrap();
    assert_eq!(format_of(&store), FORMAT);
    assert_eq!(shown(&calendar, "2027-01-11", "2027-01-11").len(), 1);
}

/// A date without lessons.
fn without(
    class: Option<u32>,
    days: (&str, &str),
    times: (Option<&str>, Option<&str>),
) -> EventDetails {
    EventDetails {
        class,
        kind: EventKind::NoLessons,
        title: "Wandertag".into(),
        first: days.0.into(),
        last: days.1.into(),
        begins: times.0.map(str::to_owned),
        ends: times.1.map(str::to_owned),
        note: String::new(),
    }
}

#[test]
fn dates_without_lessons_take_lessons_out() {
    let (_data, calendar) = calendar();
    // On Monday, 2027-01-11: class 1 at 8:00 and 10:00, class 2 at 9:00. On Tuesday class 1 at 8:00.
    let at = |class, weekday, begins: &str| WeeklyDetails {
        class,
        weekday,
        begins: format!("{begins}:00"),
        ends: format!("{begins}:45"),
        ..monday()
    };
    for lesson in [
        at(1, 1, "08"),
        at(1, 1, "10"),
        at(2, 1, "09"),
        at(1, 2, "08"),
    ] {
        add(&calendar, &lesson);
    }
    let (mon, tue) = ("2027-01-11", "2027-01-12");
    let all = ["11 08", "11 09", "11 10", "12 08"];
    for (date, expected) in [
        (
            without(Some(1), (mon, mon), (None, None)),
            &["11 09", "12 08"][..],
        ),
        (without(None, (mon, mon), (None, None)), &["12 08"]),
        (without(None, (mon, tue), (None, None)), &[]),
        (
            without(Some(2), (mon, tue), (None, None)),
            &["11 08", "11 10", "12 08"],
        ),
        // A part of a day. A lesson that is only cut drops out, and one that ends just then does not.
        (
            without(None, (mon, mon), (Some("09:30"), Some("10:00"))),
            &["11 08", "11 10", "12 08"],
        ),
        (
            without(None, (mon, mon), (Some("08:45"), Some("10:01"))),
            &["11 08", "12 08"],
        ),
        (
            without(None, (mon, mon), (Some("09:00"), None)),
            &["11 08", "12 08"],
        ),
        // From Monday at 9:45 to Tuesday at 8:00, and to 8:01.
        (
            without(None, (mon, tue), (Some("09:45"), Some("08:00"))),
            &["11 08", "11 09", "12 08"],
        ),
        (
            without(None, (mon, tue), (Some("09:45"), Some("08:01"))),
            &["11 08", "11 09"],
        ),
        (
            without(None, ("2027-01-13", "2027-01-20"), (None, None)),
            &all,
        ),
        (
            EventDetails {
                kind: EventKind::Other,
                ..without(None, (mon, tue), (None, None))
            },
            &all,
        ),
    ] {
        let case = format!("{date:?}");
        calendar.write(None, date).unwrap();
        let shown = shown(&calendar, mon, "2027-01-17");
        let shown: Vec<_> = shown.iter().map(|one| &one[8..13]).collect();
        assert_eq!(shown, expected, "{case}");
        let id = calendar.overview(None).unwrap().events[0].id;
        calendar.delete(id).unwrap();
    }
    assert_eq!(shown(&calendar, mon, tue).len(), 4, "they come back");
}

#[test]
fn a_lesson_that_was_moved_stays_on_a_day_without_lessons() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    calendar
        .write(
            None,
            without(None, ("2027-01-11", "2027-01-15"), (None, None)),
        )
        .unwrap();
    assert_eq!(shown(&calendar, "2027-01-11", "2027-01-17"), [""; 0]);
    calendar
        .change_lesson(id, "2027-01-11", moved("2027-01-14"))
        .unwrap();
    assert_eq!(
        shown(&calendar, "2027-01-11", "2027-01-17"),
        ["2027-01-14 10:00 Moved"]
    );
}

#[test]
fn only_lessons_by_hand_drop_out() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    calendar
        .change_lesson(id, "2027-01-11", Some(LessonChange::Cancelled))
        .unwrap();
    let put = calendar.with(|store| {
        store.execute_batch(
            "INSERT INTO kinds (name, used, class) VALUES ('Geo 8b', 'class', 1);
             INSERT INTO lessons (kind, key, day, begins, ends, room, cancelled) VALUES
                 ('Geo 8b', '', '2027-01-11', '09:00', '09:45', 'R 1', 0);",
        )?;
        Ok(())
    });
    put.unwrap();
    let (first, last) = ("2027-01-11", "2027-01-11");
    let before = ["2027-01-11 08:00 Cancelled", "2027-01-11 09:00 Held"];
    assert_eq!(shown(&calendar, first, last), before);
    // The one that was cancelled goes as in the holidays, and what the program says stays.
    let date = without(Some(1), (first, last), (None, None));
    calendar.write(None, date).unwrap();
    assert_eq!(shown(&calendar, first, last), before[1..]);
}
