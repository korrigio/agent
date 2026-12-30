//! To-dos by hand and by the agent, and what happens to them when their lesson changes. The days are around today.

use std::sync::Arc;

use super::super::changes::AS_FORMAT_7;
use super::super::timetable::tests::{add_in, calendar, classes, free, monday};
use super::super::{LessonChange, WeeklyDetails};
use super::*;
use crate::key_store::Memory;

const STATE: Option<FederalState> = Some(FederalState::BY);

/// The Monday after so many weeks, and so many days later.
fn day(calendar: &Calendar, weeks: i64, days: i64) -> String {
    let monday = calendar.today().unwrap().monday();
    monday.plus(7 * weeks + days).to_string()
}

fn details(text: &str, day: Option<&str>) -> TodoDetails {
    TodoDetails {
        class: Some(1),
        text: text.into(),
        due: day.map(|day| Due {
            day: day.into(),
            lesson: None,
        }),
        done: None,
    }
}

/// A lesson of class 1 on every Monday, now and in the next years.
fn mondays(calendar: &Calendar) -> u32 {
    let years = calendar.today().unwrap().school_years();
    let added = calendar.with(|store| add_in(store, &monday(), years));
    u32::try_from(added.unwrap()).unwrap()
}

fn all(calendar: &Calendar) -> Vec<ListedTodo> {
    calendar.todos(STATE).unwrap().all
}

/// Like "Kopieren 2027-01-18 Cancelled".
fn shown(calendar: &Calendar) -> Vec<String> {
    let text = |one: ListedTodo| {
        let details = &one.todo.details;
        let mut text = details.text.clone();
        if let Some(day) = details.day() {
            text = text + " " + day;
        }
        if let Some(lesson) = one.lesson {
            text = format!("{text} {lesson:?}");
        }
        if details.done.is_some() {
            text += " done";
        }
        text
    };
    all(calendar).into_iter().map(text).collect()
}

fn id(calendar: &Calendar, text: &str) -> u32 {
    let all = all(calendar);
    let one = all.iter().find(|one| one.todo.details.text == text);
    one.unwrap().todo.id
}

fn write(text: &str, day: Option<&str>) -> TodoWish {
    TodoWish::Write {
        replaces: None,
        class: Some(1),
        text: text.into(),
        day: day.map(str::to_owned),
        with_lesson: Some(false),
    }
}

fn for_lesson(text: &str, day: &str) -> TodoWish {
    TodoWish::Write {
        replaces: None,
        class: Some(1),
        text: text.into(),
        day: Some(day.into()),
        with_lesson: Some(true),
    }
}

fn agent(
    calendar: &Calendar,
    call: &str,
    wishes: &[TodoWish],
) -> Result<Change<Todo>, TodosNotChanged> {
    let by = AgentCall {
        chat: "chat",
        call,
        class: Some(1),
    };
    calendar.change_todos(&by, STATE, wishes).unwrap()
}

