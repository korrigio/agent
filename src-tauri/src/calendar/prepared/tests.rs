//! What is prepared for lessons and exams, and how lessons went. All tests are in the school year 2026/27, whenever they run.

use std::sync::Arc;

use super::super::changes::AS_FORMAT_7;
use super::super::timetable::tests::{add, calendar, classes, free, monday};
use super::super::{
    AgentCall, DateWish, EventDetails, GoesTo, KindChoice, LessonChange, WeeklyDetails, Weeks,
};
use super::*;
use crate::key_store::Memory;

/// Monday, 11 January 2027.
const MONDAY: &str = "2027-01-11";

fn now(day: &str, clock: &str) -> Now {
    Now {
        day: Day::parse(day).unwrap(),
        clock: clock.into(),
    }
}

fn at(weekday: u8, begins: &str, ends: &str) -> WeeklyDetails {
    WeeklyDetails {
        weekday,
        begins: begins.into(),
        ends: ends.into(),
        ..monday()
    }
}

fn of(class: u32, lesson: WeeklyDetails) -> WeeklyDetails {
    WeeklyDetails { class, ..lesson }
}

fn coming(calendar: &Calendar, day: &str, clock: &str) -> Coming {
    let state = Some(FederalState::BY);
    calendar.coming(state, &now(day, clock)).unwrap()
}

/// Like "1 2027-01-11 08:00-08:45 Held": the class, when it is, and its state.
fn text(occasion: &Occasion) -> String {
    let time = |time: &Option<String>| time.clone().unwrap_or_default();
    format!(
        "{} {} {}-{} {:?}",
        occasion.class.unwrap_or_default(),
        occasion.first,
        time(&occasion.begins),
        time(&occasion.ends),
        occasion.state
    )
}

fn texts(planned: &[Planned]) -> Vec<String> {
    planned.iter().map(|one| text(&one.occasion)).collect()
}

/// The lessons that are over, with their remarks.
fn over(coming: &Coming) -> Vec<(String, Option<&str>)> {
    let over = coming.over.iter();
    over.map(|one| {
        let remark = one.remark.as_ref().map(|it| it.text.as_str());
        (text(&one.occasion), remark)
    })
    .collect()
}

fn cancel(calendar: &Calendar, id: u32, day: &str) {
    let change = Some(LessonChange::Cancelled);
    calendar.change_lesson(id, day, change).unwrap();
}

fn weekly(id: u32, day: &str) -> Part {
    Part::Weekly {
        id,
        day: day.into(),
    }
}

fn exam(title: &str, first: &str) -> EventDetails {
    EventDetails {
        class: Some(1),
        kind: EventKind::Exam,
        title: title.into(),
        first: first.into(),
        last: first.into(),
        begins: None,
        ends: None,
        note: String::new(),
    }
}

/// The number of the only date.
fn only_event(calendar: &Calendar) -> u32 {
    let events = calendar.overview(None).unwrap().events;
    assert_eq!(events.len(), 1, "{events:?}");
    events[0].id
}

fn remark(lesson: Part, day: &str, text: &str) -> Remark {
    Remark {
        lesson,
        class: 1,
        day: day.into(),
        begins: "08:00".into(),
        text: text.into(),
    }
}

#[test]
fn shows_today_and_the_next_day_with_a_lesson() {
    let (_data, calendar) = calendar();
    add(&calendar, &at(1, "08:00", "08:45"));
    add(&calendar, &of(2, at(1, "10:00", "10:45")));
    add(&calendar, &at(4, "09:00", "09:45"));
    let monday = [
        "1 2027-01-11 08:00-08:45 Held",
        "2 2027-01-11 10:00-10:45 Held",
    ];
    let thursday = "1 2027-01-14 09:00-09:45 Held";
    // Also what is over today.
    let shown = texts(&coming(&calendar, MONDAY, "09:30").lessons);
    assert_eq!(shown, [monday[0], monday[1], thursday]);
    // A day without lessons, and one minute later the next day has begun.
    let shown = texts(&coming(&calendar, "2027-01-13", "23:59").lessons);
    assert_eq!(shown, [thursday]);
    let shown = texts(&coming(&calendar, "2027-01-14", "00:00").lessons);
    let next = monday.map(|text| text.replace("01-11", "01-18"));
    assert_eq!(shown, [thursday, &next[0], &next[1]]);
    // Over a weekend.
    let shown = texts(&coming(&calendar, "2027-01-16", "12:00").lessons);
    assert_eq!(shown, next);
}

