//! Speaks sentences, in a program of its own (`program.rs`): `Speaker::speak` is the app's side, `speak_if_requested` the other
//! one.
//!
//! The settings of the voice are based on `engines/speech/src/speech.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck,
//! GPL-3.0. Changed on 2026-12-29: one voice, and all sentences in one go.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use sherpa_onnx::{GenerationConfig, OfflineTts, OfflineTtsConfig};

use super::program::{Program, print, threads, work_if_requested};

/// The hidden argument of the app.
const ARGUMENT: &str = "--speak";

/// How long the program may take for the voice and the first sentence, and then for each other one. A slow laptop needs a small
/// part of it.
const EACH: Duration = Duration::from_secs(60);

/// A spoken sentence in one channel. Empty if there is nothing in it that can be spoken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// Samples in a second.
    pub rate: u32,
    pub samples: Vec<i16>,
}

/// What the program prints for each sentence, in their order.
#[derive(Serialize, Deserialize)]
struct Spoken {
    rate: u32,
    samples: String,
}

impl Spoken {
    /// Nothing if it is broken.
    fn sound(self) -> Option<Sound> {
        let bytes = BASE64_STANDARD.decode(self.samples).ok()?;
        let samples = bytes.as_chunks().0.iter();
        (self.rate > 0).then(|| Sound {
            rate: self.rate,
            samples: samples.map(|bytes| i16::from_le_bytes(*bytes)).collect(),
        })
    }
}

pub(super) struct Speaker(Program);

impl Speaker {
    /// `app` is the app's own program, `voice` the folder with the files of the voice.
    pub(super) fn new(app: &Path, voice: &Path) -> Self {
        Self(Program::new(app, voice, ARGUMENT, EACH))
    }

    /// Passes on each sentence as soon as it is spoken. Dropping the future ends the program.
    pub(super) async fn speak(
        &self,
        sentences: &[&str],
        mut on_sound: impl FnMut(Sound),
    ) -> io::Result<()> {
        let mut arrived = Arrived::default();
        let pass_on = |spoken| arrived.take(spoken).into_iter().for_each(&mut on_sound);
        self.0.run(&serde_json::to_vec(sentences)?, pass_on).await?;
        arrived.check(sentences.len())
    }
}

/// What came from the program so far.
#[derive(Debug, Default)]
struct Arrived {
    count: usize,
    is_heard: bool,
    is_broken: bool,
}

impl Arrived {
    /// The sound to pass on. Behind a broken one there is none any more, because it would stand for another sentence.
    fn take(&mut self, spoken: Spoken) -> Option<Sound> {
        self.count += 1;
        let sound = spoken.sound();
        self.is_broken |= sound.is_none();
        self.is_heard |= sound
            .as_ref()
            .is_some_and(|sound| !sound.samples.is_empty());
        sound.filter(|_| !self.is_broken)
    }

    fn check(&self, wanted: usize) -> io::Result<()> {
        if self.count == wanted && self.is_heard && !self.is_broken {
            return Ok(());
        }
        Err(io::Error::other(format!("{wanted} sentences: {self:?}")))
    }
}

/// Speaks the sentences in the input if the app was started for it.
pub(crate) fn speak_if_requested(arguments: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    work_if_requested(arguments, ARGUMENT, speak)
}

fn speak() -> io::Result<()> {
    let sentences: Vec<String> = serde_json::from_reader(io::stdin().lock())?;
    let voice = OfflineTts::create(&settings())
        .ok_or_else(|| io::Error::other("the voice could not be loaded"))?;
    for sentence in sentences {
        // The library takes no text with this character.
        let sentence = sentence.replace('\0', "");
        let config = GenerationConfig::default();
        let sound = voice.generate_with_config(&sentence, &config, None::<fn(&[f32], f32) -> bool>);
        let samples = sound.as_ref().map_or(&[][..], |sound| sound.samples());
        let bytes: Vec<u8> = samples
            .iter()
            .flat_map(|sample| {
                ((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes()
            })
            .collect();
        print(&Spoken {
            rate: voice.sample_rate().try_into().map_err(io::Error::other)?,
            samples: BASE64_STANDARD.encode(bytes),
        })?;
    }
    Ok(())
}

fn settings() -> OfflineTtsConfig {
    let mut config = OfflineTtsConfig::default();
    config.model.vits.model = Some("de_DE-thorsten-high.onnx".into());
    config.model.vits.tokens = Some("tokens.txt".into());
    config.model.vits.data_dir = Some("espeak-ng-data".into());
    config.model.num_threads = threads();
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_sound_is_none() {
        let sound = |rate, samples: &str| {
            let samples = samples.into();
            Spoken { rate, samples }.sound()
        };
        let samples = vec![1, -2];
        assert_eq!(
            sound(22_050, "AQD+/w=="),
            Some(Sound {
                rate: 22_050,
                samples
            })
        );
        assert!(sound(22_050, "").unwrap().samples.is_empty());
        assert_eq!(sound(0, "AQD+/w=="), None);
        assert_eq!(sound(22_050, "?"), None);
    }

    #[test]
    fn everything_has_to_come_and_something_has_to_be_heard() {
        let spoken = |rate, samples: &str| Spoken {
            rate,
            samples: samples.into(),
        };
        let loud = || spoken(22_050, "AQD+/w==");
        let after = |all: Vec<Spoken>, wanted| {
            let mut arrived = Arrived::default();
            let passed_on = all.into_iter().filter_map(|one| arrived.take(one)).count();
            (passed_on, arrived.check(wanted).is_ok())
        };
        assert_eq!(after(vec![loud(), spoken(22_050, "")], 2), (2, true));
        assert_eq!(after(vec![loud()], 2), (1, false));
        assert_eq!(after(vec![spoken(22_050, "")], 1), (1, false));
        assert_eq!(after(vec![loud(), spoken(0, ""), loud()], 3), (1, false));
    }
}
