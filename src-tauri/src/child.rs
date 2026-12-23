//! What all programs have in common that the app starts itself.

use std::io;
use std::path::Path;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

/// How much of a program's text is kept.
const TEXT_BYTES: u64 = 64 * 1024;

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
