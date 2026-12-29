//! Plays the sentences of an answer while the next ones are still being spoken, and tells which one can be heard.
//!
//! Based on `src-tauri/src/speech/playback.rs` and `audio.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0.
//! Changed on 2026-12-29: every sentence is kept until it was heard, so that another speed needs no new speech, and a
//! loudspeaker that is gone is noticed.

use std::collections::VecDeque;
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};
use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;

use super::speaker::Sound;
use super::tempo::shorten;

/// How often the reading looks at the loudspeaker and at what the teacher wants.
pub(super) const TICK: Duration = Duration::from_millis(20);

/// A loudspeaker that has not gone on for so many looks is gone, that is three seconds.
const STANDSTILL: u32 = 150;

/// The one being heard and the next one.
const QUEUED: usize = 2;

/// In percent. Slower than the voice itself is not offered.
const SPEEDS: std::ops::RangeInclusive<u16> = 100..=200;

/// A part of an answer that is spoken in one go.
#[derive(Clone, Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Sentence {
    pub text: String,
    /// The silence after it, in milliseconds.
    pub pause: u16,
    /// The number of its paragraph. The teacher can go on to the next one.
    pub paragraph: u32,
}

/// What the window learns while an answer is read.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "content")]
pub enum Reading {
    /// The sentence with this number begins.
    Sentence(u32),
    /// Always the last one.
    Ended(Option<ReadingProblem>),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ReadingProblem {
    /// The voice has to be loaded first.
    NoVoice,
    /// There is no loudspeaker, or it was gone before the end.
    NoLoudspeaker,
    Failed,
}

/// What the teacher does with a reading.
#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "content")]
pub enum ReadingChange {
    Pause,
    GoOn,
    NextParagraph,
    /// In percent of the usual one.
    Speed(u16),
}

#[derive(Clone, Default)]
pub(super) struct ReadingControls(Arc<Wanted>);

#[derive(Default)]
struct Wanted {
    stop: CancellationToken,
    is_paused: AtomicBool,
    /// How often the teacher wanted to go on to the next paragraph.
    skips: AtomicU32,
    speed: AtomicU16,
}

impl ReadingControls {
    pub(super) fn with_speed(speed: u16) -> Self {
        let controls = Self::default();
        controls.change(ReadingChange::Speed(speed));
        controls
    }

    pub(super) fn change(&self, change: ReadingChange) {
        match change {
            ReadingChange::Pause => self.0.is_paused.store(true, SeqCst),
            ReadingChange::GoOn => self.0.is_paused.store(false, SeqCst),
            ReadingChange::NextParagraph => {
                self.0.skips.fetch_add(1, SeqCst);
            }
            ReadingChange::Speed(speed) => {
                let speed = speed.clamp(*SPEEDS.start(), *SPEEDS.end());
                self.0.speed.store(speed, SeqCst);
            }
        }
    }

