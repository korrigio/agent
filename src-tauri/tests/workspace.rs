//! Runs the closed workspace with the Deno and the Python runtime that are supplied with the app.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use korrigio_agent::files::{Change, Files, Problem};
use korrigio_agent::workspace::{File, Finished, Limits, Outcome, Workspace, WorkspaceError};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// The supplied program, where Tauri puts it beside the app.
fn program() -> PathBuf {
    let app = std::env::var_os("CARGO_BIN_EXE_korrigio-agent").expect("cargo sets it");
    Path::new(&app).with_file_name(format!(
        "korrigio-agent-workspace{}",
        std::env::consts::EXE_SUFFIX
    ))
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../workspace")
}

fn workspace() -> Workspace {
    Workspace::new(&program(), &folder())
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
        name: "Übung.txt".into(),
        bytes: "ä".into(),
    };
    let code = r#"
from pptx import Presentation
text = open("Übung.txt", encoding="utf-8").read()
open("Übung.txt", "a", encoding="utf-8").write("ß")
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
    assert_eq!(file("Übung.txt"), "äß".as_bytes());
    assert!(file("neu.pptx").starts_with(b"PK"));
}

/// The agent's code changes a document, the teacher edits it, and the next change builds on that.
#[tokio::test]
async fn continues_in_the_file_that_the_teacher_edited() {
    let (folder, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut files = Files::open(data.path()).unwrap();
    files.choose(folder.path()).unwrap();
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
        path: format!("Globus/{}", created.name),
        bytes: created.bytes,
    };
    let first = files.prepare("Blatt erstellt", vec![create]).unwrap();
    files.save(first).unwrap();

    let path = "Globus/Übung.docx";
    let opened = files.open_file(path).unwrap();
    let result = finish(&write("Übung.docx", "zweite Aufgabe"), &[opened.file]).await;
    let edit = |based_on, result: Finished| Change::Edit {
        path: path.into(),
        based_on,
        bytes: result.files.into_iter().next().unwrap().bytes,
    };
    let second = edit(opened.version, result);
    // Meanwhile the teacher adds something in Word, for which the workspace stands in.
    let in_folder = folder.path().join(path);
    let theirs = File {
        name: "Übung.docx".into(),
        bytes: std::fs::read(&in_folder).unwrap(),
    };
    let theirs = finish(&write("Übung.docx", "von der Lehrkraft"), &[theirs]).await;
    std::fs::write(&in_folder, &theirs.files[0].bytes).unwrap();
    let second = files.prepare("Blatt ergänzt", vec![second]).unwrap();
    assert_eq!(files.save(second), Err(Problem::Changed(vec![path.into()])));

    let opened = files.open_file(path).unwrap();
    let result = finish(&write("Übung.docx", "zweite Aufgabe"), &[opened.file]).await;
    let lines = "['erste Aufgabe', 'von der Lehrkraft', 'zweite Aufgabe']\n";
    assert_eq!(result.output, lines);
    let expected = result.files[0].bytes.clone();
    let third = edit(opened.version, result);
    let third = files.prepare("Blatt ergänzt", vec![third]).unwrap();
    files.save(third).unwrap();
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
    let outcome = Workspace::new(&program(), empty.path())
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
    let missing = Workspace::new(Path::new("/missing/program"), &folder());
    let error = missing.run("", &[], Limits::default()).await.unwrap_err();
    assert!(error.to_string().contains("/missing/program"), "{error}");
}

/// Only Linux shows the running programs as files.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn gives_the_program_no_environment_and_ends_it_when_the_call_is_dropped() {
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
    let workspace = Workspace::new(&copy, &folder());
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
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the program still runs");
}
