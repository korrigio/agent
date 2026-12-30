//! Recognising lessons again, and the way of a link: to a simulated program for timetables, the key store and the store.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{StatusCode, Uri, header::LOCATION};
use axum::response::{IntoResponse, Response};
use tempfile::TempDir;
use tokio::sync::Notify;

use super::*;
use crate::files::{ClassKind, Colour};
use crate::key_store::{Memory, refused};

const SECRET: &str = "stunden-geheim";

fn known(id: u32, kind: &str, key: &str, day: &str, begins: &str) -> Known {
    let Found {
        kind,
        key,
        day,
        begins,
        ends,
        ..
    } = found(kind, key, day, begins);
    Known {
        id,
        kind,
        key,
        day,
        begins,
        ends,
        is_cancelled: false,
    }
}

/// A lesson of 45 minutes.
fn found(kind: &str, key: &str, day: &str, begins: &str) -> Found {
    Found {
        kind: kind.into(),
        key: key.into(),
        day: day.into(),
        begins: begins.into(),
        ends: format!("{}:45", &begins[..2]),
        room: String::new(),
        is_cancelled: false,
    }
}

/// What happens to each stored lesson: where it is now, or that it is cancelled. Then the new ones.
fn compared(
    known: &[Known],
    lessons: Vec<Found>,
    uses: &[(&str, GoesTo)],
) -> (Vec<(u32, String)>, Vec<String>) {
    let uses = uses
        .iter()
        .map(|(name, goes_to)| ((*name).into(), *goes_to));
    let answer = Answer {
        lessons,
        ..Answer::default()
    };
    let changes = compare(known, answer, &uses.collect());
    let place = |one: &Found| format!("{} {} {}", one.kind, one.day, one.begins);
    let same = changes.same.iter().map(|(id, one)| (*id, place(one)));
    let cancelled = changes.cancelled.iter().map(|id| (*id, "-".into()));
    let mut all: Vec<_> = same.chain(cancelled).collect();
    all.sort();
    (all, changes.new.iter().map(place).collect())
}

const GEO: &str = "Geo 8b";
/// So that the answer covers the whole time.
fn around() -> [Found; 2] {
    [
        found("Rand", "x", "2027-01-04", "08:00"),
        found("Rand", "y", "2027-01-29", "08:00"),
    ]
}

fn with_around(lessons: &[Found]) -> Vec<Found> {
    [&around()[..], lessons].concat()
}

/// Only what happens to the stored ones.
fn after(known: &[Known], lessons: &[Found]) -> Vec<(u32, String)> {
    compared(known, with_around(lessons), &[]).0
}

fn at(id: u32, place: &str) -> (u32, String) {
    (id, place.into())
}

#[test]
fn a_lesson_stays_the_same_when_the_program_numbers_anew() {
    let stored = [
        known(1, GEO, "a", "2027-01-11", "08:00"),
        known(2, GEO, "b", "2027-01-13", "10:00"),
    ];
    // The numbers have even changed places.
    let new = [
        found(GEO, "b", "2027-01-11", "08:00"),
        found(GEO, "a", "2027-01-13", "10:00"),
    ];
    let same = [
        at(1, "Geo 8b 2027-01-11 08:00"),
        at(2, "Geo 8b 2027-01-13 10:00"),
    ];
    assert_eq!(after(&stored, &new), same);
}

#[test]
fn a_moved_lesson_is_found_by_its_number_or_in_its_week() {
    let stored = [
        known(1, GEO, "a", "2027-01-11", "08:00"),
        known(2, GEO, "b", "2027-01-13", "10:00"),
    ];
    let stays = found(GEO, "b", "2027-01-13", "10:00");
    let second = at(2, "Geo 8b 2027-01-13 10:00");
    // With its number also into another week.
    let far = found(GEO, "a", "2027-01-22", "12:00");
    assert_eq!(
        after(&stored, &[stays.clone(), far]),
        [at(1, "Geo 8b 2027-01-22 12:00"), second.clone()]
    );
    let near = found(GEO, "neu", "2027-01-15", "12:00");
    assert_eq!(
        after(&stored, &[stays.clone(), near]),
        [at(1, "Geo 8b 2027-01-15 12:00"), second.clone()]
    );
    // Without a number and in another week it can be any other lesson.
    let other = found(GEO, "neu", "2027-01-18", "12:00");
    let (all, new) = compared(&stored, with_around(&[stays, other]), &[]);
    assert_eq!(all, [at(1, "-"), second]);
    assert!(new.contains(&"Geo 8b 2027-01-18 12:00".into()), "{new:?}");
}

