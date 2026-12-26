//! Worksheets and presentations of the teacher that show how new ones shall look. Mostly they are just finished ones. The app
//! keeps a copy, and every chat can use it. What belongs to the look and what is old content, the agent decides with
//! `workspace/office/template.py`: nothing old comes along unless it is kept on purpose.

use std::fmt::Write;
use std::path::PathBuf;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use tokio_util::sync::CancellationToken;

use super::added::{Refusal, check_package, has_room};
use super::shared::{PYTHON, TEACHER};
use super::show::address;
use super::store::{Chat, MAX_NAME, Store, WorkFile, damaged, short_name};
use super::tools::{Done, ERROR, PRINTED, check, cut};
use super::{Agent, Item, Pause, unless_stopped};
use crate::files::{ADDED, Problem, Unread, comparable, portable, read_chosen, version_of};
use crate::one_line;
use crate::pages::{PagesError, ending_of};
use crate::photo;
use crate::workspace::{File, Finished, Limits, Outcome, WorkspaceError};

/// The window names these two limits too, see `src/Templates.tsx`.
const MAX_TEMPLATES: usize = 15;
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Characters of the sentence about the use. The window knows it too.
const MAX_PURPOSE: usize = 200;
/// The longer side of the picture of the first page, in pixels.
const PICTURE_SIDE: u32 = 480;
/// Below the files that the teacher has added: like them, a template in a working folder stays as it is and goes with the chat.
const FOLDER: &str = "Vorlagen";

/// From format 7 to 8 of the chats. The content is seldom read and never changed, so it is here and not a file of its own.
pub const TABLE: &str = "
CREATE TABLE templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, purpose TEXT NOT NULL, kind TEXT NOT NULL,
    picture BLOB, content BLOB NOT NULL
);
";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TemplateKind {
    Word,
    PowerPoint,
}

impl TemplateKind {
    const ALL: [Self; 2] = [Self::Word, Self::PowerPoint];

    /// Of the content that the app keeps, and how the store names it.
    fn ending(self) -> &'static str {
        match self {
            Self::Word => "docx",
            Self::PowerPoint => "pptx",
        }
    }

    /// What a file with this ending becomes.
    fn of(ending: &str) -> Option<Self> {
        match ending {
            "docx" | "dotx" => Some(Self::Word),
            "pptx" | "potx" | "ppsx" => Some(Self::PowerPoint),
            _ => None,
        }
    }

    fn stored(ending: &str) -> Result<Self, Problem> {
        let mut all = Self::ALL.into_iter();
        let kind = all.find(|kind| kind.ending() == ending);
        kind.ok_or_else(|| damaged("the kind of a template"))
    }

    /// The instructions for the model.
    fn guide(self) -> &'static str {
        match self {
            Self::Word => "/office/word.md",
            Self::PowerPoint => "/office/powerpoint.md",
        }
    }

    /// For the model.
    fn name(self) -> &'static str {
        match self {
            Self::Word => "Word",
            Self::PowerPoint => "PowerPoint",
        }
    }
}

/// The endings of the files that the teacher can choose.
pub const ENDINGS: &[&str] = &["docx", "dotx", "pptx", "potx", "ppsx"];

/// A template as the window shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct Template {
    pub id: u32,
    pub name: String,
    /// What it is for, in the words of the teacher. It can be empty.
    pub purpose: String,
    pub kind: TemplateKind,
    /// The address with the picture of the first page in it. Nothing if it cannot be drawn.
    pub picture: Option<String>,
}

/// Why a file did not become a template. Nothing was stored then.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "detail")]
pub enum TemplateProblem {
    /// Only Word and PowerPoint, and nothing with macros.
    WrongKind,
    TooLarge,
    TooMany,
    /// It has a password.
    Locked,
    /// The agent could not use it.
    Damaged,
    /// The system does not give it.
    Unreadable,
    App(Problem),
}

impl From<Problem> for TemplateProblem {
    fn from(problem: Problem) -> Self {
        Self::App(problem)
    }
}

impl From<Unread> for TemplateProblem {
    fn from(problem: Unread) -> Self {
        match problem {
            Unread::Folder => Self::WrongKind,
            Unread::TooLarge => Self::TooLarge,
            Unread::Failed(cause) => {
                eprintln!("a template could not be read: {cause}");
                Self::Unreadable
            }
        }
    }
}

#[derive(Deserialize)]
pub struct UseTemplate {
    name: String,
}

/// The name of the file with this name of a template.
fn file_name(name: &str, kind: TemplateKind) -> String {
    // Without the ending, which `portable` would take for the name when there is nothing else, for example "...".
    format!("{}.{}", portable(name), kind.ending())
}

