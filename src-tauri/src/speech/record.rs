//! Records the microphone and cuts what it hears into pieces, while the teacher still speaks.
//!
//! Based on `src-tauri/src/speech/capture.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on
//! 2026-12-24: 15 minutes instead of 2, the pieces are given on during the recording, silent ones are left out, a
//! microphone that is gone keeps what was said, and quieter microphones are heard.

use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::DictationProblem;

/// Samples in a second, as the model wants them. There is one channel.
pub(super) const RATE: u32 = 16_000;

/// Then the recording ends by itself, for a microphone that somebody has forgotten.
const LONGEST: Duration = Duration::from_secs(15 * 60);

/// The loudness is measured for each tenth of a second.
const BLOCK: usize = RATE as usize / 10;

/// A block whose root mean square is below this is silence, -60 dB. Very quiet speech is still written down rightly, and for
/// noise the model writes nothing.
const HEARD: f32 = 0.001;

/// A block with a root mean square of a tenth is shown as the greatest loudness.
const GAIN: f32 = 10.0;

/// Longer pieces need more memory. A piece ends at the quietest block between these numbers of blocks.
const SHORTEST_PIECE: usize = 200;
const LONGEST_PIECE: usize = 280;

/// How often the recording looks for new samples. The microphone keeps those of a tenth of a second.
pub(super) const TICK: Duration = Duration::from_millis(20);

/// A microphone that brings nothing for so long is gone.
pub(super) const GONE: Duration = Duration::from_secs(3);

/// What the teacher or the app does with a recording.
#[derive(Clone, Default)]
pub(super) struct Controls {
    /// The teacher has finished speaking.
    pub(super) end: CancellationToken,
    /// Nobody wants the text any more.
    pub(super) discard: CancellationToken,
}

/// Why a recording ended whose pieces count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum End {
    /// The teacher ended it.
    Ended,
    /// It has reached its greatest length.
    Full,
    /// The microphone is gone.
    Lost,
}

/// The microphone of the system, or one that is simulated.
pub(super) trait Microphone {
    fn open(&self) -> Result<Box<dyn Stream>, DictationProblem>;
}

pub(super) trait Stream {
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// Appends the samples of all channels that have arrived since the last time. Never waits.
    fn read(&mut self, into: &mut Vec<f32>);
}

/// Turns samples into the rate of the model and cuts them into pieces.
struct Recorder<'a> {
    channels: usize,
    /// Frames that come in for each sample that goes out.
    step: f64,
    /// Where the next sample lies between `last` and the next frame.
    position: f64,
    last: Option<f32>,
    /// Samples of a frame that is not complete yet.
    partial: Vec<f32>,
    /// What was not given on yet, and the root mean square of each whole block of it.
    samples: Vec<f32>,
    blocks: Vec<f32>,
    /// All samples since the beginning.
    total: usize,
    heard: bool,
    /// Every sample was exactly zero, which no open microphone brings.
    zeros: bool,
    on_loudness: &'a dyn Fn(f32),
    on_piece: &'a dyn Fn(Vec<f32>),
}

impl<'a> Recorder<'a> {
    fn new(
        rate: u32,
        channels: u16,
        on_loudness: &'a dyn Fn(f32),
        on_piece: &'a dyn Fn(Vec<f32>),
    ) -> Self {
        Self {
            channels: usize::from(channels),
            step: f64::from(rate) / f64::from(RATE),
            position: 0.0,
            last: None,
            partial: Vec::new(),
            samples: Vec::new(),
            blocks: Vec::new(),
            total: 0,
            heard: false,
            zeros: true,
            on_loudness,
            on_piece,
        }
    }

    fn push(&mut self, samples: &[f32]) {
        for &sample in samples {
            self.partial.push(sample);
            if self.partial.len() < self.channels {
                continue;
            }
            let frame = self.partial.iter().sum::<f32>() / self.channels as f32;
            self.partial.clear();
            let Some(last) = self.last.replace(frame) else {
                continue;
            };
            // A straight line between the last frame and this one.
            while self.position < 1.0 && !self.is_full() {
                self.add(last + (frame - last) * self.position as f32);
                self.position += self.step;
            }
            self.position -= 1.0;
        }
    }

    fn add(&mut self, sample: f32) {
        self.samples.push(sample);
        self.total += 1;
        self.zeros &= sample == 0.0;
        if !self.samples.len().is_multiple_of(BLOCK) {
            return;
        }
        let block = &self.samples[self.samples.len() - BLOCK..];
        let power = block.iter().map(|sample| sample * sample).sum::<f32>() / BLOCK as f32;
        self.blocks.push(power.sqrt());
        (self.on_loudness)((power.sqrt() * GAIN).sqrt().min(1.0));
        if self.blocks.len() > LONGEST_PIECE {
            let quietest = (SHORTEST_PIECE..LONGEST_PIECE)
                .min_by(|&a, &b| self.blocks[a].total_cmp(&self.blocks[b]));
            self.give_on(quietest.unwrap_or(LONGEST_PIECE));
        }
    }