/// Some programs use one number for several lessons.
#[test]
fn a_number_that_is_there_twice_says_nothing() {
    let stored = [known(1, GEO, "a", "2027-01-11", "08:00")];
    let twice = [
        found(GEO, "a", "2027-01-19", "08:00"),
        found(GEO, "a", "2027-01-20", "08:00"),
    ];
    assert_eq!(after(&stored, &twice), [at(1, "-")]);
    // Or another number for the lesson of another class.
    let other = [found("Geo 9c", "a", "2027-01-19", "08:00")];
    assert_eq!(after(&stored, &other), [at(1, "-")]);
}

#[test]
fn an_entry_in_its_place_is_the_same_lesson_unless_it_is_for_another_class() {
    let stored = [known(1, GEO, "a", "2027-01-11", "08:00")];
    let instead = |kind: &str| [found(kind, "neu", "2027-01-11", "08:00")];
    for kind in ["Geo 8b Vertretung", "Vertretung", "Geo 8ab"] {
        let place = format!("{kind} 2027-01-11 08:00");
        assert_eq!(after(&stored, &instead(kind)), [at(1, &place)], "{kind}");
    }
    let (all, new) = compared(&stored, with_around(&instead("Vertretung 9c")), &[]);
    assert_eq!(all, [at(1, "-")]);
    assert_eq!(new.len(), 3, "{new:?}");

    // What the teacher has decided counts more than the names.
    let ours = (GEO, GoesTo::Class(1));
    for (goes_to, is_same) in [
        (GoesTo::Class(1), true),
        (GoesTo::Class(2), false),
        (GoesTo::Nowhere, false),
    ] {
        let uses = [ours, ("Aufsicht", goes_to)];
        let (all, _) = compared(&stored, with_around(&instead("Aufsicht")), &uses);
        assert_eq!(all[0].1 != "-", is_same, "{goes_to:?}");
    }
    // It overlaps, but it does not take place either.
    let mut cancelled = instead("Vertretung");
    cancelled[0].is_cancelled = true;
    assert_eq!(after(&stored, &cancelled), [at(1, "-")]);
}

/// First Monday is cancelled, and later Tuesday is moved with a new number.
#[test]
fn a_cancelled_lesson_does_not_come_back_as_a_moved_one() {
    let mut stored = [
        known(1, GEO, "a", "2027-01-11", "08:00"),
        known(2, GEO, "b", "2027-01-12", "10:00"),
    ];
    stored[0].is_cancelled = true;
    let moved = [found(GEO, "neu", "2027-01-13", "10:00")];
    assert_eq!(after(&stored, &moved), [at(2, "Geo 8b 2027-01-13 10:00")]);
    // When it is there again, it takes place.
    let back = [
        found(GEO, "a", "2027-01-11", "08:00"),
        found(GEO, "b", "2027-01-12", "10:00"),
    ];
    assert_eq!(after(&stored, &back).len(), 2);
}

#[test]
fn only_what_the_answer_covers_can_be_cancelled() {
    let stored = [
        known(1, GEO, "a", "2027-01-08", "08:00"),
        known(2, GEO, "b", "2027-01-13", "08:00"),
        known(3, GEO, "c", "2027-01-20", "08:00"),
    ];
    let answer = |days: &[&str]| {
        let lessons = days.iter().map(|day| found("Rand", "", day, "12:00"));
        compared(&stored, lessons.collect(), &[]).0
    };
    assert_eq!(answer(&["2027-01-11", "2027-01-15"]), [at(2, "-")]);
    assert_eq!(answer(&["2027-01-13"]), [at(2, "-")]);
    // Nothing is known about any day.
    assert_eq!(answer(&[]), []);

    let incomplete = Answer {
        lessons: around().into(),
        is_incomplete: true,
        ..Answer::default()
    };
    let changes = compare(&stored, incomplete, &HashMap::new());
    assert_eq!((changes.same, changes.cancelled), (vec![], vec![]));
}

