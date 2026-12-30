//! The store of the calendar, and the holidays from a simulated service.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Notify;

use super::holidays::{MAX_ANSWER, is_current, read};
use super::timetable::tests::classes;
use super::*;
use crate::key_store::Memory;

const CLASS: u32 = 1;
const OTHER: u32 = 2;

fn closed(data: &Path, service: &str) -> Calendar {
    Calendar::at(data.into(), Arc::new(Memory::default()), service, None)
}

fn opened(data: &Path, service: &str) -> Calendar {
    let calendar = closed(data, service);
    calendar.open(&classes(&[CLASS, OTHER])).unwrap();
    calendar
}

fn calendar() -> (TempDir, Calendar) {
    let data = tempfile::tempdir().unwrap();
    let calendar = opened(data.path(), "http://127.0.0.1:9");
    (data, calendar)
}

fn details(title: &str, first: &str) -> EventDetails {
    EventDetails {
        class: Some(CLASS),
        kind: EventKind::Exam,
        title: title.into(),
        first: first.into(),
        last: first.into(),
        begins: None,
        ends: None,
        note: String::new(),
    }
}

fn exam() -> EventDetails {
    details("Globus", "2027-01-18")
}

fn all(calendar: &Calendar) -> Vec<CalendarEvent> {
    calendar.overview(None).unwrap().events
}

fn holidays_of(calendar: &Calendar, state: FederalState) -> Option<Holidays> {
    calendar.overview(Some(state)).unwrap().holidays
}

fn titles(calendar: &Calendar) -> Vec<String> {
    let events = all(calendar).into_iter();
    events.map(|event| event.details.title).collect()
}

/// A change of a single date.
#[derive(Clone, Debug, PartialEq)]
struct EventChange {
    id: u32,
    before: Option<CalendarEvent>,
    after: Option<CalendarEvent>,
}

/// What the agent does with a call in a chat of the class: it enters a date, changes one, or deletes one.
fn agent(
    calendar: &Calendar,
    call: &str,
    replaces: Option<u32>,
    details: Option<EventDetails>,
) -> Result<EventChange, NotChanged> {
    one(calendar, by("chat", call, Some(CLASS)), replaces, details)
}

fn by<'a>(chat: &'a str, call: &'a str, class: Option<u32>) -> AgentCall<'a> {
    AgentCall { chat, call, class }
}

fn one(
    calendar: &Calendar,
    by: AgentCall,
    replaces: Option<u32>,
    details: Option<EventDetails>,
) -> Result<EventChange, NotChanged> {
    let change = match details {
        Some(details) => {
            let wish = DateWish { replaces, details };
            calendar.enter(&by, vec![wish]).unwrap()?.change
        }
        None => {
            let dates = replaces.into_iter().collect();
            calendar.delete_all(&by, &dates).unwrap()?
        }
    };
    let only = |list: Vec<CalendarEvent>| {
        assert!(list.len() < 2);
        list.into_iter().next()
    };
    Ok(EventChange {
        id: change.id,
        before: only(change.before),
        after: only(change.after),
    })
}

#[test]
fn a_date_is_tidied_and_checked() {
    let tidied = EventDetails {
        title: "  Fahrt\n nach  Köln ".into(),
        first: "2026-12-30".into(),
        last: "2027-01-02".into(),
        begins: Some("8:00".into()),
        ends: Some("07:30".into()),
        note: " Bus\nam Tor ".into(),
        ..exam()
    }
    .checked()
    .unwrap();
    assert_eq!(tidied.title, "Fahrt nach Köln");
    assert_eq!(tidied.note, "Bus\nam Tor");
    // Over several days the end belongs to the last one.
    assert_eq!(tidied.begins.as_deref(), Some("08:00"));
    assert_eq!(tidied.ends.as_deref(), Some("07:30"));
    let no_times = EventDetails {
        begins: Some(String::new()),
        ends: Some(" ".into()),
        ..exam()
    };
    assert_eq!(no_times.checked().unwrap(), exam());

    let times = |begins: Option<&str>, ends: Option<&str>| EventDetails {
        begins: begins.map(str::to_owned),
        ends: ends.map(str::to_owned),
        ..exam()
    };
    let last = |last: &str| EventDetails {
        last: last.into(),
        ..exam()
    };
    assert!(last("2028-01-18").checked().is_ok(), "a whole year");
    let note = "ä".repeat(MAX_NOTE + 1);
    for (wrong, reason) in [
        (details(" ", "2027-01-18"), "this one has 0"),
        (details(&"ä".repeat(101), "2027-01-18"), "this one has 101"),
        (EventDetails { note, ..exam() }, "this one has 501"),
        (details("Globus", "2027-02-29"), "is no day"),
        (last("nie"), "is no day"),
        (last("2027-01-17"), "must not be before"),
        (last("2028-01-19"), "at most 366 days"),
        (times(None, Some("09:00")), "needs its beginning"),
        (times(Some("08:00"), Some("08:00")), "after the beginning"),
        (times(Some("24:00"), None), "is no time"),
        (times(Some("08:60"), None), "is no time"),
        (times(Some("8"), None), "is no time"),
        (times(Some("08:5"), None), "is no time"),
        (times(Some("+8:00"), None), "is no time"),
    ] {
        let refused = wrong.clone().checked().unwrap_err();
        assert!(refused.contains(reason), "{wrong:?}: {refused}");
    }
    assert!(details(&"ä".repeat(100), "2027-01-18").checked().is_ok());
}

