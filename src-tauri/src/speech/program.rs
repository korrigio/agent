//! What writing down and speaking have in common: both need much memory and libraries that can crash, so the app starts itself a
//! second time for them, behind the guard.

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::time::timeout;

use crate::child::{guarded, read_beginning, without_window};

/// More threads hardly make it faster, and the agent works beside it.
const MAX_THREADS: usize = 4;

pub(super) struct Program {
    app: PathBuf,
    folder: PathBuf,
    argument: &'static str,
    /// How long it may take for loading and the first line, and then for each other one.
    each: Duration,
}

impl Program {
    /// `app` is the app's own program and `argument` its hidden one. It runs in `folder`, that of its model, so that no name of
    /// a folder, for example with an umlaut, reaches the libraries.
    pub(super) fn new(app: &Path, folder: &Path, argument: &'static str, each: Duration) -> Self {
        Self {
            app: dunce::simplified(app).into(),
            folder: dunce::simplified(folder).into(),
            argument,
            each,
        }
    }

    /// Gives it the input and passes on each line as soon as it comes. Dropping the future ends the program.
    pub(super) async fn run<Line: DeserializeOwned>(
        &self,
        input: &[u8],
        on_line: impl FnMut(Line),
    ) -> io::Result<()> {
        let mut command = guarded(&self.app, &self.app);
        command
            .arg(self.argument)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        without_window(&mut command);
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().expect("it is piped");
        let stdout = child.stdout.take().expect("it is piped");
        let stderr = child.stderr.take().expect("it is piped");
        let message = tokio::spawn(read_beginning(stderr));
        // The guard ends the program as soon as this input is closed, so it stays open until the program has ended.
        let send = async {
            stdin.write_all(&(input.len() as u64).to_le_bytes()).await?;
            stdin.write_all(input).await?;
            stdin.flush().await
        };
        // A program that ends early does not take its whole input. Its own message says more about that.
        let (_, read): (io::Result<()>, _) = tokio::join!(send, read(stdout, on_line, self.each));
        read?;
        let status = timeout(self.each, child.wait()).await??;
        if !status.success() {
            let message = message.await??;
            return Err(io::Error::other(format!(
                "the program ended with {status}: {message}"
            )));
        }
        Ok(())
    }
}

/// Fails if there is nothing new for so long. The libraries can print other lines.
async fn read<Line: DeserializeOwned>(
    output: impl AsyncRead + Unpin,
    mut on_line: impl FnMut(Line),
    each: Duration,
) -> io::Result<()> {
    let mut lines = BufReader::new(output).lines();
    while let Some(line) = timeout(each, lines.next_line()).await?? {
        if let Ok(line) = serde_json::from_str(&line) {
            on_line(line);
        }
    }
    Ok(())
}

/// The program's side: does the work if the app was started with this argument for it.
pub(super) fn work_if_requested(
    mut arguments: impl Iterator<Item = OsString>,
    argument: &str,
    work: impl FnOnce() -> io::Result<()>,
) -> Option<ExitCode> {
    if arguments.next().as_deref() != Some(OsStr::new(argument)) {
        return None;
    }
    Some(match keep_out_of_dumps().and_then(|()| work()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    })
}

/// Prints a line in one go, and on a line of its own whatever was printed before.
pub(super) fn print(line: &impl Serialize) -> io::Result<()> {
    let line = serde_json::to_string(line)?;
    let mut output = io::stdout().lock();
    output.write_all(format!("\n{line}\n").as_bytes())?;
    output.flush()
}

pub(super) fn threads() -> i32 {
    let threads = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    threads.min(MAX_THREADS) as i32
}

/// The libraries can crash, and what the system then keeps of the memory must not contain what somebody said or reads.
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

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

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

    #[derive(Deserialize, Debug, PartialEq)]
    struct Said {
        text: String,
    }

    #[tokio::test]
    async fn what_was_printed_counts_also_when_nothing_more_comes() {
        let (mut program, output) = tokio::io::duplex(1024);
        let printed = concat!(
            "a message of a library\n\n",
            r#"{"text":"Größe"}"#,
            "\n",
            r#"{"te"#,
        );
        program.write_all(printed.as_bytes()).await.unwrap();
        let mut lines: Vec<Said> = vec![];
        let hanging = read(output, |line| lines.push(line), Duration::from_millis(50)).await;
        assert_eq!(hanging.unwrap_err().kind(), io::ErrorKind::TimedOut);
        let text = "Größe".into();
        assert_eq!(lines, [Said { text }]);
    }
}