/// In February the whole timetable changes, and the program gives every lesson a new number.
#[test]
fn a_new_half_year_moves_the_lessons_within_their_weeks() {
    let days = |days: [&'static str; 2]| days.map(|day| [day, day]).concat();
    let stored: Vec<_> = (1..)
        .zip(days(["2027-01-11", "2027-01-18"]))
        .zip(["08:00", "09:00", "08:00", "09:00"])
        .map(|((id, day), begins)| known(id, GEO, "", day, begins))
        .collect();
    let new: Vec<_> = days(["2027-01-14", "2027-01-21"])
        .into_iter()
        .zip(["11:00", "12:00", "11:00", "12:00"])
        .map(|(day, begins)| found(GEO, "", day, begins))
        .collect();
    assert_eq!(
        after(&stored, &new),
        [
            at(1, "Geo 8b 2027-01-14 11:00"),
            at(2, "Geo 8b 2027-01-14 12:00"),
            at(3, "Geo 8b 2027-01-21 11:00"),
            at(4, "Geo 8b 2027-01-21 12:00"),
        ]
    );
}

/// The simulated program for timetables.
struct Program {
    /// What it answers at any address that has none of its own below.
    answer: Mutex<(u16, String)>,
    asked: Mutex<Vec<String>>,
    /// Requests for "/langsam" wait for it.
    gate: Notify,
}

async fn answer(State(program): State<Arc<Program>>, uri: Uri) -> Response {
    program.asked.lock().unwrap().push(uri.to_string());
    let to = |address: &str| (StatusCode::FOUND, [(LOCATION, address.to_owned())]).into_response();
    match uri.path() {
        "/umzug" => return to("https://neu.test/kalender"),
        "/umzug-hier" => return to("kalender"),
        "/kreis" => return to("/kreis"),
        "/offen" => return to("http://neu.test/kalender"),
        "/router" => return to("https://router.test/kalender"),
        "/router-zahl" => return to("https://192.168.0.1/kalender"),
        "/selbst" => return to("https://[::ffff:127.0.0.1]/kalender"),
        "/unbekannt" => return to("https://unbekannt.test/kalender"),
        "/langsam" => program.gate.notified().await,
        _ => {}
    }
    let (status, text) = program.answer.lock().unwrap().clone();
    (StatusCode::from_u16(status).unwrap(), text).into_response()
}

struct Desk {
    _data: TempDir,
    keys: Arc<Memory>,
    program: Arc<Program>,
    calendar: Arc<Calendar>,
}

impl Desk {
    async fn new() -> Self {
        let program = Arc::new(Program {
            answer: Mutex::new((200, String::new())),
            asked: Mutex::default(),
            gate: Notify::new(),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new()
            .fallback(answer)
            .with_state(program.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let data = tempfile::tempdir().unwrap();
        let keys = Arc::new(Memory::default());
        let mut calendar = Calendar::at(data.path().into(), keys.clone(), "", Some(&origin));
        calendar.links.names = vec![
            ("router.test", vec![[192, 168, 0, 1].into()]),
            ("unbekannt.test", vec![]),
        ];
        calendar.links.patience = Duration::from_secs(5);
        calendar.open(&classes()).unwrap();
        let desk = Self {
            _data: data,
            keys,
            program,
            calendar: Arc::new(calendar),
        };
        desk.shows(&[("Geo 8b", 0, "08:00"), ("Mathe 9c", 1, "10:00")]);
        desk
    }

    /// From now on the program has these lessons: a kind, a day after next Monday and a time.
    fn shows(&self, lessons: &[(&str, i64, &str)]) {
        let lessons = lessons.iter().map(|(kind, day, begins)| {
            let day = self.day(*day).replace('-', "");
            let begins = begins.replace(':', "");
            format!("BEGIN:VEVENT\nUID:{kind}{day}\nSUMMARY:{kind}\nDTSTART:{day}T{begins}00\nDURATION:PT45M\nEND:VEVENT\n")
        });
        let lessons: String = lessons.collect();
        self.answers(200, &format!("BEGIN:VCALENDAR\n{lessons}END:VCALENDAR\n"));
    }

    fn answers(&self, status: u16, text: &str) {
        *self.program.answer.lock().unwrap() = (status, text.into());
    }

    fn day(&self, after_monday: i64) -> String {
        let monday = self.calendar.today().unwrap().monday().plus(7);
        monday.plus(after_monday).to_string()
    }

    /// Every lesson of the next weeks as the teacher sees it.
    fn lessons(&self) -> Vec<String> {
        let (first, last) = (self.day(0), self.day(27));
        let lessons = self.calendar.with(|store| lessons(store, &first, &last));
        let mut lessons = lessons.unwrap();
        lessons.sort_by(|a, b| (&a.day, &a.begins).cmp(&(&b.day, &b.begins)));
        let text = |one: Lesson| {
            let class = one.class.map_or("-".into(), |class| class.to_string());
            format!("{} {class} {:?}", one.title.unwrap(), one.state)
        };
        lessons.into_iter().map(text).collect()
    }

    fn asked(&self) -> usize {
        self.program.asked.lock().unwrap().len()
    }

    async fn connect(&self, path: &str) -> Result<(), TimetableProblem> {
        self.calendar.connect_timetable(&address(path)).await
    }

    fn source(&self) -> Option<TimetableSource> {
        self.calendar.timetable_source(&classes()).unwrap()
    }

    /// The store cannot change this table any more.
    fn block(&self, is_blocked: bool) {
        let query = match is_blocked {
            true => {
                "CREATE TRIGGER blocked BEFORE DELETE ON source BEGIN SELECT RAISE(ABORT, 'no'); END"
            }
            false => "DROP TRIGGER blocked",
        };
        let done = self.calendar.with(|store| Ok(store.execute_batch(query)?));
        done.unwrap();
    }
}

fn classes() -> Vec<Class> {
    let class = |(id, name): (u32, &str)| Class {
        id,
        name: name.into(),
        kind: ClassKind::default(),
        colour: Colour::default(),
        folders: Vec::new(),
    };
    [(1, "8b Geografie"), (2, "9c Mathe")].map(class).into()
}

fn address(path: &str) -> String {
    format!("https://untis.test/{path}?token={SECRET}")
}

const BOTH: [&str; 2] = ["Geo 8b - Held", "Mathe 9c - Held"];

#[tokio::test]
async fn a_link_brings_its_lessons_and_their_classes() {
    let desk = Desk::new().await;
    assert_eq!(desk.source(), None);
    let link = address("kalender").replace("https://", " WebCal://");
    desk.calendar.connect_timetable(&link).await.unwrap();
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));
    assert_eq!(desk.lessons(), BOTH);

    let source = desk.source().unwrap();
    assert_eq!(
        (source.kind, &*source.name),
        (SourceKind::Link, "untis.test")
    );
    let kinds: Vec<_> = (source.kinds.iter())
        .map(|kind| (&*kind.name, kind.goes_to, kind.suggested, kind.coming))
        .collect();
    let open = GoesTo::Open;
    assert_eq!(
        kinds,
        [("Geo 8b", open, Some(1), 1), ("Mathe 9c", open, Some(2), 1)]
    );
    assert_eq!(source.kinds[0].next.as_ref().unwrap().day, desk.day(0));

    let choice = |name: &str, goes_to| KindChoice {
        name: name.into(),
        goes_to,
    };
    let choices = [
        choice("Geo 8b", GoesTo::Class(1)),
        choice("Mathe 9c", GoesTo::Nowhere),
        choice("Gibt es nicht", GoesTo::Class(1)),
    ];
    desk.calendar.assign_kinds(&choices).unwrap();
    assert_eq!(desk.lessons(), ["Geo 8b 1 Held"]);
    let kinds = desk.source().unwrap().kinds;
    assert_eq!(kinds.len(), 2);
    assert_eq!(kinds[0].suggested, None, "the teacher has decided");

    // A new kind is asked for, and what was decided counts for later lessons too.
    desk.shows(&[
        ("Geo 8b", 7, "08:00"),
        ("Mathe 9c", 8, "10:00"),
        ("Chor", 0, "15:00"),
        ("Geo 8b", 0, "08:00"),
    ]);
    desk.calendar.renew_timetable(true).await.unwrap();
    assert_eq!(
        desk.lessons(),
        ["Geo 8b 1 Held", "Chor - Held", "Geo 8b 1 Held"]
    );
    let first = &desk.source().unwrap().kinds[0];
    assert_eq!((&*first.name, first.goes_to), ("Chor", GoesTo::Open));

    // The class goes, and its lessons are not shown any more, also after the next reading.
    desk.calendar.forget_class(1).unwrap();
    desk.calendar.renew_timetable(true).await.unwrap();
    assert_eq!(desk.lessons(), ["Chor - Held"]);
}

/// Which lessons a class has and until when.
#[tokio::test]
async fn a_class_knows_only_its_own_lessons() {
    let desk = Desk::new().await;
    desk.connect("kalender").await.unwrap();
    let today = desk.calendar.today().unwrap();
    let of = |class| {
        let known = desk
            .calendar
            .lessons_of(class, None, today, today.plus(30))
            .unwrap();
        (known.lessons.len(), known.known_until)
    };
    assert_eq!(of(1), (0, None), "nobody has said yet whose they are");
    let choice = KindChoice {
        name: "Geo 8b".into(),
        goes_to: GoesTo::Class(1),
    };
    desk.calendar.assign_kinds(&[choice]).unwrap();
    // The timetable goes on until the lesson of the other class, unless that is already in the next school year.
    let year = |day: &str| Day::parse(day).unwrap().school_year();
    let until = match year(&desk.day(0)) == year(&desk.day(1)) {
        true => desk.day(1),
        false => desk.day(0),
    };
    assert_eq!(of(1), (1, Some(until)));
    assert_eq!(of(2), (0, None));
}

#[tokio::test]
async fn follows_a_few_redirects_but_not_everywhere() {
    use TimetableProblem::{Offline, Refused, Unusable};
    let desk = Desk::new().await;
    for path in ["umzug", "umzug-hier"] {
        desk.connect(path).await.unwrap();
    }
    for (path, problem) in [
        ("kreis", Unusable),
        ("offen", Refused),
        ("router", Refused),
        ("router-zahl", Refused),
        ("selbst", Refused),
        ("unbekannt", Offline),
    ] {
        let before = desk.asked();
        assert_eq!(desk.connect(path).await, Err(problem), "{path}");
        let expected = if path == "kreis" { 4 } else { 1 };
        assert_eq!(desk.asked() - before, expected, "{path}");
    }
    assert_eq!(desk.keys.get(LINK), Some(address("umzug-hier")));
    // The school has its program in its own network, and the teacher has entered that.
    let near = "https://router.test/router-zahl";
    desk.calendar.connect_timetable(near).await.unwrap();
}

#[tokio::test]
async fn refuses_what_is_no_link() {
    let desk = Desk::new().await;
    let long = format!("https://untis.test/{}", "a".repeat(2560));
    for (link, problem) in [
        ("", TimetableProblem::NotALink),
        ("untis.test/kalender", TimetableProblem::NotALink),
        ("http://untis.test/kalender", TimetableProblem::NotALink),
        ("file:///etc/passwd", TimetableProblem::NotALink),
        ("webcal://", TimetableProblem::NotALink),
        ("ähnlich://", TimetableProblem::NotALink),
        (&long, TimetableProblem::TooLong),
    ] {
        let refused = desk.calendar.connect_timetable(link).await;
        assert_eq!(refused, Err(problem), "{link}");
    }
    assert_eq!((desk.asked(), desk.source()), (0, None));
}

#[tokio::test]
async fn without_a_good_answer_everything_stays() {
    use TimetableProblem::{NotACalendar, Refused, TooLarge, Unusable};
    let desk = Desk::new().await;
    desk.connect("kalender").await.unwrap();
    let read = desk.source().unwrap().read;
    let many: Vec<String> = (0..=MAX_KINDS).map(|number| format!("K{number}")).collect();
    let many: Vec<_> = many.iter().map(|kind| (&**kind, 0, "08:00")).collect();
    desk.shows(&many);
    let many = desk.program.answer.lock().unwrap().1.clone();
    for (status, text, problem) in [
        (404, "", Refused),
        (401, "", Refused),
        (429, "", Unusable),
        (503, "", Unusable),
        (200, "<html>Bitte anmelden</html>", NotACalendar),
        (200, "BEGIN:VCALENDAR\nBEGIN:VEVENT\n", NotACalendar),
        (200, &" ".repeat(ics::MAX_BYTES + 1), TooLarge),
        (200, &many, TooLarge),
    ] {
        desk.answers(status, text);
        let renewed = desk.calendar.renew_timetable(true).await;
        assert_eq!(renewed, Err(problem), "{status}");
        assert_eq!(desk.connect("anderer").await, Err(problem), "{status}");
        assert_eq!(desk.lessons(), BOTH);
    }
    assert_eq!(desk.source().unwrap().read, read);
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));

    // A mistake in the package that reads it ends nothing else.
    desk.answers(200, "PANIC");
    let renewed = desk.calendar.renew_timetable(true).await;
    assert_eq!(renewed, Err(NotACalendar));

    // The lesson disappears, and another day shows that the answer covers it.
    desk.shows(&[("Mathe 9c", -7, "10:00"), ("Mathe 9c", 1, "10:00")]);
    desk.calendar.renew_timetable(true).await.unwrap();
    assert_eq!(desk.lessons(), ["Geo 8b - Cancelled", "Mathe 9c - Held"]);
}