    /// Gives on what was recorded up to this block, unless it is silent.
    fn give_on(&mut self, blocks: usize) {
        let rest = self.samples.split_off(blocks * BLOCK);
        let piece = std::mem::replace(&mut self.samples, rest);
        self.give(piece, blocks);
    }

    fn give(&mut self, piece: Vec<f32>, blocks: usize) {
        if self
            .blocks
            .drain(..blocks)
            .any(|loudness| loudness >= HEARD)
        {
            self.heard = true;
            (self.on_piece)(piece);
        }
    }

    fn is_full(&self) -> bool {
        self.total >= RATE as usize * LONGEST.as_secs() as usize
    }

    /// Gives on the rest.
    fn finish(mut self, end: End) -> Result<End, DictationProblem> {
        // Also what is shorter than a block.
        let piece = std::mem::take(&mut self.samples);
        self.give(piece, self.blocks.len());
        match end {
            _ if self.heard => Ok(end),
            End::Lost if self.total == 0 => Err(DictationProblem::NoMicrophone),
            _ => Err(silence(
                self.zeros && self.total > 0,
                cfg!(target_os = "macos"),
            )),
        }
    }
}

/// Why nothing was heard. macOS opens the microphone for an app that may not use it and brings zeros.
pub(super) fn silence(zeros: bool, macos: bool) -> DictationProblem {
    if zeros && macos {
        DictationProblem::NotAllowed
    } else {
        DictationProblem::NothingHeard
    }
}

/// Records until the teacher ends it, the longest time is over or the microphone is gone. Nothing comes back when the
/// recording is discarded. Needs a thread of its own, on which the stream of the system stays.
pub(super) fn record(
    microphone: &dyn Microphone,
    controls: &Controls,
    on_loudness: &dyn Fn(f32),
    on_piece: &dyn Fn(Vec<f32>),
    tick: Duration,
    gone: Duration,
) -> Option<Result<End, DictationProblem>> {
    // Opening it can ask the teacher for a permission.
    if controls.discard.is_cancelled() {
        return None;
    }
    let mut stream = match microphone.open() {
        Ok(stream) if stream.rate() > 0 && stream.channels() > 0 => stream,
        Ok(_) => return Some(Err(DictationProblem::NoMicrophone)),
        Err(problem) => return Some(Err(problem)),
    };
    let mut recorder = Recorder::new(stream.rate(), stream.channels(), on_loudness, on_piece);
    let mut arrived = Vec::new();
    let mut last = Instant::now();
    loop {
        if controls.discard.is_cancelled() {
            return None;
        }
        // Asked first, so that everything until then is still read.
        let is_ended = controls.end.is_cancelled();
        arrived.clear();
        stream.read(&mut arrived);
        recorder.push(&arrived);
        if recorder.is_full() {
            return Some(recorder.finish(End::Full));
        }
        if is_ended {
            return Some(recorder.finish(End::Ended));
        }
        if !arrived.is_empty() {
            last = Instant::now();
        } else if last.elapsed() >= gone {
            return Some(recorder.finish(End::Lost));
        }
        std::thread::sleep(tick);
    }
}

/// The systems name a refused permission in their own words, and some refuse already when the microphone is looked for.
pub(super) fn not_opened(error: &impl std::fmt::Debug) -> DictationProblem {
    let words = format!("{error:?}");
    eprintln!("the microphone could not be opened: {words}");
    let words = words.to_lowercase();
    if ["denied", "permission"]
        .iter()
        .any(|word| words.contains(word))
    {
        DictationProblem::NotAllowed
    } else {
        DictationProblem::NoMicrophone
    }
}

/// The one that is chosen in the settings of the computer.
pub(super) struct SystemMicrophone;

impl Microphone for SystemMicrophone {
    fn open(&self) -> Result<Box<dyn Stream>, DictationProblem> {
        let opened = rodio::microphone::MicrophoneBuilder::new()
            .default_device()
            .map_err(|error| not_opened(&error))?
            .default_config()
            .map_err(|error| not_opened(&error))?
            .open_stream()
            .map_err(|error| not_opened(&error))?;
        Ok(Box::new(SystemStream(opened)))
    }
}

struct SystemStream(rodio::microphone::Microphone);

impl Stream for SystemStream {
    fn rate(&self) -> u32 {
        rodio::Source::sample_rate(&self.0).get()
    }

    fn channels(&self) -> u16 {
        rodio::Source::channels(&self.0).get()
    }

    fn read(&mut self, into: &mut Vec<f32>) {
        // Only what is there already. Asking for more would wait for the microphone.
        let there = self.0.size_hint().0;
        into.extend(self.0.by_ref().take(there));
    }
}