fn change_lesson(calendar: &Calendar, lesson: u32, day: &str, change: Option<LessonChange>) {
    calendar.change_lesson(lesson, day, change).unwrap();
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
fn a_todo_is_tidied_and_checked() {
    let tidied = details("  Raum\n buchen ", Some(" 2027-01-18 ")).checked();
    assert_eq!(tidied, Ok(details("Raum buchen", Some("2027-01-18"))));
    let with = |class, lesson| TodoDetails {
        class,
        due: Some(Due {
            day: "2027-01-18".into(),
            lesson: Some(lesson),
        }),
        ..details("a", None)
    };
    let done = TodoDetails {
        done: Some("gestern".into()),
        ..details("a", None)
    };
    for (wrong, reason) in [
        (details(" \n", None), "this one has 0"),
        (details(&"ä".repeat(201), None), "this one has 201"),
        (details("a", Some("2027-02-29")), "is no day"),
        (done, "is no day"),
        (
            with(Some(1), Part::Date { id: 1 }),
            "only belong to a lesson",
        ),
        (with(None, Part::Program { id: 1 }), "Only a class"),
    ] {
        let refused = wrong.checked().unwrap_err();
        assert!(refused.contains(reason), "{refused}");
    }
    assert!(details(&"ä".repeat(200), None).checked().is_ok());
    assert!(with(Some(1), Part::Program { id: 1 }).checked().is_ok());
}

#[test]
fn the_teacher_enters_changes_ticks_and_deletes() {
    let (_data, calendar) = calendar();
    let (soon, later) = (day(&calendar, 1, 0), day(&calendar, 2, 0));
    for (text, day) in [
        ("Irgendwann", None),
        ("Zuletzt", Some(&*later)),
        ("Zuerst", Some(&*soon)),
        ("Danach", Some(&*soon)),
        ("Auch irgendwann", None),
    ] {
        calendar.write_todo(None, details(text, day)).unwrap();
    }
    let texts = || -> Vec<String> {
        let all = all(&calendar).into_iter();
        all.map(|one| one.todo.details.text).collect()
    };
    let order = [
        "Zuerst",
        "Danach",
        "Zuletzt",
        "Irgendwann",
        "Auch irgendwann",
    ];
    assert_eq!(texts(), order);

    // It stays where it was, with another number.
    let old = id(&calendar, "Zuerst");
    let new = details("Als Erstes", Some(&soon));
    calendar.write_todo(Some(old), new.clone()).unwrap();
    assert_eq!(texts()[0], "Als Erstes");
    let late = calendar.write_todo(Some(old), details("Zu spät", None));
    assert_eq!(late, Err(Problem::TodoChanged));
    assert_eq!(calendar.delete_todo(old), Err(Problem::TodoChanged));
    let now = id(&calendar, "Als Erstes");
    calendar.write_todo(Some(now), new.clone()).unwrap();
    assert_eq!(id(&calendar, "Als Erstes"), now, "nothing was different");
    assert_eq!(
        calendar.write_todo(Some(now), details("", None)),
        Err(Problem::TodoInvalid)
    );

    // What is done is still shown for a month.
    let done = |days: i64| TodoDetails {
        done: Some(calendar.today().unwrap().plus(-days).to_string()),
        ..new.clone()
    };
    calendar.write_todo(Some(now), done(30)).unwrap();
    assert_eq!(shown(&calendar)[0], format!("Als Erstes {soon} done"));
    calendar
        .write_todo(Some(id(&calendar, "Als Erstes")), done(31))
        .unwrap();
    assert_eq!(texts(), order[1..]);
    calendar.delete_todo(id(&calendar, "Danach")).unwrap();
    assert_eq!(texts(), order[2..]);
}

#[test]
fn a_todo_moves_with_its_lesson_and_stays_when_there_is_none() {
    let (_data, calendar) = calendar();
    let lesson = mondays(&calendar);
    let (monday, thursday) = (day(&calendar, 1, 0), day(&calendar, 1, 3));
    agent(&calendar, "1", &[for_lesson("Kopieren", &monday)]).unwrap();
    let number = id(&calendar, "Kopieren");
    let is = |expected: String| {
        assert_eq!(shown(&calendar), [format!("Kopieren {expected}")]);
        // Nobody who has it open is refused because of its lesson.
        assert_eq!(id(&calendar, "Kopieren"), number);
    };
    is(format!("{monday} TakesPlace"));
    change_lesson(&calendar, lesson, &monday, Some(LessonChange::Cancelled));
    is(format!("{monday} Cancelled"));
    change_lesson(&calendar, lesson, &monday, moved(&thursday));
    is(format!("{thursday} TakesPlace"));
    assert_eq!(calendar.can_undo_todos(1), Ok(true));
    change_lesson(&calendar, lesson, &monday, None);
    is(format!("{monday} TakesPlace"));

    // Holidays take it out, and later it is back.
    free(&calendar, "Ferien", None, &monday, &thursday);
    is(format!("{monday} Gone"));
    let ended = calendar.with(|store| Ok(store.execute("DELETE FROM holidays", [])?));
    ended.unwrap();
    is(format!("{monday} TakesPlace"));

    // On another weekday from now on.
    let on_tuesday = WeeklyDetails {
        weekday: 2,
        ..super::super::timetable::tests::monday()
    };
    calendar
        .write_weekly(Some(lesson), on_tuesday.clone())
        .unwrap();
    let tuesday = day(&calendar, 1, 1);
    is(format!("{tuesday} TakesPlace"));
    // The lesson of another class is not its lesson, and the last day that was known stays.
    let of_other = WeeklyDetails {
        class: 2,
        ..on_tuesday.clone()
    };
    calendar.write_weekly(Some(lesson), of_other).unwrap();
    is(format!("{tuesday} Gone"));
    calendar.write_weekly(Some(lesson), on_tuesday).unwrap();
    is(format!("{tuesday} TakesPlace"));
    calendar.delete_weekly(lesson).unwrap();
    is(format!("{tuesday} Gone"));
}

#[test]
fn a_todo_follows_a_lesson_of_the_timetable_program() {
    let (_data, calendar) = calendar();
    let (monday, friday) = (day(&calendar, 1, 0), day(&calendar, 1, 4));
    let run = |query: &str| {
        let done = calendar.with(|store| Ok(store.execute_batch(query)?));
        done.unwrap();
    };
    run(&format!(
        "INSERT INTO kinds VALUES ('Geo', 'class', 1);
         INSERT INTO lessons (id, kind, key, day, begins, ends, room, cancelled)
         VALUES (5, 'Geo', '', '{monday}', '08:00', '08:45', '', 0)"
    ));
    agent(&calendar, "1", &[for_lesson("Kopieren", &monday)]).unwrap();
    run(&format!("UPDATE lessons SET day = '{friday}'"));
    assert_eq!(shown(&calendar), [format!("Kopieren {friday} TakesPlace")]);
    run("UPDATE lessons SET cancelled = 1");
    assert_eq!(shown(&calendar), [format!("Kopieren {friday} Cancelled")]);
    // The timetable was removed.
    run("DELETE FROM lessons; DELETE FROM kinds");
    assert_eq!(shown(&calendar), [format!("Kopieren {friday} Gone")]);
}

#[test]
fn the_agent_takes_the_first_lesson_of_the_day_that_takes_place() {
    let (_data, calendar) = calendar();
    let early = mondays(&calendar);
    let years = calendar.today().unwrap().school_years();
    let at_ten = WeeklyDetails {
        begins: "10:00".into(),
        ends: "10:45".into(),
        ..monday()
    };
    let of_other = WeeklyDetails {
        class: 2,
        begins: "07:00".into(),
        ..monday()
    };
    let added = calendar.with(|store| {
        add_in(store, &of_other, years)?;
        add_in(store, &at_ten, years)
    });
    let late = u32::try_from(added.unwrap()).unwrap();
    let monday = day(&calendar, 1, 0);
    let lesson = |change: Change<Todo>| change.after[0].details.due.clone().unwrap().lesson;
    let part = |id| Part::Weekly {
        id,
        day: monday.clone(),
    };
    let first = agent(&calendar, "1", &[for_lesson("a", &monday)]).unwrap();
    assert_eq!(lesson(first), Some(part(early)));
    change_lesson(&calendar, early, &monday, Some(LessonChange::Cancelled));
    let second = agent(&calendar, "2", &[for_lesson("b", &monday)]).unwrap();
    assert_eq!(lesson(second), Some(part(late)));

    let tuesday = day(&calendar, 1, 1);
    let none = agent(&calendar, "3", &[for_lesson("c", &tuesday)]);
    assert_eq!(none, Err(TodosNotChanged::NoLesson(tuesday)));
    let no_day = TodoWish::Write {
        replaces: None,
        class: Some(1),
        text: "c".into(),
        day: None,
        with_lesson: Some(true),
    };
    assert!(matches!(
        agent(&calendar, "4", &[no_day]),
        Err(TodosNotChanged::Wrong(_))
    ));
}

#[test]
fn another_wording_keeps_the_lesson_and_another_day_does_not() {
    let (_data, calendar) = calendar();
    let lesson = mondays(&calendar);
    let (monday, tuesday) = (day(&calendar, 1, 0), day(&calendar, 1, 1));
    agent(&calendar, "1", &[for_lesson("Karten", &monday)]).unwrap();
    // Also when the lesson is not there any more.
    calendar.delete_weekly(lesson).unwrap();
    let change = |call: &str, text: &str, day: &str, with_lesson| {
        let wish = TodoWish::Write {
            replaces: Some(all(&calendar)[0].todo.id),
            class: Some(1),
            text: text.into(),
            day: Some(day.into()),
            with_lesson,
        };
        agent(&calendar, call, &[wish]).unwrap();
        shown(&calendar).remove(0)
    };
    let expected = format!("Karten kopieren {monday} Gone");
    assert_eq!(change("2", "Karten kopieren", &monday, None), expected);
    let expected = format!("Karten kopieren {tuesday}");
    assert_eq!(change("3", "Karten kopieren", &tuesday, None), expected);

    let lesson = mondays(&calendar);
    agent(&calendar, "4", &[for_lesson("Globus", &monday)]).unwrap();
    let expected = format!("Globus {monday}");
    assert_eq!(change("5", "Globus", &monday, Some(false)), expected);
    calendar.delete_weekly(lesson).unwrap();
}

#[test]
fn one_call_does_everything_or_nothing_and_only_once() {
    let (data, calendar) = calendar();
    let soon = day(&calendar, 1, 0);
    let steps = [write("Liste holen", Some(&soon)), write("Brief", None)];
    let entered = agent(&calendar, "1", &steps).unwrap();
    assert_eq!((entered.before.len(), entered.after.len()), (0, 2));
    drop(calendar);
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1, 2])).unwrap();
    assert_eq!(agent(&calendar, "1", &steps).unwrap(), entered);
    let both = [format!("Liste holen {soon}"), "Brief".into()];
    assert_eq!(shown(&calendar), both);

    let known = id(&calendar, "Brief");
    let foreign = TodoDetails {
        class: Some(2),
        ..details("Fremdes", None)
    };
    calendar.write_todo(None, foreign).unwrap();
    let foreign = id(&calendar, "Fremdes");
    let delete = TodoWish::Delete { id: known };
    let tick = |id, is_done| TodoWish::Tick { id, is_done };
    let replace = |replaces, text: &str| TodoWish::Write {
        replaces: Some(replaces),
        class: Some(1),
        text: text.into(),
        day: None,
        with_lesson: Some(false),
    };
    let before = shown(&calendar);
    let is_known = |refused: TodosNotChanged| matches!(refused, TodosNotChanged::Known(_));
    for (call, wrong) in [
        TodoWish::Delete { id: foreign },
        tick(foreign, true),
        replace(foreign, "Meins"),
        tick(4711, true),
    ]
    .into_iter()
    .enumerate()
    {
        let refused = agent(&calendar, &format!("a{call}"), &[delete.clone(), wrong]);
        assert!(
            matches!(refused, Err(TodosNotChanged::Gone(_))),
            "{refused:?}"
        );
    }
    for (call, there) in [
        tick(known, false),
        replace(known, "Brief"),
        write("LISTE HOLEN", Some(&soon)),
    ]
    .into_iter()
    .enumerate()
    {
        let refused = agent(&calendar, &format!("b{call}"), &[write("Neu", None), there]);
        assert!(is_known(refused.unwrap_err()));
    }
    let empty = agent(&calendar, "c", &[write("Neu", None), write(" ", None)]);
    assert!(matches!(empty, Err(TodosNotChanged::Wrong(_))));
    assert_eq!(shown(&calendar), before);
}

