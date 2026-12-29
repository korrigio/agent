use std::io::Cursor;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::HeaderMap;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::{ImageFormat, RgbImage};
use serde_json::{Value, json};

use super::*;

pub(super) static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The server of Korrigio. It gives these answers, the first one last, and then takes everything.
#[derive(Default)]
struct Server {
    answers: Mutex<Vec<Answer>>,
    asked: Mutex<Vec<(HeaderMap, Value)>>,
}

#[derive(Clone, Copy)]
enum Answer {
    Status(u16),
    /// It takes the message, and the answer gets lost.
    Lost,
}

async fn answer(State(server): State<Arc<Server>>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let body = serde_json::from_slice(&body).unwrap();
    server.asked.lock().unwrap().push((headers, body));
    let next = server.answers.lock().unwrap().pop();
    match next.unwrap_or(Answer::Status(201)) {
        Answer::Status(status) => StatusCode::from_u16(status).unwrap(),
        Answer::Lost => std::future::pending().await,
    }
}

async fn server(answers: &[Answer]) -> (Arc<Server>, Sender) {
    let server = Arc::new(Server {
        answers: Mutex::new(answers.iter().rev().copied().collect()),
        ..Server::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/feedback", listener.local_addr().unwrap());
    let router = Router::new()
        .fallback(answer)
        .layer(DefaultBodyLimit::disable())
        .with_state(server.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (server, Sender::to(address, Duration::from_millis(500)))
}

impl Server {
    fn keys(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        let keys = asked.iter().map(|(headers, _)| &headers["idempotency-key"]);
        keys.map(|key| key.to_str().unwrap().to_owned()).collect()
    }
}

const WORDS: &str = "Das Arbeitsblatt für GEHEIM hat einen Fehler.";
const EMAIL: &str = "lehrkraft@schule.example";

fn feedback(message: &str, email: &str) -> Feedback {
    Feedback {
        kind: FeedbackKind::Bug,
        message: message.into(),
        email: email.into(),
        picture: None,
    }
}

#[tokio::test]
async fn sends_what_stands_in_the_panel_and_nothing_else() {
    let (server, sender) = server(&[]).await;
    let whole = Feedback {
        kind: FeedbackKind::Suggestion,
        picture: Some("data:image/png;base64,AAAA".into()),
        ..feedback(&format!("  {WORDS}\n"), &format!(" {EMAIL} "))
    };
    assert_eq!(sender.send(&whole).await, Ok(()));
    assert_eq!(sender.send(&feedback(WORDS, " ")).await, Ok(()));
    let asked = server.asked.lock().unwrap();
    let about_app = |body: Value| {
        let mut body = body;
        body["app_version"] = env!("CARGO_PKG_VERSION").into();
        body["platform"] = std::env::consts::OS.into();
        body["os_version"] = system().into();
        body
    };
    assert_eq!(
        asked[0].1,
        about_app(json!({
            "feedback_type": "suggestion",
            "message": WORDS,
            "contact_email": EMAIL,
            "image_base64": "data:image/png;base64,AAAA",
        }))
    );
    assert_eq!(
        asked[1].1,
        about_app(json!({ "feedback_type": "bug", "message": WORDS }))
    );
    let mut names: Vec<_> = asked[0].0.keys().map(|name| name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "accept",
            "content-length",
            "content-type",
            "host",
            "idempotency-key",
            "user-agent"
        ]
    );
    assert_eq!(asked[0].0["user-agent"], web::NAME);
    assert!((1..=MAX_SYSTEM).contains(&system().chars().count()));
}

#[tokio::test]
async fn a_second_try_after_a_lost_answer_has_the_same_key() {
    let (server, sender) = server(&[Answer::Lost, Answer::Status(409), Answer::Status(201)]).await;
    let message = feedback(WORDS, EMAIL);
    assert_eq!(sender.send(&message).await, Err(FeedbackProblem::Offline));
    // The server is still busy with the first one.
    assert_eq!(
        sender.send(&message).await,
        Err(FeedbackProblem::Unavailable)
    );
    let other = feedback("Etwas ganz anderes.", EMAIL);
    let same = server.keys();
    assert_eq!(same[0], same[1]);
    assert!(Uuid::parse_str(&same[0]).is_ok_and(|key| key.get_version_num() == 4));
    assert_eq!(sender.send(&message).await, Ok(()));
    assert_eq!(server.keys()[2], same[0]);
    // It has arrived. The same words later are a new message, and other words always are.
    assert_eq!(sender.send(&message).await, Ok(()));
    assert_eq!(sender.send(&other).await, Ok(()));
    let keys = server.keys();
    assert!(keys[3] != keys[0] && keys[4] != keys[0] && keys[4] != keys[3]);
}

#[tokio::test]
async fn other_words_after_a_failure_have_another_key() {
    let (server, sender) = server(&[Answer::Status(503)]).await;
    let sent = sender.send(&feedback(WORDS, "")).await;
    assert_eq!(sent, Err(FeedbackProblem::Unavailable));
    assert_eq!(sender.send(&feedback(WORDS, EMAIL)).await, Ok(()));
    let keys = server.keys();
    assert_ne!(keys[0], keys[1]);
}

#[tokio::test]
async fn explains_every_answer_and_logs_nothing_of_the_message() {
    use FeedbackProblem::*;
    let refusals = [
        (400, Refused),
        (404, Unavailable),
        (409, Unavailable),
        (413, PictureTooLarge),
        (422, Refused),
        (429, TooMany),
        (500, Unavailable),
        (503, Unavailable),
        // It never sends the message on to another address.
        (307, Unavailable),
    ];
    let answers = refusals.map(|(status, _)| Answer::Status(status));
    let (server, sender) = server(&[&answers[..], &[Answer::Lost]].concat()).await;
    let message = feedback(WORDS, EMAIL);
    for (status, problem) in refusals {
        assert_eq!(sender.send(&message).await, Err(problem), "{status}");
    }
    assert_eq!(sender.send(&message).await, Err(Offline));
    assert_eq!(server.asked.lock().unwrap().len(), refusals.len() + 1);
    // Nobody listens there.
    let nowhere = Sender::to("http://127.0.0.1:9/feedback".into(), PATIENCE);
    assert_eq!(nowhere.send(&message).await, Err(Offline));
    let logged = LOGGED.lock().unwrap().join("\n");
    assert!(logged.contains("HTTP 422") && logged.contains("cannot be reached"));
    assert!(
        !logged.contains("GEHEIM") && !logged.contains("schule.example"),
        "{logged}"
    );
}

#[tokio::test]
async fn refuses_what_the_server_would_refuse() {
    use FeedbackProblem::*;
    let (server, sender) = server(&[]).await;
    let sent = async |message: &str, email: &str| sender.send(&feedback(message, email)).await;
    assert_eq!(sent("  zu kurz     ", "").await, Err(TooShort));
    assert_eq!(sent(&"ä".repeat(5001), "").await, Err(TooLong));
    for email in [
        "schule",
        "a@b",
        "@schule.de",
        "a@.de",
        "a@schule.",
        "a b@schule.de",
        "a@b@schule.de",
        "ä@schule.de",
        &format!("a@{}.de", "b".repeat(250)),
    ] {
        assert_eq!(sent(WORDS, email).await, Err(EmailInvalid), "{email}");
    }
    assert!(server.asked.lock().unwrap().is_empty());
    assert_eq!(sent(&"ä".repeat(10), "").await, Ok(()));
    assert_eq!(
        sent(&"ä".repeat(5000), "a.b+c@mail.schule.de").await,
        Ok(())
    );
}

fn file(name: &str, bytes: &[u8]) -> (tempfile::TempDir, Chosen) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    (folder, Chosen::File(path))
}

fn drawn(format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    let image = RgbImage::from_pixel(60, 30, image::Rgb([200, 0, 0]));
    image.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

#[tokio::test]
async fn takes_pictures_and_only_them() {
    let kinds = [
        ("a.png", ImageFormat::Png, "data:image/png;base64,"),
        ("a.JPG", ImageFormat::Jpeg, "data:image/jpeg;base64,"),
        ("a.webp", ImageFormat::WebP, "data:image/jpeg;base64,"),
        ("a.bmp", ImageFormat::Bmp, "data:image/png;base64,"),
    ];
    for (name, format, begin) in kinds {
        let (_folder, chosen) = file(name, &drawn(format));
        let address = picture(chosen).await.unwrap();
        let content = address
            .strip_prefix(begin)
            .unwrap_or_else(|| panic!("{name}"));
        let picture = image::load_from_memory(&STANDARD.decode(content).unwrap()).unwrap();
        assert_eq!((picture.width(), picture.height()), (60, 30));
    }
    let pasted = Chosen::Pixels {
        width: 1,
        height: 1,
        pixels: vec![0; 4],
    };
    assert!(picture(pasted).await.is_ok());

    let not_pictures = [
        ("brief.pdf", &b"%PDF-1.7"[..]),
        ("kaputt.png", b"kein Bild"),
        ("leer.png", b""),
        ("foto.heic", b"\0\0\0\x18ftypheic"),
    ];
    for (name, bytes) in not_pictures {
        let (_folder, chosen) = file(name, bytes);
        assert_eq!(
            picture(chosen).await,
            Err(FeedbackProblem::NotAPicture),
            "{name}"
        );
    }
    let folder = tempfile::tempdir().unwrap();
    let chosen = Chosen::File(folder.path().into());
    assert_eq!(picture(chosen).await, Err(FeedbackProblem::NotAPicture));
    let gone = Chosen::File(folder.path().join("GEHEIM.png"));
    assert_eq!(picture(gone).await, Err(FeedbackProblem::Unreadable));
    let logged = LOGGED.lock().unwrap().join("\n");
    assert!(logged.contains("cannot be read") && !logged.contains("GEHEIM"));
    let no_clipboard = FeedbackProblem::from(Problem::NoClipboard);
    assert_eq!(no_clipboard, FeedbackProblem::NoClipboard);
    let other = FeedbackProblem::from(Problem::Failed);
    assert_eq!(other, FeedbackProblem::Failed);
}

#[tokio::test]
async fn a_picture_does_not_say_where_it_was_taken() {
    // A small photo that is upright already, with a note of the camera.
    let jpeg = drawn(ImageFormat::Jpeg);
    let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\0\0\0\0\0".to_vec();
    exif.extend(b"GEHEIMER ORT");
    let length = (exif.len() + 2) as u16;
    let noted = [
        &jpeg[..2],
        &[0xff, 0xe1],
        &length.to_be_bytes(),
        &exif,
        &jpeg[2..],
    ]
    .concat();
    let (_folder, chosen) = file("a.jpg", &noted);
    let address = picture(chosen).await.unwrap();
    let content = STANDARD.decode(address.split_once(',').unwrap().1).unwrap();
    assert!(image::load_from_memory(&content).is_ok());
    assert!(!content.windows(7).any(|part| part == b"GEHEIME"));
}

#[tokio::test]
async fn refuses_a_picture_that_is_too_large() {
    let (_folder, chosen) = file("a.png", b"");
    let Chosen::File(path) = &chosen else {
        unreachable!()
    };
    // Without its content, this takes no room on the disk.
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert_eq!(picture(chosen).await, Err(FeedbackProblem::PictureTooLarge));
    let too_heavy = || {
        Ok(Photo {
            format: crate::ai::PictureFormat::Png,
            bytes: vec![0; MAX_PICTURE_BYTES + 1],
            preview: vec![],
        })
    };
    assert_eq!(
        prepared(too_heavy).await,
        Err(FeedbackProblem::PictureTooLarge)
    );
}

#[tokio::test]
async fn sends_what_the_agent_has_suggested_and_nothing_else() {
    let (server, sender) = server(&[]).await;
    let suggested = Feedback::suggested(FeedbackKind::Bug, WORDS.into());
    sender.send(&suggested).await.unwrap();
    let asked = server.asked.lock().unwrap();
    let body = &asked[0].1;
    assert_eq!(body["message"], WORDS);
    let mut fields: Vec<_> = body.as_object().unwrap().keys().collect();
    fields.sort();
    let expected = [
        "app_version",
        "feedback_type",
        "message",
        "os_version",
        "platform",
    ];
    assert_eq!(fields, expected);
}