#[test]
fn keeps_the_dates_in_their_order() {
    let (data, calendar) = calendar();
    let at = |title: &str, day: &str, begins: Option<&str>| EventDetails {
        begins: begins.map(str::to_owned),
        ..details(title, day)
    };
    for date in [
        at("Neujahr", "2027-01-01", None),
        at("spät", "2026-12-31", Some("10:00")),
        at("früh", "2026-12-31", Some("08:00")),
        at("ganz", "2026-12-31", None),
    ] {
        calendar.write(None, date).unwrap();
    }
    let without_class = EventDetails {
        class: None,
        kind: EventKind::Other,
        note: "Aula".into(),
        ..details("Konferenz", "2026-10-25")
    };
    calendar.write(None, without_class.clone()).unwrap();
    let expected = ["Konferenz", "ganz", "früh", "spät", "Neujahr"];
    assert_eq!(titles(&calendar), expected);
    drop(calendar);
    let again = opened(data.path(), "");
    assert_eq!(titles(&again), expected);
    assert_eq!(all(&again)[0].details, without_class);
}

#[test]
fn nobody_overwrites_a_change_that_they_have_not_seen() {
    let (_data, calendar) = calendar();
    calendar.write(None, exam()).unwrap();
    let first = all(&calendar)[0].id;
    // Nothing is different, so the number stays.
    calendar.write(Some(first), exam()).unwrap();
    assert_eq!(all(&calendar)[0].id, first);

    let moved = details("Globus", "2027-01-20");
    calendar.write(Some(first), moved.clone()).unwrap();
    let now = all(&calendar);
    assert_eq!(now[0].details, moved);
    assert_ne!(now[0].id, first);
    let late = calendar.write(Some(first), details("Alt", "2027-01-18"));
    assert_eq!(late, Err(Problem::EventChanged));
    assert_eq!(calendar.delete(first), Err(Problem::EventChanged));
    assert_eq!(
        agent(&calendar, "1", Some(first), None),
        Err(NotChanged::Gone(first, now.clone()))
    );
    assert_eq!(
        calendar.write(None, details("", "2027-01-18")),
        Err(Problem::EventInvalid)
    );
    assert_eq!(all(&calendar), now);
    calendar.delete(now[0].id).unwrap();
    assert_eq!(all(&calendar), []);
}

#[test]
fn each_change_of_the_agent_can_be_taken_back_once() {
    let (_data, calendar) = calendar();
    let entered = agent(&calendar, "1", None, Some(exam())).unwrap();
    let id = entered.after.as_ref().unwrap().id;
    assert_eq!(entered.before, None);
    let moved = details("Globus", "2027-01-20");
    let changed = agent(&calendar, "2", Some(id), Some(moved.clone())).unwrap();
    assert_eq!(changed.before, entered.after);
    // What was entered is not there any more like this.
    assert_eq!(calendar.can_undo(entered.id), Ok(false));
    assert_eq!(calendar.undo(entered.id), Ok(false));
    let id = changed.after.as_ref().unwrap().id;
    let deleted = agent(&calendar, "3", Some(id), None).unwrap();
    assert_eq!(deleted.after, None);
    assert_eq!(all(&calendar), []);

    assert_eq!(calendar.can_undo(changed.id), Ok(false));
    assert_eq!(calendar.can_undo(deleted.id), Ok(true));
    assert_eq!(calendar.undo(deleted.id), Ok(true));
    assert_eq!(all(&calendar)[0].details, moved);
    assert_eq!(calendar.can_undo(deleted.id), Ok(false));
    assert_eq!(calendar.undo(deleted.id), Ok(false));
    assert_eq!(all(&calendar).len(), 1);

    let id = all(&calendar)[0].id;
    let changed = agent(&calendar, "4", Some(id), Some(exam())).unwrap();
    assert_eq!(calendar.undo(changed.id), Ok(true));
    assert_eq!(all(&calendar)[0].details, moved);
    let entered = agent(&calendar, "5", None, Some(exam())).unwrap();
    assert_eq!(calendar.undo(entered.id), Ok(true));
    assert_eq!(all(&calendar)[0].details, moved);
    assert_eq!(all(&calendar).len(), 1);
}

