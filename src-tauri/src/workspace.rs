//! Starts the closed workspace, in which the agent's Python code runs. `workspace/start.mjs` is the same for
//! the tests in Deno. The arguments below are the security boundary and exist only once, for both.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::child::{NOT_STARTED, guarded, read_beginning, without_window};
use crate::frames;

const DENO_ARGUMENTS: &str = include_str!("../../workspace/deno-arguments.json");

/// How long the program may take to end after its input was closed.
const ENDING: Duration = Duration::from_secs(5);

pub struct Workspace {
    app: PathBuf,
    program: PathBuf,
    folder: PathBuf,
}

/// A file going into or coming out of the workspace. Its name is a path below the working folder with "/" between
/// its parts. One that comes out is untrusted: it has no "..", but must be checked before it is used as a path.
#[derive(Debug)]
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    /// All files and the printed text together.
    pub output_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(60),
            output_bytes: 512 * 1024 * 1024,
        }
    }
}

#[derive(Debug)]
pub enum Outcome {
    Finished(Finished),
    TimeOver,
    OutputTooLarge,
}

/// The code ran to its end or to a Python error; the files are there in both cases.
#[derive(Debug)]
pub struct Finished {
    pub output: String,
    pub error: Option<String>,
    pub files: Vec<File>,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("{} could not be started in {}: {cause}", program.display(), folder.display())]
    Start {
        program: PathBuf,
        folder: PathBuf,
        cause: io::Error,
    },
    #[error("the workspace ended with {status}: {message}")]
    Failed { status: ExitStatus, message: String },
    #[error("the workspace did not take its input: {0}")]
    Input(io::Error),
    #[error("the connection to the workspace broke: {0}")]
    Connection(io::Error),
    #[error("the workspace sent an invalid answer")]
    InvalidAnswer,
}

/// Why the app stops waiting for the program before the time is over.
enum Stop {
    TooLarge,
    Broken(io::Error),
}

impl Workspace {
    /// `app` is the app's own program, `folder` contains `runner.mjs`, `frames.mjs`, `office/` and `runtime/`.
    pub fn new(app: &Path, program: &Path, folder: &Path) -> Self {
        // Windows can hand out paths that begin with \\?\, which not every program understands.
        Self {
            app: dunce::simplified(app).into(),
            program: dunce::simplified(program).into(),
            folder: dunce::simplified(folder).into(),
        }
    }

    /// Runs Python code with copies of the files. Dropping the future ends the program.
    pub async fn run(
        &self,
        code: &str,
        files: &[File],
        limits: Limits,
    ) -> Result<Outcome, WorkspaceError> {
        let frame = frames::encode(code, files);
        let mut child = self
            .command()
            .spawn()
            .map_err(|cause| WorkspaceError::Start {
                program: self.app.clone(),
                folder: self.folder.clone(),
                cause,
            })?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        // The guard ends the program as soon as this input is closed, so it stays open until the program has ended.
        let send = async move {
            stdin.write_all(&(frame.len() as u64).to_le_bytes()).await?;
            stdin.write_all(&frame).await?;
            stdin.flush().await?;
            Ok(stdin)
        };
        let work = async {
            let (sent, answer, message) = tokio::try_join!(
                async { Ok(send.await) },
                read_answer(stdout, limits.output_bytes),
                async { read_beginning(stderr).await.map_err(Stop::Broken) },
            )?;
            let status = child.wait().await.map_err(Stop::Broken)?;
            Ok((sent, answer, message, status))
        };
        let ended = tokio::time::timeout(limits.time, work).await;
        if !matches!(ended, Ok(Ok(_))) {
            // The input is closed by now. Waiting only makes sure that nothing runs on beside the next call.
            let _ = tokio::time::timeout(ENDING, child.wait()).await;
        }
        let (sent, answer, message, status) = match ended {
            Ok(Ok(ended)) => ended,
            Ok(Err(Stop::TooLarge)) => return Ok(Outcome::OutputTooLarge),
            Ok(Err(Stop::Broken(cause))) => return Err(WorkspaceError::Connection(cause)),
            Err(_) => return Ok(Outcome::TimeOver),
        };
        // A program that ends early also breaks its input, so its own message comes first.
        if status.code() == Some(NOT_STARTED.into()) {
            return Err(WorkspaceError::Start {
                program: self.program.clone(),
                folder: self.folder.clone(),
                cause: io::Error::other(message),
            });
        }
        if !status.success() {
            return Err(WorkspaceError::Failed { status, message });
        }
        sent.map_err(|cause: io::Error| WorkspaceError::Input(cause))?;
        let result = frames::decode(&answer).map_err(|_| WorkspaceError::InvalidAnswer)?;
        Ok(Outcome::Finished(result))
    }

    fn command(&self) -> Command {
        let arguments: Vec<String> =
            serde_json::from_str(DENO_ARGUMENTS).expect("the file is part of the app");
        let mut command = guarded(&self.app, &self.program);
        command
            .args(arguments)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        without_window(&mut command);
        command
    }
}

async fn read_answer(stdout: impl AsyncRead + Unpin, limit: u64) -> Result<Vec<u8>, Stop> {
    let mut answer = Vec::new();
    let mut limited = stdout.take(limit.saturating_add(1));
    let read = limited.read_to_end(&mut answer).await;
    match read.map_err(Stop::Broken)? as u64 {
        size if size > limit => Err(Stop::TooLarge),
        _ => Ok(answer),
    }
}
