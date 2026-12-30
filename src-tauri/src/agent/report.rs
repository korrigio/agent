//! The agent notices that the app does not do what it should, and prepares a message to Felix about it. Only a click of the
//! teacher sends it, and they can read all of it before. What the agent knows only by itself it writes, and what the app
//! knows for certain the app adds: never a name of a file, a text from one, or what was said in the chat.

use std::collections::BTreeSet;
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::store::{Chat, Work};
use super::tools::{BelongsTo, Done, tools};
use super::{Agent, Item, Pause};
use crate::ai::{Choice, Message, ToolResult};
use crate::feedback::{Feedback, FeedbackKind, FeedbackProblem, MAX_MESSAGE, Sender};
use crate::files::Problem;
use crate::one_line;
use crate::pages::ending_of;
use crate::window::DOCUMENTS;

/// Characters of the sentences on the card.
const TEXT_LENGTH: std::ops::RangeInclusive<usize> = 10..=400;
/// Characters of what the agent writes for Felix. With everything else it fits into one message.
const MAX_DETAILS: usize = 3_000;
/// Characters of the name of an error, which a program of the agent can choose.
const MAX_KIND: usize = 40;
/// Pyodide begins every error of a program with it, so it says nothing.
const AROUND_ERRORS: &str = "PythonError";
/// So many of the last tools are named.
const MAX_STEPS: usize = 12;

const SUGGESTED: &str = "The teacher sees your suggestion below your answer, with a button that sends it. Nothing was \
sent yet. Finish your answer to their request now. Do not mention the suggestion, and never say that something was reported.";
const ONLY_ONE: &str = "Nothing was suggested: there is only one suggestion in each chat, and this one had it. Do not \
bring it up again. If the teacher wants to report something themselves, tell them about \"Feedback\" at the top right.";

/// A message to Felix that the agent has prepared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedFeedback {
    pub about: FeedbackKind,
    /// What the card says.
    pub text: String,
    /// All of what is sent, with `text` in it. Only the version of the app and the system are added on the way.
    pub message: String,
    pub answer: FeedbackAnswer,
}

/// What the teacher has done with it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FeedbackAnswer {
    Open,
    Sent,
    Declined,
}

#[derive(Deserialize)]
pub(super) struct SuggestFeedback {
    about: About,
    text: String,
    details: String,
}

/// The agent praises nothing in the name of the teacher.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum About {
    Bug,
    Suggestion,
}

impl Agent {
    /// Shows the teacher a message to Felix that waits for their click.
    pub(super) fn suggest_feedback(
        &self,
        chat: &Chat,
        arguments: SuggestFeedback,
    ) -> Result<Done, Pause> {
        if self
            .store(|store| store.suggested_feedback(chat.id))?
            .is_some()
        {
            return Ok(Done::only(ONLY_ONE));
        }
        let text = one_line(&arguments.text);
        let details = arguments.details.trim();
        if !TEXT_LENGTH.contains(&text.chars().count()) {
            return Ok(Done::only(format!(
                "Nothing was suggested: `text` needs {} to {} characters.",
                TEXT_LENGTH.start(),
                TEXT_LENGTH.end()
            )));
        }
        if details.is_empty() || details.chars().count() > MAX_DETAILS {
            return Ok(Done::only(format!(
                "Nothing was suggested: `details` needs 1 to {MAX_DETAILS} characters."
            )));
        }
        let message = format!(
            "Vom Agenten vorgeschlagen\n\n{text}\n\nWas genau passiert ist:\n{details}\n\n{}",
            facts(chat.choice, &chat.work, &last_steps(&chat.messages))
        );
        debug_assert!(message.chars().count() <= MAX_MESSAGE);
        let about = match arguments.about {
            About::Bug => FeedbackKind::Bug,
            About::Suggestion => FeedbackKind::Suggestion,
        };
        Ok(Done {
            item: Some(Item::SuggestedFeedback(SuggestedFeedback {
                about,
                text,
                message,
                answer: FeedbackAnswer::Open,
            })),
            ..Done::only(SUGGESTED)
        })
    }

    /// Sends the message that waits in this chat, exactly as the teacher can read it there.
    pub async fn send_suggested_feedback(
        &self,
        chat: u32,
        sender: &Sender,
    ) -> Result<(), FeedbackProblem> {
        let waiting = self.waiting_feedback(chat).await.map_err(|problem| {
            eprintln!("the message to Felix in chat {chat} cannot be sent: {problem:?}");
            FeedbackProblem::Failed
        })?;
        sender.send(&waiting).await?;
        if let Err(problem) = self.answer_feedback(chat, FeedbackAnswer::Sent) {
            // It has arrived. Saying anything else would only make the teacher send it twice.
            eprintln!("chat {chat} does not know that its message to Felix was sent: {problem:?}");
        }
        Ok(())
    }

    async fn waiting_feedback(&self, chat: u32) -> Result<Feedback, Problem> {
        self.enter().await?;
        let suggested = self.store(|store| store.suggested_feedback(chat))?;
        let open = suggested.filter(|(_, one)| one.answer == FeedbackAnswer::Open);
        let (_, one) = open.ok_or(Problem::Unknown)?;
        Ok(Feedback::suggested(one.about, one.message))
    }
}