    pub(super) fn stop(&self) -> &CancellationToken {
        &self.0.stop
    }
}

/// What plays sounds one after the other, or something simulated. Nothing of it may wait: the device can be gone.
pub(super) trait Loudspeaker {
    fn add(&mut self, rate: u32, samples: Vec<f32>);
    /// The sounds that were not heard to their end yet.
    fn left(&self) -> usize;
    /// How far the present sound is.
    fn position(&self) -> Duration;
    fn set_paused(&mut self, is_paused: bool);
    /// Forgets every sound. A paused one stays paused.
    fn clear(&mut self);
}

/// Plays all sentences and returns why it has ended early. A reading that was stopped has no problem. Needs a thread of its own,
/// on which the stream of the system stays. The sounds come in the order of the sentences, and at last why there are no more.
pub(super) fn play<L: Loudspeaker>(
    open: impl Fn() -> Result<L, ReadingProblem>,
    sentences: &[Sentence],
    sounds: &Receiver<Result<Sound, ReadingProblem>>,
    controls: &ReadingControls,
    on_sentence: impl Fn(u32),
    tick: Duration,
) -> Option<ReadingProblem> {
    let wanted = &controls.0;
    let mut loudspeaker: Option<L> = None;
    // What has arrived. A sentence that was heard or left out is empty.
    let mut arrived: Vec<Sound> = Vec::new();
    let mut end: Option<Option<ReadingProblem>> = None;
    let mut queue: VecDeque<usize> = VecDeque::new();
    let mut next = 0;
    let mut is_rest_left_out = false;
    let mut told = None;
    let mut skips = 0;
    let mut speed = wanted.speed.load(SeqCst);
    let mut is_paused = false;
    let mut position = Duration::ZERO;
    let mut standstill = 0;
    loop {
        if wanted.stop.is_cancelled() {
            return None;
        }
        while end.is_none() {
            match sounds.try_recv() {
                Ok(Ok(sound)) => arrived.push(sound),
                Ok(Err(problem)) => end = Some(Some(problem)),
                Err(TryRecvError::Disconnected) => end = Some(None),
                Err(TryRecvError::Empty) => break,
            }
        }
        let left = loudspeaker.as_ref().map_or(0, L::left);
        while queue.len() > left {
            if let Some(heard) = queue.pop_front() {
                arrived[heard] = Sound::default();
            }
        }

        let current = queue.front().copied().unwrap_or(next);
        let mut go_to = None;
        let wanted_speed = wanted.speed.load(SeqCst);
        if wanted_speed != speed {
            speed = wanted_speed;
            go_to = Some(current);
        }
        while skips != wanted.skips.load(SeqCst) {
            skips = skips.wrapping_add(1);
            let from = go_to.unwrap_or(current);
            let present = sentences.get(from).map(|sentence| sentence.paragraph);
            let is_later =
                |sentence: &Sentence| present.is_some_and(|present| sentence.paragraph > present);
            let later = sentences.iter().position(is_later);
            is_rest_left_out = later.is_none();
            go_to = Some(later.unwrap_or(sentences.len()));
        }
        if let Some(place) = go_to {
            if let Some(loudspeaker) = &mut loudspeaker {
                loudspeaker.clear();
            }
            queue.clear();
            told = None;
            next = place;
        }

        let wants_pause = wanted.is_paused.load(SeqCst);
        if wants_pause != is_paused {
            is_paused = wants_pause;
            if let Some(loudspeaker) = &mut loudspeaker {
                loudspeaker.set_paused(is_paused);
            }
        }
        while queue.len() < QUEUED
            && let (Some(sentence), Some(sound)) = (sentences.get(next), arrived.get(next))
        {
            if loudspeaker.is_none() {
                match open() {
                    Ok(mut opened) => {
                        opened.set_paused(is_paused);
                        loudspeaker = Some(opened);
                    }
                    Err(problem) => return Some(problem),
                }
            }
            if let Some(loudspeaker) = &mut loudspeaker {
                loudspeaker.add(sound.rate, at_speed(sound, sentence.pause, speed));
            }
            queue.push_back(next);
            next += 1;
        }
        if let Some(&heard) = queue.front()
            && told != Some(heard)
        {
            told = Some(heard);
            on_sentence(heard as u32);
        }
        if queue.is_empty() {
            // Whoever has left out the rest does not wait for it.
            if is_rest_left_out {
                return None;
            }
            // Also behind the last sentence it can still turn out that something was wrong.
            if let Some(problem) = end
                && next >= arrived.len().min(sentences.len())
            {
                return problem;
            }
        }

        let now = loudspeaker.as_ref().map(L::position).unwrap_or_default();
        if is_paused || queue.is_empty() || now != position {
            standstill = 0;
        } else {
            standstill += 1;
        }
        position = now;
        if standstill >= STANDSTILL {
            eprintln!("the loudspeaker does not go on");
            return Some(ReadingProblem::NoLoudspeaker);
        }
        std::thread::sleep(tick);
    }
}

/// The samples of a sentence with the silence after it.
fn at_speed(sound: &Sound, pause: u16, speed: u16) -> Vec<f32> {
    let samples = sound.samples.iter();
    let samples = samples
        .map(|&sample| f32::from(sample) / 32_768.0)
        .collect();
    let mut samples = shorten(samples, sound.rate, f32::from(speed) / 100.0);
    // The pause is in milliseconds and the speed in percent.
    let silence = u64::from(sound.rate) * u64::from(pause) * 100 / 1_000 / u64::from(speed);
    samples.resize(samples.len() + silence as usize, 0.0);
    samples
}

/// The one that is chosen in the settings of the computer. It is closed when this is dropped.
pub(super) struct SystemLoudspeaker {
    player: Player,
    device: MixerDeviceSink,
}

impl SystemLoudspeaker {
    pub(super) fn open() -> Result<Self, ReadingProblem> {
        let mut device = DeviceSinkBuilder::open_default_sink().map_err(|error| {
            eprintln!("the loudspeaker could not be opened: {error}");
            ReadingProblem::NoLoudspeaker
        })?;
        device.log_on_drop(false);
        Ok(Self {
            player: Player::connect_new(device.mixer()),
            device,
        })
    }
}

impl Loudspeaker for SystemLoudspeaker {
    fn add(&mut self, rate: u32, samples: Vec<f32>) {
        let rate = NonZero::new(rate).unwrap_or(NonZero::<u32>::MIN);
        let sound = SamplesBuffer::new(NonZero::<u16>::MIN, rate, samples);
        self.player.append(sound);
    }