#[test]
fn holidays_and_days_that_are_cancelled_altogether_are_no_school_days() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    free(&calendar, "Ferien", None, "2027-01-12", "2027-01-20");
    cancel(&calendar, id, "2027-01-25");
    let shown = coming(&calendar, MONDAY, "07:00");
    assert_eq!(
        texts(&shown.lessons),
        [
            "1 2027-01-11 08:00-08:45 Held",
            "1 2027-02-01 08:00-08:45 Held"
        ]
    );
    // Today it says so, and what was prepared for it is still there.
    let lesson = [weekly(id, "2027-01-25")];
    calendar.prepare(1, &lesson, "chat", true).unwrap();
    let shown = coming(&calendar, "2027-01-25", "09:00");
    assert_eq!(
        texts(&shown.lessons)[0],
        "1 2027-01-25 08:00-08:45 Cancelled"
    );
    assert_eq!(shown.lessons[0].chats, ["chat"]);
    // It did not take place, so the one before is still the last one.
    assert_eq!(
        over(&shown),
        [("1 2027-01-11 08:00-08:45 Held".to_owned(), None)]
    );
}

#[test]
fn without_a_timetable_there_are_only_exams() {
    let (_data, calendar) = calendar();
    let today = Day::parse(MONDAY).unwrap();
    for (title, days) in [("gestern", -1), ("heute", 0), ("nah", 14), ("fern", 15)] {
        let day = today.plus(days).to_string();
        calendar.write(None, exam(title, &day)).unwrap();
    }
    let trip = EventDetails {
        kind: EventKind::Other,
        ..exam("Ausflug", MONDAY)
    };
    calendar.write(None, trip).unwrap();
    let none = EventDetails {
        class: None,
        ..exam("ohne Klasse", "2027-01-12")
    };
    calendar.write(None, none).unwrap();
    let long = EventDetails {
        last: "2027-01-12".into(),
        ..exam("seit Tagen", "2027-01-08")
    };
    calendar.write(None, long).unwrap();

    let shown = coming(&calendar, MONDAY, "23:00");
    assert_eq!((shown.lessons, shown.over), (vec![], vec![]));
    let titles = shown.exams.iter().map(|one| one.occasion.title.as_deref());
    let titles: Vec<&str> = titles.map(Option::unwrap).collect();
    assert_eq!(titles, ["seit Tagen", "heute", "ohne Klasse", "nah"]);
}

#[test]
fn other_dates_that_are_near_are_beside_the_exams() {
    let (_data, calendar) = calendar();
    for (title, kind, class, first, last) in [
        ("vorbei", EventKind::Other, None, "2027-01-10", "2027-01-10"),
        ("Fahrt", EventKind::NoLessons, Some(1), "2027-01-08", MONDAY),
        (
            "Prüfung",
            EventKind::Exam,
            Some(1),
            "2027-01-12",
            "2027-01-12",
        ),
        (
            "Konferenz",
            EventKind::Other,
            None,
            "2027-01-25",
            "2027-01-25",
        ),
        ("fern", EventKind::Other, None, "2027-01-26", "2027-01-26"),
    ] {
        let date = EventDetails {
            class,
            kind,
            title: title.into(),
            first: first.into(),
            last: last.into(),
            begins: None,
            ends: None,
            note: String::new(),
        };
        calendar.write(None, date).unwrap();
    }
    let shown = coming(&calendar, MONDAY, "23:00");
    let titles: Vec<_> = shown.dates.iter().map(|one| &one.details.title).collect();
    assert_eq!(titles, ["Fahrt", "Konferenz"]);
    assert_eq!(shown.exams.len(), 1);
}

