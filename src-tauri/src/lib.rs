//! The app around the agent: its window, and the closed workspace in which the agent's code runs.

pub mod ai;
pub mod files;
mod frames;
mod window;
pub mod workspace;

use std::process::ExitCode;

use tauri::utils::platform::{external_bin_dir, resource_dir};
use tauri::{Env, PackageInfo};
use tauri_specta::{Builder, ErrorHandlingMode, collect_commands};

use ai::{Ai, SystemKeyStore};
use workspace::{Limits, Outcome, Workspace};

/// Starts the app. With `--check-workspace` it only checks, without a window, that the supplied workspace
/// works: the proof for an installed app.
pub fn main() -> ExitCode {
    let context = tauri::generate_context!();
    if std::env::args_os().any(|argument| argument == "--check-workspace") {
        let check = check_workspace(context.package_info());
        return match tauri::async_runtime::block_on(check) {
            Ok(()) => ExitCode::SUCCESS,
            Err(reason) => {
                eprintln!("{reason}");
                ExitCode::FAILURE
            }
        };
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(window::Service::default())
        .manage(Ai::new(SystemKeyStore {
            app: context.config().identifier.clone(),
        }))
        .invoke_handler(commands().invoke_handler())
        .run(context)
        .expect("the window could not be started");
    ExitCode::SUCCESS
}

/// Everything the window can ask of the app. `src/bindings.ts` is generated from it.
fn commands() -> Builder<tauri::Wry> {
    Builder::new()
        .commands(collect_commands![
            window::choose_folder,
            window::list_files,
            window::show_history,
            window::restore_version,
            window::undo_change,
            window::open_file,
            window::ai_accounts,
            window::sign_in_chatgpt,
            window::cancel_sign_in,
            window::connect_gemini,
            window::disconnect_ai,
            window::open_page,
        ])
        .error_handling(ErrorHandlingMode::Result)
}

/// The workspace supplied with the app: its program lies beside the app's own, its files in the resources.
fn supplied_workspace(package: &PackageInfo) -> tauri::utils::Result<Workspace> {
    let program = format!("korrigio-agent-workspace{}", std::env::consts::EXE_SUFFIX);
    Ok(Workspace::new(
        &external_bin_dir()?.join(program),
        &resource_dir(package, &Env::default())?.join("workspace"),
    ))
}

async fn check_workspace(package: &PackageInfo) -> Result<(), String> {
    let code = r#"
from docx import Document
sheet = Document()
sheet.add_paragraph("bereit")
sheet.save("check.docx")
print(Document("check.docx").paragraphs[0].text)
"#;
    let outcome = supplied_workspace(package)
        .map_err(|error| error.to_string())?
        .run(code, &[], Limits::default())
        .await
        .map_err(|error| error.to_string())?;
    match outcome {
        Outcome::Finished(result) if result.output == "bereit\n" && result.files.len() == 1 => {
            Ok(())
        }
        other => Err(format!("unexpected result: {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use specta_typescript::Typescript;

    /// Writes the bindings when they are out of date, so running the test again succeeds.
    #[test]
    fn bindings_for_the_window_are_current() {
        let committed = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/bindings.ts");
        let generated = tempfile::NamedTempFile::new().unwrap();
        super::commands()
            .export(Typescript::default(), generated.path())
            .unwrap();
        let generated = std::fs::read_to_string(generated.path()).unwrap();
        // The generator leaves spaces at the ends of lines, which the check of the commit refuses.
        let lines = generated
            .lines()
            .map(|line| format!("{}\n", line.trim_end()));
        let generated: String = lines.collect();
        if std::fs::read_to_string(committed).unwrap_or_default() != generated {
            std::fs::write(committed, generated).unwrap();
            panic!("src/bindings.ts was out of date and has been written again");
        }
    }
}
