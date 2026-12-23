//! Starts the closed workspace, in which the agent's Python code runs. `workspace/start.mjs` is the same for
//! the tests in Deno. The arguments below are the security boundary and exist only once, for both.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::frames;

const DENO_ARGUMENTS: &str = include_str!("../../workspace/deno-arguments.json");

/// How much of the program's own error messages is kept.
const MESSAGE_BYTES: u64 = 64 * 1024;

pub struct Workspace {
    program: PathBuf,
    folder: PathBuf,
}

/// A file going into or coming out of the workspace. A name that comes out is untrusted: it is any text and
/// must be checked before it is used as a path.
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
    /// `folder` contains `runner.mjs`, `frames.mjs` and `runtime/`.
    pub fn new(program: &Path, folder: &Path) -> Self {
        // Windows can hand out paths that begin with \\?\, which not every program understands.
        Self {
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
                program: self.program.clone(),
                folder: self.folder.clone(),
                cause,
            })?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let send = async move {
            stdin.write_all(&frame).await?;
            stdin.shutdown().await
        };
        let work = async {
            let (sent, answer, message) = tokio::try_join!(
                async { Ok(send.await) },
                read_answer(stdout, limits.output_bytes),
                async { read_message(stderr).await.map_err(Stop::Broken) },
            )?;
            let status = child.wait().await.map_err(Stop::Broken)?;
            Ok((sent, answer, message, status))
        };
        let ended = tokio::time::timeout(limits.time, work).await;
        if !matches!(ended, Ok(Ok(_))) {
            child.kill().await.map_err(WorkspaceError::Connection)?;
        }
        let (sent, answer, message, status) = match ended {
            Ok(Ok(ended)) => ended,
            Ok(Err(Stop::TooLarge)) => return Ok(Outcome::OutputTooLarge),
            Ok(Err(Stop::Broken(cause))) => return Err(WorkspaceError::Connection(cause)),
            Err(_) => return Ok(Outcome::TimeOver),
        };
        // A program that ends early also breaks its input, so its own message comes first.
        if !status.success() {
            return Err(WorkspaceError::Failed { status, message });
        }
        sent.map_err(WorkspaceError::Input)?;
        let result = frames::decode(&answer).map_err(|_| WorkspaceError::InvalidAnswer)?;
        Ok(Outcome::Finished(result))
    }

    fn command(&self) -> Command {
        let arguments: Vec<String> =
            serde_json::from_str(DENO_ARGUMENTS).expect("the file is part of the app");
        let mut command = Command::new(&self.program);
        command
            .args(arguments)
            .current_dir(&self.folder)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
            // Windows programs need SystemRoot to start at all.
            if let Some(root) = std::env::var_os("SystemRoot") {
                command.env("SystemRoot", root);
            }
        }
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

/// Keeps the beginning and reads on to the end, because a full pipe would stop the program.
async fn read_message(mut stderr: impl AsyncRead + Unpin) -> io::Result<String> {
    let mut message = Vec::new();
    (&mut stderr)
        .take(MESSAGE_BYTES)
        .read_to_end(&mut message)
        .await?;
    tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await?;
    Ok(String::from_utf8_lossy(&message).into_owned())
}