#[test]
fn lessons_that_follow_each_other_are_one() {
    let (_data, calendar) = calendar();
    let first = add(&calendar, &at(1, "08:00", "08:45"));
    let second = add(
        &calendar,
        &WeeklyDetails {
            room: "Sporthalle".into(),
            ..at(1, "09:15", "10:00")
        },
    );
    // One minute more than a break, and another class at the same time.
    let third = add(&calendar, &at(1, "10:31", "11:15"));
    add(&calendar, &of(2, at(1, "08:30", "09:30")));
    let double = "1 2027-01-11 08:00-10:00 Held";
    let (other, late) = (
        "2 2027-01-11 08:30-09:30 Held",
        "1 2027-01-11 10:31-11:15 Held",
    );
    let shown = coming(&calendar, MONDAY, "07:00").lessons;
    assert_eq!(texts(&shown)[..3], [double, other, late]);
    let parts = [weekly(first, MONDAY), weekly(second, MONDAY)];
    assert_eq!(shown[0].occasion.parts, parts);
    assert_eq!(shown[0].occasion.room, "R 203, Sporthalle");
    assert_eq!(shown[2].occasion.parts, [weekly(third, MONDAY)]);

    // It is prepared as one, and what is stored stays when one half is cancelled.
    calendar.prepare(1, &parts, "chat", true).unwrap();
    calendar.set_finished(1, &parts, true).unwrap();
    let shown = &coming(&calendar, MONDAY, "07:00").lessons[0];
    assert!(
        shown.occasion.is_finished && shown.chats == ["chat"],
        "{shown:?}"
    );
    cancel(&calendar, first, MONDAY);
    let shown = coming(&calendar, MONDAY, "07:00").lessons;
    assert_eq!(
        texts(&shown)[..3],
        [
            "1 2027-01-11 08:00-08:45 Cancelled",
            other,
            "1 2027-01-11 09:15-10:00 Held"
        ]
    );
    for one in [&shown[0], &shown[2]] {
        assert!(one.occasion.is_finished && one.chats == ["chat"], "{one:?}");
    }
    // Of two lessons only one is finished, so both together are not.
    calendar.change_lesson(first, MONDAY, None).unwrap();
    calendar.set_finished(1, &parts[..1], false).unwrap();
    assert!(
        !coming(&calendar, MONDAY, "07:00").lessons[0]
            .occasion
            .is_finished
    );
}

#[test]
fn asks_after_a_lesson_until_the_next_one_begins() {
    let (_data, calendar) = calendar();
    add(&calendar, &at(1, "08:00", "08:45"));
    add(&calendar, &at(1, "08:50", "09:35"));
    add(&calendar, &at(1, "13:00", "13:45"));
    add(&calendar, &of(2, at(1, "11:00", "11:45")));
    add(&calendar, &at(4, "09:00", "09:45"));
    let asked = |day: &str, clock: &str| {
        let over = coming(&calendar, day, clock).over.into_iter();
        over.map(|one| text(&one.occasion)).collect::<Vec<_>>()
    };
    let thursday = "1 2027-01-07 09:00-09:45 Held";
    let other = "2 2027-01-04 11:00-11:45 Held";
    let double = "1 2027-01-11 08:00-09:35 Held";
    assert_eq!(asked(MONDAY, "07:59"), [thursday, other]);
    // During it, and in the break within it, there is nothing to say yet.
    assert_eq!(asked(MONDAY, "08:00"), [other]);
    assert_eq!(asked(MONDAY, "08:47"), [other]);
    assert_eq!(asked(MONDAY, "09:34"), [other]);
    assert_eq!(asked(MONDAY, "09:35"), [double, other]);
    // Two lessons of one class on one day are asked for one after the other.
    let other = "2 2027-01-11 11:00-11:45 Held";
    assert_eq!(asked(MONDAY, "12:59"), [other, double]);
    let late = "1 2027-01-11 13:00-13:45 Held";
    assert_eq!(asked(MONDAY, "13:45"), [late, other]);
    // Over days.
    assert_eq!(asked("2027-01-14", "08:59"), [late, other]);
    assert_eq!(asked("2027-01-14", "09:00"), [other]);
}

/// It is found by any lesson of a double one, also when it was written before the other half was known.
#[test]
fn what_was_said_about_a_lesson_counts_for_the_double_lesson() {
    let (_data, calendar) = calendar();
    let second = add(&calendar, &at(1, "08:50", "09:35"));
    let said = remark(weekly(second, MONDAY), MONDAY, " Gut,\n aber  laut. ");
    calendar.write_remark(&said).unwrap();
    add(&calendar, &at(1, "08:00", "08:45"));
    let double = "1 2027-01-11 08:00-09:35 Held";
    let shown = coming(&calendar, MONDAY, "10:00");
    assert_eq!(over(&shown), [(double.into(), Some("Gut, aber laut."))]);
    // When its lesson belongs to another class, the sentence does not go along.
    let other = of(2, at(1, "08:50", "09:35"));
    calendar.write_weekly(Some(second), other).unwrap();
    let shown = coming(&calendar, MONDAY, "10:00");
    assert!(
        shown.over.iter().all(|one| one.remark.is_none()),
        "{shown:?}"
    );
}

