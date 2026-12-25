//! Writes down what was said. The model needs much memory, so the app starts itself a second time for it, behind the guard:
//! `Writer::write` is the app's side, `write_down_if_requested` the other one.
//!
//! The settings of the recogniser are based on `engines/speech/src/speech.rs` of ChessRiddle Studio, Copyright (C) 2026
//! Felix Beck, GPL-3.0. Changed on 2026-12-24: another model.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::time::timeout;

use super::record::RATE;
use crate::child::{guarded, read_beginning, without_window};

/// The hidden argument of the app. Its folder is that of the model, so that no name of a folder, for example with an umlaut,
/// reaches the libraries of the recogniser.
const ARGUMENT: &str = "--write-down";

/// How long the program may take for the model and the first piece, and then for each other one. A slow laptop needs a small
/// part of it.
const EACH: Duration = Duration::from_secs(90);

/// More threads hardly make it faster, and the agent works beside it.
const MAX_THREADS: usize = 4;

/// What the program prints for a piece as soon as it is written down. Its libraries can print other lines.
#[derive(Serialize, Deserialize)]
struct Written {
    piece: usize,
    text: String,
}

pub(super) struct Writer {
    app: PathBuf,
    model: PathBuf,
}

impl Writer {
    /// `app` is the app's own program, `model` the folder with the files of the model.
    pub(super) fn new(app: &Path, model: &Path) -> Self {
        Self {
            app: dunce::simplified(app).into(),
            model: dunce::simplified(model).into(),
        }
    }

    /// The text of each piece, or nothing for one that could not be written down. Dropping the future ends the program.
    pub(super) async fn write(&self, pieces: &[Vec<f32>]) -> Vec<Option<String>> {
        let mut texts = vec![None; pieces.len()];
        // What was written down before an error still counts.
        if let Err(error) = self.run(pieces, &mut texts).await {
            eprintln!("not everything could be written down: {error}");
        }
        texts
    }

    async fn run(&self, pieces: &[Vec<f32>], texts: &mut [Option<String>]) -> io::Result<()> {
        let mut command = guarded(&self.app, &self.app);
        command
            .arg(ARGUMENT)
            .current_dir(&self.model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        without_window(&mut command);
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().expect("it is piped");
        let stdout = child.stdout.take().expect("it is piped");
        let stderr = child.stderr.take().expect("it is piped");
        let message = tokio::spawn(read_beginning(stderr));
        let input = encode(pieces);
        // The guard ends the program as soon as this input is closed, so it stays open until the program has ended.
        let send = async {
            stdin.write_all(&(input.len() as u64).to_le_bytes()).await?;
            stdin.write_all(&input).await?;
            stdin.flush().await
        };
        // A program that ends early does not take its whole input. Its own message says more about that.
        let (_, read): (io::Result<()>, _) = tokio::join!(send, read(stdout, texts, EACH));
        read?;
        let status = timeout(EACH, child.wait()).await??;
        if !status.success() {
            let message = message.await??;
            return Err(io::Error::other(format!(
                "the program ended with {status}: {message}"
            )));
        }
        Ok(())
    }
}

/// Puts each text in its place as soon as it comes. Fails if there is nothing new for so long.
async fn read(
    output: impl AsyncRead + Unpin,
    texts: &mut [Option<String>],
    each: Duration,
) -> io::Result<()> {
    let mut lines = BufReader::new(output).lines();
    while let Some(line) = timeout(each, lines.next_line()).await?? {
        if let Ok(Written { piece, text }) = serde_json::from_str(&line)
            && let Some(place) = texts.get_mut(piece)
        {
            *place = Some(text);
        }
    }
    Ok(())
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
    mut arguments: impl Iterator<Item = OsString>,
) -> Option<ExitCode> {
    if arguments.next().as_deref() != Some(OsStr::new(ARGUMENT)) {
        return None;
    }
    Some(match write_down() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    })
}

fn write_down() -> io::Result<()> {
    keep_out_of_dumps()?;
    let recogniser = OfflineRecognizer::create(&settings())
        .ok_or_else(|| io::Error::other("the model could not be loaded"))?;
    let mut input = io::stdin().lock();
    let mut number = 0;
    while let Some(piece) = decode(&mut input)? {
        let stream = recogniser.create_stream();
        stream.accept_waveform(RATE as i32, &piece);
        recogniser.decode(&stream);
        if let Some(result) = stream.get_result() {
            let line = serde_json::to_string(&Written {
                piece: number,
                text: result.text.trim().into(),
            })?;
            // In one go, and on a line of its own whatever was printed before.
            io::stdout().write_all(format!("\n{line}\n").as_bytes())?;
        }
        number += 1;
    }
    Ok(())
}

/// The libraries of the recogniser can crash, and what the system then keeps of the memory must not contain the recording.
/// macOS keeps nothing of it by itself.
fn keep_out_of_dumps() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::process::{DumpableBehavior, set_dumpable_behavior};

        set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::S_OK;
        use windows_sys::Win32::System::ErrorReporting::{
            WER_FAULT_REPORTING_FLAG_NOHEAP, WerSetFlags,
        };

        // SAFETY: it takes only a number.
        let result = unsafe { WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP) };
        if result != S_OK {
            return Err(io::Error::from_raw_os_error(result));
        }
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
    let threads = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    model.num_threads = threads.min(MAX_THREADS) as i32;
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

    /// `tests/speech.rs` has the test for Linux.
    #[cfg(windows)]
    #[test]
    fn a_report_of_a_crash_has_no_recording() {
        use windows_sys::Win32::System::ErrorReporting::{
            WER_FAULT_REPORTING_FLAG_NOHEAP, WerGetFlags,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        keep_out_of_dumps().unwrap();
        let mut flags = 0;
        // SAFETY: the handle of the own process is always valid, and `flags` lives until the call returns.
        let result = unsafe { WerGetFlags(GetCurrentProcess(), &mut flags) };
        assert_eq!(result, 0);
        assert_ne!(flags & WER_FAULT_REPORTING_FLAG_NOHEAP, 0);
    }

    #[tokio::test]
    async fn what_was_written_down_counts_also_when_nothing_more_comes() {
        let (mut program, output) = tokio::io::duplex(1024);
        let printed = concat!(
            "a message of a library\n\n",
            r#"{"piece":1,"text":"Größe"}"#,
            "\n",
            r#"{"piece":9,"text":"nobody asked for it"}"#,
            "\n",
            r#"{"piece":0,"te"#,
        );
        program.write_all(printed.as_bytes()).await.unwrap();
        let mut texts = [None, None, None];
        let hanging = read(output, &mut texts, Duration::from_millis(50)).await;
        assert_eq!(hanging.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(texts, [None, Some("Größe".into()), None]);
    }
}
