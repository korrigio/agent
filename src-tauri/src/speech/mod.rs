//! Speaking instead of typing. What the teacher says is written down on this computer. The recording is only in the memory
//! and is gone as soon as its text is there.

mod model;
mod record;
#[cfg(test)]
mod tests;
mod writer;

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use serde::Serialize;
use specta::Type;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;

use crate::agent::Agent;

pub use model::{LoadProblem, Model};
use record::{Controls, End, GONE, Microphone, SystemMicrophone, TICK, record};
use writer::Writer;
pub(crate) use writer::write_down_if_requested;

/// After so many failures in a row, the program itself does not work.
const FAILURES: u32 = 2;

/// Stands in the text where a piece could not be written down.
const MISSING: &str = "[…]";

/// What the window learns while the teacher speaks and afterwards.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "content")]
pub enum Dictation {
    /// How loud it was just now, in percent. The first one says that the recording has begun.
    Loudness(u8),
    /// The microphone is closed, and the rest is being written down.
    Writing,
    /// Always the last one, except when the recording was discarded.
    #[serde(rename_all = "camelCase")]
    Ended {
        text: String,
        problem: Option<DictationProblem>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DictationProblem {
    /// The model has to be loaded first.
    NoModel,
    NoMicrophone,
    /// The system does not let the app use the microphone.
    NotAllowed,
    NothingHeard,
    /// The microphone was gone before the teacher had finished. The text ends there.
    MicrophoneLost,
    /// The longest time was over. The text ends there.
    TimeOver,
    /// A part of the text is missing and marked.
    Incomplete,
    Failed,
}

pub struct Speech {
    pub model: Model,
    writer: Writer,
    /// The recording that runs, or the last one.
    current: Mutex<Controls>,
}

impl Speech {
    /// `app` is the app's own program, `data` its own folder.
    pub fn new(app: &Path, data: &Path) -> Self {
        let model = Model::new(data);
        Self {
            writer: Writer::new(app, &model.place()),
            model,
            current: Mutex::default(),
        }
    }

    /// Records until `end` and then writes down the rest. `tell` learns everything. Another recording is discarded.
    pub fn begin(
        self: Arc<Self>,
        agent: Arc<Agent>,
        tell: impl Fn(Dictation) + Clone + Send + 'static,
    ) -> Result<(), DictationProblem> {
        let controls = Controls::default();
        self.replace(controls.clone()).discard.cancel();
        if !self.model.is_ready() {
            return Err(DictationProblem::NoModel);
        }
        let program = Program {
            agent,
            speech: self.clone(),
        };
        run(SystemMicrophone, program, controls, tell).map_err(|error| {
            eprintln!("the recording could not begin: {error}");
            DictationProblem::Failed
        })
    }

    /// The teacher has finished speaking.
    pub fn end(&self) {
        let current = self.current.lock();
        current.unwrap_or_else(PoisonError::into_inner).end.cancel();
    }

    /// Nobody wants the text any more.
    pub fn discard(&self) {
        self.replace(Controls::default()).discard.cancel();
    }

    /// The text of each piece with 16,000 samples in a second, or nothing for one that could not be written down. The model is
    /// not deleted meanwhile.
    pub async fn write(&self, pieces: &[Vec<f32>]) -> Vec<Option<String>> {
        let _files = self.model.files.lock().await;
        self.writer.write(pieces).await
    }

    fn replace(&self, next: Controls) -> Controls {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut current, next)
    }
}

/// What writes pieces down, or something simulated.
trait WritesDown: Send + Sync + 'static {
    /// Waits until there is enough memory for `write`, which is kept as long as the result exists.
    fn turn(&self) -> impl Future<Output = Box<dyn Send + '_>> + Send;
    /// The text of each piece, or nothing for one that could not be written down.
    fn write(&self, pieces: &[Vec<f32>]) -> impl Future<Output = Vec<Option<String>>> + Send;
}

struct Program {
    agent: Arc<Agent>,
    speech: Arc<Speech>,
}