#[test]
fn what_the_teacher_did_later_stays() {
    let (_data, calendar) = calendar();
    let moved = details("Globus", "2027-01-20");
    let entered = agent(&calendar, "1", None, Some(exam())).unwrap();
    let id = entered.after.unwrap().id;
    calendar.write(Some(id), moved.clone()).unwrap();
    assert_eq!(calendar.can_undo(entered.id), Ok(false));
    assert_eq!(calendar.undo(entered.id), Ok(false));
    assert_eq!(all(&calendar)[0].details, moved);

    let id = all(&calendar)[0].id;
    let changed = agent(&calendar, "2", Some(id), Some(exam())).unwrap();
    calendar.delete(changed.after.unwrap().id).unwrap();
    assert_eq!(calendar.undo(changed.id), Ok(false));
    assert_eq!(all(&calendar), []);

    // The teacher has entered again what the agent deleted, and does not get it twice.
    calendar.write(None, exam()).unwrap();
    let deleted = agent(&calendar, "3", Some(all(&calendar)[0].id), None).unwrap();
    calendar
        .write(None, details("GLOBUS", "2027-01-18"))
        .unwrap();
    assert_eq!(calendar.can_undo(deleted.id), Ok(false));
    assert_eq!(calendar.undo(deleted.id), Ok(false));
    assert_eq!(titles(&calendar), ["GLOBUS"]);
}

#[test]
fn a_change_of_the_note_alone_can_be_taken_back() {
    let (_data, calendar) = calendar();
    calendar.write(None, exam()).unwrap();
    let noted = EventDetails {
        note: "Kapitel 1.7".into(),
        ..exam()
    };
    let id = all(&calendar)[0].id;
    let changed = agent(&calendar, "1", Some(id), Some(noted.clone())).unwrap();
    assert_eq!(all(&calendar)[0].details, noted);
    assert_eq!(calendar.undo(changed.id), Ok(true));
    assert_eq!(all(&calendar)[0].details, exam());
}

#[test]
fn a_call_that_is_done_again_changes_nothing_more() {
    let (data, calendar) = calendar();
    let entered = agent(&calendar, "1", None, Some(exam())).unwrap();
    let id = entered.after.as_ref().unwrap().id;
    drop(calendar);
    let calendar = opened(data.path(), "");
    let again = agent(&calendar, "1", None, Some(exam())).unwrap();
    assert_eq!(again, entered);
    // Also when the teacher was faster than the chat.
    calendar.delete(id).unwrap();
    let again = agent(&calendar, "1", None, Some(exam())).unwrap();
    assert_eq!(again, entered);
    assert_eq!(all(&calendar), []);

    // The same number of a call in another chat is another call.
    let other = by("another", "1", Some(CLASS));
    let other = one(&calendar, other, None, Some(exam()));
    assert_ne!(other.unwrap().id, entered.id);
    assert_eq!(all(&calendar).len(), 1);
}

#[test]
fn the_agent_enters_nothing_twice() {
    let (_data, calendar) = calendar();
    calendar.write(None, exam()).unwrap();
    let known = all(&calendar)[0].clone();
    let double = EventDetails {
        note: "Noch einmal".into(),
        ..details("globus", "2027-01-18")
    };
    let refused = Err(NotChanged::Known(vec![known.clone()]));
    assert_eq!(agent(&calendar, "1", None, Some(double)), refused);
    assert_eq!(agent(&calendar, "2", Some(known.id), Some(exam())), refused);
    // At another time it is something else.
    let later = EventDetails {
        begins: Some("10:00".into()),
        ..exam()
    };
    agent(&calendar, "3", None, Some(later.clone())).unwrap();
    // A date must not become the double of another one either.
    assert_eq!(
        agent(&calendar, "4", Some(known.id), Some(later.clone())),
        Err(NotChanged::Known(vec![all(&calendar)[1].clone()]))
    );
    assert_eq!(all(&calendar).len(), 2);
}