#[test]
fn a_double_lesson_ends_where_another_one_begins_and_can_be_moved() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &at(1, "08:00", "08:45"));
    add(&calendar, &at(1, "09:10", "09:55"));
    let double = "1 2027-01-11 08:00-09:55 Held";
    let shown = || texts(&coming(&calendar, MONDAY, "07:00").lessons);
    assert_eq!(shown()[0], double);
    // In the break the teacher has another class, which is cancelled later.
    let other = add(&calendar, &of(2, at(1, "08:45", "09:10")));
    assert_eq!(shown()[0], "1 2027-01-11 08:00-08:45 Held");
    assert_eq!(shown()[2], "1 2027-01-11 09:10-09:55 Held");
    cancel(&calendar, other, MONDAY);
    assert_eq!(shown()[0], double);
    // One half has another time than always.
    let moved = LessonChange::Moved {
        day: MONDAY.into(),
        begins: "10:00".into(),
        ends: "10:45".into(),
        room: String::new(),
    };
    calendar.change_lesson(id, MONDAY, Some(moved)).unwrap();
    assert!(shown().contains(&"1 2027-01-11 09:10-10:45 Moved".to_owned()));
}

#[test]
fn a_remark_is_replaced_cut_off_and_deleted() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let write = |day: &str, text: &str| {
        let remark = remark(weekly(id, day), day, text);
        calendar.write_remark(&remark).unwrap();
    };
    let shown = || {
        let remarks = calendar.remarks(1).unwrap().into_iter();
        remarks.map(|one| (one.day, one.text)).collect::<Vec<_>>()
    };
    let (old, new) = ("2027-01-04", MONDAY);
    write(new, "Lief gut.");
    write(old, "Zu wenig Zeit.");
    write(old, "Aufgabe 3 fehlt noch.");
    write(old, " \n");
    let entry = |day: &str, text: &str| (day.to_owned(), text.to_owned());
    assert_eq!(
        shown(),
        [entry(new, "Lief gut."), entry(old, "Aufgabe 3 fehlt noch.")]
    );
    write(new, &"ä".repeat(MAX_REMARK + 1));
    assert_eq!(shown()[0].1.chars().count(), MAX_REMARK);
    assert_eq!(calendar.remarks(2).unwrap(), []);

    // It does not go with its lesson.
    calendar.delete_weekly(id).unwrap();
    assert_eq!(shown().len(), 2);
    for _ in 0..2 {
        calendar.delete_remark(&weekly(id, new)).unwrap();
        assert_eq!(shown(), [entry(old, "Aufgabe 3 fehlt noch.")]);
    }
}

#[test]
fn what_is_prepared_stays_with_the_same_lesson() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let lesson = [weekly(id, "2027-01-18")];
    // Twice is harmless.
    for _ in 0..2 {
        calendar.prepare(1, &lesson, "eins", true).unwrap();
        calendar.prepare(1, &lesson, "zwei", true).unwrap();
        calendar.set_finished(1, &lesson, true).unwrap();
    }
    let on = |day: &str| {
        let planned = coming(&calendar, day, "07:00").lessons.remove(0);
        let shown = (planned.occasion.first, planned.occasion.is_finished);
        (shown.0, shown.1, planned.chats)
    };
    let kept = |day: &str| (day.to_owned(), true, vec!["eins".to_owned(), "zwei".into()]);
    let empty = |day: &str| (day.to_owned(), false, vec![]);
    assert_eq!(on("2027-01-18"), kept("2027-01-18"));
    assert_eq!(on("2027-01-25"), empty("2027-01-25"));

    // A single lesson that is moved is still the same one.
    let moved = LessonChange::Moved {
        day: "2027-01-20".into(),
        begins: "10:00".into(),
        ends: "10:45".into(),
        room: String::new(),
    };
    calendar
        .change_lesson(id, "2027-01-18", Some(moved))
        .unwrap();
    assert_eq!(on("2027-01-20"), kept("2027-01-20"));
    calendar.change_lesson(id, "2027-01-18", None).unwrap();

    // Every lesson of the normal week is on another day, once later and once earlier.
    for (weekday, day) in [(5, "2027-01-22"), (2, "2027-01-19")] {
        let changed = at(weekday, "08:00", "08:45");
        calendar.write_weekly(Some(id), changed).unwrap();
        assert_eq!(on(day), kept(day));
    }
    // For another class it was not prepared.
    let other = of(2, at(2, "08:00", "08:45"));
    calendar.write_weekly(Some(id), other).unwrap();
    assert_eq!(on("2027-01-19"), empty("2027-01-19"));
    let back = at(2, "08:00", "08:45");
    calendar.write_weekly(Some(id), back).unwrap();

    let lesson = [weekly(id, "2027-01-19")];
    calendar.prepare(1, &lesson, "eins", false).unwrap();
    calendar.set_finished(1, &lesson, false).unwrap();
    assert_eq!(on("2027-01-19").2, ["zwei"]);
    assert!(!on("2027-01-19").1);
    // Without a chat only the changes of the calendar go.
    calendar.set_finished(1, &lesson, true).unwrap();
    calendar.forget_chat("zwei").unwrap();
    assert_eq!(on("2027-01-19"), ("2027-01-19".into(), true, vec![]));
}

