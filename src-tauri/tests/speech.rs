//! Writes down recordings with the app's own program. The test with the real model, which the app itself loads first (670 MB),
//! only runs when it is asked for: `cargo test --test speech -- --ignored --nocapture`.
//!
//! The voice in `recordings/` belongs to nobody who speaks there: it was made by a program with the voice "Thorsten"
//! (CC0, https://github.com/thorstenMueller/Thorsten-Voice).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use korrigio_agent::speech::Speech;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

const RATE: usize = 16_000;

/// What the voice says in the recording.
const SPOKEN: &str = "Ich möchte mit der Klasse 8b das Gradnetz der Erde behandeln. Die Schüler sollen am Ende \
    Längengrade und Breitengrade unterscheiden. Wir haben 45 Minuten Zeit und im Buch steht das auf Seite 47.";

/// The longest piece that the app makes.
const PIECE: usize = 28 * RATE;

fn recording() -> Vec<f32> {
    let bytes = include_bytes!("recordings/gradnetz.wav");
    let samples = &bytes[44..];
    let samples = samples.as_chunks().0.iter();
    samples
        .map(|bytes| f32::from(i16::from_le_bytes(*bytes)) / 32_768.0)
        .collect()
}

fn app() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_korrigio-agent")
        .expect("cargo sets it")
        .into()
}

/// How many programs of the app write something down for this folder.
fn writing_in(data: &Path) -> usize {
    let mut system = System::new().unwrap();
    let kind = ProcessRefreshKind::nothing()
        .with_cmd(UpdateKind::Always)
        .with_cwd(UpdateKind::Always)
        .without_tasks();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let data = data.file_name().unwrap().to_str().unwrap();
    let writes = |process: &&sysinfo::Process| {
        // Not the guard, which has the argument as well.
        let is_program = process.cmd().get(1).is_some_and(|it| it == "--write-down");
        let folder = process.cwd().map(|cwd| cwd.to_string_lossy().into_owned());
        is_program && folder.is_some_and(|folder| folder.contains(data))
    };
    system.processes().values().filter(writes).count()
}

async fn until_writing(data: &Path, count: usize) {
    for _ in 0..200 {
        if writing_in(data) == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "{} programs are running instead of {count}",
        writing_in(data)
    );
}

#[tokio::test]
async fn a_model_that_cannot_be_loaded_gives_no_text() {
    let data = tempfile::tempdir().unwrap();
    let lock = include_str!("../../speech/lock.json");
    let lock: serde_json::Value = serde_json::from_str(lock).unwrap();
    let place = data
        .path()
        .join("speech")
        .join(lock["model"]["name"].as_str().unwrap());
    std::fs::create_dir_all(&place).unwrap();
    for file in lock["model"]["files"].as_array().unwrap() {
        std::fs::write(place.join(file["name"].as_str().unwrap()), "nothing").unwrap();
    }
    let speech = Speech::new(&app(), data.path());
    let texts = speech.write(&[recording(), recording()]).await;
    assert_eq!(texts, [None, None]);
}

/// `SPEECH_MINUTES` makes it longer than a minute.
#[tokio::test]
#[ignore = "loads 670 MB"]
async fn writes_down_german_with_terms_and_numbers() {
    // The folder of a teacher can have such a name.
    let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join("Jürgen & Söhne");
    let speech = Speech::new(&app(), &data);
    speech.model.load(|_| {}).await.unwrap();
    assert!(speech.model.is_ready());

    let recording = recording();
    let texts = speech.write(std::slice::from_ref(&recording)).await;
    let text = texts[0].as_deref().expect("nothing was written down");
    println!("{text}");
    for number in ["Klasse 8b", "45 Minuten", "Seite 47"] {
        assert!(text.contains(number), "{number} is not in: {text}");
    }
    // The model calculates a little differently on each kind of processor, so single words can differ.
    let written: Vec<_> = text.split(' ').collect();
    let missing: Vec<_> = (SPOKEN.split(' '))
        .filter(|word| !written.contains(word))
        .collect();
    assert!(missing.len() <= 3, "{missing:?} are not in: {text}");

    let minutes = std::env::var("SPEECH_MINUTES").map_or(1, |minutes| minutes.parse().unwrap());
    let spoken: Vec<f32> = recording
        .into_iter()
        .cycle()
        .take(minutes * 60 * RATE)
        .collect();
    let pieces: Vec<_> = spoken.chunks(PIECE).map(<[f32]>::to_vec).collect();
    let begin = Instant::now();
    let texts = speech.write(&pieces).await;
    println!("{minutes} minutes of speech took {:.1?}", begin.elapsed());
    assert!(texts.iter().all(Option::is_some), "{texts:?}");
    let words = texts.iter().flatten().map(|text| text.split(' ').count());
    assert!(words.sum::<usize>() > minutes * 90, "{texts:?}");

    // The window is closed meanwhile.
    let pieces = vec![pieces[0].clone(); 60];
    let mut writing = Box::pin(speech.write(&pieces));
    tokio::select! {
        _ = &mut writing => panic!("it is finished already"),
        () = until_writing(&data, 1) => {}
    }
    drop(writing);
    until_writing(&data, 0).await;
}
