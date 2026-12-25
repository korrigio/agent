//! Calendar files that were written for these tests. A real one contains names and never belongs here.

use super::*;

/// Reading this panics. No file is known with which the package does it.
pub(in super::super) const PANIC: &[u8] = b"PANIC";

fn day(text: &str) -> Day {
    Day::parse(text).unwrap()
}

fn period() -> (Day, Day) {
    (day("2025-08-01"), day("2028-07-31"))
}

fn file(entries: &[&str]) -> String {
    let entry = |lines: &&str| format!("BEGIN:VEVENT\n{lines}\nEND:VEVENT\n");
    let entries: String = entries.iter().map(entry).collect();
    format!("BEGIN:VCALENDAR\nVERSION:2.0\n{entries}END:VCALENDAR\n").replace('\n', "\r\n")
}

fn read_all(entries: &[&str]) -> Answer {
    read(file(entries).as_bytes(), period()).unwrap()
}

/// Each lesson like "2027-01-11 08:00-08:45".
fn times(entries: &[&str]) -> Vec<String> {
    let lessons = read_all(entries).lessons.into_iter();
    let time = |one: Found| format!("{} {}-{}", one.day, one.begins, one.ends);
    lessons.map(time).collect()
}

/// The package alone loses the last lesson here.
#[test]
fn the_end_of_a_series_is_a_moment_and_not_a_time_of_the_clock() {
    let begin = "UID:a\nDTSTART;TZID=Europe/Berlin:20270712T080000\nDURATION:PT45M\n";
    let three = [
        "2027-07-12 08:00-08:45",
        "2027-07-19 08:00-08:45",
        "2027-07-26 08:00-08:45",
    ];
    for (until, expected) in [
        ("20270726T060000Z", &three[..]),
        ("20270726T055959Z", &three[..2]),
        ("20270726T080000", &three[..]),
        ("20270726", &three[..]),
        ("20270725", &three[..2]),
        // Before it begins: only its own day is left.
        ("20270101", &three[..1]),
    ] {
        let entry = format!("{begin}RRULE:FREQ=WEEKLY;UNTIL={until}");
        assert_eq!(times(&[&entry]), expected, "{until}");
    }
}

/// The package alone shows a series in UTC two hours too early.
#[test]
fn every_time_is_on_the_clock_here() {
    let series = |zone: &str, begin: &str| {
        let entry =
            format!("UID:a\nDTSTART{zone}:{begin}\nDURATION:PT45M\nRRULE:FREQ=WEEKLY;COUNT=2");
        times(&[&entry])
    };
    // The clocks change on 25 October 2026 and on 28 March 2027.
    let stays = ["2026-10-20 08:00-08:45", "2026-10-27 08:00-08:45"];
    for zone in [
        ";TZID=Europe/Berlin",
        ";TZID=\"W. Europe Standard Time\"",
        ";TZID=Unbekannt",
        "",
    ] {
        assert_eq!(series(zone, "20261020T080000"), stays, "{zone}");
    }
    let in_spring = ["2027-03-22 08:00-08:45", "2027-03-29 08:00-08:45"];
    assert_eq!(series(";TZID=Europe/Berlin", "20270322T080000"), in_spring);
    // In UTC there is no such change, so on the clock here there is.
    assert_eq!(
        series("", "20261020T060000Z"),
        ["2026-10-20 08:00-08:45", "2026-10-27 07:00-07:45"]
    );
    assert_eq!(
        series(";TZID=Europe/London", "20261020T080000"),
        ["2026-10-20 09:00-09:45", "2026-10-27 09:00-09:45"]
    );
}

/// The package alone shows both the old and the new lesson, or takes the one of another series.
#[test]
fn a_single_day_of_a_series_is_different() {
    let series = |uid: &str| {
        format!(
            "UID:{uid}\nSUMMARY:{uid}\nSEQUENCE:0\nDTSTART;TZID=Europe/Berlin:20270111T080000\nDURATION:PT45M\nRRULE:FREQ=WEEKLY;COUNT=4\nEXDATE;TZID=Europe/Berlin:20270125T080000"
        )
    };
    let moved = "UID:b\nSUMMARY:b\nSEQUENCE:3\nRECURRENCE-ID:20270118T070000Z\nDTSTART;TZID=Europe/Berlin:20270119T100000\nDURATION:PT45M";
    let answer = read_all(&[&series("a"), &series("b"), moved]);
    let found: Vec<_> = (answer.lessons.iter())
        .map(|one| (one.kind.as_str(), one.day.as_str(), one.begins.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("a", "2027-01-11", "08:00"),
            ("b", "2027-01-11", "08:00"),
            ("a", "2027-01-18", "08:00"),
            ("b", "2027-01-19", "10:00"),
            ("a", "2027-02-01", "08:00"),
            ("b", "2027-02-01", "08:00"),
        ]
    );
    // The moved one has the same number as before, and every lesson has another one.
    let alone = read_all(&[&series("b")]).lessons;
    assert_eq!(alone[1].key, answer.lessons[3].key);
    let mut keys: Vec<_> = answer.lessons.iter().map(|one| &one.key).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 6);

    // Without its series, and with a day alone.
    assert_eq!(times(&[moved]), ["2027-01-19 10:00-10:45"]);
    let whole_day = series("a").replace(
        "EXDATE;TZID=Europe/Berlin:20270125T080000",
        "EXDATE;VALUE=DATE:20270118,20270125",
    );
    assert_eq!(
        times(&[&whole_day]),
        ["2027-01-11 08:00-08:45", "2027-02-01 08:00-08:45"]
    );
}