#[test]
fn the_agent_reaches_only_the_dates_of_its_class() {
    let (_data, calendar) = calendar();
    for class in [Some(OTHER), None] {
        let foreign = EventDetails { class, ..exam() };
        calendar.write(None, foreign).unwrap();
    }
    let foreign = all(&calendar);
    calendar
        .write(None, details("Eigene", "2027-02-01"))
        .unwrap();
    let before = all(&calendar);
    let own = before.last().unwrap();
    for event in &foreign {
        for details in [None, Some(exam())] {
            let refused = agent(&calendar, "1", Some(event.id), details);
            assert_eq!(refused, Err(NotChanged::Gone(event.id, vec![own.clone()])));
        }
    }
    assert_eq!(all(&calendar), before);
}

/// What a chat without a class does.
#[test]
fn without_a_class_the_agent_reaches_all_dates() {
    let (_data, calendar) = calendar();
    let of = |class, title: &str| EventDetails {
        class,
        ..details(title, "2027-01-18")
    };
    for (class, title) in [
        (Some(CLASS), "Eins"),
        (Some(OTHER), "Zwei"),
        (None, "Keins"),
    ] {
        calendar.write(None, of(class, title)).unwrap();
    }
    let ids: Vec<u32> = all(&calendar).iter().map(|event| event.id).collect();
    let general = |call, replaces, details| one(&calendar, by("c", call, None), replaces, details);
    // To another class, and from one to none.
    general("1", Some(ids[0]), Some(of(Some(OTHER), "Eins"))).unwrap();
    let moved = general("2", Some(ids[1]), Some(of(None, "Zwei"))).unwrap();
    general("3", Some(ids[2]), None).unwrap();
    let now = || -> Vec<_> {
        let events = all(&calendar).into_iter();
        events
            .map(|it| (it.details.class, it.details.title))
            .collect()
    };
    let expected = [(Some(OTHER), "Eins".into()), (None, "Zwei".into())];
    assert_eq!(now(), expected);
    assert_eq!(calendar.undo(moved.id), Ok(true));
    assert_eq!(now()[1], (Some(OTHER), "Zwei".into()));
}

#[test]
fn a_list_is_entered_and_taken_back_as_a_whole() {
    let (_data, calendar) = calendar();
    calendar.write(None, exam()).unwrap();
    calendar.write(None, details("Alt", "2027-02-01")).unwrap();
    let before = titles(&calendar);
    let [known, old] = all(&calendar).try_into().unwrap();
    let new = |title: &str, day: &str| DateWish {
        replaces: None,
        details: details(title, day),
    };
    let replacing = |id, title: &str| DateWish {
        replaces: Some(id),
        ..new(title, "2027-02-02")
    };
    let enter = |call, wishes| calendar.enter(&by("c", call, Some(CLASS)), wishes).unwrap();

    // A number that is gone refuses everything, also when it was used up by the same call.
    let gone = enter("1", vec![new("A", "2027-03-01"), replacing(4711, "B")]);
    let both = vec![known.clone(), old.clone()];
    assert_eq!(gone, Err(NotChanged::Gone(4711, both)));
    let twice = enter("1", vec![replacing(old.id, "B"), replacing(old.id, "C")]);
    assert!(matches!(twice, Err(NotChanged::Gone(id, _)) if id == old.id));
    assert_eq!(titles(&calendar), before);

    let wishes = vec![
        new("globus", "2027-01-18"),
        new("A", "2027-03-01"),
        replacing(old.id, "Neu"),
        // It stands twice in the file.
        new("A", "2027-03-01"),
    ];
    let entered = enter("1", wishes).unwrap();
    assert_eq!(titles(&calendar), ["Globus", "Neu", "A"]);
    let change = &entered.change;
    // The one that takes the place of another one comes first.
    let titles_of = |events: &[CalendarEvent]| -> Vec<String> {
        events.iter().map(|it| it.details.title.clone()).collect()
    };
    assert_eq!(titles_of(&change.before), ["Alt"]);
    assert_eq!(titles_of(&change.after), ["Neu", "A"]);
    assert_eq!(titles_of(&entered.known), ["Globus", "A"]);
    assert_eq!(calendar.undo(change.id), Ok(true));
    assert_eq!(titles(&calendar), before);

    // What the teacher has changed in one of them keeps all of them.
    let wishes = vec![new("A", "2027-03-01"), new("B", "2027-03-02")];
    let change = enter("2", wishes).unwrap().change;
    calendar
        .write(Some(change.after[1].id), details("B", "2027-03-03"))
        .unwrap();
    assert_eq!(calendar.can_undo(change.id), Ok(false));
    assert_eq!(calendar.undo(change.id), Ok(false));
    assert_eq!(titles(&calendar), ["Globus", "Alt", "A", "B"]);

    let ids: BTreeSet<u32> = all(&calendar).iter().map(|event| event.id).collect();
    let delete = |call, ids: &BTreeSet<u32>| {
        let change = calendar.delete_all(&by("c", call, Some(CLASS)), ids);
        change.unwrap()
    };
    let more = ids.iter().copied().chain([4711]).collect();
    assert!(matches!(delete("3", &more), Err(NotChanged::Gone(4711, _))));
    assert_eq!(all(&calendar).len(), 4);
    let deleted = delete("3", &ids).unwrap();
    assert_eq!(all(&calendar), []);
    assert_eq!(delete("3", &ids).unwrap(), deleted, "done again");
    assert_eq!(calendar.undo(deleted.id), Ok(true));
    assert_eq!(all(&calendar).len(), 4);
}

