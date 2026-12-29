//! Dictation with a simulated microphone and a simulated program. The tests of the recording are based on those in
//! `src-tauri/src/speech/capture.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0; changed on 2026-12-24.
//! The real model is tested in `tests/speech.rs`.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

use super::record::*;
use super::*;
use crate::agent::{self, Commons};
use crate::ai::Ai;
use crate::files::FileService;
use crate::key_store::SystemKeyStore;
use crate::pages::Pages;
use crate::workspace::Workspace;

const SECOND: usize = RATE as usize;
const FAST: Duration = Duration::from_millis(1);
const LONG: Duration = Duration::from_secs(10);

fn tone(frames: usize, channels: usize, loudness: f32) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            let sample = loudness * (frame as f32 * 0.05).sin();
            std::iter::repeat_n(sample, channels)
        })
        .collect()
}

/// Speech with half a second of silence at each of these times.
fn speech(seconds: usize, pauses: &[usize]) -> Vec<f32> {
    let mut samples = tone(seconds * SECOND, 1, 0.3);
    for pause in pauses {
        samples[pause * SECOND..pause * SECOND + SECOND / 2].fill(0.0);
    }
    samples
}

/// Brings these samples one after the other and then nothing.
struct Simulated {
    opens: Result<(), DictationProblem>,
    rate: u32,
    channels: u16,
    reads: Vec<Vec<f32>>,
    /// Whether the microphone is open.
    open: Arc<AtomicBool>,
}

impl Simulated {
    fn with(reads: Vec<Vec<f32>>) -> Self {
        Self {
            opens: Ok(()),
            rate: RATE,
            channels: 1,
            reads,
            open: Arc::default(),
        }
    }

    fn refusing(problem: DictationProblem) -> Self {
        Self {
            opens: Err(problem),
            ..Self::with(vec![])
        }
    }
}

struct SimulatedStream {
    rate: u32,
    channels: u16,
    reads: std::vec::IntoIter<Vec<f32>>,
    open: Arc<AtomicBool>,
}

impl Microphone for Simulated {
    fn open(&self) -> Result<Box<dyn Stream>, DictationProblem> {
        self.opens?;
        self.open.store(true, SeqCst);
        Ok(Box::new(SimulatedStream {
            rate: self.rate,
            channels: self.channels,
            reads: self.reads.clone().into_iter(),
            open: self.open.clone(),
        }))
    }
}

impl Stream for SimulatedStream {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn read(&mut self, into: &mut Vec<f32>) {
        into.extend(self.reads.next().unwrap_or_default());
    }
}

impl Drop for SimulatedStream {
    fn drop(&mut self) {
        self.open.store(false, SeqCst);
    }
}

struct Heard {
    end: Option<Result<End, DictationProblem>>,
    /// The lengths of the pieces in samples.
    pieces: Vec<usize>,
    loudness: Vec<f32>,
}

/// Records until the microphone brings nothing any more, which counts as gone.
fn heard(microphone: &Simulated, controls: &Controls) -> Heard {
    let pieces = RefCell::new(Vec::new());
    let loudness = RefCell::new(Vec::new());
    let end = record(
        microphone,
        controls,
        &|value| loudness.borrow_mut().push(value),
        &|piece| pieces.borrow_mut().push(piece.len()),
        FAST,
        FAST * 20,
    );
    Heard {
        end,
        pieces: pieces.into_inner(),
        loudness: loudness.into_inner(),
    }
}

#[test]
fn stereo_becomes_one_channel_in_the_rate_of_the_model() {
    let microphone = Simulated {
        rate: 48_000,
        channels: 2,
        ..Simulated::with(vec![tone(48_000, 2, 0.5)])
    };
    let heard = heard(&microphone, &Controls::default());
    assert_eq!(heard.pieces, [SECOND]);
    assert_eq!(heard.loudness.len(), 10, "one for each tenth of a second");
    let loud = |value: &f32| (0.5..=1.0).contains(value);
    assert!(heard.loudness.iter().all(loud), "{:?}", heard.loudness);
}

#[test]
fn a_long_recording_is_cut_at_its_quietest_moments() {
    let microphone = Simulated::with(vec![speech(70, &[24, 49])]);
    let heard = heard(&microphone, &Controls::default());
    let [first, second, rest] = heard.pieces[..] else {
        panic!("{:?}", heard.pieces);
    };
    let pause = |start: usize| start * SECOND..=start * SECOND + SECOND / 2;
    assert!(pause(24).contains(&first), "{first}");
    assert!(pause(49).contains(&(first + second)), "{second}");
    assert_eq!(first + second + rest, 70 * SECOND - 1);
}

