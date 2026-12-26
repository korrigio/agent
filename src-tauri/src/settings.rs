//! What the app remembers of the teacher's choices, in one small file in its own folder. The window changes it, and every
//! part of the app can read it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ai::{Choice, Service};
use crate::calendar::FederalState;
use crate::files::{Problem, write_whole};

/// Every field needs a default, so that the file of an older version still counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The first start is over: the teacher has connected an AI and chosen a folder, or goes on without a folder.
    pub introduced: bool,
    /// What new chats work with. Without it they take what is recommended.
    pub new_chats: Option<Choice>,
    /// The services of which the teacher has read where their content goes.
    pub noticed: Vec<Service>,
    pub wording: Wording,
    pub files: FilesPanel,
    /// The computer does not say when a chat has ended.
    pub silent: bool,
    /// Whose holidays the calendar shows. Without it there are none.
    pub state: Option<FederalState>,
    /// How much of the calendar the teacher wants to see. Without a choice it follows from whether there is a timetable.
    pub calendar_span: Option<CalendarSpan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CalendarSpan {
    Month,
    Week,
}

/// The panel with the files beside a chat, as the teacher left it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct FilesPanel {
    pub open: bool,
    /// In pixels. The window makes it smaller where there is less room.
    pub width: u16,
}

impl Default for FilesPanel {
    fn default() -> Self {
        Self {
            open: false,
            width: 440,
        }
    }
}

/// How the agent names groups of people. Without a choice it writes "die Schüler" (Felix, 2026-12-24).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Wording {
    /// "die Schüler"
    #[default]
    Short,
    /// "die Schülerinnen und Schüler"
    Both,
    /// "die Schüler:innen"
    Colon,
}

pub struct SettingsFile(PathBuf);

impl SettingsFile {
    /// `data` is the app's own folder.
    pub fn new(data: &Path) -> Self {
        Self(data.join("settings.json"))
    }

    /// Without a file the defaults count, also when what it contains cannot be understood. A file that cannot be reached is a
    /// problem, so that nobody replaces it by the defaults.
    pub fn read(&self) -> Result<Settings, Problem> {
        let bytes = match fs::read(&self.0) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
            read => read?,
        };
        Ok(serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            eprintln!("the settings cannot be understood: {error}");
            Settings::default()
        }))
    }

    /// The file always has either the old settings or the new ones.
    pub fn write(&self, settings: &Settings) -> Result<(), Problem> {
        let bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::from)?;
        Ok(write_whole(&self.0, &bytes)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_settings_and_accepts_those_of_other_versions() {
        let data = tempfile::tempdir().unwrap();
        let file = SettingsFile::new(&data.path().join("not there yet"));
        assert_eq!(file.read().unwrap(), Settings::default());
        let introduced = Settings {
            introduced: true,
            ..Settings::default()
        };
        let all = Settings {
            new_chats: Some(Choice::recommended(Service::Gemini)),
            noticed: vec![Service::Gemini],
            wording: Wording::Colon,
            files: FilesPanel {
                open: true,
                width: 700,
            },
            silent: true,
            state: Some(FederalState::BY),
            calendar_span: Some(CalendarSpan::Month),
            ..introduced.clone()
        };
        for settings in [&introduced, &all] {
            file.write(settings).unwrap();
            assert_eq!(file.read().unwrap(), *settings);
        }
        file.write(&Settings::default()).unwrap();
        assert_eq!(file.read().unwrap(), Settings::default());

        for (stored, expected) in [
            ("{}", Settings::default()),
            (
                r#"{ "introduced": true, "later": [1] }"#,
                introduced.clone(),
            ),
            (r#"{ "files": {} }"#, Settings::default()),
            ("{ half", Settings::default()),
        ] {
            fs::write(&file.0, stored).unwrap();
            assert_eq!(file.read().unwrap(), expected, "{stored}");
        }

        // Something that is there but cannot be read is not taken for no file.
        fs::remove_file(&file.0).unwrap();
        fs::create_dir(&file.0).unwrap();
        assert_eq!(file.read(), Err(Problem::Failed));
        assert_eq!(file.write(&introduced), Err(Problem::Failed));
    }
}