/// One line, not empty, not too long, and with a number if another template has it. Names that become the same file count as the
/// same too.
fn free_name(name: &str, others: &[String]) -> String {
    let name = match short_name(name) {
        name if name.is_empty() => "Vorlage".into(),
        name => name,
    };
    let as_file = |name: &str| comparable(&file_name(name, TemplateKind::Word));
    let taken: Vec<String> = others.iter().map(|other| as_file(other)).collect();
    let numbered = (2..).map(|number| {
        let number = format!(" ({number})");
        let room = MAX_NAME - number.len();
        let beginning: String = name.chars().take(room).collect();
        format!("{}{number}", beginning.trim_end())
    });
    let mut names = std::iter::once(name.clone()).chain(numbered);
    names
        .find(|name| !taken.contains(&as_file(name)))
        .expect("there is always a next number")
}

/// What a program has made, or why it did not end well, for the log. That the workspace does not start is a fault of the app.
pub(super) fn finished(
    ran: Result<Outcome, WorkspaceError>,
) -> Result<Result<Finished, String>, Problem> {
    let reason = match ran {
        Ok(Outcome::Finished(ran)) => match &ran.error {
            None => return Ok(Ok(ran)),
            Some(error) => cut(error, ERROR),
        },
        Ok(Outcome::TimeOver) => "it took too long".into(),
        Ok(Outcome::OutputTooLarge) => "it became too large".into(),
        Err(error @ WorkspaceError::Start { .. }) => {
            eprintln!("{error}");
            return Err(Problem::Failed);
        }
        Err(error) => cut(&error.to_string(), ERROR),
    };
    Ok(Err(reason))
}

impl Store {
    pub fn templates(&self) -> Result<Vec<Template>, Problem> {
        let query = "SELECT id, name, purpose, kind, picture FROM templates ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let mut rows = query.query([])?;
        let mut templates = Vec::new();
        while let Some(row) = rows.next()? {
            let picture: Option<Vec<u8>> = row.get(4)?;
            templates.push(Template {
                id: row.get(0)?,
                name: row.get(1)?,
                purpose: row.get(2)?,
                kind: TemplateKind::stored(&row.get::<_, String>(3)?)?,
                picture: picture.map(|jpeg| address("image/jpeg", &jpeg)),
            });
        }
        Ok(templates)
    }

    /// The names of all templates but this one.
    fn template_names(&self, but: Option<u32>) -> Result<Vec<String>, Problem> {
        let query = "SELECT name FROM templates WHERE id IS NOT ? ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let names = query.query_map([but], |row| row.get(0))?;
        Ok(names.collect::<Result<_, _>>()?)
    }

    fn add_template(
        &self,
        name: &str,
        kind: TemplateKind,
        picture: Option<&[u8]>,
        content: &[u8],
    ) -> Result<Template, TemplateProblem> {
        let others = self.template_names(None)?;
        // Another one can have come while the app looked at this one.
        if others.len() >= MAX_TEMPLATES {
            return Err(TemplateProblem::TooMany);
        }
        let query = "INSERT INTO templates (name, purpose, kind, picture, content)
                     VALUES (?, '', ?, ?, ?) RETURNING id";
        let name = free_name(name, &others);
        let values = params![name, kind.ending(), picture, content];
        let id = self.database.query_row(query, values, |row| row.get(0));
        Ok(Template {
            id: id.map_err(Problem::from)?,
            purpose: String::new(),
            kind,
            picture: picture.map(|jpeg| address("image/jpeg", jpeg)),
            name,
        })
    }

    pub fn change_template(&self, id: u32, name: &str, purpose: &str) -> Result<(), Problem> {
        let name = free_name(name, &self.template_names(Some(id))?);
        let purpose: String = one_line(purpose).chars().take(MAX_PURPOSE).collect();
        let query = "UPDATE templates SET name = ?, purpose = ? WHERE id = ?";
        match self
            .database
            .execute(query, params![name, purpose.trim_end(), id])?
        {
            0 => Err(Problem::Unknown),
            _ => Ok(()),
        }
    }

    /// That it is gone already is no problem.
    pub fn delete_template(&self, id: u32) -> Result<(), Problem> {
        let query = "DELETE FROM templates WHERE id = ?";
        self.database.execute(query, [id])?;
        Ok(())
    }

    /// The template with this name, with its content.
    fn template(&self, name: &str) -> Result<Option<(String, TemplateKind, Vec<u8>)>, Problem> {
        let names = self.template_names(None)?;
        let wanted = comparable(&one_line(name));
        let Some(name) = names.into_iter().find(|name| comparable(name) == wanted) else {
            return Ok(None);
        };
        let query = "SELECT kind, content FROM templates WHERE name = ?";
        let found = self.database.query_row(query, [&name], |row| {
            Ok((row.get::<_, String>(0)?, row.get(1)?))
        });
        let Some((kind, content)) = found.optional()? else {
            return Ok(None);
        };
        Ok(Some((name, TemplateKind::stored(&kind)?, content)))
    }

