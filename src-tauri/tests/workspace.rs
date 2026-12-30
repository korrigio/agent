//! Runs the closed workspace with the Deno and the Python runtime that are supplied with the app.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use korrigio_agent::files::{Change, ClassKind, Files, Problem};
use korrigio_agent::workspace::{File, Finished, Limits, Outcome, Workspace, WorkspaceError};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

fn app() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_korrigio-agent")
        .expect("cargo sets it")
        .into()
}

/// The supplied program, where Tauri puts it beside the app.
fn program() -> PathBuf {
    app().with_file_name(format!(
        "korrigio-agent-workspace{}",
        std::env::consts::EXE_SUFFIX
    ))
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../workspace")
}

fn workspace() -> Workspace {
    Workspace::new(&app(), &program(), &folder())
}

async fn finish(code: &str, files: &[File]) -> Finished {
    match workspace().run(code, files, Limits::default()).await {
        Ok(Outcome::Finished(result)) => result,
        other => panic!("not finished: {other:?}"),
    }
}

#[tokio::test]
async fn runs_python_with_files_in_both_directions() {
    let file = File {
        name: "Globus/Übung.txt".into(),
        bytes: "ä".into(),
    };
    let code = r#"
from pptx import Presentation
text = open("Globus/Übung.txt", encoding="utf-8").read()
open("Globus/Übung.txt", "a", encoding="utf-8").write("ß")
Presentation().save("neu.pptx")
print(text)
raise ValueError("falsch")
"#;
    let result = finish(code, &[file]).await;
    assert_eq!(result.output, "ä\n");
    assert!(result.error.unwrap().contains("ValueError: falsch"));
    let file = |name: &str| {
        let found = result.files.iter().find(|file| file.name == name);
        &found.unwrap_or_else(|| panic!("{name} is missing")).bytes
    };
    assert_eq!(file("Globus/Übung.txt"), "äß".as_bytes());
    assert!(file("neu.pptx").starts_with(b"PK"));
}