#[test]
fn from_one_day_on_a_series_is_different() {
    let series = "UID:a\nDTSTART:20270111T080000\nDURATION:PT45M\nRRULE:FREQ=WEEKLY;COUNT=4";
    let later = "UID:a\nLOCATION:Neu\nRECURRENCE-ID;RANGE=THISANDFUTURE:20270118T080000\nDTSTART:20270119T090000\nDURATION:PT90M";
    let alone = "UID:a\nRECURRENCE-ID:20270125T080000\nDTSTART:20270125T120000\nDURATION:PT45M";
    assert_eq!(
        times(&[series, later, alone]),
        [
            "2027-01-11 08:00-08:45",
            "2027-01-19 09:00-10:30",
            "2027-01-25 12:00-12:45",
            "2027-02-02 09:00-10:30",
        ]
    );
}

#[test]
fn a_series_can_have_further_days() {
    let entry = "UID:a\nDTSTART:20270111T080000\nDURATION:PT45M\nRDATE:20270112T080000,20270111T080000\nRDATE;VALUE=PERIOD:20270113T080000/PT90M,20270114T080000/20270114T083000";
    assert_eq!(
        times(&[entry]),
        [
            "2027-01-11 08:00-08:45",
            "2027-01-12 08:00-08:45",
            "2027-01-13 08:00-09:30",
            "2027-01-14 08:00-08:30",
        ]
    );
}

#[test]
fn whole_days_are_no_lessons() {
    let answer = read_all(&[
        "UID:a\nSUMMARY:Fahrt\nDTSTART;VALUE=DATE:20270111\nDTEND;VALUE=DATE:20270113",
        "UID:b\nSUMMARY:Lager\nDTSTART:20270111T080000\nDTEND:20270113T080000",
        "UID:c\nSUMMARY:Ferien\nDTSTART;VALUE=DATE:20270111\nRRULE:FREQ=DAILY;COUNT=5",
        // Too long ago to be shown, so it is not counted.
        "UID:d\nSUMMARY:Damals\nDTSTART;VALUE=DATE:20150111",
        "UID:e\nSUMMARY:Geo\nDTSTART:20270111T080000",
        "UID:f\nSUMMARY:Ewig\nDTSTART:20270111T080000\nDURATION:P99999999W",
        "UID:g\nSUMMARY:Ewig\nDTSTART:20270111T080000\nRDATE;VALUE=PERIOD:20270112T080000/P99999999W",
    ]);
    assert_eq!(answer.others, 5);
    let [lesson, _] = &answer.lessons[..] else {
        panic!("{answer:?}")
    };
    // An entry without an end is there all the same.
    assert_eq!((&*lesson.begins, &*lesson.ends), ("08:00", "08:00"));
}

#[test]
fn reads_long_lines_umlauts_and_what_is_cancelled() {
    let answer = read_all(&[
        "UID:a\nSUMMARY:Ge\n o 8b\\, Prü\n fung\nLOCATION:R 203\\nKeller\nDTSTART:20270111T080000",
        "UID:b\nSUMMARY:Geo\nDESCRIPTION:Thema: 5 Vulkane\\nGeo 08B Bec\nSTATUS:CANCELLED\nDTSTART:20270112T080000",
        "UID:c\nSUMMARY:Entfall: Geo\nDTSTART:20270113T080000",
        "UID:d\nDTSTART:20270114T080000",
    ]);
    let found: Vec<_> = (answer.lessons.iter())
        .map(|one| (one.kind.as_str(), one.room.as_str(), one.is_cancelled))
        .collect();
    assert_eq!(
        found,
        [
            ("Geo 8b, Prüfung", "R 203 Keller", false),
            ("Geo · 8b", "", true),
            ("Geo", "", true),
            ("Ohne Titel", "", false),
        ]
    );

    let latin: Vec<u8> = file(&["UID:a\nSUMMARY:Übung\nDTSTART:20270111T080000"])
        .chars()
        .map(|sign| u8::try_from(sign).unwrap())
        .collect();
    assert_eq!(read(&latin, period()).unwrap().lessons[0].kind, "Übung");
    // Of a room only so much that it stays a room.
    let long = format!(
        "UID:a\nLOCATION:{}\nDTSTART:20270111T080000",
        "ä".repeat(500)
    );
    assert_eq!(read_all(&[&long]).lessons[0].room.chars().count(), MAX_ROOM);
}

