//! The app around the agent: its window, and the closed workspace in which the agent's code runs.

pub mod agent;
pub mod ai;
pub mod backup;
pub mod calendar;
mod child;
mod copying;
pub mod feedback;
pub mod files;
mod frames;
mod intake;
pub mod key_store;
mod messages;
pub mod official;
pub mod pages;
mod photo;
mod settings;
pub mod snapshot;
pub mod speech;
mod title_row;
mod updates;
mod web;
mod window;
pub mod workspace;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use tauri::utils::platform::{external_bin_dir, resource_dir};
use tauri::webview::{NewWindowResponse, WebviewWindowBuilder};
use tauri::{App, Env, Manager, PackageInfo, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::{Builder, ErrorHandlingMode, collect_commands};

use agent::{Agent, Commons};
use ai::Ai;
use backup::{Backups, Start};
use calendar::Calendar;
use copying::Copying;
use files::FileService;
use intake::Drops;
use key_store::SystemKeyStore;
use messages::Clicks;
use official::Official;
use pages::{Converter, Pages, find_libre_office};
use settings::SettingsFile;
use speech::Speech;
use workspace::{Limits, Outcome, Workspace};

/// Starts the app. With `--check-workspace` it only checks, without a window, that the supplied workspace and
/// converter work and the licences are there: the proof for an installed app.
pub fn main() -> ExitCode {
    let arguments = || std::env::args_os().skip(1);
    if let Some(ended) = child::guard_if_requested(arguments())
        .or_else(|| pages::draw_pages_if_requested(arguments()))
        .or_else(|| speech::write_down_if_requested(arguments()))
        .or_else(|| speech::speak_if_requested(arguments()))
    {
        return ended;
    }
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
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| set_up(app))
        .invoke_handler(commands().invoke_handler())
        .run(context)
        .expect("the window could not be started");
    ExitCode::SUCCESS
}

/// So long the app waits at its start for the one that has just prepared a restore, and for files that others have open.
const BEFORE_RESTORE: Duration = Duration::from_secs(15);

/// What the teacher reads when a restore can neither be finished nor taken back at the moment.
const STUCK: &str = "Die Sicherung ist erst zum Teil zurückgeholt, weil ein anderes Programm Dateien der App benutzt. Es ist \
nichts verloren. Starte den Computer neu und öffne Korrigio Agent dann noch einmal.";

/// Makes the parts of the app and then its window.
fn set_up(app: &mut App) -> Result<(), Box<dyn Error>> {
    let data = app.path().app_local_data_dir()?;
    let start = backup::start(&data, BEFORE_RESTORE);
    if start == Start::Stuck {
        // Nothing may be opened now, so there is no window. The next start goes on.
        let handle = app.handle().clone();
        let message = app.dialog().message(STUCK).title("Korrigio Agent");
        message.show(move |_| handle.exit(1));
        return Ok(());
    }
    let keys = Arc::new(SystemKeyStore::new(app.config().identifier.clone()));
    let ai = Arc::new(Ai::new(keys.clone()));
    let files = Arc::new(FileService::new(data.clone()));
    app.manage(Drops::default());
    app.manage(Copying::default());
    app.manage(SettingsFile::new(&data));
    app.manage(Arc::new(Speech::new(&std::env::current_exe()?, &data)));
    app.manage(Clicks::default());
    app.manage(feedback::Sender::default());
    app.manage(updates::Updates::default());
    let agent = Arc::new(Agent {
        ai: ai.clone(),
        files: files.clone(),
        workspace: supplied_workspace(app.package_info())?,
        pages: supplied_pages(app.package_info(), find_libre_office(), &data.join("pages"))?,
        commons: Commons::default(),
        calendar: Calendar::new(data.clone(), keys),
        official: Official::default(),
        data: data.clone(),
        limits: agent::Limits::default(),
        state: agent::State::default(),
    });
    app.manage(Backups::new(data, files.clone(), agent.clone(), start));
    app.manage(agent.clone());
    app.manage(ai);
    app.manage(files);
    let window = app.config().app.windows.first().cloned();
    let window = window.ok_or("the configuration has no window")?;
    #[cfg(target_os = "macos")]
    if let Err(error) = title_row::set_menu_bar(app.handle()) {
        eprintln!("the menu bar could not be made: {error}");
    }
    let window = title_row::without_title_bar(WebviewWindowBuilder::from_config(app, &window)?)
        // The links in the search suggestions of Google want a new window.
        .on_new_window(|address, _| {
            let _ = window::open_in_browser(address.as_str());
            NewWindowResponse::Deny
        })
        .build()?;
    #[cfg(target_os = "linux")]
    title_row::add_shadow(&window);
    tauri::async_runtime::spawn(messages::tell(window.clone(), agent));
    let handle = app.handle().clone();
    window.on_window_event(move |event| {
        match event {
            WindowEvent::DragDrop(drag) => handle.state::<Drops>().handle(drag),
            // Nobody can end the recording or the reading any more.
            WindowEvent::Destroyed => {
                let speech = handle.state::<Arc<Speech>>();
                speech.discard();
                speech.stop_reading();
            }
            _ => {}
        }
    });
    Ok(())
}