#[test]
fn the_pieces_come_while_the_teacher_still_speaks() {
    // Ten minutes in one go, one second at a time.
    let second = tone(SECOND, 1, 0.3);
    let microphone = Simulated::with(vec![second; 600]);
    let controls = Controls::default();
    let (tenths, pieces, at_first) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let end = record(
        &microphone,
        &controls,
        &|_| {
            tenths.set(tenths.get() + 1);
            if tenths.get() == 5999 {
                controls.end.cancel();
            }
        },
        &|piece| {
            assert!(piece.len() <= 28 * SECOND);
            if pieces.get() == 0 {
                at_first.set(tenths.get());
            }
            pieces.set(pieces.get() + piece.len());
        },
        Duration::ZERO,
        LONG,
    );
    assert_eq!(end, Some(Ok(End::Ended)));
    assert!(at_first.get() < 300, "{}", at_first.get());
    assert_eq!(pieces.get(), 600 * SECOND - 1);
}

#[test]
fn a_forgotten_microphone_is_closed_after_15_minutes() {
    let minute = tone(60 * SECOND, 1, 0.3);
    let microphone = Simulated::with(vec![minute; 20]);
    let heard = heard(&microphone, &Controls::default());
    assert_eq!(heard.end, Some(Ok(End::Full)));
    assert_eq!(heard.pieces.iter().sum::<usize>(), 15 * 60 * SECOND);
    assert!(!microphone.open.load(SeqCst));
}

#[test]
fn a_click_keeps_what_was_said_until_then() {
    let microphone = Simulated::with(vec![tone(SECOND, 1, 0.3); 3]);
    let controls = Controls::default();
    controls.end.cancel();
    let heard = heard(&microphone, &controls);
    assert_eq!(heard.end, Some(Ok(End::Ended)));
    assert_eq!(heard.pieces.len(), 1);
}

#[test]
fn a_microphone_that_is_gone_keeps_what_was_said() {
    let microphone = Simulated::with(vec![speech(30, &[])]);
    let heard = heard(&microphone, &Controls::default());
    assert_eq!(heard.end, Some(Ok(End::Lost)));
    assert_eq!(heard.pieces.iter().sum::<usize>(), 30 * SECOND - 1);
}

#[test]
fn a_microphone_that_is_refused_missing_or_mute_is_told() {
    for problem in [DictationProblem::NotAllowed, DictationProblem::NoMicrophone] {
        let heard = heard(&Simulated::refusing(problem), &Controls::default());
        assert_eq!(heard.end, Some(Err(problem)));
    }
    let mute = heard(&Simulated::with(vec![]), &Controls::default());
    assert_eq!(mute.end, Some(Err(DictationProblem::NoMicrophone)));
}

#[test]
fn silence_is_not_written_down() {
    // Quieter than speech into a quiet microphone, and longer than one piece.
    let microphone = Simulated::with(vec![tone(40 * SECOND, 1, 0.001)]);
    let silent = heard(&microphone, &Controls::default());
    assert_eq!(silent.pieces, [0_usize; 0]);
    assert_eq!(silent.end, Some(Err(DictationProblem::NothingHeard)));

    let quiet = heard(
        &Simulated::with(vec![tone(SECOND, 1, 0.002)]),
        &Controls::default(),
    );
    assert_eq!(quiet.pieces.len(), 1);

    // A long pause in the middle.
    let mut samples = speech(90, &[]);
    samples[25 * SECOND..60 * SECOND].fill(0.0);
    let paused = heard(&Simulated::with(vec![samples]), &Controls::default());
    let written = paused.pieces.iter().sum::<usize>();
    assert!(written < 80 * SECOND, "{written}");
}

#[test]
fn only_zeros_on_macos_mean_a_refusal() {
    // Also when they are longer than a piece, which is given on or left out before the end.
    let zeros = heard(
        &Simulated::with(vec![vec![0.0; 40 * SECOND]]),
        &Controls::default(),
    );
    let expected = match cfg!(target_os = "macos") {
        true => DictationProblem::NotAllowed,
        false => DictationProblem::NothingHeard,
    };
    assert_eq!(zeros.end, Some(Err(expected)));
    assert_eq!(silence(true, true), DictationProblem::NotAllowed);
    assert_eq!(silence(false, true), DictationProblem::NothingHeard);
    assert_eq!(silence(true, false), DictationProblem::NothingHeard);
}