#[tokio::test]
async fn reads_again_only_when_it_is_time_or_the_teacher_wants_it() {
    let desk = Desk::new().await;
    assert_eq!(desk.calendar.renew_timetable(true).await, Ok(()));
    assert_eq!(desk.asked(), 0, "there is no link");
    desk.connect("kalender").await.unwrap();
    let renew = async |is_wanted| desk.calendar.renew_timetable(is_wanted).await;
    assert_eq!((renew(false).await, desk.asked()), (Ok(()), 1));
    desk.answers(503, "");
    let broken = Err(TimetableProblem::Unusable);
    assert_eq!((renew(true).await, desk.asked()), (broken, 2));
    // The problem is still there, also without asking again.
    assert_eq!((renew(false).await, desk.asked()), (broken, 2));
    // The clock was set back since then. What the teacher wants is done all the same.
    desk.calendar.tries().last = Some((SystemTime::now() + Duration::from_secs(3600), broken));
    assert_eq!((renew(true).await, desk.asked()), (broken, 3));
    desk.calendar.tries().last = Some((SystemTime::now() + Duration::from_secs(3600), broken));
    assert_eq!((renew(false).await, desk.asked()), (broken, 4));

    // After a start of the app nothing was tried yet.
    desk.calendar.tries().last = None;
    desk.shows(&[("Geo 8b", 0, "08:00")]);
    assert_eq!((renew(false).await, desk.asked()), (Ok(()), 5));

    let now = SystemTime::now();
    let ago = |minutes: u64| now - Duration::from_secs(minutes * 60);
    for (tried, ended, expected) in [
        (ago(239), Ok(()), true),
        (ago(241), Ok(()), false),
        (ago(29), broken, true),
        (ago(31), broken, false),
        // The clock was set back.
        (now + Duration::from_secs(60), Ok(()), false),
    ] {
        assert_eq!(is_fresh(tried, ended, now), expected);
    }
}

