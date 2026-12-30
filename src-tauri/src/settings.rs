//! What the app remembers of the teacher's choices, in one small file in its own folder. The window changes it, and every
//! part of the app can read it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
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
    /// The bar on the left is hidden, on every page.
    pub bar_hidden: bool,
    /// The computer does not say when a chat has ended.
    pub silent: bool,
    pub reading: ReadingAloud,
    /// Whose holidays the calendar shows. Without it there are none.
    pub state: Option<FederalState>,
    /// How much of the calendar the teacher wants to see. Without a choice it follows from whether there is a timetable.
    pub calendar_span: Option<CalendarSpan>,
    /// The classes and areas that the teacher does not want to see in the school year of the calendar. Nothing in it stands for the school.
    pub hidden_in_year: Vec<Option<u32>>,
    /// The tabs in their order, so that they are there again after a restart. The start page is always the first one and not in it.
    #[serde(deserialize_with = "known_tabs")]
    #[specta(type = Vec<TabPage>)]
    pub tabs: Vec<TabPage>,
    /// The one that was open. Nothing for the start page.
    #[serde(deserialize_with = "known_tab")]
    #[specta(type = Option<TabPage>)]
    pub open_tab: Option<TabPage>,
    /// The teacher has read what closing a tab does.
    pub tabs_explained: bool,
}

/// What a tab shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TabPage {
    Chat {
        chat: u32,
    },
    /// A chat that has not begun, in a class or without one.
    NewChat {
        class: Option<u32>,
    },
    Calendar,
    Settings,
    Help,
    /// What the agent remembers for a class.
    Notes {
        class: u32,
    },
    Curriculum {
        class: u32,
    },
    /// The plan of a class for its school year.
    Year {
        class: u32,
    },
}

/// Leaves out what this version does not know, so that one tab does not cost the teacher all other settings.
fn known_tabs<'de, D: Deserializer<'de>>(tabs: D) -> Result<Vec<TabPage>, D::Error> {
    let tabs = match Value::deserialize(tabs)? {
        Value::Array(tabs) => tabs,
        Value::Null => vec![],
        other => vec![other],
    };
    Ok(tabs.into_iter().filter_map(understood).collect())
}

fn known_tab<'de, D: Deserializer<'de>>(tab: D) -> Result<Option<TabPage>, D::Error> {
    let tab = Value::deserialize(tab)?;
    Ok(if tab.is_null() { None } else { understood(tab) })
}

fn understood(tab: Value) -> Option<TabPage> {
    let known = serde_json::from_value(tab);
    known
        .inspect_err(|error| eprintln!("a tab cannot be understood: {error}"))
        .ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CalendarSpan {
    Month,
    Week,
    /// A school year with all classes and areas.
    Year,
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

/// How answers are read aloud.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ReadingAloud {
    /// Each answer is read as soon as the agent has finished, if the teacher sees the chat.
    pub automatic: bool,
    /// In percent of the voice's usual speed.
    pub speed: u16,
}

impl Default for ReadingAloud {
    fn default() -> Self {
        Self {
            automatic: false,
            speed: 100,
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
            bar_hidden: true,
            silent: true,
            reading: ReadingAloud {
                automatic: true,
                speed: 150,
            },
            state: Some(FederalState::BY),
            calendar_span: Some(CalendarSpan::Year),
            hidden_in_year: vec![None, Some(7)],
            tabs: vec![
                TabPage::Chat { chat: 3 },
                TabPage::NewChat { class: None },
                TabPage::Notes { class: 7 },
                TabPage::Calendar,
            ],
            open_tab: Some(TabPage::Notes { class: 7 }),
            tabs_explained: true,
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
            (r#"{ "files": {}, "reading": {} }"#, Settings::default()),
            ("{ half", Settings::default()),
            // A tab of a later version does not cost the others, and nothing else either.
            (
                r#"{ "introduced": true, "openTab": { "kind": "map" },
                    "tabs": [{ "kind": "map" }, { "kind": "chat", "chat": 3 }] }"#,
                Settings {
                    tabs: vec![TabPage::Chat { chat: 3 }],
                    ..introduced.clone()
                },
            ),
            (r#"{ "introduced": true, "tabs": 3 }"#, introduced.clone()),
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