impl WritesDown for Program {
    async fn turn(&self) -> Box<dyn Send + '_> {
        Box::new(self.agent.memory_to_write_down().await)
    }

    async fn write(&self, pieces: &[Vec<f32>]) -> Vec<Option<String>> {
        self.speech.write(pieces).await
    }
}

/// Records and writes down at the same time, and tells the result unless it is discarded.
fn run(
    microphone: impl Microphone + Send + 'static,
    writer: impl WritesDown,
    controls: Controls,
    tell: impl Fn(Dictation) + Clone + Send + 'static,
) -> io::Result<()> {
    let (pieces, ended) = start(microphone, controls.clone(), tell.clone())?;
    tauri::async_runtime::spawn(async move {
        let written = dictation(pieces, ended, &writer);
        // Dropping it also ends the wait for memory and the program that writes.
        if let Some(Some(result)) = controls.discard.run_until_cancelled(written).await {
            tell(result);
        }
    });
    Ok(())
}

type Ended = Option<Result<End, DictationProblem>>;

/// Records on a thread of its own. The pieces come while the teacher still speaks, and in the end why it is over.
fn start(
    microphone: impl Microphone + Send + 'static,
    controls: Controls,
    tell: impl Fn(Dictation) + Send + 'static,
) -> io::Result<(UnboundedReceiver<Vec<f32>>, oneshot::Receiver<Ended>)> {
    let (piece, pieces) = unbounded_channel();
    let (end, ended) = oneshot::channel();
    let work = move || {
        let on_loudness = |loudness| tell(Dictation::Loudness((loudness * 100.0) as u8));
        // Without a receiver nobody wants them any more.
        let on_piece = |samples| drop(piece.send(samples));
        let recorded = record(&microphone, &controls, &on_loudness, &on_piece, TICK, GONE);
        if let Some(Ok(_)) = recorded {
            tell(Dictation::Writing);
        }
        let _ = end.send(recorded);
    };
    thread::Builder::new().spawn(work)?;
    Ok((pieces, ended))
}

/// Writes down the pieces as they come and says in the end what was said. Whatever has arrived while others needed the memory
/// is written down together.
async fn dictation(
    mut pieces: UnboundedReceiver<Vec<f32>>,
    ended: oneshot::Receiver<Ended>,
    writer: &impl WritesDown,
) -> Option<Dictation> {
    let mut texts = Vec::new();
    while let Some(piece) = pieces.recv().await {
        let _turn = writer.turn().await;
        let mut waiting = vec![piece];
        while let Ok(piece) = pieces.try_recv() {
            waiting.push(piece);
        }
        let mut written = writer.write(&waiting).await;
        // Each one once more and alone, so that a bad piece does not take others with it.
        let mut failures = 0;
        for (piece, text) in waiting.iter().zip(&mut written) {
            if text.is_none() && failures < FAILURES {
                *text = writer
                    .write(std::slice::from_ref(piece))
                    .await
                    .pop()
                    .flatten();
                failures = if text.is_none() { failures + 1 } else { 0 };
            }
        }
        texts.extend(written);
    }
    // Without an answer the thread has broken down.
    let end = ended.await.unwrap_or(Some(Err(DictationProblem::Failed)))?;
    Some(result(&texts, end))
}

fn result(texts: &[Option<String>], end: Result<End, DictationProblem>) -> Dictation {
    let missing = texts.iter().filter(|text| text.is_none()).count();
    let words = texts.iter().map(|text| text.as_deref().unwrap_or(MISSING));
    let words: Vec<_> = words.filter(|text| !text.is_empty()).collect();
    let problem = match end {
        _ if missing > 0 && missing == words.len() => {
            return Dictation::Ended {
                text: String::new(),
                problem: Some(DictationProblem::Failed),
            };
        }
        _ if missing > 0 => Some(DictationProblem::Incomplete),
        Err(problem) => Some(problem),
        Ok(End::Lost) => Some(DictationProblem::MicrophoneLost),
        Ok(End::Full) => Some(DictationProblem::TimeOver),
        Ok(End::Ended) if words.is_empty() => Some(DictationProblem::NothingHeard),
        Ok(End::Ended) => None,
    };
    Dictation::Ended {
        text: words.join(" "),
        problem,
    }
}