    fn left(&self) -> usize {
        self.player.len()
    }

    fn position(&self) -> Duration {
        self.player.get_pos()
    }

    fn set_paused(&mut self, is_paused: bool) {
        if is_paused {
            self.player.pause();
        } else {
            self.player.play();
        }
    }

    fn clear(&mut self) {
        // `Player::clear` waits for the device, for ever if it is gone. Dropping the player ends its sounds without that.
        let is_paused = self.player.is_paused();
        self.player = Player::connect_new(self.device.mixer());
        self.set_paused(is_paused);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::{Sender, channel};

    use super::*;

    const RATE: u32 = 1_000;

    /// So many looks a sound lasts.
    const LOOKS: u64 = 5;

    /// Notes the lengths of all sounds that were heard to their end.
    #[derive(Clone, Default)]
    struct Simulated(Rc<RefCell<State>>);

    #[derive(Default)]
    struct State {
        queue: VecDeque<usize>,
        heard: Vec<usize>,
        is_paused: bool,
        position: u64,
        /// It takes sounds and plays none.
        is_gone: bool,
    }

    impl Simulated {
        fn open(&self) -> Result<Self, ReadingProblem> {
            Ok(self.clone())
        }

        fn heard(&self) -> Vec<usize> {
            self.0.borrow().heard.clone()
        }
    }

    impl Loudspeaker for Simulated {
        fn add(&mut self, rate: u32, samples: Vec<f32>) {
            assert_eq!(rate, RATE);
            self.0.borrow_mut().queue.push_back(samples.len());
        }

        fn left(&self) -> usize {
            let mut state = self.0.borrow_mut();
            if !state.is_paused && !state.is_gone {
                state.position += 1;
                if !state.queue.is_empty() && state.position.is_multiple_of(LOOKS) {
                    let heard = state.queue.pop_front();
                    state.heard.extend(heard);
                }
            }
            state.queue.len()
        }

        fn position(&self) -> Duration {
            Duration::from_millis(self.0.borrow().position)
        }

        fn set_paused(&mut self, is_paused: bool) {
            self.0.borrow_mut().is_paused = is_paused;
        }

        fn clear(&mut self) {
            let mut state = self.0.borrow_mut();
            state.queue.clear();
            state.position = 0;
        }
    }

    /// Two sentences in the first paragraph, and one in each of the other two. Each has a length of its own.
    fn sentences() -> Vec<Sentence> {
        let sentence = |paragraph| Sentence {
            text: String::new(),
            pause: 60,
            paragraph,
        };
        [0, 0, 1, 2].map(sentence).into()
    }

    fn sound(length: usize) -> Result<Sound, ReadingProblem> {
        Ok(Sound {
            rate: RATE,
            samples: vec![1; length],
        })
    }

    type Sounds = Sender<Result<Sound, ReadingProblem>>;

    fn all_sounds() -> (Sounds, Receiver<Result<Sound, ReadingProblem>>) {
        let (sender, sounds) = channel();
        for length in [1, 2, 3, 4] {
            sender.send(sound(length)).unwrap();
        }
        (sender, sounds)
    }

    /// Plays to the end. `on_sentence` can change something while a sentence is heard.
    fn play_with(
        loudspeaker: &Simulated,
        sounds: &Receiver<Result<Sound, ReadingProblem>>,
        controls: &ReadingControls,
        on_sentence: impl Fn(u32),
    ) -> Option<ReadingProblem> {
        let open = || loudspeaker.open();
        let tick = Duration::from_micros(10);
        play(open, &sentences(), sounds, controls, on_sentence, tick)
    }

    #[test]
    fn every_sentence_is_told_and_heard_once() {
        let (loudspeaker, told) = (Simulated::default(), RefCell::new(vec![]));
        let (sender, sounds) = all_sounds();
        drop(sender);
        let controls = ReadingControls::with_speed(100);
        let end = play_with(&loudspeaker, &sounds, &controls, |number| {
            told.borrow_mut().push(number);
        });
        assert_eq!(end, None);
        assert_eq!(loudspeaker.heard(), [61, 62, 63, 64]);
        assert_eq!(told.into_inner(), [0, 1, 2, 3]);
    }

    #[test]
    fn the_next_paragraph_comes_at_once_and_after_the_last_one_it_ends() {
        let loudspeaker = Simulated::default();
        // The sounds are still being made, and nobody has to wait for them at the end.
        let (_sender, sounds) = all_sounds();
        let controls = ReadingControls::with_speed(100);
        let end = play_with(&loudspeaker, &sounds, &controls, |number| {
            if number != 2 {
                controls.change(ReadingChange::NextParagraph);
            }
        });
        assert_eq!(end, None);
        // Only the second paragraph was heard to its end.
        assert_eq!(loudspeaker.heard(), [63]);
    }

    #[test]
    fn another_speed_says_the_sentence_again() {
        let (loudspeaker, told) = (Simulated::default(), RefCell::new(vec![]));
        let (sender, sounds) = all_sounds();
        drop(sender);
        let controls = ReadingControls::with_speed(100);
        let end = play_with(&loudspeaker, &sounds, &controls, |number| {
            if told.borrow().is_empty() {
                controls.change(ReadingChange::Speed(150));
            }
            told.borrow_mut().push(number);
        });
        assert_eq!(end, None);
        assert_eq!(told.into_inner(), [0, 0, 1, 2, 3]);
        // The pause of 60 samples is shorter now.
        assert_eq!(loudspeaker.heard(), [41, 42, 43, 44]);
        controls.change(ReadingChange::Speed(900));
        assert_eq!(controls.0.speed.load(SeqCst), 200);
    }

    #[test]
    fn a_pause_lasts_until_it_goes_on_and_is_no_lost_loudspeaker() {
        let loudspeaker = Simulated::default();
        let (sender, sounds) = all_sounds();
        drop(sender);
        let controls = ReadingControls::with_speed(100);
        controls.change(ReadingChange::Pause);
        let teacher = controls.clone();
        let waiting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            teacher.change(ReadingChange::GoOn);
        });
        assert_eq!(play_with(&loudspeaker, &sounds, &controls, |_| {}), None);
        assert!(waiting.is_finished());
        assert_eq!(loudspeaker.heard(), [61, 62, 63, 64]);
    }