#[test]
fn what_is_prepared_for_an_exam_goes_along_with_every_change() {
    let (_data, calendar) = calendar();
    calendar.write(None, exam("Globus", "2027-01-18")).unwrap();
    let id = only_event(&calendar);
    calendar
        .prepare(1, &[Part::Date { id }], "chat", true)
        .unwrap();
    let is_kept = || {
        let exams = coming(&calendar, MONDAY, "07:00").exams;
        exams.len() == 1 && exams[0].chats == ["chat"]
    };
    assert!(is_kept());
    // The teacher changes it.
    let changed = exam("Globus und Karte", "2027-01-19");
    calendar.write(Some(id), changed).unwrap();
    assert!(is_kept());
    // The agent changes it, and that is undone.
    let by = |call| AgentCall {
        chat: "other",
        call,
        class: Some(1),
    };
    let new = |title: &str, day: &str| DateWish {
        replaces: None,
        details: exam(title, day),
    };
    let changed = DateWish {
        replaces: Some(only_event(&calendar)),
        ..new("Karte", "2027-01-20")
    };
    // Also when the same call enters another one.
    let wishes = vec![new("Test", "2027-03-21"), changed];
    let change = calendar.enter(&by("1"), wishes).unwrap().unwrap().change;
    assert!(is_kept());
    assert!(calendar.undo(change.id).unwrap());
    assert!(is_kept());
    // The agent deletes it, and that is undone.
    let known = [only_event(&calendar)].into();
    let change = calendar.delete_all(&by("2"), &known).unwrap().unwrap();
    assert!(coming(&calendar, MONDAY, "07:00").exams.is_empty());
    assert!(calendar.undo(change.id).unwrap());
    assert!(is_kept());
    // A new one that is undone takes nothing from it.
    let wishes = vec![new("Test", "2027-01-21")];
    let change = calendar.enter(&by("3"), wishes).unwrap().unwrap().change;
    assert!(calendar.undo(change.id).unwrap());
    assert!(is_kept());
}

#[test]
fn offers_a_chat_what_comes_and_what_it_already_has() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    add(&calendar, &of(2, at(2, "08:00", "08:45")));
    cancel(&calendar, id, "2027-01-25");
    cancel(&calendar, id, "2027-02-01");
    calendar.write(None, exam("Fern", "2027-06-01")).unwrap();
    calendar.write(None, exam("Vorbei", "2027-01-08")).unwrap();
    let own = [weekly(id, "2026-11-02"), weekly(id, "2027-02-01")];
    calendar.prepare(1, &own, "chat", true).unwrap();
    let offered = |chat: &str| {
        let now = now(MONDAY, "08:45");
        let known = calendar.occasions(1, chat, None, &now).unwrap();
        texts(&known)
    };
    let mut all = offered("chat");
    assert_eq!(all.remove(0), "1 2026-11-02 08:00-08:45 Held");
    // The one of today is over and that of the 25th is cancelled.
    assert_eq!(all.remove(1), "1 2027-02-01 08:00-08:45 Cancelled");
    assert_eq!(all[0], "1 2027-01-18 08:00-08:45 Held");
    assert_eq!(all.last().unwrap(), "1 2027-06-01 - Held");
    assert!(all.iter().all(|one| one.starts_with("1 ")), "{all:?}");
    assert_eq!(offered("other"), all);
}

#[test]
fn a_removed_class_takes_everything_with_it() {
    let (data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let count = |calendar: &Calendar| {
        let count = calendar.with(|store| {
            let query = "SELECT (SELECT count(*) FROM prepared) + (SELECT count(*) FROM chosen), (SELECT count(*) FROM remarks)";
            Ok(store.query_row(query, [], |row| Ok((row.get(0)?, row.get(1)?)))?)
        });
        count.unwrap()
    };
    let fill = |calendar: &Calendar| {
        for class in [1, 2] {
            let lesson = weekly(id, &format!("2027-01-0{class}"));
            let parts = [lesson.clone()];
            calendar.prepare(class, &parts, "chat", true).unwrap();
            calendar.choose(class, &parts, &file("a", 0)).unwrap();
            let remark = Remark {
                class,
                ..remark(lesson, MONDAY, "Gut.")
            };
            calendar.write_remark(&remark).unwrap();
        }
    };
    // These classes have nothing else in the calendar.
    calendar.delete_weekly(id).unwrap();
    fill(&calendar);
    assert_eq!(count(&calendar), (4, 2));
    calendar.forget_class(1).unwrap();
    assert_eq!(count(&calendar), (2, 1));
    // The app ended before the calendar learned about it.
    fill(&calendar);
    drop(calendar);
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[2])).unwrap();
    assert_eq!(count(&calendar), (2, 1));
    assert_eq!(calendar.remarks(1).unwrap(), []);
}