/// The agent's code changes a document, the teacher edits it, and the next change builds on that.
#[tokio::test]
async fn continues_in_the_file_that_the_teacher_edited() {
    let (folder, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut files = Files::open(data.path()).unwrap();
    let class = files.create_class(folder.path(), ClassKind::Class).unwrap();
    let path = &format!("{}/Globus/Übung.docx", class.folders[0].name);
    let class = class.id;
    let write = |name: &str, line: &str| {
        format!(
            r#"
import os
from docx import Document
document = Document("{name}") if os.path.exists("{name}") else Document()
document.add_paragraph("{line}")
document.save("{name}")
print([paragraph.text for paragraph in document.paragraphs])
"#
        )
    };
    let result = finish(&write("Übung.docx", "erste Aufgabe"), &[]).await;
    let [created] = <[File; 1]>::try_from(result.files).unwrap();
    let create = Change::Create {
        path: path.into(),
        bytes: created.bytes,
    };
    let first = files
        .prepare(class, "Blatt erstellt", vec![create])
        .unwrap();
    files.save(class, first).unwrap();

    let opened = files.open_file(class, path).unwrap();
    let result = finish(&write("Übung.docx", "zweite Aufgabe"), &[opened.file]).await;
    let edit = |based_on, result: Finished| Change::Edit {
        path: path.into(),
        based_on,
        bytes: result.files.into_iter().next().unwrap().bytes,
    };
    let second = edit(opened.version, result);
    // Meanwhile the teacher adds something in Word, for which the workspace stands in.
    let in_folder = folder.path().join("Globus/Übung.docx");
    let theirs = File {
        name: "Übung.docx".into(),
        bytes: std::fs::read(&in_folder).unwrap(),
    };
    let theirs = finish(&write("Übung.docx", "von der Lehrkraft"), &[theirs]).await;
    std::fs::write(&in_folder, &theirs.files[0].bytes).unwrap();
    let second = files.prepare(class, "Blatt ergänzt", vec![second]).unwrap();
    assert_eq!(
        files.save(class, second),
        Err(Problem::Changed(vec![path.into()]))
    );

    let opened = files.open_file(class, path).unwrap();
    let result = finish(&write("Übung.docx", "zweite Aufgabe"), &[opened.file]).await;
    let lines = "['erste Aufgabe', 'von der Lehrkraft', 'zweite Aufgabe']\n";
    assert_eq!(result.output, lines);
    let expected = result.files[0].bytes.clone();
    let third = edit(opened.version, result);
    let third = files.prepare(class, "Blatt ergänzt", vec![third]).unwrap();
    files.save(class, third).unwrap();
    assert_eq!(std::fs::read(&in_folder).unwrap(), expected);
    let beside = std::fs::read_dir(in_folder.parent().unwrap()).unwrap();
    assert_eq!(beside.count(), 1, "there is no second copy");
}

#[derive(Deserialize)]
struct Attempts {
    attempts: Vec<Attempt>,
    control: String,
}

#[derive(Deserialize)]
struct Attempt {
    name: String,
    code: String,
    reason: String,
}

/// The attempts of `workspace/isolation.test.mjs`.
#[tokio::test]
async fn refuses_every_attempt_to_get_out() {
    let printed = Command::new(program())
        .args(["run", "--no-config", "--allow-read", "attempts.mjs"])
        .current_dir(folder())
        .env_remove("NODE_OPTIONS")
        .output()
        .unwrap();
    assert!(printed.status.success(), "{printed:?}");
    let Attempts { attempts, control } = serde_json::from_slice(&printed.stdout).unwrap();
    assert!(!attempts.is_empty());
    assert_eq!(finish(&control, &[]).await.output, "escaped\nescaped\n");

    let at_once = Arc::new(Semaphore::new(4));
    let mut running = JoinSet::new();
    for Attempt { name, code, reason } in attempts {
        let at_once = at_once.clone();
        running.spawn(async move {
            let _turn = at_once.acquire().await.unwrap();
            let outcome = workspace().run(&code, &[], Limits::default()).await;
            let refused = matches!(&outcome, Ok(Outcome::Finished(Finished { output, .. }))
                if output.starts_with("refused") && output.contains(&reason));
            (!refused).then(|| format!("{name}: {outcome:?}"))
        });
    }
    let escaped: Vec<_> = running.join_all().await.into_iter().flatten().collect();
    assert!(escaped.is_empty(), "{escaped:#?}");
}

#[tokio::test]
async fn stops_endless_code() {
    let limits = Limits {
        time: Duration::from_secs(5),
        ..Limits::default()
    };
    let outcome = workspace().run("while True: pass", &[], limits).await;
    assert!(matches!(outcome, Ok(Outcome::TimeOver)), "{outcome:?}");
}

#[tokio::test]
async fn stops_too_much_output() {
    let limits = Limits {
        output_bytes: 1_000_000,
        ..Limits::default()
    };
    let code = r#"open("big", "wb").write(bytes(5_000_000))"#;
    let outcome = workspace().run(code, &[], limits).await;
    assert!(
        matches!(outcome, Ok(Outcome::OutputTooLarge)),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn limits_memory() {
    let code = "blocks = []\nwhile True: blocks.append(bytearray(50_000_000))";
    let error = finish(code, &[]).await.error.unwrap();
    assert!(error.contains("MemoryError"), "{error}");
}

#[tokio::test]
async fn reads_long_messages_to_the_end_and_keeps_the_beginning() {
    let code = r#"
import js
js.eval("console.error('x'.repeat(1_000_000)); Deno.exit(3)")
"#;
    match workspace().run(code, &[], Limits::default()).await {
        Err(WorkspaceError::Failed { status, message }) => {
            assert_eq!(status.code(), Some(3));
            assert_eq!(message, "x".repeat(64 * 1024));
        }
        other => panic!("not failed: {other:?}"),
    }
}

#[tokio::test]
async fn reports_why_the_program_ended_without_reading_its_input() {
    let empty = tempfile::tempdir().unwrap();
    let large = File {
        name: "large".into(),
        bytes: vec![0; 20_000_000],
    };
    let outcome = Workspace::new(&app(), &program(), empty.path())
        .run("", &[large], Limits::default())
        .await;
    match outcome {
        Err(WorkspaceError::Failed { message, .. }) => {
            assert!(message.contains("runner.mjs"), "{message}");
        }
        other => panic!("not failed: {other:?}"),
    }
}

#[tokio::test]
async fn names_a_missing_program() {
    let missing = Workspace::new(&app(), Path::new("/missing/program"), &folder());
    let error = missing.run("", &[], Limits::default()).await.unwrap_err();
    assert!(matches!(error, WorkspaceError::Start { .. }), "{error}");
    assert!(error.to_string().contains("/missing/program"), "{error}");
}

/// The guard, with a program that runs this JavaScript.
fn guarded(script: &str) -> Command {
    let mut command = Command::new(app());
    command
        .arg("--guard")
        .arg(program())
        .args(["eval", script])
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    command
}

const ENDLESS: &str = "console.log('runs'); setInterval(() => {}, 1000)";

#[test]
fn passes_input_output_and_exit_code_through_the_guard() {
    let script = "console.log(await new Response(Deno.stdin.readable).text()); Deno.exit(7)";
    let mut guard = guarded(script).spawn().unwrap();
    let mut input = guard.stdin.take().unwrap();
    input.write_all(&5_u64.to_le_bytes()).unwrap();
    input.write_all(b"hallo").unwrap();
    // The input is still open, and the program ends by itself.
    let ended = guard.wait_with_output().unwrap();
    assert_eq!(ended.stdout, b"hallo\n");
    assert_eq!(ended.status.code(), Some(7));
    drop(input);
}

/// The output only ends when nobody can write into it any more, neither the guard nor the program.
#[test]
fn ends_the_program_when_the_input_closes() {
    let mut guard = guarded(ENDLESS).spawn().unwrap();
    let mut input = guard.stdin.take().unwrap();
    input.write_all(&0_u64.to_le_bytes()).unwrap();
    let mut output = guard.stdout.take().unwrap();
    output.read_exact(&mut [0; 5]).unwrap();
    drop(input);
    output.read_to_end(&mut Vec::new()).unwrap();
    assert!(!guard.wait().unwrap().success());
}

/// More input than a pipe holds, and a program that never reads it.
#[test]
fn ends_a_program_that_does_not_read_its_input() {
    let mut guard = guarded(ENDLESS).spawn().unwrap();
    let mut input = guard.stdin.take().unwrap();
    input.write_all(&1_000_000_u64.to_le_bytes()).unwrap();
    input.write_all(&[0; 1_000_000]).unwrap();
    let mut output = guard.stdout.take().unwrap();
    output.read_exact(&mut [0; 5]).unwrap();
    drop(input);
    output.read_to_end(&mut Vec::new()).unwrap();
    assert!(!guard.wait().unwrap().success());
}

/// Python stands in for the app and is killed.
#[cfg(unix)]
#[test]
fn ends_the_program_when_the_app_is_killed() {
    let killed = r#"
import os, signal, subprocess, sys
guard = subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
guard.stdin.write(bytes(8)); guard.stdin.flush()
guard.stdout.readline()
print("runs", flush=True)
sys.stdin.readline()
os.kill(os.getpid(), signal.SIGKILL)
"#;
    // Its own text, by which the programs are found again.
    let guard = guarded("console.log('runs'); setInterval(() => {}, 2323)");
    let running = || {
        let found = Command::new("ps").args(["-A", "-o", "args="]).output();
        let found = String::from_utf8(found.unwrap().stdout).unwrap();
        // The program's path is in the arguments of the guard as well.
        let ours =
            |line: &str| line.contains("korrigio-agent-workspace") && line.ends_with("2323)");
        found.lines().any(ours)
    };
    let mut app = Command::new("python3")
        .args(["-c", killed])
        .arg(guard.get_program())
        .args(guard.get_args())
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    app.stdout.take().unwrap().read_exact(&mut [0; 5]).unwrap();
    assert!(running());
    app.stdin.take().unwrap().write_all(b"now\n").unwrap();
    app.wait().unwrap();
    for _ in 0..100 {
        if !running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the guard or the program still runs");
}

/// Only Linux shows the running programs as files.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn gives_the_program_no_environment_and_ends_it_in_every_case() {
    let own = tempfile::tempdir().unwrap();
    let copy = own.path().canonicalize().unwrap().join("dropped");
    std::fs::copy(program(), &copy).unwrap();
    let running = || {
        let mut processes = std::fs::read_dir("/proc").unwrap().flatten();
        processes.find_map(|process| {
            let program = std::fs::read_link(process.path().join("exe")).ok()?;
            (program == copy).then(|| process.path())
        })
    };
    let workspace = Workspace::new(&app(), &copy, &folder());
    let mut call = Box::pin(workspace.run("while True: pass", &[], Limits::default()));
    let started = async {
        loop {
            if let Some(process) = running() {
                return process;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let process = tokio::select! {
        outcome = &mut call => panic!("ended by itself: {outcome:?}"),
        process = started => process,
    };
    // Not printed when this fails: it can contain secrets, and the logs on GitHub are public.
    let environment = std::fs::read(process.join("environ")).unwrap();
    assert!(environment.is_empty(), "the program got an environment");
    drop(call);
    for _ in 0..100 {
        if running().is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(running().is_none(), "it runs on after the call was dropped");

    // After a limit it has ended before the call returns.
    let short = Limits {
        time: Duration::from_secs(4),
        ..Limits::default()
    };
    let outcome = workspace.run("while True: pass", &[], short).await;
    assert!(matches!(outcome, Ok(Outcome::TimeOver)), "{outcome:?}");
    assert!(running().is_none(), "it runs on after the time was over");
    let little = Limits {
        output_bytes: 1000,
        ..Limits::default()
    };
    // It never writes again, so it would not notice by itself that nobody reads any more.
    let large = "import js\njs.eval(\"console.log('x'.repeat(2000))\")\nwhile True: pass";
    let outcome = workspace.run(large, &[], little).await;
    assert!(
        matches!(outcome, Ok(Outcome::OutputTooLarge)),
        "{outcome:?}"
    );
    assert!(running().is_none(), "it runs on after too much output");
}