    #[test]
    fn what_was_spoken_before_a_failure_is_still_heard() {
        let loudspeaker = Simulated::default();
        let (sender, sounds) = channel();
        sender.send(sound(1)).unwrap();
        sender.send(sound(2)).unwrap();
        sender.send(Err(ReadingProblem::Failed)).unwrap();
        let controls = ReadingControls::with_speed(100);
        let end = play_with(&loudspeaker, &sounds, &controls, |_| {});
        assert_eq!(end, Some(ReadingProblem::Failed));
        assert_eq!(loudspeaker.heard(), [61, 62]);
    }

    /// The voice can speak nothing of it, which is only known at the end.
    #[test]
    fn a_failure_behind_the_last_sentence_is_told_as_well() {
        let (sender, sounds) = all_sounds();
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            sender.send(Err(ReadingProblem::Failed)).unwrap();
        });
        let controls = ReadingControls::with_speed(100);
        let end = play_with(&Simulated::default(), &sounds, &controls, |_| {});
        assert_eq!(end, Some(ReadingProblem::Failed));
        late.join().unwrap();
    }

    #[test]
    fn more_sounds_than_sentences_end_as_well() {
        let (sender, sounds) = all_sounds();
        sender.send(sound(5)).unwrap();
        sender.send(Err(ReadingProblem::Failed)).unwrap();
        let loudspeaker = Simulated::default();
        let controls = ReadingControls::with_speed(100);
        let end = play_with(&loudspeaker, &sounds, &controls, |_| {});
        assert_eq!(end, Some(ReadingProblem::Failed));
        assert_eq!(loudspeaker.heard(), [61, 62, 63, 64]);
    }

    #[test]
    fn a_loudspeaker_that_is_missing_or_gone_is_told() {
        let (_sender, sounds) = all_sounds();
        let controls = ReadingControls::with_speed(100);
        let missing = || Err::<Simulated, _>(ReadingProblem::NoLoudspeaker);
        let end = play(missing, &sentences(), &sounds, &controls, |_| {}, TICK);
        assert_eq!(end, Some(ReadingProblem::NoLoudspeaker));

        let gone = Simulated::default();
        gone.0.borrow_mut().is_gone = true;
        let (_sender, sounds) = all_sounds();
        let end = play_with(&gone, &sounds, &controls, |_| {});
        assert_eq!(end, Some(ReadingProblem::NoLoudspeaker));
    }

    #[test]
    fn stopping_ends_it_also_while_nothing_is_spoken_yet() {
        let (_sender, sounds) = channel();
        let controls = ReadingControls::with_speed(100);
        controls.stop().cancel();
        let loudspeaker = Simulated::default();
        assert_eq!(play_with(&loudspeaker, &sounds, &controls, |_| {}), None);
        assert!(loudspeaker.heard().is_empty());
    }

    #[test]
    fn the_silence_after_a_sentence_gets_shorter_with_the_speed() {
        let sound = sound(10).unwrap();
        assert_eq!(at_speed(&sound, 500, 100).len(), 510);
        assert_eq!(at_speed(&sound, 500, 200).len(), 260);
    }
}