/// A lesson of the timetable program keeps its number, so what is prepared stays there.
#[test]
fn prepares_lessons_of_the_timetable_program() {
    let (_data, calendar) = calendar();
    let put = calendar.with(|store| {
        store.execute_batch(
            "INSERT INTO kinds (name, used) VALUES ('Geo 8b', 'open');
             INSERT INTO lessons (id, kind, key, day, begins, ends, room, cancelled) VALUES
                 (7, 'Geo 8b', '', '2027-01-11', '08:00', '08:45', 'R 1', 0),
                 (8, 'Geo 8b', '', '2027-01-11', '08:45', '09:30', 'R 1', 0);",
        )?;
        Ok(())
    });
    put.unwrap();
    // Without a class it is only in the calendar.
    assert!(coming(&calendar, MONDAY, "07:00").lessons.is_empty());
    let choice = KindChoice {
        name: "Geo 8b".into(),
        goes_to: GoesTo::Class(1),
    };
    calendar.assign_kinds(&[choice]).unwrap();
    let parts = [Part::Program { id: 7 }, Part::Program { id: 8 }];
    calendar.prepare(1, &parts, "chat", true).unwrap();
    let shown = &coming(&calendar, MONDAY, "07:00").lessons;
    assert_eq!(texts(shown), ["1 2027-01-11 08:00-09:30 Held"]);
    assert_eq!(
        (&shown[0].occasion.parts[..], &shown[0].chats[..]),
        (&parts[..], &["chat".to_owned()][..])
    );
    assert_eq!(shown[0].occasion.room, "R 1");
}

#[test]
fn a_calendar_of_format_2_goes_on() {
    let (data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let old = calendar.with(|store| {
        store.execute_batch(AS_FORMAT_7)?;
        store.execute_batch(
            "DROP TABLE prepared; DROP TABLE remarks; DROP TABLE chosen; DROP TABLE plans; DROP TABLE sequences; DROP TABLE plan_calls; DROP TABLE todos; DROP TABLE todo_changes; PRAGMA user_version = 2;",
        )?;
        Ok(())
    });
    old.unwrap();
    drop(calendar);
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1])).unwrap();
    let lesson = [weekly(id, MONDAY)];
    calendar.prepare(1, &lesson, "chat", true).unwrap();
    assert_eq!(
        coming(&calendar, MONDAY, "07:00").lessons[0].chats,
        ["chat"]
    );
}

/// Alternating weeks are only days of the lesson that takes place in them.
#[test]
fn looks_for_the_next_lesson_over_a_week_without_one() {
    let (_data, calendar) = calendar();
    let every_second = WeeklyDetails {
        weeks: Weeks::A,
        ..monday()
    };
    add(&calendar, &every_second);
    let letter = calendar.set_letter(Day::parse(MONDAY).unwrap(), super::super::Letter::A);
    letter.unwrap();
    let shown = coming(&calendar, "2027-01-12", "08:00");
    assert_eq!(texts(&shown.lessons), ["1 2027-01-25 08:00-08:45 Held"]);
}

fn look(calendar: &Calendar, part: &Part, day: &str) -> Result<Look, Problem> {
    let day = Day::parse(day).unwrap();
    calendar.look(part, day, Some(FederalState::BY), &now(MONDAY, "09:00"))
}

/// The lesson before this one, as `text` writes it, and what was said about it.
fn before(calendar: &Calendar, part: &Part, day: &str) -> Option<(String, Option<String>)> {
    let before = look(calendar, part, day).unwrap().before;
    before.map(|(one, remark)| (text(&one.occasion), remark.map(|remark| remark.text)))
}