    /// What the agent gets with every message. Nothing if there are no templates.
    pub fn describe_templates(&self) -> Result<String, Problem> {
        let query = "SELECT name, kind, purpose FROM templates ORDER BY id";
        let mut query = self.database.prepare(query)?;
        let mut rows = query.query([])?;
        let mut text = String::new();
        while let Some(row) = rows.next()? {
            let (name, purpose): (String, String) = (row.get(0)?, row.get(2)?);
            let kind = TemplateKind::stored(&row.get::<_, String>(1)?)?;
            let _ = write!(text, "- \"{name}\" ({})", kind.name());
            if !purpose.is_empty() {
                let _ = write!(text, ": {purpose}");
            }
            text.push('\n');
        }
        Ok(match text.is_empty() {
            true => text,
            false => format!("\n\n# Templates of the teacher when this work began\n\n{text}"),
        })
    }

    /// Refuses what the app itself would not have stored, because the store can come from a file.
    pub fn check_templates(&self) -> Result<(), Problem> {
        let query = "SELECT kind, name, purpose, length(content) FROM templates";
        let mut query = self.database.prepare(query)?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            TemplateKind::stored(&row.get::<_, String>(0)?)?;
            let (name, purpose): (String, String) = (row.get(1)?, row.get(2)?);
            let is_line =
                |text: &str, most| one_line(text) == *text && text.chars().count() <= most;
            let is_right = !name.is_empty()
                && is_line(&name, MAX_NAME)
                && is_line(&purpose, MAX_PURPOSE)
                && row.get::<_, i64>(3)? <= MAX_BYTES as i64;
            if !is_right {
                return Err(damaged("a template"));
            }
        }
        Ok(())
    }
}

impl Agent {
    pub async fn templates(&self) -> Result<Vec<Template>, Problem> {
        self.enter().await?;
        self.store(|store| store.templates())
    }