#[test]
fn the_words_of_the_systems_for_a_refusal_are_understood() {
    for (words, problem) in [
        (
            "BuildStream(Error { kind: PermissionDenied })",
            DictationProblem::NotAllowed,
        ),
        (
            "Access is denied. (0x80070005)",
            DictationProblem::NotAllowed,
        ),
        ("NoDevice", DictationProblem::NoMicrophone),
    ] {
        assert_eq!(not_opened(&words), problem, "{words}");
    }
}

#[test]
fn a_recording_that_is_discarded_before_it_begins_opens_no_microphone() {
    let controls = Controls::default();
    controls.discard.cancel();
    let refusing = Simulated::refusing(DictationProblem::NoMicrophone);
    assert_eq!(heard(&refusing, &controls).end, None);
}

/// Writes the length of each piece in seconds, and fails for the calls that `fails` names.
struct Scripted {
    calls: Arc<AtomicUsize>,
    /// The number of the call, counted from 1, and the piece in it.
    fails: fn(usize, usize) -> bool,
    memory: Arc<Semaphore>,
    /// Never comes to an end.
    hangs: bool,
    running: Arc<AtomicBool>,
}

impl Default for Scripted {
    fn default() -> Self {
        Self {
            calls: Arc::default(),
            fails: |_, _| false,
            memory: Arc::new(Semaphore::new(1)),
            hangs: false,
            running: Arc::default(),
        }
    }
}

struct Running(Arc<AtomicBool>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(false, SeqCst);
    }
}

impl WritesDown for Scripted {
    async fn turn(&self) -> Box<dyn Send + '_> {
        Box::new(self.memory.acquire().await.unwrap())
    }

    async fn write(&self, pieces: &[Vec<f32>]) -> Vec<Option<String>> {
        let call = self.calls.fetch_add(1, SeqCst) + 1;
        self.running.store(true, SeqCst);
        let _running = Running(self.running.clone());
        if self.hangs {
            std::future::pending::<()>().await;
        }
        let texts = pieces.iter().enumerate().map(|(number, piece)| {
            (!(self.fails)(call, number)).then(|| format!("{}s", piece.len() / SECOND))
        });
        texts.collect()
    }
}

/// The dictation of pieces with these lengths in seconds, which all wait already.
async fn written(
    seconds: &[usize],
    writer: &Scripted,
    end: Result<End, DictationProblem>,
) -> Dictation {
    let (piece, pieces) = unbounded_channel();
    for seconds in seconds {
        piece.send(vec![0.1; seconds * SECOND]).unwrap();
    }
    drop(piece);
    let (sender, ended) = oneshot::channel();
    sender.send(Some(end)).unwrap();
    dictation(pieces, ended, writer).await.unwrap()
}

fn ended(text: &str, problem: Option<DictationProblem>) -> Dictation {
    Dictation::Ended {
        text: text.into(),
        problem,
    }
}

#[tokio::test]
async fn the_texts_of_all_pieces_are_joined() {
    let writer = Scripted::default();
    let result = written(&[1, 2, 3], &writer, Ok(End::Ended)).await;
    assert_eq!(result, ended("1s 2s 3s", None));
    assert_eq!(writer.calls.load(SeqCst), 1, "together");
    for (end, problem) in [
        (End::Lost, DictationProblem::MicrophoneLost),
        (End::Full, DictationProblem::TimeOver),
    ] {
        let result = written(&[1], &Scripted::default(), Ok(end)).await;
        assert_eq!(result, ended("1s", Some(problem)));
    }
    let nothing = Some(DictationProblem::NothingHeard);
    let result = written(&[], &writer, Err(DictationProblem::NothingHeard)).await;
    assert_eq!(result, ended("", nothing));
}

#[test]
fn an_empty_text_means_that_nothing_was_heard() {
    let empty = [Some(String::new())];
    let nothing = Some(DictationProblem::NothingHeard);
    assert_eq!(result(&empty, Ok(End::Ended)), ended("", nothing));
}

