//! New versions of the app. GitHub, where they are published, is asked for one, and it is installed only when the teacher wants it and
//! nothing is going on. The updater of Tauri refuses a file that was not signed with the key whose public half is in `tauri.conf.json`.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use tauri::AppHandle;
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tokio::sync::Mutex;

use crate::agent::Agent;
use crate::files::Problem;

/// To learn whether there is a new version.
const ASKING: Duration = Duration::from_secs(30);
/// To load it, also with the slow internet of a school.
const LOADING: Duration = Duration::from_secs(60 * 60);

/// The new version that was found last.
#[derive(Default)]
pub struct Updates(Mutex<Option<Update>>);

/// What the teacher learns about it before they install it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct NewVersion {
    version: String,
    /// What is new in it, in Markdown: its section in `CHANGELOG.md`. Unlike the file of the version it is not signed, so it is only shown.
    notes: Option<String>,
}

/// Why there is no new version now. The window has a text for each.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum UpdateProblem {
    /// GitHub was not reached, or the connection was lost.
    Offline,
    /// It is not what was signed, for example because something on the way has changed it.
    Damaged,
    /// The new version could not be put in the place of this one.
    NotInstalled,
    App(Problem),
}

impl From<Problem> for UpdateProblem {
    fn from(problem: Problem) -> Self {
        Self::App(problem)
    }
}

impl Updates {
    /// A newer version, if there is one.
    pub async fn find(&self, app: &AppHandle) -> Result<Option<NewVersion>, UpdateProblem> {
        // What a developer has just built is never replaced.
        if cfg!(debug_assertions) {
            return Ok(None);
        }
        let mut found = self.0.lock().await;
        let updater = app.updater_builder().timeout(ASKING).build();
        *found = updater.map_err(offline)?.check().await.map_err(offline)?;
        if let Some(update) = &mut *found {
            // Otherwise the time to ask would also be the one to load.
            update.timeout = Some(LOADING);
        }
        Ok(found.as_ref().map(|update| NewVersion {
            version: update.version.clone(),
            notes: notes(update.body.as_deref()),
        }))
    }

    /// Loads the version that was found, installs it and starts the app again. So it returns only when this did not work.
    pub async fn install(
        &self,
        app: AppHandle,
        agent: Arc<Agent>,
        tell: impl Fn(u32) + Send,
    ) -> Result<(), UpdateProblem> {
        let found = self.0.lock().await;
        let update = found.clone().ok_or(Problem::Unknown)?;
        // Better now than after the teacher has waited for the download.
        agent.check_all_idle()?;
        let mut loaded = 0;
        let count = move |bytes: usize, all: Option<u64>| {
            loaded += bytes as u64;
            if let Some(percent) = percent(loaded, all) {
                tell(percent);
            }
        };
        let file = update.download(count, || {}).await.map_err(not_loaded)?;
        let install = move || {
            update.install(file).map_err(|error| {
                eprintln!("the new version cannot be installed: {error}");
                UpdateProblem::NotInstalled
            })?;
            // On Windows the installer has already ended the app and starts it again.
            app.restart()
        };
        agent.when_idle(install).await?
    }
}

/// Nothing if the release says nothing, as those up to 1.1.0.
fn notes(body: Option<&str>) -> Option<String> {
    let body = body?.trim();
    (!body.is_empty()).then(|| body.to_owned())
}

/// How much is there. Nothing if the server has not said how much it will be.
fn percent(loaded: u64, all: Option<u64>) -> Option<u32> {
    let all = all.filter(|all| *all > 0)?;
    u32::try_from(loaded.min(all) * 100 / all).ok()
}

fn offline(error: Error) -> UpdateProblem {
    eprintln!("a new version cannot be loaded: {error}");
    UpdateProblem::Offline
}

fn not_loaded(error: Error) -> UpdateProblem {
    match error {
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => {
            eprintln!("the new version is not the signed one: {error}");
            UpdateProblem::Damaged
        }
        error => offline(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_changed_file_from_a_lost_connection() {
        let changed = Error::SignatureUtf8("?".into());
        assert_eq!(not_loaded(changed), UpdateProblem::Damaged);
        assert_eq!(not_loaded(Error::ReleaseNotFound), UpdateProblem::Offline);
    }

    #[test]
    fn has_only_notes_that_say_something() {
        assert_eq!(notes(None), None);
        assert_eq!(notes(Some(" \n")), None);
        assert_eq!(notes(Some("\n- Neu\n\n")), Some("- Neu".into()));
    }

    #[test]
    fn says_how_much_is_loaded() {
        assert_eq!(percent(0, Some(200)), Some(0));
        assert_eq!(percent(199, Some(200)), Some(99));
        // A server that said too little.
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(300, Some(0)), None);
        assert_eq!(percent(300, None), None);
    }
}