#[test]
fn each_call_of_the_agent_is_taken_back_as_a_whole() {
    let (_data, calendar) = calendar();
    let soon = day(&calendar, 1, 0);
    let steps = [
        write("Eins", None),
        write("Zwei", None),
        write("Drei", None),
    ];
    let entered = agent(&calendar, "1", &steps).unwrap();
    let start = shown(&calendar);
    let undo = |change: &Change<Todo>| calendar.undo_todos(change.id);

    let tick = ["Eins", "Drei"].map(|text| TodoWish::Tick {
        id: id(&calendar, text),
        is_done: true,
    });
    let ticked = agent(&calendar, "2", &tick).unwrap();
    assert_eq!(shown(&calendar), ["Eins done", "Zwei", "Drei done"]);
    // Something of the first call was changed since.
    assert_eq!(undo(&entered), Ok(false));
    assert_eq!(undo(&ticked), Ok(true));
    assert_eq!(undo(&ticked), Ok(false));
    assert_eq!(shown(&calendar), start);

    let change = TodoWish::Write {
        replaces: Some(id(&calendar, "Eins")),
        class: Some(1),
        text: "Erstens".into(),
        day: Some(soon.clone()),
        with_lesson: Some(false),
    };
    let changed = agent(&calendar, "3", &[change]).unwrap();
    assert_eq!(shown(&calendar)[0], format!("Erstens {soon}"));
    assert_eq!(undo(&changed), Ok(true));
    assert_eq!(shown(&calendar), start);

    let delete = ["Eins", "Zwei"].map(|text| TodoWish::Delete {
        id: id(&calendar, text),
    });
    let deleted = agent(&calendar, "4", &delete).unwrap();
    assert_eq!(shown(&calendar), ["Drei"]);
    // The teacher has entered one of them again and does not get it twice.
    calendar.write_todo(None, details("eins", None)).unwrap();
    assert_eq!(calendar.can_undo_todos(deleted.id), Ok(false));
    assert_eq!(undo(&deleted), Ok(false));
    calendar.delete_todo(id(&calendar, "eins")).unwrap();
    assert_eq!(undo(&deleted), Ok(true));
    assert_eq!(shown(&calendar), start);
}