#[tokio::test]
async fn two_at_once_read_it_once() {
    let desk = Desk::new().await;
    desk.connect("kalender").await.unwrap();
    desk.keys.put(LINK, &address("langsam"));
    let renew = || {
        let calendar = desk.calendar.clone();
        tokio::spawn(async move { calendar.renew_timetable(true).await })
    };
    let (first, second) = (renew(), renew());
    while desk.asked() < 2 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Both have asked by now.
    tokio::time::sleep(Duration::from_millis(50)).await;
    desk.program.gate.notify_waiters();
    assert_eq!(first.await.unwrap(), Ok(()));
    assert_eq!(second.await.unwrap(), Ok(()));
    assert_eq!(desk.asked(), 2);
}

#[tokio::test]
async fn a_program_that_never_answers_counts_as_unreachable() {
    let mut desk = Desk::new().await;
    let calendar = Arc::get_mut(&mut desk.calendar).unwrap();
    calendar.links.patience = Duration::from_millis(50);
    let refused = desk.connect("langsam").await;
    assert_eq!(refused, Err(TimetableProblem::Offline));
}

/// The teacher removes or replaces the link while the app reads it.
#[tokio::test]
async fn a_slow_answer_brings_nothing_back() {
    for (replaces, is_refused) in [(false, false), (true, false), (true, true)] {
        let desk = Desk::new().await;
        desk.connect("kalender").await.unwrap();
        desk.keys.put(LINK, &address("langsam"));
        let slow = {
            let calendar = desk.calendar.clone();
            tokio::spawn(async move { calendar.renew_timetable(true).await })
        };
        while desk.asked() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        desk.shows(&[("Neu", 0, "08:00")]);
        match replaces {
            true => desk.connect("neu").await.unwrap(),
            false => desk.calendar.remove_timetable().await.unwrap(),
        }
        let expected = desk.lessons();
        // Neither its lessons nor its problem count for what is there now.
        match is_refused {
            true => desk.answers(500, ""),
            false => desk.shows(&[("Alt", 0, "12:00")]),
        }
        desk.program.gate.notify_waiters();
        assert_eq!(slow.await.unwrap(), Ok(()));
        assert_eq!(desk.calendar.renew_timetable(false).await, Ok(()));
        assert_eq!(desk.lessons(), expected);
        let link = replaces.then(|| address("neu"));
        assert_eq!(desk.keys.get(LINK), link);
        assert_eq!(desk.source().is_some(), replaces);
    }
}

