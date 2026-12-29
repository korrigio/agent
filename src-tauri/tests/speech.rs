//! Writes down recordings and speaks with the app's own program. The tests with the real model and the real voice, which the app
//! itself loads first (790 MB), only run when they are asked for: `cargo test --test speech -- --ignored --nocapture`.
//!
//! The voice in `recordings/` belongs to nobody who speaks there: it was made by a program with the voice "Thorsten"
//! (CC0, https://github.com/thorstenMueller/Thorsten-Voice).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use korrigio_agent::speech::Speech;
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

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

fn processes() -> System {
    let mut system = System::new().unwrap();
    let kind = ProcessRefreshKind::nothing()
        .with_cmd(UpdateKind::Always)
        .with_cwd(UpdateKind::Always)
        .without_tasks();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    system
}

/// Not the guard, which has the argument as well.
fn writes_down(process: &Process) -> bool {
    process.cmd().get(1).is_some_and(|it| it == "--write-down")
}

/// The program that writes something down for this folder. Linux does not say in which folder it is itself, because it leaves
/// no core dump, but says it of its guard.
async fn until_writing(data: &Path) -> Pid {
    let data = data.file_name().unwrap().to_str().unwrap();
    for _ in 0..200 {
        let system = processes();
        let is_for_data = |process: &&Process| {
            let guard = process.parent().and_then(|guard| system.process(guard));
            let folder = guard.and_then(Process::cwd);
            writes_down(process)
                && folder.is_some_and(|folder| folder.to_string_lossy().contains(data))
        };
        if let Some(process) = system.processes().values().find(is_for_data) {
            return process.pid();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("nothing is written down");
}

async fn until_ended(writer: Pid) {
    for _ in 0..200 {
        if !processes().process(writer).is_some_and(writes_down) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the program is still running");
}

/// The app with everything loaded. The tests share the folder and look for the programs in it, so each has its turn until it
/// drops the last part.
async fn loaded() -> (Speech, PathBuf, tokio::sync::MutexGuard<'static, ()>) {
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let turn = TURN.lock().await;
    // The folder of a teacher can have such a name.
    let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join("Jürgen & Söhne");
    let speech = Speech::new(&app(), &data);
    speech.recogniser.load(|_| {}).await.unwrap();
    speech.voice.load(|_| {}).await.unwrap();
    assert!(speech.recogniser.is_ready() && speech.voice.is_ready());
    (speech, data, turn)
}

/// Files with the right names that are no model. Returns their folder.
fn broken_model(data: &Path) -> PathBuf {
    broken(data, "model")
}

/// `part` is a name in the lock.
fn broken(data: &Path, part: &str) -> PathBuf {
    let lock = include_str!("../../speech/lock.json");
    let lock: serde_json::Value = serde_json::from_str(lock).unwrap();
    let place = data
        .join("speech")
        .join(lock[part]["name"].as_str().unwrap());
    std::fs::create_dir_all(&place).unwrap();
    for file in lock[part]["files"].as_array().unwrap() {
        let file = place.join(file["name"].as_str().unwrap());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "nothing").unwrap();
    }
    place
}

#[tokio::test]
async fn a_model_that_cannot_be_loaded_gives_no_text() {
    let data = tempfile::tempdir().unwrap();
    broken_model(data.path());
    let speech = Speech::new(&app(), data.path());
    let texts = speech.write(&[recording(), recording()]).await;
    assert_eq!(texts, [None, None]);
}

#[tokio::test]
async fn a_voice_that_cannot_be_loaded_is_an_error() {
    let data = tempfile::tempdir().unwrap();
    broken(data.path(), "voice");
    let speech = Speech::new(&app(), data.path());
    let spoken = speech.speak(&["Guten Morgen."], |_| panic!("it has no voice"));
    assert!(spoken.await.is_err());
}

/// It would contain what the teacher said.
#[cfg(target_os = "linux")]
#[test]
fn a_crash_leaves_no_core_dump() {
    use std::os::unix::process::ExitStatusExt;

    let data = tempfile::tempdir().unwrap();
    // Without the limit that many systems set, so that only the program itself prevents it.
    let crashed = std::process::Command::new("sh")
        .args([
            "-c",
            "ulimit -S -c $(ulimit -H -c) && exec \"$0\" --write-down",
        ])
        .arg(app())
        .current_dir(broken_model(data.path()))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(crashed.status.signal().is_some(), "{crashed:?}");
    assert!(!crashed.status.core_dumped(), "{crashed:?}");
}

/// `SPEECH_MINUTES` makes it longer than a minute.
#[tokio::test]
#[ignore = "loads 790 MB"]
async fn writes_down_german_with_terms_and_numbers() {
    let (speech, data, _turn) = loaded().await;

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
    let writer = tokio::select! {
        _ = &mut writing => panic!("it is finished already"),
        writer = until_writing(&data) => writer,
    };
    drop(writing);
    until_ended(writer).await;
}

/// Speaks and then writes down what it has heard. The voice never speaks twice in exactly the same way, and in three of
/// sixty readings one word was written down as another one. So two of three have to be right.
#[tokio::test]
#[ignore = "loads 790 MB"]
async fn speaks_german_that_can_be_understood() {
    let (speech, _, _turn) = loaded().await;

    let texts = [
        "Die Schüler unterscheiden am Ende Längengrade und Breitengrade.",
        "🙂",
        "Der Einstieg dauert 8 bis 10 Minuten, zum Beispiel mit einer Karte.",
    ];
    let readings = [texts; 3].concat();
    let mut sounds = vec![];
    let begin = Instant::now();
    let spoken = speech.speak(&readings, |sound| sounds.push(sound)).await;
    spoken.unwrap();
    println!("speaking took {:.1?}", begin.elapsed());
    assert_eq!(sounds.len(), readings.len());

    // The recogniser wants another rate. The nearest sample is good enough for it.
    let heard = sounds.chunks(texts.len()).flat_map(|reading| {
        [&reading[0], &reading[2]].map(|sound| {
            let count = sound.samples.len() * RATE / sound.rate as usize;
            let near = |place: usize| sound.samples[place * sound.rate as usize / RATE];
            let samples = (0..count).map(|place| f32::from(near(place)) / 32_768.0);
            samples.collect::<Vec<_>>()
        })
    });
    let written = speech.write(&heard.collect::<Vec<_>>()).await;
    println!("{written:?}");
    let is_right = |reading: &[Option<String>]| {
        let text = reading.iter().flatten().cloned().collect::<Vec<_>>();
        let text = text.join(" ");
        let words = [
            "Schüler",
            "Längengrade",
            "Breitengrade",
            "10 Minuten",
            "zum Beispiel",
            "Karte",
        ];
        words.iter().all(|words| text.contains(words))
    };
    assert!(written.iter().all(Option::is_some), "{written:?}");
    let right = written.chunks(2).filter(|reading| is_right(reading));
    assert!(right.count() >= 2, "{written:?}");
}