#[test]
fn the_dates_of_a_class_go_with_it() {
    let (data, calendar) = calendar();
    let fill = |calendar: &Calendar| {
        for class in [Some(OTHER), None] {
            let date = EventDetails { class, ..exam() };
            calendar.write(None, date).unwrap();
        }
        let entered = agent(calendar, "1", None, Some(exam())).unwrap();
        let id = entered.after.unwrap().id;
        agent(calendar, "2", Some(id), None).unwrap()
    };
    let of = |calendar: &Calendar| -> Vec<Option<u32>> {
        let events = all(calendar).into_iter();
        events.map(|event| event.details.class).collect()
    };
    let deleted = fill(&calendar);
    calendar.write(None, exam()).unwrap();
    calendar.forget_class(CLASS).unwrap();
    assert_eq!(of(&calendar), [Some(OTHER), None]);
    // Otherwise the date would come back without its class.
    assert_eq!(calendar.undo(deleted.id), Ok(false));

    // The app ended before the calendar learned it.
    let deleted = fill(&calendar);
    drop(calendar);
    let calendar = closed(data.path(), "");
    calendar.open(&classes(&[OTHER])).unwrap();
    assert_eq!(calendar.undo(deleted.id), Ok(false));
    assert_eq!(of(&calendar), [Some(OTHER), None, Some(OTHER), None]);
}

#[test]
fn without_its_chat_a_change_cannot_be_taken_back() {
    let (_data, calendar) = calendar();
    let entered = agent(&calendar, "1", None, Some(exam())).unwrap();
    calendar.forget_chat("another").unwrap();
    assert_eq!(calendar.can_undo(entered.id), Ok(true));
    calendar.forget_chat("chat").unwrap();
    assert_eq!(calendar.can_undo(entered.id), Ok(false));
    assert_eq!(titles(&calendar), ["Globus"]);
}

#[test]
fn a_broken_calendar_says_so_and_never_no() {
    let data = tempfile::tempdir().unwrap();
    let calendar = closed(data.path(), "");
    let broken = || Problem::CalendarUnavailable;
    assert_eq!(calendar.overview(None), Err(broken()), "not open yet");
    let file = data.path().join("calendar.db");
    std::fs::write(
        &file,
        "this is no database, but long enough to be looked at",
    )
    .unwrap();
    assert_eq!(calendar.open(&[]), Err(broken()));
    assert_eq!(calendar.can_undo(1), Err(broken()));
    assert_eq!(calendar.undo(1), Err(broken()));
    std::fs::remove_file(&file).unwrap();
    // The next try can work.
    calendar.open(&[]).unwrap();
    assert_eq!(calendar.can_undo(1), Ok(false));

    // It breaks while the app is running.
    let database = Connection::open(&file).unwrap();
    database
        .execute_batch("DROP TABLE changes; DROP TABLE events")
        .unwrap();
    assert_eq!(calendar.can_undo(1), Err(broken()));
    assert_eq!(calendar.overview(None), Err(broken()));

    database
        .pragma_update(None, "user_version", FORMAT + 1)
        .unwrap();
    let newer = closed(data.path(), "");
    assert_eq!(newer.open(&[]), Err(broken()), "of a later version");
}