#[tokio::test]
async fn a_bad_piece_does_not_take_others_with_it() {
    // The program breaks down at the second piece, and alone the others work.
    let writer = Scripted {
        fails: |call, piece| (call == 1 && piece > 0) || call == 2,
        ..Scripted::default()
    };
    let result = written(&[1, 2, 3, 4], &writer, Ok(End::Ended)).await;
    let incomplete = Some(DictationProblem::Incomplete);
    assert_eq!(result, ended("1s […] 3s 4s", incomplete));

    let writer = Scripted {
        fails: |call, _| call == 1,
        ..Scripted::default()
    };
    let result = written(&[1, 2], &writer, Ok(End::Ended)).await;
    assert_eq!(result, ended("1s 2s", None));
}

#[tokio::test]
async fn a_program_that_never_works_is_not_started_for_every_piece() {
    let writer = Scripted {
        fails: |_, _| true,
        ..Scripted::default()
    };
    let result = written(&[1; 30], &writer, Ok(End::Ended)).await;
    assert_eq!(result, ended("", Some(DictationProblem::Failed)));
    assert_eq!(writer.calls.load(SeqCst), 3);
}

type Steps = UnboundedReceiver<Dictation>;

fn begun(microphone: Simulated, writer: Scripted) -> (Controls, Steps) {
    let controls = Controls::default();
    let (step, steps) = unbounded_channel();
    let tell = move |told| drop(step.send(told));
    run(microphone, writer, controls.clone(), tell).unwrap();
    (controls, steps)
}

async fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let wait = async {
        while !is_so() {
            tokio::time::sleep(FAST).await;
        }
    };
    timeout(LONG, wait).await.expect(what);
}

/// The steps without the loudness, until nobody can tell any more.
async fn rest(mut steps: Steps) -> Vec<Dictation> {
    let mut told = Vec::new();
    let all = async {
        while let Some(step) = steps.recv().await {
            if !matches!(step, Dictation::Loudness(_)) {
                told.push(step);
            }
        }
    };
    timeout(LONG, all).await.expect("nothing ends it");
    told
}

#[tokio::test]
async fn while_others_need_the_memory_the_pieces_wait_and_are_written_together() {
    let writer = Scripted::default();
    let (memory, calls) = (writer.memory.clone(), writer.calls.clone());
    let others = memory.clone().acquire_owned().await.unwrap();
    let microphone = Simulated::with(vec![speech(100, &[25, 50, 75])]);
    let open = microphone.open.clone();
    let (controls, steps) = begun(microphone, writer);
    until("it does not begin", || open.load(SeqCst)).await;
    controls.end.cancel();
    until("it stays open", || !open.load(SeqCst)).await;
    assert_eq!(calls.load(SeqCst), 0);
    drop(others);
    let told = rest(steps).await;
    let [
        Dictation::Writing,
        Dictation::Ended {
            text,
            problem: None,
        },
    ] = &told[..]
    else {
        panic!("{told:?}");
    };
    assert_eq!(text.split(' ').count(), 4, "{text}");
    assert_eq!(calls.load(SeqCst), 1);
}

#[tokio::test]
async fn a_closed_window_ends_the_recording_the_wait_and_the_program() {
    // While the teacher speaks. The microphone goes on for longer than the test.
    let microphone = Simulated::with(vec![tone(SECOND / 10, 1, 0.3); 5000]);
    let open = microphone.open.clone();
    let (controls, steps) = begun(microphone, Scripted::default());
    until("it does not begin", || open.load(SeqCst)).await;
    controls.discard.cancel();
    assert_eq!(rest(steps).await, []);
    assert!(!open.load(SeqCst));

    // While it waits for the memory.
    let writer = Scripted::default();
    let (memory, calls) = (writer.memory.clone(), writer.calls.clone());
    let others = memory.clone().acquire_owned().await.unwrap();
    let (controls, mut steps) = begun(Simulated::with(vec![speech(1, &[])]), writer);
    controls.end.cancel();
    while steps.recv().await != Some(Dictation::Writing) {}
    controls.discard.cancel();
    assert_eq!(rest(steps).await, []);
    drop(others);
    assert_eq!(calls.load(SeqCst), 0);
    assert_eq!(memory.available_permits(), 1);

    // While the program runs.
    let writer = Scripted {
        hangs: true,
        ..Scripted::default()
    };
    let (memory, running) = (writer.memory.clone(), writer.running.clone());
    let (controls, steps) = begun(Simulated::with(vec![speech(1, &[])]), writer);
    controls.end.cancel();
    until("it does not run", || running.load(SeqCst)).await;
    controls.discard.cancel();
    assert_eq!(rest(steps).await, [Dictation::Writing]);
    assert!(!running.load(SeqCst));
    assert_eq!(memory.available_permits(), 1);
}