#[test]
fn finds_the_lesson_before() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let second = add(&calendar, &at(1, "08:45", "09:30"));
    let other = add(&calendar, &of(2, at(1, "07:00", "07:45")));
    free(&calendar, "Ferien", None, "2026-12-21", "2027-01-08");
    let held = |day: &str| format!("1 {day} 08:00-09:30 Held");
    // The first one after the holidays, and what was said about its second half counts for both.
    let said = remark(weekly(second, "2026-12-14"), "2026-12-14", "Zu laut.");
    calendar.write_remark(&said).unwrap();
    assert_eq!(
        before(&calendar, &weekly(id, MONDAY), MONDAY),
        Some((held("2026-12-14"), Some("Zu laut.".into())))
    );
    // Weeks ahead it is the one before it in the timetable, also from the second half.
    let later = weekly(second, "2027-03-15");
    assert_eq!(
        before(&calendar, &later, "2027-03-15"),
        Some((held("2027-03-08"), None))
    );
    // One that is cancelled does not count.
    for lesson in [id, second] {
        cancel(&calendar, lesson, "2027-03-08");
    }
    assert_eq!(
        before(&calendar, &later, "2027-03-15").unwrap().0,
        held("2027-03-01")
    );
    // The first of the school year has none, and the other class is none of them.
    let first = weekly(id, "2026-08-03");
    assert_eq!(before(&calendar, &first, "2026-08-03"), None);
    let foreign = before(&calendar, &weekly(other, MONDAY), MONDAY).unwrap();
    assert_eq!(foreign.0, "2 2026-12-14 07:00-07:45 Held");
}

#[test]
fn looks_at_one_lesson_or_exam() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let lesson = weekly(id, MONDAY);
    calendar
        .write_remark(&remark(lesson.clone(), MONDAY, "Gut."))
        .unwrap();
    let found = look(&calendar, &lesson, MONDAY).unwrap();
    assert!(found.is_over);
    assert_eq!(found.remark.unwrap().text, "Gut.");
    // It is found where it is now.
    let moved = LessonChange::Moved {
        day: "2027-01-13".into(),
        begins: "10:00".into(),
        ends: "10:45".into(),
        room: String::new(),
    };
    calendar.change_lesson(id, MONDAY, Some(moved)).unwrap();
    let found = look(&calendar, &lesson, "2027-01-13").unwrap();
    assert!(!found.is_over);
    assert_eq!(
        text(&found.planned.occasion),
        "1 2027-01-13 10:00-10:45 Moved"
    );
    calendar.delete_weekly(id).unwrap();
    assert_eq!(look(&calendar, &lesson, MONDAY), Err(Problem::LessonGone));

    calendar.write(None, exam("Globus", "2027-01-18")).unwrap();
    let part = Part::Date {
        id: only_event(&calendar),
    };
    let found = look(&calendar, &part, "2027-01-18").unwrap();
    assert_eq!((found.is_over, found.before), (false, None));
    let Part::Date { id } = part else {
        unreachable!()
    };
    let changed = exam("Karte", "2027-01-18");
    calendar.write(Some(id), changed).unwrap();
    assert_eq!(
        look(&calendar, &part, "2027-01-18"),
        Err(Problem::EventChanged)
    );
}

#[test]
fn a_week_has_its_lessons_with_what_is_prepared() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let second = add(&calendar, &at(1, "08:45", "09:30"));
    add(&calendar, &of(2, at(3, "08:00", "08:45")));
    let gone = add(&calendar, &at(5, "08:00", "08:45"));
    cancel(&calendar, gone, "2027-01-15");
    let week = |day: &str| {
        let day = Day::parse(day).unwrap();
        let state = Some(FederalState::BY);
        calendar.planned_week(state, day).unwrap()
    };
    // Only one half is ticked.
    calendar
        .set_finished(1, &[weekly(id, MONDAY)], true)
        .unwrap();
    let shown = week("2027-01-17");
    assert_eq!(
        texts(&shown),
        [
            "1 2027-01-11 08:00-09:30 Held",
            "2 2027-01-13 08:00-08:45 Held",
            "1 2027-01-15 08:00-08:45 Cancelled",
        ]
    );
    assert!(!shown[0].occasion.is_finished);
    calendar
        .set_finished(1, &[weekly(second, MONDAY)], true)
        .unwrap();
    assert!(week(MONDAY)[0].occasion.is_finished);
    free(&calendar, "Ferien", None, "2027-02-08", "2027-02-12");
    assert_eq!(texts(&week("2027-02-10")), Vec::<String>::new());
    assert_eq!(week("2027-06-07").len(), 3);
}

#[test]
fn a_chat_keeps_a_lesson_that_is_far_away() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let far = weekly(id, "2027-04-26");
    calendar.prepare(1, &[far], "chat", true).unwrap();
    let last = |chat: &str| {
        let known = calendar.occasions(1, chat, None, &now(MONDAY, "07:00"));
        texts(&known.unwrap()).pop().unwrap()
    };
    assert_eq!(last("chat"), "1 2027-04-26 08:00-08:45 Held");
    assert_eq!(last("other"), "1 2027-03-08 08:00-08:45 Held");
}