/// An entry of OpenHolidays.
fn entry(name: &str, first: &str, last: &str, rest: Value) -> Value {
    let mut entry = json!({
        "id": "7451c518-92c2-4d26-9381-6d5745865a54", "startDate": first, "endDate": last, "type": "School",
        "name": [{ "language": "DE", "text": name }], "regionalScope": "Regional", "temporalScope": "FullDay",
        "nationwide": false,
    });
    entry
        .as_object_mut()
        .unwrap()
        .extend(rest.as_object().unwrap().clone());
    entry
}

fn of_state(code: &str) -> Value {
    json!({ "subdivisions": [{ "code": code, "shortName": &code[3..] }] })
}

fn read_all(entries: &[Value], state: &str) -> Result<Vec<Holiday>, HolidaysProblem> {
    read(json!(entries).to_string().as_bytes(), state, true)
}

fn named(days: &[Holiday]) -> Vec<(&str, Option<&str>)> {
    let named = days
        .iter()
        .map(|day| (day.name.as_str(), day.only.as_deref()));
    named.collect()
}

#[test]
fn a_day_of_a_single_town_is_not_for_the_state() {
    let bavaria = [
        entry(
            "Friedensfest",
            "2026-08-08",
            "2026-08-08",
            of_state("DE-BY-AU"),
        ),
        entry(
            "Buß- und Bettag",
            "2026-11-18",
            "2026-11-18",
            of_state("DE-BY"),
        ),
        entry(
            "Neujahr",
            "2027-01-01",
            "2027-01-01",
            json!({ "nationwide": true }),
        ),
        entry(
            "Weihnachtsferien",
            "2026-12-24",
            "2027-01-08",
            of_state("DE-BY"),
        ),
    ];
    let days = read_all(&bavaria, "DE-BY").unwrap();
    let expected = ["Buß- und Bettag", "Neujahr", "Weihnachtsferien"];
    assert_eq!(named(&days), expected.map(|name| (name, None)));
    assert_eq!(
        (days[2].first.as_str(), days[2].last.as_str()),
        ("2026-12-24", "2027-01-08")
    );
    assert!(days[2].is_school);
}

#[test]
fn what_is_only_for_a_part_of_the_state_says_so() {
    let with = |state: &str, rest: Value| {
        let mut all = of_state(state);
        all.as_object_mut()
            .unwrap()
            .extend(rest.as_object().unwrap().clone());
        entry("Ferien", "2027-02-08", "2027-02-13", all)
    };
    let groups = |codes: &[&str]| {
        let groups: Vec<_> = codes.iter().map(|code| json!({ "code": code })).collect();
        with("DE-MV", json!({ "groups": groups }))
    };
    let (general, other) = ("DE-MV-ABS", "DE-MV-BBS");
    let entries = [
        groups(&[general]),
        groups(&[other]),
        groups(&[general, other]),
    ];
    let days = read_all(&entries, "DE-MV").unwrap();
    let only: Vec<_> = days.iter().map(|day| day.only.as_deref()).collect();
    let expected = [
        Some("allgemeinbildende Schulen"),
        Some("berufliche Schulen"),
        None,
    ];
    assert_eq!(only, expected);

    let comment = json!([{ "language": "DE", "text": "Inseln Sylt,\nFöhr" }]);
    let islands = with(
        "DE-SH",
        json!({ "comment": comment, "tags": ["Exception"] }),
    );
    let days = read_all(&[islands], "DE-SH").unwrap();
    assert_eq!(named(&days), [("Ferien", Some("Inseln Sylt, Föhr"))]);
}

#[test]
fn a_wrong_answer_is_not_used_in_part() {
    let good = || entry("Ferien", "2027-02-08", "2027-02-13", of_state("DE-BY"));
    let wrong = |first: &str, last: &str, name: &str| entry(name, first, last, of_state("DE-BY"));
    for broken in [
        wrong("2027-02-30", "2027-03-01", "Ferien"),
        wrong("2027-02-08", "2027-02-07", "Ferien"),
        wrong("2027-02-08", "2027-02-08", " "),
    ] {
        let answer = read_all(&[good(), broken], "DE-BY");
        assert_eq!(answer, Err(HolidaysProblem::Unusable));
    }
    for answer in [
        "",
        "<html>",
        "{\"status\":400}",
        "[{\"startDate\":\"2027-02-08\"}]",
    ] {
        let answer = read(answer.as_bytes(), "DE-BY", true);
        assert_eq!(answer, Err(HolidaysProblem::Unusable));
    }
    assert_eq!(read_all(&[], "DE-BY"), Err(HolidaysProblem::NoData));
    // A long or strange name does not get into the instructions of the agent as it is.
    let long = entry(
        &format!("A\u{7}\n{}", "b".repeat(200)),
        "2027-02-08",
        "2027-02-08",
        of_state("DE-BY"),
    );
    let days = read_all(&[long], "DE-BY").unwrap();
    assert!(days[0].name.starts_with("A b") && days[0].name.chars().count() == 80);
}