#[test]
fn what_takes_place_counts_more_than_what_is_cancelled_beside_it() {
    let held = "UID:a\nSUMMARY:Geo\nDTSTART:20270111T080000\nDURATION:PT45M";
    let cancelled = "UID:b\nSUMMARY:Geo\nSTATUS:CANCELLED\nDTSTART:20270111T080000\nDURATION:PT45M";
    for entries in [[held, cancelled], [cancelled, held]] {
        let answer = read_all(&entries);
        assert_eq!(answer.lessons.len(), 1);
        assert!(!answer.lessons[0].is_cancelled);
    }
}

#[test]
fn something_else_or_a_part_of_a_calendar_is_refused() {
    let whole = file(&[
        "UID:a\nDTSTART:20270111T080000",
        "UID:b\nDTSTART:20270112T080000",
    ]);
    assert_eq!(read(whole.as_bytes(), period()).unwrap().lessons.len(), 2);
    for wrong in [
        "",
        "<!DOCTYPE html>\n<html><body>Anmelden</body></html>\n",
        "END:VCALENDAR\n",
        "BEGIN:VCARD\nFN:Ada\nEND:VCARD\nEND:VCALENDAR\n",
    ] {
        let refused = read(wrong.as_bytes(), period());
        assert_eq!(refused, Err(Unread::NotACalendar), "{wrong}");
    }
    // The package reads the first lesson of a file that ends anywhere after it.
    for end in whole.len() / 2..whole.trim_end().len() {
        let refused = read(&whole.as_bytes()[..end], period());
        assert_eq!(refused, Err(Unread::NotACalendar), "{end}");
    }
    // An empty one is right: there are holidays.
    assert_eq!(read_all(&[]), Answer::default());
    let twice = format!("\u{feff}{whole}\r\n{whole}\r\n\r\n");
    let twice = read(twice.as_bytes(), period()).unwrap();
    assert_eq!(twice.lessons.len(), 2);
}

#[test]
fn an_unreadable_entry_does_not_stop_the_others() {
    let good = "UID:a\nDTSTART:20270111T080000";
    assert!(!read_all(&[good]).is_incomplete);
    for bad in [
        "UID:b",
        "UID:b\nDTSTART:morgen",
        "UID:b\nDTSTART:20270231T080000",
        "UID:b\nDTSTART:20270111T080000\nRRULE:FREQ=MANCHMAL",
        "UID:b\nDTSTART:20270111T080000\nRRULE:FREQ=DAILY;BYHOUR=99",
        "UID:b\nDTSTART:20270111T080000\nRECURRENCE-ID:gestern",
        // It would need more than 40,000 steps until today.
        "UID:b\nDTSTART:19000111T080000\nRRULE:FREQ=DAILY",
    ] {
        let answer = read_all(&[good, bad]);
        assert!(answer.is_incomplete, "{bad}");
        assert_eq!(answer.lessons.len(), 1, "{bad}");
    }
}

#[test]
fn a_file_cannot_keep_the_app_busy() {
    let endless = "UID:a\nDTSTART:20200111T080000\nRRULE:FREQ=DAILY";
    let answer = read_all(&[endless]);
    assert_eq!(answer.lessons.len(), 1096, "only three school years");
    let seconds = "UID:a\nDTSTART:20270111T080000\nRRULE:FREQ=SECONDLY";
    assert!(read_all(&[seconds]).lessons.is_empty());

    let too_long = vec![b' '; MAX_BYTES + 1];
    assert_eq!(read(&too_long, period()), Err(Unread::TooLarge));
    let too_many = vec!["DTSTART:20270111T080000"; MAX_ENTRIES + 1];
    let refused = read(file(&too_many).as_bytes(), period());
    assert_eq!(refused, Err(Unread::TooLarge));
    let hours: Vec<String> = (0..10)
        .map(|hour| format!("DTSTART:20250801T1{hour}0000\nRRULE:FREQ=DAILY"))
        .collect();
    let hours: Vec<&str> = hours.iter().map(String::as_str).collect();
    let refused = read(file(&hours).as_bytes(), period());
    assert_eq!(refused, Err(Unread::TooLarge), "more than 10,000 lessons");
}