fn file(path: &str, since: u32) -> ChosenPath {
    ChosenPath {
        path: path.into(),
        since,
    }
}

#[test]
fn chosen_files_stay_with_their_lesson_and_exam() {
    let (_data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let second = add(&calendar, &at(1, "08:45", "09:30"));
    let parts = [weekly(id, "2027-01-18"), weekly(second, "2027-01-18")];
    let (one, two) = (file("8b/Globus.pptx", 3), file("8b/Karte.pdf", 4));
    // Twice is harmless, and a file can belong to several lessons.
    for _ in 0..2 {
        calendar.choose(1, &parts, &one).unwrap();
        calendar.choose(1, &parts[1..], &two).unwrap();
        calendar
            .choose(1, &[weekly(id, "2027-01-25")], &two)
            .unwrap();
    }
    let on = |day: &str| {
        let mut lessons = coming(&calendar, day, "07:00").lessons;
        assert_eq!(lessons[0].occasion.first, day);
        lessons.remove(0).files
    };
    assert_eq!(on("2027-01-18"), [one.clone(), two.clone()]);
    assert_eq!(on("2027-01-25"), std::slice::from_ref(&two));
    // The same name later can be another file.
    let later = file("8b/Globus.pptx", 9);
    calendar.choose(1, &parts[..1], &later).unwrap();
    assert_eq!(
        calendar.chosen(1, &parts[..1]).unwrap(),
        [one.clone(), later.clone()]
    );
    calendar.leave_out(1, &parts, &[one, later]).unwrap();
    assert_eq!(on("2027-01-18"), std::slice::from_ref(&two));
    assert!(calendar.chosen(2, &parts).unwrap().is_empty());

    // Another weekday, another class and back.
    calendar.delete_weekly(id).unwrap();
    let on_tuesday = |class| of(class, at(2, "08:45", "09:30"));
    calendar.write_weekly(Some(second), on_tuesday(1)).unwrap();
    assert_eq!(on("2027-01-19"), std::slice::from_ref(&two));
    calendar.write_weekly(Some(second), on_tuesday(2)).unwrap();
    assert_eq!(on("2027-01-19"), []);

    calendar.write(None, exam("Globus", "2027-01-18")).unwrap();
    let old = only_event(&calendar);
    calendar.choose(1, &[Part::Date { id: old }], &two).unwrap();
    let changed = exam("Karte", "2027-01-20");
    calendar.write(Some(old), changed).unwrap();
    assert_eq!(calendar.planned_exams().unwrap()[0].files, [two]);
}

/// The table is new in format 5.
#[test]
fn a_calendar_of_format_4_goes_on() {
    let (data, calendar) = calendar();
    let id = add(&calendar, &monday());
    let lesson = [weekly(id, MONDAY)];
    calendar.prepare(1, &lesson, "chat", true).unwrap();
    let old = calendar.with(|store| {
        store.execute_batch(AS_FORMAT_7)?;
        store.execute_batch("DROP TABLE chosen; DROP TABLE plans; DROP TABLE sequences; DROP TABLE plan_calls; DROP TABLE todos; DROP TABLE todo_changes; PRAGMA user_version = 4;")?;
        Ok(())
    });
    old.unwrap();
    drop(calendar);
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1])).unwrap();
    let globe = file("8b/Globus.pptx", 0);
    calendar.choose(1, &lesson, &globe).unwrap();
    let shown = coming(&calendar, MONDAY, "07:00").lessons.remove(0);
    assert_eq!(
        (shown.chats, shown.files),
        (vec!["chat".to_owned()], vec![globe])
    );
}

#[test]
fn knows_whether_there_is_a_timetable() {
    let (_data, calendar) = calendar();
    assert!(!calendar.has_timetable().unwrap());
    let query = |query: &str| {
        let done = calendar.with(|store| Ok(store.execute(query, [])?));
        done.unwrap();
    };
    add(&calendar, &monday());
    // Whenever the test runs, this year is not over and the other one is.
    query("UPDATE weekly SET last = '2099-07-31'");
    assert!(calendar.has_timetable().unwrap());
    query("UPDATE weekly SET last = '2020-07-31'");
    assert!(!calendar.has_timetable().unwrap());
    query("INSERT INTO source (kind, name, read, others) VALUES ('file', 'a.ics', 0, 0)");
    assert!(calendar.has_timetable().unwrap());
}