#[test]
fn holidays_get_old_after_a_month_and_with_the_school_year() {
    let day = |text: &str| Day::parse(text).unwrap();
    let known = |loaded: &str| {
        let (first, last) = day(loaded).school_years();
        Holidays {
            loaded: loaded.into(),
            first: first.to_string(),
            last: last.to_string(),
            days: Vec::new(),
        }
    };
    for (loaded, today, expected) in [
        ("2026-12-25", "2026-12-25", true),
        ("2026-12-25", "2027-01-23", true),
        ("2026-12-25", "2027-01-24", false),
        ("2027-07-31", "2027-08-01", false),
        // The clock of the computer was wrong.
        ("2027-01-02", "2027-01-01", false),
    ] {
        let is_new = is_current(&known(loaded), day(today));
        assert_eq!(is_new, expected, "{loaded} on {today}");
    }
}

/// What the simulated service answers for a state: the status and the entries of both kinds.
type Answers = HashMap<&'static str, (u16, Value)>;

struct Service {
    answers: Mutex<Answers>,
    asked: Mutex<Vec<String>>,
    /// Requests for Hesse wait for it.
    gate: Notify,
}

async fn answer(State(service): State<Arc<Service>>, uri: Uri) -> Response {
    let query = uri.query().unwrap_or_default().to_owned();
    service.asked.lock().unwrap().push(uri.to_string());
    if query.contains("DE-HE") {
        service.gate.notified().await;
    }
    let answers = service.answers.lock().unwrap();
    let Some((_, (status, entries))) = answers.iter().find(|(state, _)| query.contains(**state))
    else {
        return "[]".into_response();
    };
    match status {
        302 => Redirect::temporary("/SchoolHolidays?DE-BY").into_response(),
        200 => {
            let kind = uri.path().trim_start_matches('/');
            // Otherwise a good answer, but longer than anything that can be right.
            let spaces = if query.contains("DE-SN") {
                MAX_ANSWER
            } else {
                0
            };
            format!("{}{}", entries[kind], " ".repeat(spaces)).into_response()
        }
        status => (StatusCode::from_u16(*status).unwrap(), "[]").into_response(),
    }
}