/// A chat without a class reaches those of all classes and areas and those that belong to none.
#[test]
fn a_chat_without_a_class_reaches_all_and_the_others_only_their_own() {
    let (_data, calendar) = calendar();
    mondays(&calendar);
    let change = |call: &str, wish: TodoWish| {
        let by = AgentCall {
            chat: "general",
            call,
            class: None,
        };
        calendar.change_todos(&by, STATE, &[wish]).unwrap()
    };
    let to = |replaces, class, text: &str, day: Option<&str>, with_lesson| TodoWish::Write {
        replaces,
        class,
        text: text.into(),
        day: day.map(str::to_owned),
        with_lesson,
    };
    change("1", to(None, None, "Fahrtkosten", None, None)).unwrap();
    let own = id(&calendar, "Fahrtkosten");
    let refused = agent(&calendar, "2", &[TodoWish::Delete { id: own }]);
    assert_eq!(refused, Err(TodosNotChanged::Gone(own)));

    let monday = day(&calendar, 1, 0);
    change(
        "3",
        to(None, Some(1), "Kopieren", Some(&monday), Some(true)),
    )
    .unwrap();
    let of_class = |text: &str| {
        let all = all(&calendar).into_iter();
        let mut all = all.map(|one| one.todo.details);
        let one = all.find(|one| one.text == text).unwrap();
        (one.class, one.due.is_some_and(|due| due.lesson.is_some()))
    };
    assert_eq!(of_class("Kopieren"), (Some(1), true));
    // The lesson is one of the class, so it does not come along to another one.
    let known = Some(id(&calendar, "Kopieren"));
    let moved = change("4", to(known, Some(2), "Kopieren", Some(&monday), None)).unwrap();
    assert_eq!(of_class("Kopieren"), (Some(2), false));
    assert_eq!(calendar.undo_todos(moved.id), Ok(true));
    assert_eq!(of_class("Kopieren"), (Some(1), true));
    let copied = id(&calendar, "Kopieren");
    change(
        "5",
        TodoWish::Tick {
            id: copied,
            is_done: true,
        },
    )
    .unwrap();
    let copied = id(&calendar, "Kopieren");
    change("6", TodoWish::Delete { id: copied }).unwrap();
    assert_eq!(shown(&calendar), ["Fahrtkosten"]);
}