#[tokio::test]
async fn a_refused_microphone_reaches_the_window() {
    let refusing = Simulated::refusing(DictationProblem::NotAllowed);
    let (_controls, steps) = begun(refusing, Scripted::default());
    let refused = Some(DictationProblem::NotAllowed);
    assert_eq!(rest(steps).await, [ended("", refused)]);
}

/// An agent that nobody has asked for anything yet.
fn agent(data: &Path) -> Arc<Agent> {
    let nothing = Path::new("");
    let keys = Arc::new(SystemKeyStore::new("de.korrigio.test"));
    Arc::new(Agent {
        ai: Arc::new(Ai::new(keys.clone())),
        files: Arc::new(FileService::new(data.into())),
        workspace: Workspace::new(nothing, nothing, nothing),
        pages: Pages::new(nothing, nothing, None, data),
        commons: Commons::default(),
        calendar: crate::calendar::Calendar::new(data.into(), keys),
        official: crate::official::Official::default(),
        data: data.into(),
        limits: agent::Limits::default(),
        state: agent::State::default(),
    })
}

/// Whether it comes to an end without anything else.
async fn ends<T>(work: impl Future<Output = T>) -> bool {
    timeout(Duration::from_millis(100), work).await.is_ok()
}

#[tokio::test]
async fn a_new_recording_ends_the_one_before_and_needs_the_model() {
    let data = tempfile::tempdir().unwrap();
    let speech = Arc::new(Speech::new(Path::new(""), data.path()));
    let before = Controls::default();
    replace(&speech.current, before.clone());
    let begun = speech.clone().begin(agent(data.path()), |_| {});
    assert_eq!(begun, Err(DictationProblem::NoModel));
    assert!(before.discard.is_cancelled());

    let current = Controls::default();
    replace(&speech.current, current.clone());
    speech.end();
    assert!(current.end.is_cancelled() && !current.discard.is_cancelled());
    speech.discard();
    assert!(current.discard.is_cancelled());
}

#[tokio::test]
async fn it_takes_all_the_shared_memory_and_the_model_stays_meanwhile() {
    let data = tempfile::tempdir().unwrap();
    let program = Program {
        agent: agent(data.path()),
        speech: Arc::new(Speech::new(Path::new(""), data.path())),
    };
    let turn = program.turn().await;
    assert!(!ends(program.turn()).await);
    drop(turn);
    assert!(ends(program.turn()).await);

    // As long as somebody works on the files of the model, nothing is written down, and the other way round.
    let files = program.speech.recogniser.files.lock().await;
    assert!(!ends(program.write(&[])).await);
    assert!(!ends(program.speech.recogniser.remove()).await);
    drop(files);
    assert!(ends(program.write(&[])).await);
}

/// A reading that runs, and what the next step does with it.
fn reading(speech: &Speech) -> ReadingControls {
    let controls = ReadingControls::with_speed(100);
    replace(&speech.reading, controls.clone());
    controls
}

#[tokio::test]
async fn a_reading_ends_with_a_recording_another_one_and_without_its_voice() {
    let data = tempfile::tempdir().unwrap();
    let speech = Arc::new(Speech::new(Path::new(""), data.path()));
    let is_over = |controls: &ReadingControls| controls.stop().is_cancelled();

    let running = reading(&speech);
    let refused = speech.clone().begin(agent(data.path()), |_| {});
    assert_eq!(refused, Err(DictationProblem::NoModel));
    assert!(is_over(&running));

    let running = reading(&speech);
    let refused = (speech.clone()).read(agent(data.path()), vec![], 100, |_| {});
    assert_eq!(refused, Err(ReadingProblem::NoVoice));
    assert!(is_over(&running));

    let running = reading(&speech);
    speech.remove(Download::Recogniser).await.unwrap();
    assert!(!is_over(&running));
    speech.remove(Download::Voice).await.unwrap();
    assert!(is_over(&running));

    let running = reading(&speech);
    speech.stop_reading();
    assert!(is_over(&running));
}

#[tokio::test]
async fn the_voice_stays_while_it_speaks() {
    let data = tempfile::tempdir().unwrap();
    let speech = Speech::new(Path::new(""), data.path());
    let using = speech.voice.files.lock().await;
    assert!(!ends(speech.speak(&["Hallo."], |_| {})).await);
    assert!(!ends(speech.remove(Download::Voice)).await);
    drop(using);
    assert!(ends(speech.remove(Download::Voice)).await);
}
