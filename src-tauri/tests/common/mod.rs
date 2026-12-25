//! What several test programs need.

use std::path::Path;
use std::process::Command;

/// Makes a script that can be started at once.
///
/// Another program writes it. If this one did, a program that another test starts at the same moment could hold the file open
/// for a moment, and Linux starts nothing that is open for writing ("Text file busy").
pub fn write_script(program: &Path, commands: &str) {
    let written = Command::new("/bin/sh")
        .args(["-c", r#"printf '%s' "$2" > "$1" && chmod 755 "$1""#, "sh"])
        .arg(program)
        .arg(format!("#!/bin/sh\n{commands}\n"))
        .status();
    assert!(written.unwrap().success());
}