/// Everything the window can ask of the app. `src/bindings.ts` is generated from it.
fn commands() -> Builder<tauri::Wry> {
    Builder::new()
        .commands(collect_commands![
            window::list_classes,
            window::create_class,
            window::create_class_with_folder,
            window::rename_class,
            window::colour_class,
            window::remove_class,
            window::link_folder,
            window::share_folder,
            window::make_shared_folder,
            window::missing_folders,
            window::find_folder,
            window::unlink_folder,
            window::list_files,
            window::show_history,
            window::restore_version,
            window::undo_change,
            window::open_file,
            window::save_pdf,
            window::open_to_print,
            window::show_document,
            window::compare_change,
            window::draw_pages,
            window::file_stamp,
            window::leave_document,
            window::about_app,
            window::open_licences,
            window::read_settings,
            window::write_settings,
            window::ai_accounts,
            window::sign_in_chatgpt,
            window::sign_in_grok,
            window::cancel_connecting,
            window::connect_gemini,
            window::own_models,
            window::connect_own,
            window::disconnect_ai,
            window::open_page,
            window::open_link,
            window::watch_chats,
            window::search_chats,
            window::open_chat,
            window::add_files,
            window::remove_files,
            window::hand_over,
            window::save_lesson,
            window::open_lesson,
            window::watch_drops,
            window::watch_messages,
            window::begin_chat,
            window::send_message,
            window::continue_chat,
            window::stop_chat,
            window::send_next_now,
            window::take_next,
            window::see_chat,
            window::copy_answer,
            window::rename_chat,
            window::delete_chat,
            window::assign_chat,
            window::read_notes,
            window::write_note,
            window::delete_note,
            window::set_subject,
            window::read_templates,
            window::add_template,
            window::change_template,
            window::delete_template,
            window::read_curricula,
            window::describe_class,
            window::add_curriculum,
            window::find_official_curricula,
            window::add_official_curriculum,
            window::use_curriculum,
            window::confirm_curricula,
            window::change_curriculum,
            window::delete_curriculum,
            window::read_calendar,
            window::write_event,
            window::delete_event,
            window::renew_holidays,
            window::can_undo_event,
            window::undo_event,
            window::can_undo_year,
            window::undo_year,
            window::read_todos,
            window::write_todo,
            window::delete_todo,
            window::read_lessons_ahead,
            window::can_undo_todos,
            window::undo_todos,
            window::read_week,
            window::write_weekly,
            window::delete_weekly,
            window::change_lesson,
            window::set_week_letter,
            window::timetable_source,
            window::connect_timetable,
            window::import_timetable,
            window::renew_timetable,
            window::remove_timetable,
            window::assign_kinds,
            window::read_upcoming,
            window::read_situation,
            window::choose_file,
            window::read_occasions,
            window::set_prepares,
            window::set_finished,
            window::read_remarks,
            window::write_remark,
            window::delete_remark,
            window::read_year,
            window::read_whole_year,
            window::change_year,
            window::save_year,
            window::backup_size,
            window::save_backup,
            window::open_backup,
            window::close_backup,
            window::restore_backup,
            window::restore_end,
            window::speech_download,
            window::load_speech_download,
            window::stop_loading_speech_download,
            window::remove_speech_download,
            window::begin_dictation,
            window::end_dictation,
            window::discard_dictation,
            window::read_aloud,
            window::change_reading,
            window::stop_reading,
            window::add_feedback_picture,
            window::take_screenshot,
            window::send_feedback,
            window::send_suggested_feedback,
            window::answer_feedback,
            window::change_window,
            window::window_shape,
            window::find_update,
            window::install_update,
        ])
        .constant("DOCUMENT_ENDINGS", window::DOCUMENTS)
        .error_handling(ErrorHandlingMode::Result)
}

/// The workspace supplied with the app: its program lies beside the app's own, its files in the resources.
fn supplied_workspace(package: &PackageInfo) -> Result<Workspace, Box<dyn Error>> {
    let program = format!("korrigio-agent-workspace{}", std::env::consts::EXE_SUFFIX);
    Ok(Workspace::new(
        &std::env::current_exe()?,
        &external_bin_dir()?.join(program),
        &resource_dir(package, &Env::default())?.join("workspace"),
    ))
}

/// The text without line breaks and needless spaces.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The supplied converter lies in the resources, and the app itself draws the pages. `folder` is only for them.
fn supplied_pages(
    package: &PackageInfo,
    libre_office: Option<PathBuf>,
    folder: &Path,
) -> Result<Pages, Box<dyn Error>> {
    Ok(Pages::new(
        &std::env::current_exe()?,
        &resource_dir(package, &Env::default())?.join("converter"),
        libre_office,
        folder,
    ))
}

async fn check_workspace(package: &PackageInfo) -> Result<(), String> {
    let resources = resource_dir(package, &Env::default()).map_err(|error| error.to_string())?;
    std::fs::read_to_string(resources.join(window::LICENCES))
        .map_err(|error| format!("the licences cannot be read: {error}"))?;
    let code = r#"
import json, os, office, pypdf, read_text
json.dump({"blocks": [{"type": "paragraph", "text": "bereit"}]}, open("spec.json", "w"))
office.run("docx_create", "spec.json", "check.docx")
os.remove("spec.json")
print(read_text.text("check.docx"))
"#;
    let outcome = supplied_workspace(package)
        .map_err(|error| error.to_string())?
        .run(code, &[], Limits::default())
        .await
        .map_err(|error| error.to_string())?;
    let document = match outcome {
        Outcome::Finished(mut result)
            if result.output.ends_with("\nbereit\n") && result.files.len() == 1 =>
        {
            result.files.remove(0)
        }
        other => return Err(format!("unexpected result: {other:?}")),
    };
    // Not the app's own folder, which an open window can be using.
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    // Without LibreOffice, which would hide that the supplied converter does not work.
    let seen = supplied_pages(package, None, folder.path())
        .map_err(|error| error.to_string())?
        .look(&document, 1..=1)
        .await
        .map_err(|error| error.to_string())?;
    match seen.pictures.as_slice() {
        [picture] if seen.converted_by == Some(Converter::OnlyOffice) && !picture.incomplete => {
            Ok(())
        }
        _ => Err(format!("unexpected pages: {seen:?}")),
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
