//! Writes down what was said, in a program of its own (`program.rs`): `Writer::write` is the app's side,
//! `write_down_if_requested` the other one.
//!
//! The settings of the recogniser are based on `engines/speech/src/speech.rs` of ChessRiddle Studio, Copyright (C) 2026
//! Felix Beck, GPL-3.0. Changed on 2026-12-24: another model.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};

use super::program::{Program, print, threads, work_if_requested};
use super::record::RATE;

/// The hidden argument of the app.
const ARGUMENT: &str = "--write-down";

/// How long the program may take for the model and the first piece, and then for each other one. A slow laptop needs a small
/// part of it.
const EACH: Duration = Duration::from_secs(90);

/// What the program prints for a piece as soon as it is written down.
#[derive(Serialize, Deserialize)]
struct Written {
    piece: usize,
    text: String,
}

pub(super) struct Writer(Program);

impl Writer {
    /// `app` is the app's own program, `model` the folder with the files of the model.
    pub(super) fn new(app: &Path, model: &Path) -> Self {
        Self(Program::new(app, model, ARGUMENT, EACH))
    }

    /// The text of each piece, or nothing for one that could not be written down. Dropping the future ends the program.
    pub(super) async fn write(&self, pieces: &[Vec<f32>]) -> Vec<Option<String>> {
        let mut texts = vec![None; pieces.len()];
        let put = |Written { piece, text }| {
            if let Some(place) = texts.get_mut(piece) {
                *place = Some(text);
            }
        };
        // What was written down before an error still counts.
        if let Err(error) = self.0.run(&encode(pieces), put).await {
            eprintln!("not everything could be written down: {error}");
        }
        texts
    }
}

/// For each piece the number of its samples and then the samples.
fn encode(pieces: &[Vec<f32>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for piece in pieces {
        let length = u32::try_from(piece.len()).expect("a piece has less than a minute");
        bytes.extend(length.to_le_bytes());
        bytes.extend(piece.iter().flat_map(|sample| sample.to_le_bytes()));
    }
    bytes
}

/// The next piece, or nothing at the end.
fn decode(input: &mut impl Read) -> io::Result<Option<Vec<f32>>> {
    let mut length = [0; 4];
    match input.read_exact(&mut length) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        read => read?,
    }
    let mut bytes = vec![0; u32::from_le_bytes(length) as usize * size_of::<f32>()];
    input.read_exact(&mut bytes)?;
    let samples = bytes.as_chunks().0.iter();
    Ok(Some(
        samples.map(|bytes| f32::from_le_bytes(*bytes)).collect(),
    ))
}

/// Writes down the pieces in the input if the app was started for it.
pub(crate) fn write_down_if_requested(
    arguments: impl Iterator<Item = OsString>,
) -> Option<ExitCode> {
    work_if_requested(arguments, ARGUMENT, write_down)
}

fn write_down() -> io::Result<()> {
    let recogniser = OfflineRecognizer::create(&settings())
        .ok_or_else(|| io::Error::other("the model could not be loaded"))?;
    let mut input = io::stdin().lock();
    let mut number = 0;
    while let Some(piece) = decode(&mut input)? {
        let stream = recogniser.create_stream();
        stream.accept_waveform(RATE as i32, &piece);
        recogniser.decode(&stream);
        if let Some(result) = stream.get_result() {
            print(&Written {
                piece: number,
                text: result.text.trim().into(),
            })?;
        }
        number += 1;
    }
    Ok(())
}

fn settings() -> OfflineRecognizerConfig {
    let mut config = OfflineRecognizerConfig::default();
    let model = &mut config.model_config;
    model.transducer.encoder = Some("encoder.int8.onnx".into());
    model.transducer.decoder = Some("decoder.int8.onnx".into());
    model.transducer.joiner = Some("joiner.int8.onnx".into());
    model.tokens = Some("tokens.txt".into());
    model.model_type = Some("nemo_transducer".into());
    model.num_threads = threads();
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_comes_out_as_it_went_in() {
        let pieces = [vec![0.5, -1.0, 0.25], vec![], vec![1.0]];
        let bytes = encode(&pieces);
        let mut input = bytes.as_slice();
        for piece in &pieces {
            assert_eq!(decode(&mut input).unwrap().as_ref(), Some(piece));
        }
        assert_eq!(decode(&mut input).unwrap(), None);
        // The app was closed in the middle.
        let mut half = &bytes[..9];
        assert!(decode(&mut half).is_err());
    }
}