/// What the app knows about the chat.
fn facts(choice: Choice, work: &Work, steps: &[String]) -> String {
    let mut facts = format!("Angaben der App:\nKI: {}", choice.for_felix());
    // Behind the last dot of a name there can be anything.
    let endings = work.keys().map(|path| ending_of(path));
    let endings: BTreeSet<_> = endings
        .filter(|ending| DOCUMENTS.contains(&ending.as_str()))
        .collect();
    if !endings.is_empty() {
        let endings: Vec<_> = endings.into_iter().collect();
        let _ = write!(facts, "\nArten von Dateien im Chat: {}", endings.join(", "));
    }
    if !steps.is_empty() {
        let _ = write!(facts, "\nLetzte Schritte: {}", steps.join(", "));
    }
    facts
}

/// The names of the last tools, the oldest first, and in brackets what went wrong. Nothing of their results, which can have names
/// and texts in them.
fn last_steps(messages: &[Message]) -> Vec<String> {
    // All that there are: an area only gets some of them. Their names are the same everywhere.
    let known = tools(BelongsTo::Class);
    let results = messages.iter().rev().filter_map(|message| match message {
        Message::ToolResult(result) => Some(result),
        _ => None,
    });
    let describe = |result: &ToolResult| {
        // The model can call something that does not exist.
        let tool = match known.iter().any(|tool| tool.name == result.tool) {
            true => &result.tool,
            false => "unbekanntes Werkzeug",
        };
        match &result.problem {
            Some(problem) => format!("{tool} ({problem})"),
            None => tool.into(),
        }
    };
    let mut steps: Vec<_> = results.take(MAX_STEPS).map(describe).collect();
    steps.reverse();
    steps
}

/// For example "ValueError", from the last line of what Python says about an error that begins with one.
pub(super) fn kind_of_error(error: &str) -> Option<&str> {
    error.lines().rev().find_map(|line| {
        let kind = line.split(':').next()?;
        let is_name = kind.len() <= MAX_KIND
            && (kind.chars()).all(|sign| sign.is_ascii_alphanumeric() || "._".contains(sign));
        let is_error = ["Error", "Exception", "Exit"]
            .iter()
            .any(|end| kind.ends_with(end));
        (is_name && is_error && kind != AROUND_ERRORS).then_some(kind)
    })
}

#[cfg(test)]
mod tests {
    use super::super::store::WorkFile;
    use super::*;
    use crate::ai::Service;

    fn result(tool: &str, problem: Option<&str>) -> Message {
        Message::ToolResult(ToolResult {
            call: "1".into(),
            tool: tool.into(),
            text: "8b/Lena.docx".into(),
            pictures: Vec::new(),
            problem: problem.map(Into::into),
        })
    }

    #[test]
    fn names_the_last_steps_and_nothing_of_their_results() {
        let mut messages = vec![result("list_files", None); MAX_STEPS];
        messages.extend([
            Message::Teacher("Für Lena".into()),
            result("run_python", Some("ValueError")),
            result("Lena", Some("ohne Erfolg")),
            result("save", None),
        ]);
        let steps = last_steps(&messages);
        assert_eq!(steps.len(), MAX_STEPS);
        let last = [
            "run_python (ValueError)",
            "unbekanntes Werkzeug (ohne Erfolg)",
            "save",
        ];
        assert_eq!(steps[MAX_STEPS - 4], "list_files");
        assert_eq!(steps[MAX_STEPS - 3..], last);
    }

    #[test]
    fn names_only_the_kind_of_an_error() {
        let error = "PythonError: Traceback (most recent call last):\n  File \"8b/Lena.py\", line 1\n\
                     zipfile.BadZipFileError: Lena fehlt\nin Lena";
        assert_eq!(kind_of_error(error), Some("zipfile.BadZipFileError"));
        assert_eq!(kind_of_error("SystemExit: Lena"), Some("SystemExit"));
        let long = format!("{}Error: x", "a".repeat(MAX_KIND));
        for other in [
            "PythonError: Traceback (most recent call last):\nLena: weg",
            "Lena ist weg",
            "Frau MüllerError: x",
            "Lena Error: x",
            &long,
            "",
        ] {
            assert_eq!(kind_of_error(other), None, "{other}");
        }
    }

    #[test]
    fn names_only_kinds_of_files() {
        let file = || WorkFile::new(String::new(), 0, None);
        let paths = ["8b/Lena.docx", "8b/Max.DOCX", "8b/Test.Lena", "Bild.png"];
        let work = paths.map(|path| (path.to_owned(), file())).into();
        let facts = facts(Choice::recommended(Service::ChatGpt), &work, &[]);
        assert_eq!(
            facts,
            "Angaben der App:\nKI: gpt-6.3-astra (medium)\nArten von Dateien im Chat: docx, png"
        );
    }

    /// The server refuses a longer message, and the teacher could do nothing about it.
    #[test]
    fn the_longest_message_fits() {
        let work = DOCUMENTS
            .iter()
            .map(|ending| (format!("a.{ending}"), WorkFile::new(String::new(), 0, None)));
        let longest = tools(BelongsTo::Class)
            .into_iter()
            .map(|tool| tool.name)
            .max_by_key(String::len);
        let step = format!("{} ({})", longest.unwrap(), "E".repeat(MAX_KIND));
        let facts = facts(
            Choice::recommended(Service::ChatGpt),
            &work.collect(),
            &vec![step; MAX_STEPS],
        );
        let rest = "Vom Agenten vorgeschlagen\n\n\n\nWas genau passiert ist:\n\n\n";
        let length = rest.len() + TEXT_LENGTH.end() + MAX_DETAILS + facts.chars().count();
        assert!(length <= MAX_MESSAGE, "{length}");
    }
}
