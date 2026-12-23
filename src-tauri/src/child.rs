//! What all programs have in common that the app starts itself, and the guard that ends the agent's code when the
//! app is gone.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

/// How much of a program's text is kept.
const TEXT_BYTES: u64 = 64 * 1024;

/// The hidden argument of the app, followed by a program and its arguments.
const GUARD: &str = "--guard";

/// How the guard ends when it could not start the program. What it prints says why.
pub(crate) const NOT_STARTED: u8 = 125;

/// How often the guard looks whether the program has ended.
const INTERVAL: Duration = Duration::from_millis(20);

/// A program supplied with the app. It gets nothing of the app's environment, which can contain secrets.
pub(crate) fn supplied(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    // Windows programs need SystemRoot to start at all.
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    command
}

/// A program supplied with the app that also ends when the app closes or crashes. `app` is the app's own program: it
/// starts itself a second time as a guard. The guard's input is the length of the program's input (8 bytes, little
/// endian), that input, and then nothing for as long as the program may run. When it is closed, the program is
/// ended. This works the same on every system, also after the app was killed. To end the program, close the input
/// and never kill the guard.
pub(crate) fn guarded(app: &Path, program: &Path) -> Command {
    let mut command = supplied(app);
    command.arg(GUARD).arg(program);
    command
}

/// Does the work of the guard if the app was started for it, and ends like the program.
pub(crate) fn guard_if_requested(
    mut arguments: impl Iterator<Item = OsString>,
) -> Option<ExitCode> {
    if arguments.next().as_deref() != Some(OsStr::new(GUARD)) {
        return None;
    }
    let program = arguments.next().unwrap_or_default();
    // It has the guard's folder, environment and output.
    let mut command = Command::new(&program);
    command.args(arguments).stdin(Stdio::piped());
    without_window(&mut command);
    let mut child = match command.as_std_mut().spawn() {
        Ok(child) => child,
        Err(cause) => {
            eprintln!("{cause}");
            return Some(ExitCode::from(NOT_STARTED));
        }
    };
    let input = child.stdin.take().expect("it is piped");
    let (app_is_gone, gone) = mpsc::channel();
    std::thread::spawn(move || {
        pass_on(io::stdin().lock(), input);
        let _ = app_is_gone.send(());
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(cause) => {
                eprintln!("the program cannot be watched: {cause}");
                let _ = child.kill();
                return Some(ExitCode::FAILURE);
            }
        }
        if gone.recv_timeout(INTERVAL) != Err(RecvTimeoutError::Timeout) {
            let _ = child.kill();
            let _ = child.wait();
            return Some(ExitCode::FAILURE);
        }
    };
    // `ExitCode` has only 8 bits, the codes of Windows have more.
    let code = status.code().unwrap_or(1);
    // The program must not be able to say that it was never started.
    std::process::exit(if code == i32::from(NOT_STARTED) {
        1
    } else {
        code
    });
}

/// Gives the program its input and returns when the app has closed the pipe.
fn pass_on(mut from_app: impl Read, mut to_program: impl io::Write + Send + 'static) {
    let mut length = [0; 8];
    let mut input = Vec::new();
    if from_app.read_exact(&mut length).is_ok() {
        let _ = (&mut from_app)
            .take(u64::from_le_bytes(length))
            .read_to_end(&mut input);
    }
    // A program that does not read its input must not keep the guard from noticing that the app is gone.
    std::thread::spawn(move || {
        let _ = to_program.write_all(&input);
    });
    let _ = io::copy(&mut from_app, &mut io::sink());
}

/// Windows would open a black window for a program that prints text.
pub(crate) fn without_window(command: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Keeps the beginning and reads on to the end, because a full pipe would stop the program.
pub(crate) async fn read_beginning(mut pipe: impl AsyncRead + Unpin) -> io::Result<String> {
    let mut beginning = Vec::new();
    (&mut pipe)
        .take(TEXT_BYTES)
        .read_to_end(&mut beginning)
        .await?;
    tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await?;
    Ok(String::from_utf8_lossy(&beginning).into_owned())
}