#[tokio::test]
async fn a_file_is_read_once_and_takes_the_place_of_the_link() {
    let desk = Desk::new().await;
    desk.connect("kalender").await.unwrap();
    let choice = KindChoice {
        name: "Geo 8b".into(),
        goes_to: GoesTo::Class(1),
    };
    desk.calendar.assign_kinds(&[choice]).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Mein Plan.ics");
    let import = async || desk.calendar.import_timetable(file.clone()).await;
    assert_eq!(import().await, Err(TimetableProblem::File));
    std::fs::write(&file, "kein Kalender").unwrap();
    assert_eq!(import().await, Err(TimetableProblem::NotACalendar));
    std::fs::write(&file, vec![b' '; ics::MAX_BYTES + 1]).unwrap();
    assert_eq!(import().await, Err(TimetableProblem::TooLarge));
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));

    desk.shows(&[("Geo 8b", 1, "12:00"), ("Geo 8b", 3, "12:00")]);
    let new = desk.program.answer.lock().unwrap().1.clone();
    std::fs::write(&file, &new).unwrap();
    // The key store does not let the link go, so nothing has changed.
    desk.keys.locked.store(true, Ordering::SeqCst);
    assert_eq!(import().await, Err(TimetableProblem::KeyStore));
    assert_eq!(desk.source().unwrap().kind, SourceKind::Link);
    desk.keys.locked.store(false, Ordering::SeqCst);
    import().await.unwrap();
    let source = desk.source().unwrap();
    assert_eq!(
        (source.kind, &*source.name),
        (SourceKind::File, "Mein Plan.ics")
    );
    assert_eq!(desk.keys.get(LINK), None);
    // What was decided about the kind stays.
    assert_eq!(
        desk.lessons()[..2],
        ["Geo 8b 1 Held", "Mathe 9c - Cancelled"]
    );

    // From now on nobody asks the key store, which could want a password.
    let asked = desk.asked();
    desk.keys.locked.store(true, Ordering::SeqCst);
    assert_eq!(desk.calendar.renew_timetable(true).await, Ok(()));
    import().await.unwrap();
    desk.calendar.remove_timetable().await.unwrap();
    assert_eq!((desk.asked(), desk.source()), (asked, None));
    assert_eq!(desk.lessons(), [""; 0]);
}