async fn service() -> (Arc<Service>, String) {
    let good = |name: &str, code: &str| {
        json!({
            "SchoolHolidays": [entry(name, "2027-02-08", "2027-02-13", of_state(code))],
            "PublicHolidays": [entry("Neujahr", "2027-01-01", "2027-01-01", json!({ "nationwide": true }))],
        })
    };
    let only_public =
        json!({ "SchoolHolidays": [], "PublicHolidays": good("", "DE-SL")["PublicHolidays"] });
    let service = Arc::new(Service {
        answers: Mutex::new(HashMap::from([
            ("DE-BY", (200, good("Frühjahrsferien", "DE-BY"))),
            ("DE-HE", (200, good("Hessenferien", "DE-HE"))),
            ("DE-BE", (500, json!({}))),
            ("DE-HB", (302, json!({}))),
            ("DE-SL", (200, only_public)),
            ("DE-SN", (200, good("Zu viel", "DE-SN"))),
        ])),
        asked: Mutex::default(),
        gate: Notify::new(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new()
        .fallback(answer)
        .with_state(service.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (service, origin)
}

fn names_of(calendar: &Calendar, state: FederalState) -> Vec<String> {
    let known = holidays_of(calendar, state);
    let days = known.map(|known| known.days).unwrap_or_default();
    days.into_iter().map(|day| day.name).collect()
}

#[tokio::test]
async fn loads_the_holidays_once_and_keeps_them() {
    use FederalState::BY;
    let (service, origin) = service().await;
    let data = tempfile::tempdir().unwrap();
    let calendar = opened(data.path(), &origin);
    assert_eq!(holidays_of(&calendar, BY), None);
    calendar.renew_holidays(BY).await.unwrap();
    let expected = ["Neujahr", "Frühjahrsferien"];
    assert_eq!(names_of(&calendar, BY), expected);
    let days = holidays_of(&calendar, BY).unwrap().days;
    assert_eq!([days[0].is_school, days[1].is_school], [false, true]);
    // Without a choice there are none, whatever was loaded before.
    assert_eq!(calendar.overview(None).unwrap().holidays, None);

    let (first, last) = calendar.today().unwrap().school_years();
    let mut asked = service.asked.lock().unwrap().clone();
    asked.sort();
    let query = format!(
        "countryIsoCode=DE&languageIsoCode=DE&subdivisionCode=DE-BY&validFrom={first}&validTo={last}"
    );
    let kinds = ["/PublicHolidays", "/SchoolHolidays"];
    assert_eq!(asked, kinds.map(|kind| format!("{kind}?{query}")));

    drop(calendar);
    let calendar = opened(data.path(), &origin);
    calendar.renew_holidays(BY).await.unwrap();
    assert_eq!(service.asked.lock().unwrap().len(), 2, "they are still new");
    assert_eq!(names_of(&calendar, BY), expected);
}

#[tokio::test]
async fn without_a_good_answer_the_old_holidays_stay() {
    use FederalState::{BE, BY, HB, SL, SN, TH};
    let (service, origin) = service().await;
    let data = tempfile::tempdir().unwrap();
    let calendar = opened(data.path(), &origin);
    for (state, problem) in [
        (BE, HolidaysProblem::Unusable),
        (HB, HolidaysProblem::Unusable),
        (SN, HolidaysProblem::Unusable),
        (SL, HolidaysProblem::NoData),
        (TH, HolidaysProblem::NoData),
    ] {
        assert_eq!(calendar.renew_holidays(state).await, Err(problem));
        assert_eq!(holidays_of(&calendar, state), None);
    }

    calendar.renew_holidays(BY).await.unwrap();
    let make_old = || {
        let query = "UPDATE states SET loaded = '2020-01-01'";
        calendar
            .with(|store| Ok(store.execute(query, [])?))
            .unwrap();
    };
    let expected = ["Neujahr", "Frühjahrsferien"];
    for answer in [
        (500, json!({})),
        (200, json!({ "PublicHolidays": [], "SchoolHolidays": [] })),
    ] {
        make_old();
        service.answers.lock().unwrap().insert("DE-BY", answer);
        assert!(calendar.renew_holidays(BY).await.is_err());
        assert_eq!(names_of(&calendar, BY), expected);
    }
    // Then there are new ones, and no old one stays beside them.
    let only = |name| [entry(name, "2027-02-08", "2027-02-13", of_state("DE-BY"))];
    let new = json!({ "SchoolHolidays": only("Neu"), "PublicHolidays": only("Frei") });
    service.answers.lock().unwrap().insert("DE-BY", (200, new));
    calendar.renew_holidays(BY).await.unwrap();
    assert_eq!(names_of(&calendar, BY), ["Neu", "Frei"]);
    assert_ne!(holidays_of(&calendar, BY).unwrap().loaded, "2020-01-01");
}

#[tokio::test]
async fn without_the_internet_everything_else_works() {
    let (_data, calendar) = calendar();
    let problem = calendar.renew_holidays(FederalState::BY).await;
    assert_eq!(problem, Err(HolidaysProblem::Offline));
    calendar.write(None, exam()).unwrap();
    assert_eq!(titles(&calendar), ["Globus"]);
    let closed = closed(Path::new("/nowhere"), "");
    let problem = closed.renew_holidays(FederalState::BY).await;
    assert_eq!(problem, Err(HolidaysProblem::Calendar));
}

/// The teacher has chosen the wrong state first, and its answer comes last.
#[tokio::test]
async fn a_slow_answer_for_another_state_replaces_nothing() {
    use FederalState::{BY, HE};
    let (service, origin) = service().await;
    let data = tempfile::tempdir().unwrap();
    let calendar = Arc::new(opened(data.path(), &origin));
    let slow = {
        let calendar = calendar.clone();
        tokio::spawn(async move { calendar.renew_holidays(HE).await })
    };
    while service.asked.lock().unwrap().len() < 2 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    calendar.renew_holidays(BY).await.unwrap();
    service.gate.notify_waiters();
    slow.await.unwrap().unwrap();
    assert_eq!(names_of(&calendar, BY), ["Neujahr", "Frühjahrsferien"]);
    assert_eq!(names_of(&calendar, HE), ["Neujahr", "Hessenferien"]);
}