    /// Keeps a copy of this file as a template, if the agent can use it, and returns it. The file stays as it is.
    pub async fn add_template(&self, file: PathBuf) -> Result<Template, TemplateProblem> {
        self.enter().await?;
        if self.store(|store| store.template_names(None))?.len() >= MAX_TEMPLATES {
            return Err(TemplateProblem::TooMany);
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let ending = ending_of(&name);
        let kind = TemplateKind::of(&ending).ok_or(TemplateProblem::WrongKind)?;
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let read = tokio::task::spawn_blocking(move || read_chosen(&file, MAX_BYTES)).await;
        let bytes = read.map_err(|error| {
            eprintln!("a template could not be read: {error}");
            Problem::Failed
        })??;
        check_package(&bytes).map_err(|refusal| match refusal {
            Refusal::Locked => TemplateProblem::Locked,
            _ => TemplateProblem::Damaged,
        })?;
        let document = self.as_document(bytes, &ending, kind).await?;
        let picture = match self.first_page(&document).await {
            Ok(picture) => Some(picture),
            // The agent can use it all the same.
            Err(error) => {
                eprintln!("the first page of a template cannot be drawn: {error}");
                None
            }
        };
        self.store(|store| {
            Ok(store.add_template(&name, kind, picture.as_deref(), &document.bytes))
        })?
    }

    /// The file as an ordinary document. It is opened and listed once like the agent will do it.
    async fn as_document(
        &self,
        bytes: Vec<u8>,
        ending: &str,
        kind: TemplateKind,
    ) -> Result<File, TemplateProblem> {
        let given = File {
            name: format!("vorlage.{ending}"),
            bytes,
        };
        let wanted = format!("fertig.{}", kind.ending());
        let code = format!(
            "import template\ntemplate.prepare({}, {})",
            json!(given.name),
            json!(wanted)
        );
        let ran = {
            let _memory = self.memory_for_teacher(PYTHON).await;
            self.workspace.run(&code, &[given], Limits::default()).await
        };
        let reason = match finished(ran)? {
            Ok(ran) => {
                let mut files = ran.files.into_iter();
                match files.find(|file| file.name == wanted) {
                    Some(file) if file.bytes.len() as u64 > MAX_BYTES => {
                        return Err(TemplateProblem::TooLarge);
                    }
                    Some(file) => return Ok(file),
                    None => "there is no result".into(),
                }
            }
            Err(reason) => reason,
        };
        eprintln!("a template cannot be used: {reason}");
        Err(TemplateProblem::Damaged)
    }

    /// A small picture of the first page, by which the teacher sees that it is the right file.
    async fn first_page(&self, document: &File) -> Result<Vec<u8>, PagesError> {
        let pdf = self.converted(document).await?;
        let drawn = {
            let _memory = self.memory_for_teacher(TEACHER).await;
            self.pages.draw(&pdf, 1..=1, self.for_teacher()).await?
        };
        let page = drawn.pictures.first();
        let page = page.ok_or_else(|| PagesError::App("the first page is missing".into()))?;
        photo::smaller(&page.jpeg, PICTURE_SIDE).map_err(|_| PagesError::Damaged)
    }

    pub async fn change_template(
        &self,
        id: u32,
        name: String,
        purpose: String,
    ) -> Result<(), Problem> {
        self.enter().await?;
        self.store(|store| store.change_template(id, &name, &purpose))
    }

    pub async fn delete_template(&self, id: u32) -> Result<(), Problem> {
        self.enter().await?;
        self.store(|store| store.delete_template(id))
    }

    /// Copies a template into the working folder and says how it is built. Nothing is copied unless there is room for it.
    pub(super) async fn use_template(
        &self,
        chat: &Chat,
        arguments: UseTemplate,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        // Before the content is read, so that chats that wait do not hold it in the memory.
        let _memory = self.memory(chat.id, PYTHON, stop).await?;
        let Some((name, kind, bytes)) = self.store(|store| store.template(&arguments.name))? else {
            let names = self.store(|store| store.template_names(None))?;
            return Ok(Done::only(match names.is_empty() {
                true => "There are no templates now. Work without one.".into(),
                false => format!(
                    "There is no template with this name now. These are there: \"{}\".",
                    names.join("\", \"")
                ),
            }));
        };
        let path = format!("{ADDED}/{FOLDER}/{}", file_name(&name, kind));
        let mut work = chat.work.clone();
        let file = WorkFile::new(version_of(&bytes), bytes.len() as u64, None);
        work.insert(
            path.clone(),
            WorkFile {
                added: true,
                ..file
            },
        );
        if let Err(refusal) = check(&work) {
            return Ok(Done::only(format!(
                "The template was not copied: {refusal}"
            )));
        }
        if !has_room(&work) {
            return Ok(Done::only(
                "The template was not copied: the files that the teacher has added fill this chat. Tell them to begin a \
                 new chat for this document.",
            ));
        }
        let template = File { name: path, bytes };
        let code = format!(
            "import template\ntemplate.load({}).show()",
            json!(template.name)
        );
        let files = std::slice::from_ref(&template);
        let ran = self.workspace.run(&code, files, Limits::default());
        let parts = match finished(unless_stopped(stop, ran).await?)? {
            Ok(ran) => format!(
                "Its parts, as `show` lists them:\n{}",
                cut(&ran.output, PRINTED)
            ),
            Err(reason) => {
                eprintln!("the parts of a template could not be listed: {reason}");
                "Its parts could not be listed. Look at its pages and take over what you see."
                    .into()
            }
        };
        self.put(chat, &template.bytes)?;
        let (guide, path) = (kind.guide(), &template.name);
        Ok(Done {
            item: Some(Item::UsedTemplate { name: name.clone() }),
            work: Some(work),
            ..Done::only(format!(
                "The template \"{name}\" is in your working folder: {path}. How to use it is in {guide} under \"In the look of \
                 another\". Look at its pages before you begin.\n{parts}"
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_has_a_name_and_a_file_of_its_own() {
        let named = |name: &str, others: &[&str]| {
            let others: Vec<String> = others.iter().map(|&name| name.into()).collect();
            free_name(name, &others)
        };
        assert_eq!(named(" Mein\nBlatt ", &[]), "Mein Blatt");
        assert_eq!(named("", &[]), "Vorlage");
        assert_eq!(named("...", &["Datei"]), "... (2)");
        assert_eq!(file_name("...", TemplateKind::Word), "Datei.docx");
        assert_eq!(named("blatt", &["Blatt", "Blatt (2)"]), "blatt (3)");
        assert_eq!(named("Test 5/6", &["Test 5-6"]), "Test 5/6 (2)");
        assert_eq!(
            file_name("Test 5/6", TemplateKind::PowerPoint),
            "Test 5-6.pptx"
        );
        let long = "ä".repeat(MAX_NAME);
        let second = named(&long, &[&long]);
        assert_eq!(second.chars().count(), MAX_NAME);
        assert!(second.ends_with("ä (2)"), "{second}");
        assert_eq!(named(&long, &[&long, &second]).chars().count(), MAX_NAME);
    }

    #[test]
    fn every_ending_in_the_dialog_can_be_used() {
        assert!(
            ENDINGS
                .iter()
                .all(|ending| TemplateKind::of(ending).is_some())
        );
        for ending in ["docm", "dotm", "doc", "odt", "pdf", ""] {
            assert_eq!(TemplateKind::of(ending), None, "{ending}");
        }
    }
}