#[tokio::test]
async fn a_locked_key_store_or_a_broken_calendar_changes_nothing() {
    use TimetableProblem::{Calendar as Broken, KeyStore};
    let desk = Desk::new().await;
    let lock = |is_locked| desk.keys.locked.store(is_locked, Ordering::SeqCst);
    lock(true);
    assert_eq!(desk.connect("kalender").await, Err(KeyStore));
    assert_eq!(desk.source(), None);
    lock(false);
    desk.connect("kalender").await.unwrap();
    lock(true);
    assert_eq!(desk.connect("neu").await, Err(KeyStore));
    assert_eq!(desk.calendar.renew_timetable(true).await, Err(KeyStore));
    assert_eq!(desk.calendar.remove_timetable().await, Err(KeyStore));
    lock(false);
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));
    assert_eq!(desk.lessons(), BOTH);

    // The key store has done its part already, and gets back what it had.
    desk.block(true);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Plan.ics");
    std::fs::write(&file, "BEGIN:VCALENDAR\nEND:VCALENDAR\n").unwrap();
    assert_eq!(desk.connect("neu").await, Err(Broken));
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));
    assert_eq!(desk.calendar.import_timetable(file).await, Err(Broken));
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));
    assert_eq!(desk.calendar.remove_timetable().await, Err(Broken));
    assert_eq!(desk.keys.get(LINK), Some(address("kalender")));
    desk.block(false);
    assert_eq!(desk.lessons(), BOTH);

    // On another computer the link is missing. The lessons are there, and the timetable can still be removed.
    desk.keys.entries.lock().unwrap().clear();
    let renewed = desk.calendar.renew_timetable(true).await;
    assert_eq!(renewed, Err(TimetableProblem::NoLink));
    assert_eq!(desk.lessons(), BOTH);
    desk.calendar.remove_timetable().await.unwrap();
    assert_eq!(desk.source(), None);
}

