//! What becomes of the changes of an older version, and which ones go with a class.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::super::timetable::tests::{calendar, classes};
use super::super::{Calendar, DateWish, EventDetails, EventKind};
use super::*;
use crate::key_store::Memory;

fn exam(class: Option<u32>, title: &str) -> EventDetails {
    EventDetails {
        class,
        kind: EventKind::Exam,
        title: title.into(),
        first: "2027-01-18".into(),
        last: "2027-01-18".into(),
        begins: None,
        ends: None,
        note: String::new(),
    }
}

/// Enters dates in a chat without a class, and returns them with the number of the change.
fn enter(calendar: &Calendar, call: &str, dates: &[EventDetails]) -> Change<CalendarEvent> {
    let wish = |details: &EventDetails| DateWish {
        replaces: None,
        details: details.clone(),
    };
    let wishes = dates.iter().map(wish).collect();
    calendar.enter(&by(call), wishes).unwrap().unwrap().change
}

fn by(call: &str) -> AgentCall<'_> {
    AgentCall {
        chat: "chat",
        call,
        class: None,
    }
}

fn titles(calendar: &Calendar) -> Vec<String> {
    let events = calendar.overview(None).unwrap().events.into_iter();
    events.map(|event| event.details.title).collect()
}

fn reopened(data: &std::path::Path, ids: &[u32]) -> Calendar {
    let calendar = Calendar::new(data.into(), Arc::new(Memory::default()));
    calendar.open(&classes(ids)).unwrap();
    calendar
}

/// As version 1.3 has left it: with one date, or nothing, on each side.
#[test]
fn changes_of_format_7_can_still_be_taken_back() {
    let (data, calendar) = calendar();
    for title in ["Neu", "Geändert", "Anders"] {
        calendar.write(None, exam(Some(1), title)).unwrap();
    }
    let events = calendar.overview(None).unwrap().events;
    let json = |event: &CalendarEvent| serde_json::to_string(event).unwrap();
    let old = CalendarEvent {
        id: 77,
        details: exam(Some(1), "Alt"),
    };
    let gone = CalendarEvent {
        id: 78,
        details: exam(None, "Gelöscht"),
    };
    let wrote = calendar.with(|store| {
        store.execute_batch(AS_FORMAT_7)?;
        let query = "INSERT INTO changes (id, chat, call, class, before, after) VALUES (?, 'chat', ?1, 1, ?, ?)";
        for (id, before, after) in [
            (4, None, Some(json(&events[0]))),
            (5, Some(json(&old)), Some(json(&events[1]))),
            (9, Some(json(&gone)), None),
        ] {
            store.execute(query, params![id, before, after])?;
        }
        let query = "INSERT INTO todo_changes (chat, call, class, before, after) VALUES ('chat', 'a', NULL, '[]', '[]')";
        store.execute(query, [])?;
        Ok(())
    });
    wrote.unwrap();
    drop(calendar);

    // The conversion is interrupted before its end, and begins again at the next start.
    let file = data.path().join("calendar.db");
    let store = Connection::open(&file).unwrap();
    let half = TABLES.split("CREATE TABLE plan_changes").next().unwrap();
    store.execute_batch(half).unwrap();
    drop(store);

    let calendar = reopened(data.path(), &[1, 2]);
    calendar.with(|store| check(store)).unwrap();
    assert_eq!(titles(&calendar), ["Neu", "Geändert", "Anders"]);
    for change in [4, 5, 9] {
        assert_eq!(calendar.undo(change), Ok(true), "{change}");
    }
    assert_eq!(titles(&calendar), ["Anders", "Alt", "Gelöscht"]);
    // No number is given a second time, because older chats name it.
    let next = enter(&calendar, "neu", &[exam(None, "Später")]);
    assert_eq!(next.id, 10);
}

#[test]
fn a_change_goes_with_each_class_that_it_was_about() {
    let (data, calendar) = calendar();
    let both = enter(&calendar, "1", &[exam(Some(1), "A"), exam(Some(2), "B")]);
    let ids: BTreeSet<u32> = both.after.iter().map(|event| event.id).collect();
    let deleted = calendar.delete_all(&by("2"), &ids).unwrap().unwrap();
    // The numbers of dates and changes are no classes.
    let none = enter(&calendar, "3", &[exam(None, "C"), exam(None, "D")]);
    let other = enter(&calendar, "4", &[exam(Some(2), "E")]);
    drop(calendar);
    // What belongs to no class is no class that is gone.
    let calendar = reopened(data.path(), &[1, 2]);
    assert_eq!(calendar.can_undo(none.id), Ok(true));
    assert_eq!(calendar.can_undo(deleted.id), Ok(true));

    calendar.forget_class(1).unwrap();
    assert_eq!(calendar.undo(deleted.id), Ok(false), "A would come back");
    assert_eq!(calendar.can_undo(none.id), Ok(true));
    assert_eq!(calendar.can_undo(other.id), Ok(true));
    // The app ended before the calendar learned it.
    drop(calendar);
    let calendar = reopened(data.path(), &[]);
    assert_eq!(calendar.can_undo(other.id), Ok(false));
    assert_eq!(calendar.undo(none.id), Ok(true));
    assert_eq!(titles(&calendar), [""; 0]);
}