#[test]
fn what_belongs_to_a_class_or_a_chat_goes_with_it() {
    let (data, calendar) = calendar();
    let entered = agent(&calendar, "1", &[write("Kopieren", None)]).unwrap();
    let without = TodoDetails {
        class: None,
        ..details("Fahrtkosten", None)
    };
    calendar.write_todo(None, without).unwrap();
    calendar.forget_chat("chat").unwrap();
    assert_eq!(calendar.can_undo_todos(entered.id), Ok(false));
    assert_eq!(shown(&calendar), ["Kopieren", "Fahrtkosten"]);

    let again = agent(&calendar, "2", &[write("Raum", None)]).unwrap();
    calendar.forget_class(1).unwrap();
    assert_eq!(calendar.can_undo_todos(again.id), Ok(false));
    assert_eq!(shown(&calendar), ["Fahrtkosten"]);

    // The app ended before it could forget the class here.
    agent(&calendar, "3", &[write("Kopieren", None)]).unwrap();
    drop(calendar);
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[2])).unwrap();
    assert_eq!(shown(&calendar), ["Fahrtkosten"]);
}

/// The tables are new in format 7.
#[test]
fn a_calendar_of_format_6_goes_on() {
    let (data, calendar) = calendar();
    mondays(&calendar);
    let old = calendar.with(|store| {
        store.execute_batch(AS_FORMAT_7)?;
        let query = "DROP TABLE todos; DROP TABLE todo_changes; PRAGMA user_version = 6;";
        Ok(store.execute_batch(query)?)
    });
    old.unwrap();
    drop(calendar);
    let calendar = Calendar::new(data.path().into(), Arc::new(Memory::default()));
    calendar.open(&classes(&[1])).unwrap();
    let monday = day(&calendar, 1, 0);
    agent(&calendar, "1", &[for_lesson("Kopieren", &monday)]).unwrap();
    assert_eq!(shown(&calendar), [format!("Kopieren {monday} TakesPlace")]);
}