/// A first link does not stay in the key store when its lessons could not be stored.
#[tokio::test]
async fn a_link_that_was_not_stored_is_forgotten() {
    let desk = Desk::new().await;
    let query =
        "CREATE TRIGGER blocked BEFORE INSERT ON source BEGIN SELECT RAISE(ABORT, 'no'); END";
    let block = desk.calendar.with(|store| Ok(store.execute_batch(query)?));
    block.unwrap();
    let refused = desk.connect("kalender").await;
    assert_eq!(refused, Err(TimetableProblem::Calendar));
    assert_eq!(desk.keys.get(LINK), None);
}

/// Everything that can go wrong with a link, for the test below.
#[tokio::test]
#[ignore = "only the next test runs it"]
async fn everything_goes_wrong() {
    let desk = Desk::new().await;
    for path in ["kreis", "offen", "router", "unbekannt", "kalender"] {
        let _ = desk.connect(path).await;
    }
    desk.answers(500, SECRET);
    let _ = desk.calendar.renew_timetable(true).await;
    desk.answers(200, SECRET);
    let _ = desk.calendar.renew_timetable(true).await;
    let nobody = Calendar::at(
        desk._data.path().into(),
        desk.keys.clone(),
        "",
        Some("http://127.0.0.1:9"),
    );
    nobody.open(&classes()).unwrap();
    let _ = nobody.renew_timetable(true).await;
    for error in [
        keyring_core::Error::BadEncoding(SECRET.into()),
        keyring_core::Error::PlatformFailure(SECRET.into()),
        keyring_core::Error::Invalid("link".into(), SECRET.into()),
    ] {
        refused(error);
    }
    // Without a simulated address the name itself is looked for.
    let real = Calendar::new(desk._data.path().into(), desk.keys.clone());
    real.open(&classes()).unwrap();
    let nowhere = format!("https://korrigio.invalid/?token={SECRET}");
    let _ = real.connect_timetable(&nowhere).await;
    let nowhere = format!("https://127.0.0.1:9/?token={SECRET}");
    let _ = real.connect_timetable(&nowhere).await;
    desk.keys.locked.store(true, Ordering::SeqCst);
    let _ = desk.calendar.renew_timetable(true).await;
    eprintln!("the end is reached");
}

/// What the app writes into its log is seen from outside, so that it also contains what packages write.
#[test]
fn the_link_is_in_no_log() {
    let test = "calendar::import::tests::everything_goes_wrong";
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .env("RUST_BACKTRACE", "1")
        .output()
        .unwrap();
    let log = [run.stdout, run.stderr].concat();
    let log = String::from_utf8_lossy(&log);
    assert!(log.contains("the end is reached"), "{log}");
    assert!(
        log.matches("the timetable could not be loaded").count() >= 7,
        "{log}"
    );
    assert!(
        !log.contains(SECRET) && !log.contains("untis.test"),
        "{log}"
    );
}
