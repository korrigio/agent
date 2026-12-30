//! The tools of the agent. What the model writes is not trusted: wrong arguments and refusals are results that it can
//! correct. Only what the teacher has to solve pauses the chat.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::ops::RangeInclusive;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::shared::{PAGES, PYTHON};
use super::store::{Chat, Work, WorkFile};
use super::templates::finished;
use super::tidy::some_of;
use super::{Agent, Item, Pause, report, shorten, unless_stopped};
use crate::ai::{Picture, PictureFormat, Tool, ToolCall};
use crate::files::{Class, ClassKind, Files, LinkedFolder, Problem, SharedWith, version_of};
use crate::frames::is_plain_path;
use crate::pages::{PAGES_AT_ONCE, PagesError, Seen};
use crate::workspace::{self, File, Outcome, WorkspaceError};

/// More would not fit into the memory of the workspace.
pub const MAX_WORK_BYTES: u64 = 200 * 1024 * 1024;
const MAX_WORK_FILES: usize = 500;
const MAX_LISTED: usize = 1_000;
/// Files of the teacher in one call.
pub const MAX_OPENED: usize = 20;
/// Characters of all texts of one call together, and at least of each.
const TEXTS: usize = 60_000;
const SHORTEST_TEXT: usize = 3_000;
/// Characters of what a program printed: from the beginning and from the end.
pub const PRINTED: (usize, usize) = (20_000, 8_000);
pub const ERROR: (usize, usize) = (500, 4_000);
/// A larger picture would fill the request.
const MAX_SHOWN_PICTURE: u64 = 4 * 1024 * 1024;
const FULL: &str = "your working folder would be too full (at most 500 files and 200 MB). Delete files there that \
you no longer need.";
/// Endings that the name for a picture may already have.
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "svg", "tif", "tiff"];
/// Where an unsaved version goes when the teacher's version is opened again.
pub const EARLIER: &str = "vorher";

/// The tools for what belongs to one class or area: the teacher's folders and the other chats.
const NEED_CLASS: &[&str] = &[
    "list_files",
    "search_files",
    "search_chats",
    "read_chat",
    "save",
    "make_pdfs",
    "find_copies",
    "offer_tidying",
    "plan_tidying",
    "tidy_up",
];

/// The tools for what only a class has.
const NEED_TEACHING: &[&str] = &[
    "search_curriculum",
    "read_curriculum",
    "read_year_plan",
    "change_year_plan",
];

pub(super) const ONLY_CLASSES: &str = "Nothing was done. This is an area, and an area has no curriculum and no plan for a \
school year. Only classes have them.";

/// What these tools say in a chat without a class.
const NO_CLASS: &str = "This chat belongs to no class, so there are no folders of the teacher and no earlier chats. Nothing was done. Tell the \
teacher to choose the class or the area on the left beside this chat if the task needs their files or an earlier chat or if they want to have a file.";

/// What a tool did.
pub struct Done {
    pub text: String,
    pub pictures: Vec<Picture>,
    pub item: Option<Item>,
    /// The working folder after it, if it changed.
    pub work: Option<Work>,
    pub verdict: Verdict,
}

/// Whether a tool did what it is for. The model reads it in the text; this is for a message to Felix, so it never has names or
/// contents in it.
pub enum Verdict {
    /// As the teacher sees it: what shows them nothing had no success, because it was refused or something could not be read.
    ByItem,
    Worked,
    Failed(String),
}

impl Done {
    /// A result that only says something, for example why nothing was done. Without an item it counts as one without success,
    /// see `told`.
    pub fn only(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            pictures: Vec::new(),
            item: None,
            work: None,
            verdict: Verdict::ByItem,
        }
    }

    /// The answer of a tool that has worked and shows the teacher nothing.
    pub fn told(text: impl Into<String>) -> Self {
        Self {
            verdict: Verdict::Worked,
            ..Self::only(text)
        }
    }

    fn failed(problem: &str, text: impl Into<String>) -> Self {
        Self {
            verdict: Verdict::Failed(problem.into()),
            ..Self::only(text)
        }
    }

    /// What went wrong, in one or two words.
    pub fn problem(&self) -> Option<String> {
        match &self.verdict {
            Verdict::Failed(problem) => Some(problem.clone()),
            Verdict::ByItem if self.item.is_none() => Some("ohne Erfolg".into()),
            Verdict::ByItem | Verdict::Worked => None,
        }
    }
}

#[derive(Deserialize)]
struct ListFiles {
    search: Option<String>,
}

#[derive(Deserialize)]
struct OpenFiles {
    paths: Vec<String>,
}

#[derive(Deserialize)]
struct RunPython {
    code: String,
}

#[derive(Deserialize)]
struct LookAtPages {
    file: String,
    first: Option<usize>,
    last: Option<usize>,
}

#[derive(Deserialize)]
pub struct Save {
    pub description: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub moves: Vec<Move>,
}

#[derive(Deserialize)]
pub struct Move {
    pub from: String,
    pub to: String,
}

#[derive(Deserialize)]
struct FindPictures {
    words: String,
}

#[derive(Deserialize)]
struct FetchPicture {
    title: String,
    file: String,
}

/// To what a chat belongs, as far as the tools depend on it.
#[derive(Clone, Copy, PartialEq)]
pub enum BelongsTo {
    Class,
    Area,
    /// It reaches the dates, the to-dos and the plans of all.
    Nothing,
}

/// The tools as the model gets them in such a chat.
pub fn tools(chat: BelongsTo) -> Vec<Tool> {
    let is_area = chat == BelongsTo::Area;
    let is_general = chat == BelongsTo::Nothing;
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| Tool {
        name: name.into(),
        description: description.into(),
        parameters: json!({
            "type": "object", "properties": properties, "required": required, "additionalProperties": false,
        }),
    };
    let text = |about: &str| json!({ "type": "string", "description": about });
    let texts = |about: &str| json!({ "type": "array", "items": { "type": "string" }, "description": about });
    let number = |about: &str| json!({ "type": "integer", "minimum": 1, "description": about });
    let note = json!({
        "about": {
            "type": "string",
            "enum": match is_area {
                true => json!(["teacher", "class", "series"]),
                false => json!(["teacher", "subject", "class", "series"]),
            },
            "description": "What the note is about.",
        },
        "name": text("The name of the series, for example Globus. Or the subject, if the class has none yet."),
        "text": text("The note: one short German line of at most 200 characters that the teacher understands too."),
        "replaces": {
            "type": "array",
            "items": { "type": "integer" },
            "description": "Numbers of notes that are out of date or whose content is in the new text.",
        },
        "teacher_words": text("The words of the teacher that show it, copied exactly from their message in this chat or from what they said about a lesson."),
        "is_new": {
            "type": "boolean",
            "description": "Only after a refusal: your note says something else than the one the teacher deleted.",
        },
    });
    let level = json!({
        "type": "string",
        "enum": ["lower", "upper"],
        "description": "For lower or upper secondary. Only when the class has a curriculum for each.",
    });
    let school_year = json!({
        "type": "string",
        "enum": ["this", "next"],
        "description": "Which school year. This one if left out.",
    });
    let kind_of_date = match is_area {
        true => json!({ "type": "string", "enum": ["other"] }),
        false => json!({
            "type": "string",
            "enum": ["exam", "other", "noLessons"],
            "description": match is_general {
                true => "noLessons: there are no lessons on these days, or between these times: for this class, or for all of them if \
                         it belongs to none. The app then takes out the lessons that the teacher entered by hand, and counts without \
                         them. An area has only the kind `other`.",
                false => "noLessons: this class has no lessons on these days, or between these times, for example on a \
                          trip. The app then takes out the lessons that the teacher entered by hand, and counts without them.",
            },
        }),
    };
    let belongs_to = text(
        "The name of the class or area to which it belongs, as it stands at the end of your instructions. An empty text if it is for \
         the whole school or belongs to none. Give it also when you change something.",
    );
    let class_of_plan =
        text("The name of the class, as it stands at the end of your instructions.");
    let mut date = json!({
        "kind": kind_of_date,
        "title": text("What it is, in a few German words, for example \"Schulaufgabe Globus\". At most 100 characters."),
        "first": text("The day, like 2027-01-18, or the first one of several."),
        "last": text("Only for several days: the last one."),
        "begins": text("When it begins on the first day, like 08:00, if it is known."),
        "ends": text("When it ends on the last day, if it is known."),
        "note": text("Only what else is known about it, for example the topics of an exam. At most 500 characters."),
        "changes": {
            "type": "integer",
            "description": "The number of the date that this one replaces. Give all values, also those that stay the same.",
        },
    });
    let mut todo = json!({
        "text": text("What has to be done, in a few German words, for example \"Arbeitsblätter kopieren\". At most 200 characters."),
        "day": text("Until when, like 2027-01-18. Leave it out if there is no day."),
        "changes": {
            "type": "integer",
            "description": "The number of the one that this one replaces. Give all values, also those that stay the same.",
        },
    });
    if !is_area {
        todo["with_lesson"] = json!({
            "type": "boolean",
            "description": "true: it is for the lesson of this class on `day` and moves with it. If left out, one that you change keeps its lesson as long as its day stays.",
        });
    }
    let mut required_for_date = vec!["kind", "title", "first"];
    let mut required_for_todo = vec!["text"];
    if is_general {
        date["class"] = belongs_to.clone();
        required_for_date.push("class");
        todo["class"] = belongs_to;
        required_for_todo.push("class");
    }
    let mut calendar = json!({
        "first": text("First day, like 2027-01-18. Today if left out."),
        "last": text("Last day. A year after the first one if left out."),
    });
    let mut plan_to_read = json!({ "school_year": school_year });
    let mut required_for_plan = vec!["sequences", "teacher_words"];
    if is_general {
        calendar["class"] = text(
            "Only what belongs to this class or area, by its name, for a class with its lessons. Everything if left out.",
        );
        plan_to_read["class"] = class_of_plan.clone();
        required_for_plan.push("class");
    }
    let numbers = json!({ "type": "array", "items": { "type": "integer" }, "description": "Their numbers, 1 to 30." });
    let needed_for_note: &[&str] = &["about", "teacher_words"];
    let mut tools = vec![
        tool(
            "list_files",
            "Lists the folders of this class and all files in them, and the files in your working folder. Knows only their names: \
             search_files searches in their texts.",
            json!({ "search": text("Only files whose path contains all these words. The name of the folder of the class does not count.") }),
            &[],
        ),
        tool(
            "search_files",
            "Searches in the texts of all documents in the folders of this class (docx, pptx, pdf, odt, xlsx and plain texts) and shows \
             the best files with short passages. Finds material whose name says nothing. Says what was not searched.",
            json!({ "words": text("Few German words that would stand in the material. Endings do not matter, and a word is also found within a longer one.") }),
            &["words"],
        ),
        tool(
            "search_chats",
            match is_area {
                true => {
                    "Searches in what the teacher and you said in the other chats of this area and shows the best chats with short passages."
                }
                false => {
                    "Searches in what the teacher and you said in the other chats of this class and shows the best chats with short passages, \
                     the lessons that they prepared and how those went."
                }
            },
            json!({ "words": text("Few German words that would have been said there. Endings do not matter, and a word is also found within a longer one.") }),
            &["words"],
        ),
        tool(
            "read_chat",
            "Shows what was said in another chat that search_chats has found, and which files you saved there.",
            json!({
                "chat": number("Its number."),
                "first": number("The first message that you want to read, 1 if left out."),
            }),
            &["chat"],
        ),
        tool(
            "open_files",
            "Copies files of the teacher into your working folder, under the same path, and returns their \
             text. Always gives you the current version. An unsaved version of yours moves to \"vorher/\". Also returns the \
             text of files that the teacher has added to the chat.",
            json!({ "paths": texts("Paths as list_files shows them, or those of added files, at most 20.") }),
            &["paths"],
        ),
        tool(
            "run_python",
            "Runs Python in your working folder and returns what it prints. Every file it writes, changes or deletes \
             there stays that way. Every call starts a new Python. At most 2 minutes, no internet.",
            json!({ "code": text("The program. Print what you want to see.") }),
            &["code"],
        ),
        tool(
            "look_at_pages",
            "Shows you pages of a document in your working folder as pictures (docx, pptx, ppsx, odt, doc, ppt, pdf), \
             or a picture (png, jpg, webp). At most 20 pages in one call.",
            json!({
                "file": text("Path in your working folder."),
                "first": number("First page, 1 if left out."),
                "last": number("Last page, the last possible one if left out."),
            }),
            &["file"],
        ),
        tool(
            "save",
            "Saves files from your working folder into the teacher's folders under the same path, all of them or none. \
             The path has to begin with a folder of the class; with moves a file gets another path. The teacher can undo it with one click. Look at the pages of documents first.",
            json!({
                "description": text("What the teacher reads in the history: one short German sentence."),
                "files": texts("Paths of new and changed files in your working folder."),
                "moves": {
                    "type": "array",
                    "description": "Files that get another name or folder. Open files of the teacher first.",
                    "items": {
                        "type": "object",
                        "properties": { "from": { "type": "string" }, "to": { "type": "string" } },
                        "required": ["from", "to"],
                        "additionalProperties": false,
                    },
                },
            }),
            &["description"],
        ),
        tool(
            "make_pdfs",
            "Makes PDFs of documents in the teacher's folders (docx, pptx, ppsx, odt, doc, ppt), as they are saved there, and \
             puts each beside its document with the same name. All of them or none. Only when the teacher wants PDFs. They can \
             undo it with one click.",
            json!({ "documents": texts("Paths of the documents, at most 20.") }),
            &["documents"],
        ),
        tool(
            "use_template",
            "Copies a template of the teacher into your working folder and says how it is built, before you make a new document \
             in its look.",
            json!({ "name": text("Its name, as it stands at the end of your instructions.") }),
            &["name"],
        ),
        tool(
            "search_curriculum",
            "Searches in the curriculum of this class and says on which pages or parts the words are. Without words it shows the \
             table of contents.",
            json!({
                "words": text("Few German words of the topic, as a curriculum would name it. Endings do not matter."),
                "level": level,
            }),
            &[],
        ),
        tool(
            "read_curriculum",
            "Gives you the text of pages or parts of the curriculum of this class, at most 10 in one call. Pages without text come as \
             pictures, at most 5.",
            json!({
                "first": number("First page or part, as search_curriculum counts them."),
                "last": number("Last page or part, the first one if left out."),
                "as_pictures": {
                    "type": "boolean",
                    "description": "Shows you the pages. Only when the text of a table or a figure cannot be understood.",
                },
                "level": level,
            }),
            &["first"],
        ),
        tool(
            "find_pictures",
            "Searches Wikimedia Commons for pictures with a free licence and shows you up to 6 of them.",
            json!({ "words": text("Few words, English ones find the most.") }),
            &["words"],
        ),
        tool(
            "fetch_picture",
            "Copies a picture from Wikimedia Commons into your working folder and returns the source line for the \
             document.",
            json!({
                "title": text("The title as find_pictures shows it, beginning with \"File:\"."),
                "file": text("The path for it in your working folder. The ending is set for you."),
            }),
            &["title", "file"],
        ),
        tool(
            "remember",
            "Keeps your notes up to date, which every later chat gets. With a text it stores one note, in place of those in \
             `replaces`. Without a text it only deletes those. The teacher sees each change.",
            note.clone(),
            needed_for_note,
        ),
        tool(
            "suggest_notes",
            "Shows the teacher everything that you would like to remember after a talk to get to know them or a class. It \
             stores nothing. A new suggestion replaces the last one, so give all notes each time.",
            json!({
                "notes": {
                    "type": "array",
                    "description": "As for remember. Name the number of a note that is out of date only once.",
                    "items": {
                        "type": "object",
                        "properties": note,
                        "required": needed_for_note,
                        "additionalProperties": false,
                    },
                },
            }),
            &["notes"],
        ),
        tool(
            "store_notes",
            "Stores your last suggestion in this chat, all of it or nothing. Only after the teacher has seen it and agreed.",
            json!({ "teacher_words": text("The words with which the teacher agreed, copied exactly from a message after the suggestion.") }),
            &["teacher_words"],
        ),
        tool(
            "read_calendar",
            match is_area {
                true => {
                    "Shows all dates of this area with their numbers and notes, what the teacher has to do for it, and the holidays and days off of the teacher's state."
                }
                false if is_general => {
                    "Shows all dates of all classes and areas and those that belong to none, with their numbers and notes, what the teacher has to do, and the holidays and days off of the teacher's state. For one class also its lessons with those that are cancelled and how many are left before each exam."
                }
                false => {
                    "Shows all dates of this class with their numbers and notes, what the teacher has to do for it, its lessons with those that are cancelled and how many are left before each exam, what the teacher said about how past lessons went, and the holidays and days off of the teacher's state."
                }
            },
            calendar,
            &[],
        ),
        tool(
            "enter_dates",
            match is_area {
                true => {
                    "Enters dates of this area in the teacher's calendar, for example a meeting or the end of a time limit, or \
                         changes some. All of it or nothing. The teacher sees it and can undo the whole call with one click."
                }
                false => {
                    "Enters dates in the teacher's calendar, for example an exam or a trip, or changes some. All of it or nothing: \
                          enter all dates of a list in one call. The teacher sees it and can undo the whole call with one click."
                }
            },
            json!({
                "dates": {
                    "type": "array",
                    "description": "1 to 200. What is in the calendar like this already is left out by the app.",
                    "items": {
                        "type": "object",
                        "properties": date,
                        "required": required_for_date,
                        "additionalProperties": false,
                    },
                },
                "teacher_words": text("The words of the teacher in this chat that show it, or with which they asked you to enter the dates of a file, copied exactly from their message."),
            }),
            &["dates", "teacher_words"],
        ),
        tool(
            "delete_dates",
            "Deletes dates from the teacher's calendar, all of them or none. They can undo the whole call with one click.",
            json!({
                "dates": { "type": "array", "items": { "type": "integer" }, "description": "Their numbers, 1 to 200." },
                "teacher_words": text("The words of the teacher in this chat that show it, copied exactly from their message."),
            }),
            &["dates", "teacher_words"],
        ),
        tool(
            "enter_todos",
            "Enters what the teacher has to do in their list \"Zu erledigen\", or changes something there. All of it or nothing. They see \
             it and can undo the whole call with one click.",
            json!({
                "todos": {
                    "type": "array",
                    "description": "1 to 30, in the order in which they have to be done.",
                    "items": {
                        "type": "object",
                        "properties": todo,
                        "required": required_for_todo,
                        "additionalProperties": false,
                    },
                },
                "teacher_words": text("The words of the teacher in this chat from which it comes, copied exactly from their message."),
            }),
            &["todos", "teacher_words"],
        ),
        tool(
            "tick_todos",
            "Ticks off what is done in the list \"Zu erledigen\", or opens it again. Only when the teacher says that it is done, or when \
             you have done exactly this work yourself. They can undo it with one click.",
            json!({
                "todos": numbers,
                "is_done": { "type": "boolean", "description": "false opens them again. true if left out." },
                "teacher_words": text("The words with which the teacher said that it is done, or gave you this work, copied exactly from their message."),
            }),
            &["todos", "teacher_words"],
        ),
        tool(
            "delete_todos",
            "Deletes something from the list \"Zu erledigen\" that does not have to be done any more. What is done is ticked and not \
             deleted. They can undo it with one click.",
            json!({
                "todos": numbers,
                "teacher_words": text("The words of the teacher in this chat that show it, copied exactly from their message."),
            }),
            &["todos", "teacher_words"],
        ),
        tool(
            "read_year_plan",
            "Shows the plan of a class for a school year (\"Mein Schuljahr\"): its number, its teaching sequences with what is over, how many \
             lessons still come, in each month and in all, and whether everything fits. The app has counted. Works without a plan too.",
            plan_to_read,
            if is_general { &["class"] } else { &[] },
        ),
        tool(
            "change_year_plan",
            "Stores the plan of a class for a school year, as a new one or in place of the present one. The app adds up the lessons \
             and says how many stay free. The teacher sees what is different and can undo it with one click. Look at the present \
             plan with read_year_plan before.",
            {
                let mut properties = json!({
                    "school_year": school_year,
                    "plan": {
                        "type": "integer",
                        "description": "The number of the present plan, as read_year_plan shows it now. Leave it out only if there is no plan yet.",
                    },
                    "sequences": {
                        "type": "array",
                        "description": "All teaching sequences in their order, also those that stay as they are, without those that the \
                                        present plan calls finished: they always stay. What you leave out is taken out of the plan. \
                                        At most 40 together with the finished ones.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": text("A short German title, at most 100 characters. Keep that of a sequence that stays."),
                                "lessons": number("How many lessons it needs in all, with those that the class has already had for it."),
                                "section": text("Where it is in the curriculum, for example \"2.3 Mechanik, Seite 24\". Only what you have read there. If left out, a sequence that keeps its title keeps it; an empty text takes it away."),
                                "note": text("One short German sentence, only if it helps, for example the chapter of the book. At most 300 characters. If left out, it stays as `section` does."),
                                "is_over": {
                                    "type": "boolean",
                                    "description": "The teacher has said that the class has already done it. Only at the beginning of the \
                                                    list. The next lesson then begins the sequence after it.",
                                },
                            },
                            "required": ["title", "lessons"],
                            "additionalProperties": false,
                        },
                    },
                    "lessons_per_week": {
                        "type": "number",
                        "description": "Only when the teacher has said it: for the time that the timetable does not know. 2.5 for two \
                                        and three in turn.",
                    },
                    "although_too_many": {
                        "type": "boolean",
                        "description": "true: the teacher wants it like this although it needs more lessons than come. Without it such a \
                                        plan is refused.",
                    },
                    "teacher_words": text("The words with which the teacher asked for this plan or this change, copied exactly from their message."),
                });
                if is_general {
                    properties["class"] = class_of_plan;
                }
                properties
            },
            &required_for_plan,
        ),
        tool(
            "find_copies",
            "Compares the content of all files of this class and shows which are exactly the same.",
            json!({}),
            &[],
        ),
        tool(
            "offer_tidying",
            "Ask here before you offer the teacher on your own to tidy their folders. Says whether you may: only once in \
             each class.",
            json!({}),
            &[],
        ),
        tool(
            "plan_tidying",
            "Makes a plan for a better order in the teacher's folders and shows it to them. It changes nothing. A new plan \
             replaces the last one. The files do not have to be opened.",
            json!({
                "folders": {
                    "type": "array",
                    "description": "Folders and what goes into them. They do not have to exist yet. Leave out what stays as it is.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "folder": text("Path, beginning with a folder of the class."),
                            "items": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "path": text("A file or a whole folder as it is now. What you name on its own does not \
                                                      go with its folder."),
                                        "name": text("Only for a new name, with the ending of the file."),
                                    },
                                    "required": ["path"],
                                    "additionalProperties": false,
                                },
                            },
                        },
                        "required": ["folder", "items"],
                        "additionalProperties": false,
                    },
                },
                "remove_copies": texts("Files to be removed because exactly the same content stays elsewhere, see find_copies."),
                "unsure": texts("What the teacher should decide or check: one short German sentence each, with the names of the \
                                 files. Also files that are only similar."),
            }),
            &[],
        ),
        tool(
            "tidy_up",
            "Carries out your last plan in this chat, completely or not at all. Only after the teacher has seen it and \
             agreed. They can undo it with one click.",
            json!({ "teacher_words": text("The words with which the teacher agreed, copied exactly from a message after the plan.") }),
            &["teacher_words"],
        ),
        tool(
            "suggest_feedback",
            "Prepares a message to Felix, who makes this app, about something in the app that does not work as it should or \
             is missing. The teacher sees `text` below your answer and sends it with one click, or not. Only once in a chat, \
             and as the last thing before your final answer.",
            json!({
                "about": {
                    "type": "string",
                    "enum": ["bug", "suggestion"],
                    "description": "Whether something does not work, or is missing.",
                },
                "text": text("What the problem is, in one or two short German sentences that the teacher understands, at most 400 characters."),
                "details": text("For Felix, in simple German, at most 3000 characters: what kind of task it was, what you tried, what happened instead, and what you think is the cause."),
            }),
            &["about", "text", "details"],
        ),
    ];
    tools.retain(|tool| !is_area || !NEED_TEACHING.contains(&tool.name.as_str()));
    tools
}

/// The arguments, or what is wrong with them.
fn read<T: DeserializeOwned>(call: &ToolCall) -> Result<T, String> {
    serde_json::from_str(&call.arguments)
        .map_err(|error| format!("The arguments are wrong: {error}. Nothing was done."))
}

/// A class or an area by its name, for the model.
pub fn named(kind: ClassKind, name: &str) -> String {
    match kind {
        ClassKind::Class => format!("the class {name:?}"),
        ClassKind::Area => format!("the area {name:?}"),
    }
}

/// With what something is shared, for the model. It only ever learns the names.
fn classes_of(shared: &[&SharedWith]) -> String {
    let names = shared.iter().map(|with| named(with.kind, &with.name));
    names.collect::<Vec<_>>().join(", ")
}

/// Stands behind the name of a folder. Nothing if only this class uses it.
pub fn describe_sharing(folder: &LinkedFolder) -> String {
    let mut by_part: BTreeMap<Option<&str>, Vec<&SharedWith>> = BTreeMap::new();
    for with in &folder.shared {
        by_part.entry(with.part.as_deref()).or_default().push(with);
    }
    let described = by_part.into_iter().map(|(part, shared)| match part {
        None => format!("shared with {}", classes_of(&shared)),
        Some(part) => format!(
            "`{}/{part}/` in it is shared with {}",
            folder.name,
            classes_of(&shared)
        ),
    });
    match described.collect::<Vec<_>>().join("; ") {
        sharing if sharing.is_empty() => sharing,
        sharing => format!(" ({sharing})"),
    }
}

/// Which of these files other classes use too, one line for each group of classes. Nothing if there is none.
pub fn describe_shared_files<'a>(class: &Class, paths: impl Iterator<Item = &'a str>) -> String {
    let mut by_classes: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for path in paths {
        let shared = class.shared_with(path);
        if !shared.is_empty() {
            by_classes
                .entry(classes_of(&shared))
                .or_default()
                .push(path);
        }
    }
    let lines = by_classes.into_iter().map(|(classes, paths)| {
        format!(
            "Shared with {classes}, so a change counts there too: {}.\n",
            some_of(&paths)
        )
    });
    lines.collect()
}

/// What the model can solve itself, as it reads it. Everything else the teacher has to know.
pub fn explain(problem: Problem) -> Result<String, Pause> {
    let list = |files: Vec<String>| files.join(", ");
    Ok(match problem {
        Problem::Changed(files) => format!(
            "{} was changed in the meantime, by the teacher or in another chat. Nothing was saved. Open it again and put \
             your changes into the new version.",
            list(files)
        ),
        Problem::NameTaken(files) => format!(
            "{} already exists in the teacher's folders. Nothing was saved. Open it if you want to change it, or take \
             another name.",
            list(files)
        ),
        Problem::Missing(files) => format!("{} is not in the teacher's folders.", list(files)),
        Problem::NotAllowed(files) => format!(
            "{} is not allowed. Paths begin with the name of a folder of this class, as list_files shows them, with \"/\" \
             between the parts. Other folders cannot be reached. Names must \
             work on Windows, macOS and Linux, must not begin with a dot, and must differ from each other in more than capital \
             letters. A file cannot have the name of a folder.",
            list(files)
        ),
        Problem::TooLarge(files) => format!(
            "{} is too large: over 256 MB a file cannot be opened, removed as a copy or moved to another folder of the class.",
            list(files)
        ),
        problem => return Err(Pause::Files(problem)),
    })
}

impl Agent {
    /// Does what the model asks for.
    pub(super) async fn use_tool(
        &self,
        chat: &Chat,
        call: &ToolCall,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        if stop.is_cancelled() {
            return Err(Pause::Stopped);
        }
        macro_rules! with {
            ($arguments:ident => $done:expr) => {
                match read(call) {
                    Ok($arguments) => $done.await,
                    Err(wrong) => Ok(Done::only(wrong)),
                }
            };
        }
        if chat.class.is_none() && NEED_CLASS.contains(&call.name.as_str()) {
            return Ok(Done::only(NO_CLASS));
        }
        // The chat can have used them before it got its area.
        if chat.is_area && NEED_TEACHING.contains(&call.name.as_str()) {
            return Ok(Done::only(ONLY_CLASSES));
        }
        match call.name.as_str() {
            "list_files" => with!(arguments => self.list_files(chat, arguments)),
            "search_files" => with!(arguments => self.search_files(chat, arguments, stop)),
            "search_chats" => with!(arguments => self.search_chats(chat, arguments)),
            "read_chat" => with!(arguments => self.read_chat(chat, arguments)),
            "open_files" => with!(arguments => self.open_files(chat, arguments, stop)),
            "run_python" => with!(arguments => self.run_python(chat, arguments, stop)),
            "look_at_pages" => with!(arguments => self.look_at_pages(chat, arguments, stop)),
            "save" => with!(arguments => self.save(chat, arguments, stop)),
            "make_pdfs" => with!(arguments => self.make_pdfs(chat, arguments, stop)),
            "use_template" => with!(arguments => self.use_template(chat, arguments, stop)),
            "search_curriculum" => {
                with!(arguments => self.search_curriculum(chat, call, arguments))
            }
            "read_curriculum" => {
                with!(arguments => self.read_curriculum(chat, call, arguments, stop))
            }
            "find_pictures" => with!(arguments => self.find_pictures(arguments, stop)),
            "fetch_picture" => with!(arguments => self.fetch_picture(chat, arguments, stop)),
            "find_copies" => self.find_copies(chat, stop).await,
            "offer_tidying" => self.offer_tidying(chat),
            "plan_tidying" => with!(arguments => self.plan_tidying(chat, arguments, stop)),
            "tidy_up" => with!(arguments => self.tidy_up(chat, arguments)),
            "remember" => with!(arguments => async { self.remember(chat, &arguments) }),
            "suggest_notes" => with!(arguments => async { self.suggest_notes(chat, &arguments) }),
            "store_notes" => with!(arguments => async { self.store_notes(chat, &arguments) }),
            "read_calendar" => with!(arguments => self.read_calendar(chat, arguments)),
            "enter_dates" => with!(arguments => self.enter_dates(chat, &call.id, arguments)),
            "delete_dates" => with!(arguments => self.delete_dates(chat, &call.id, arguments)),
            "enter_todos" => with!(arguments => self.enter_todos(chat, &call.id, arguments)),
            "tick_todos" => with!(arguments => self.tick_todos(chat, &call.id, arguments)),
            "delete_todos" => with!(arguments => self.delete_todos(chat, &call.id, arguments)),
            "read_year_plan" => with!(arguments => self.read_year_plan(chat, arguments)),
            "change_year_plan" => {
                with!(arguments => self.change_year_plan(chat, &call.id, arguments))
            }
            "suggest_feedback" => {
                with!(arguments => async { self.suggest_feedback(chat, arguments) })
            }
            name => Ok(Done::only(format!("There is no tool \"{name}\"."))),
        }
    }

    async fn list_files(&self, chat: &Chat, arguments: ListFiles) -> Result<Done, Pause> {
        let words = arguments.search.unwrap_or_default();
        let id = chat.class.ok_or(Problem::Unknown)?;
        let search = move |files: &mut Files| Ok((files.class(id)?, files.search(id, &words)?));
        let (class, found) = self.files.with(search).await?;
        if found.missing.len() == class.folders.len() {
            return Err(Problem::FolderUnreadable(found.missing).into());
        }
        let mut paths: Vec<String> = (found.files.iter()).map(|file| file.path()).collect();
        paths.sort();
        let mut text = format!(
            "These folders of the teacher belong to {}:\n",
            named(class.kind, &class.name)
        );
        for folder in &class.folders {
            let state = match found.missing.contains(&folder.name) {
                true => " (cannot be reached now, for example because its drive is not connected)",
                false => "",
            };
            let sharing = describe_sharing(folder);
            let _ = writeln!(text, "{}/{sharing}{state}", folder.name);
        }
        let _ = writeln!(text, "\n{} files:", paths.len());
        for path in paths.iter().take(MAX_LISTED) {
            let _ = writeln!(text, "{path}");
        }
        if paths.len() > MAX_LISTED {
            let _ = writeln!(
                text,
                "… and {} more. Search with words.",
                paths.len() - MAX_LISTED
            );
        }
        if found.truncated {
            text += "There are so many files that not all of them were searched.\n";
        }
        if found.unreadable {
            text += "Some folders or files cannot be read.\n";
        }
        let _ = write!(
            text,
            "\nYour working folder:\n{}",
            shorten::describe(&chat.work)
        );
        Ok(Done {
            item: Some(Item::Listed),
            ..Done::only(text)
        })
    }

    async fn open_files(
        &self,
        chat: &Chat,
        arguments: OpenFiles,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        if arguments.paths.len() > MAX_OPENED {
            return Ok(Done::only(format!(
                "Open at most {MAX_OPENED} files in one call."
            )));
        }
        // Before the files are read, so that chats that wait do not hold them in the memory.
        let _memory = self.memory(chat.id, PYTHON, stop).await?;
        let mut work = chat.work.clone();
        let mut text = String::new();
        let mut opened: Vec<File> = Vec::new();
        let mut added = Vec::new();
        let mut without_class = false;
        for path in arguments.paths.into_iter().collect::<BTreeSet<_>>() {
            if let Some(file) = chat.work.get(&path).filter(|file| file.added) {
                let bytes = self.content(chat, &file.content)?;
                added.push(path.clone());
                opened.push(File { name: path, bytes });
                continue;
            }
            if chat.class.is_none() {
                without_class = true;
                continue;
            }
            let file = match self.open(chat, &path).await {
                Ok(file) => file,
                Err(problem) => {
                    let _ = writeln!(text, "{}", explain(problem)?);
                    continue;
                }
            };
            let content = self.put(chat, &file.file.bytes)?;
            let size = file.file.bytes.len() as u64;
            let mut next = work.clone();
            let current = WorkFile::new(content.clone(), size, Some(content.clone()));
            let mut earlier = None;
            match next.get_mut(&file.path) {
                Some(known) if known.content == content => known.base = Some(content),
                _ => {
                    if let Some(own) = next.insert(file.path.clone(), current)
                        && !own.is_saved()
                    {
                        let path = format!("{EARLIER}/{}", file.path);
                        next.insert(path.clone(), WorkFile { base: None, ..own });
                        earlier = Some(path);
                    }
                }
            }
            if let Err(refusal) = check(&next) {
                let _ = writeln!(text, "{} was not opened: {refusal}", file.path);
                continue;
            }
            work = next;
            if let Some(earlier) = earlier {
                let _ = writeln!(
                    text,
                    "Your unsaved version of {} is now {earlier}.",
                    file.path
                );
            }
            // Two paths can lead to the same file: with a link, or where capital letters make no difference.
            if opened.iter().any(|known| known.name == file.path) {
                continue;
            }
            opened.push(File {
                name: file.path,
                bytes: file.file.bytes,
            });
        }
        if without_class {
            text += match opened.is_empty() {
                true => NO_CLASS,
                false => {
                    "The other files were not opened, because this chat belongs to no class.\n"
                }
            };
        }
        if opened.is_empty() {
            return Ok(Done::only(text));
        }
        let files = opened.iter().map(|file| file.name.clone());
        let files: Vec<String> = files.filter(|name| !added.contains(name)).collect();
        if let Some(id) = chat.class {
            let class = self.files.with(move |files| files.class(id)).await?;
            text += &describe_shared_files(&class, files.iter().map(String::as_str));
        }
        text += &self.texts(&opened, stop).await?;
        Ok(Done {
            item: Some(Item::Opened { files, added }),
            work: Some(work),
            ..Done::only(text)
        })
    }

    /// The texts of documents, each with its name. That a text cannot be read is part of the result. The caller has the
    /// memory for Python.
    async fn texts(&self, files: &[File], stop: &CancellationToken) -> Result<String, Pause> {
        #[derive(Deserialize)]
        struct Report {
            text: String,
            length: usize,
            problem: Option<String>,
        }
        let limit = (TEXTS / files.len()).max(SHORTEST_TEXT);
        let arguments = limit.to_string();
        let reports = self.read_with::<Report>("report", files, &arguments, stop);
        let reports = reports.await?;
        let Some(reports) = reports.filter(|reports| reports.len() == files.len()) else {
            let names: Vec<_> = files.iter().map(|file| file.name.as_str()).collect();
            return Ok(format!(
                "{} opened, but the text could not be read all at once. Open fewer files or look at the pages.",
                names.join(", ")
            ));
        };
        let mut text = String::new();
        for (file, report) in files.iter().zip(reports) {
            let _ = writeln!(text, "=== {} ===", file.name);
            match report.problem {
                Some(problem) => {
                    let _ = writeln!(text, "(opened, but {problem}. You can look at its pages.)");
                }
                None if report.length > limit => {
                    let _ = writeln!(
                        text,
                        "{}\n(The first {limit} of {} characters. Read the rest with run_python: \
                         `import read_text; print(read_text.text(path)[{limit}:])`.)",
                        report.text, report.length
                    );
                }
                None => {
                    let _ = writeln!(text, "{}", report.text);
                }
            }
        }
        Ok(text)
    }

    /// Calls a function of `workspace/office/read_text.py` with the paths of these files and more arguments. It prints a list with
    /// an entry for each file. When there is none, the log says why. The caller has the memory for Python.
    pub(super) async fn read_with<T: DeserializeOwned>(
        &self,
        function: &str,
        files: &[File],
        arguments: &str,
        stop: &CancellationToken,
    ) -> Result<Option<Vec<T>>, Pause> {
        let paths: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
        // Text in JSON is also a text in Python, so no name can become a part of the program.
        let paths = json!(json!(paths).to_string());
        let code = format!(
            "import json, read_text\nread_text.{function}(json.loads({paths}), {arguments})"
        );
        let limits = workspace::Limits::default();
        let ran = unless_stopped(stop, self.workspace.run(&code, files, limits)).await?;
        let read = finished(ran)?.and_then(|ran| {
            // Libraries can print warnings before it.
            let report = ran.output.lines().last().unwrap_or_default();
            serde_json::from_str(report).map_err(|error| error.to_string())
        });
        let read = read.inspect_err(|reason| eprintln!("texts could not be read: {reason}"));
        Ok(read.ok())
    }

    async fn run_python(
        &self,
        chat: &Chat,
        arguments: RunPython,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let _memory = self.memory(chat.id, PYTHON, stop).await?;
        let mut files = Vec::new();
        for (path, file) in &chat.work {
            files.push(File {
                name: path.clone(),
                bytes: self.content(chat, &file.content)?,
            });
        }
        let limits = self.limits.python;
        let ran = unless_stopped(stop, self.workspace.run(&arguments.code, &files, limits)).await?;
        let unchanged = "Your working folder is as it was before.";
        let ran = match ran {
            Ok(Outcome::Finished(ran)) => ran,
            Ok(Outcome::TimeOver) => {
                return Ok(Done::failed(
                    "zu lange gedauert",
                    format!(
                        "Stopped after {} seconds. {unchanged}",
                        self.limits.python.time.as_secs()
                    ),
                ));
            }
            Ok(Outcome::OutputTooLarge) => {
                return Ok(Done::failed(
                    "zu große Dateien",
                    format!("The files became too large. {unchanged}"),
                ));
            }
            Err(error @ WorkspaceError::Start { .. }) => {
                eprintln!("{error}");
                return Err(Problem::Failed.into());
            }
            Err(error) => {
                let error = cut(&error.to_string(), ERROR);
                return Ok(Done::failed(
                    "abgestürzt",
                    format!("Python crashed: {error}\n{unchanged}"),
                ));
            }
        };
        let mut work = Work::new();
        let mut changes = String::new();
        let mut untouched = BTreeSet::new();
        for file in ran.files {
            let known = chat.work.get(&file.name);
            if let Some(known) = known.filter(|known| known.added) {
                if version_of(&file.bytes) == known.content {
                    untouched.insert(file.name);
                }
                continue;
            }
            let content = self.put(chat, &file.bytes)?;
            let entry = match known {
                Some(known) if known.content == content => known.clone(),
                known => {
                    let word = if known.is_some() { "changed" } else { "new" };
                    let _ = writeln!(changes, "{word}: {}", file.name);
                    let base = known.and_then(|known| known.base.clone());
                    WorkFile::new(content, file.bytes.len() as u64, base)
                }
            };
            work.insert(file.name, entry);
        }
        // What the teacher has added stays, whatever the program did.
        for (path, file) in chat.work.iter().filter(|(_, file)| file.added) {
            work.insert(path.clone(), file.clone());
            if !untouched.contains(path) {
                let _ = writeln!(
                    changes,
                    "still as the teacher added it: {path}. Files of the teacher in this folder cannot be changed or deleted. \
                     Write your version to another path."
                );
            }
        }
        if let Err(refusal) = check(&work) {
            return Ok(Done::only(format!(
                "Nothing was kept: {refusal} {unchanged}"
            )));
        }
        for path in chat.work.keys().filter(|path| !work.contains_key(*path)) {
            let _ = writeln!(changes, "deleted: {path}");
        }
        let mut text = cut(&ran.output, PRINTED);
        let mut verdict = Verdict::Worked;
        if let Some(error) = ran.error {
            verdict = Verdict::Failed(report::kind_of_error(&error).unwrap_or("Fehler").into());
            let _ = write!(text, "\nError:\n{}", cut(&error, ERROR));
        }
        if !changes.is_empty() {
            let _ = write!(text, "\nFiles in your working folder:\n{changes}");
        }
        if text.is_empty() {
            text = "It ran, printed nothing and changed no file.".into();
        }
        Ok(Done {
            item: Some(Item::Calculated),
            work: (work != chat.work).then_some(work),
            verdict,
            ..Done::only(text)
        })
    }

    async fn look_at_pages(
        &self,
        chat: &Chat,
        arguments: LookAtPages,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let path = arguments.file;
        let Some(file) = chat.work.get(&path) else {
            return Ok(Done::only(format!(
                "{path} is not in your working folder. Open or create it first."
            )));
        };
        let bytes = self.content(chat, &file.content)?;
        let item = Some(Item::LookedAt { file: path.clone() });
        if let Some(format) = PictureFormat::of(&bytes) {
            if file.size > MAX_SHOWN_PICTURE {
                let text =
                    format!("{path} is too large to be shown. Make a smaller copy with Pillow.");
                return Ok(Done::only(text));
            }
            return Ok(Done {
                pictures: vec![Picture::new(format, &bytes)],
                item,
                ..Done::only(path)
            });
        }
        let first = arguments.first.unwrap_or(1).max(1);
        let last = arguments.last.unwrap_or(usize::MAX).max(first);
        let document = File {
            name: path.clone(),
            bytes,
        };
        let seen = match self.look(chat, &document, first..=last, stop).await? {
            Ok(seen) => seen,
            Err(error) => {
                if let PagesError::App(reason) = &error {
                    eprintln!("{reason}");
                }
                return Ok(Done::only(format!("{path} cannot be shown: {error}.")));
            }
        };
        let mut work = chat.work.clone();
        if let Some(file) = work.get_mut(&path) {
            file.pages = Some(seen.total);
            file.looked_at
                .extend(seen.pictures.iter().map(|picture| picture.page));
        }
        let shown = first + seen.pictures.len() - 1;
        let mut text = format!("{path}: pages {first} to {shown} of {}.", seen.total);
        if shown < seen.total.min(last) {
            let _ = write!(
                text,
                " At most {PAGES_AT_ONCE} in one call: look at the others as well."
            );
        }
        for picture in seen.pictures.iter().filter(|picture| picture.incomplete) {
            let _ = write!(
                text,
                " Something on page {} could not be drawn.",
                picture.page
            );
        }
        let pictures = seen.pictures.iter();
        Ok(Done {
            text,
            pictures: pictures
                .map(|page| Picture::new(PictureFormat::Jpeg, &page.jpeg))
                .collect(),
            item,
            work: Some(work),
            verdict: Verdict::ByItem,
        })
    }

    /// Pictures of pages, as soon as the programs for them have enough memory.
    pub(super) async fn look(
        &self,
        chat: &Chat,
        document: &File,
        wanted: RangeInclusive<usize>,
        stop: &CancellationToken,
    ) -> Result<Result<Seen, PagesError>, Pause> {
        let _memory = self.memory(chat.id, PAGES, stop).await?;
        unless_stopped(stop, self.pages.look(document, wanted)).await
    }

    async fn find_pictures(
        &self,
        arguments: FindPictures,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let words = arguments.words;
        let found = match unless_stopped(stop, self.commons.find(&words)).await? {
            Ok(found) => found,
            Err(refusal) => return Ok(Done::only(format!("No pictures: {refusal}."))),
        };
        let mut text = match found.len() {
            0 => "Nothing with a usable licence was found. Try other words.".into(),
            count => format!("{count} pictures, shown in this order:\n"),
        };
        for (number, one) in found.iter().enumerate() {
            let _ = writeln!(text, "\n{}. {}", number + 1, one.text);
        }
        Ok(Done {
            text,
            pictures: found.into_iter().map(|one| one.preview).collect(),
            item: Some(Item::SearchedPictures { words }),
            work: None,
            verdict: Verdict::ByItem,
        })
    }

    async fn fetch_picture(
        &self,
        chat: &Chat,
        arguments: FetchPicture,
        stop: &CancellationToken,
    ) -> Result<Done, Pause> {
        let fetched = match unless_stopped(stop, self.commons.fetch(&arguments.title)).await? {
            Ok(fetched) => fetched,
            Err(refusal) => return Ok(Done::only(format!("Nothing was fetched: {refusal}."))),
        };
        let ending = fetched.format.ending();
        let (folder, name) = arguments
            .file
            .rsplit_once('/')
            .map_or(("", &*arguments.file), |(folder, name)| (folder, name));
        let name = match name.rsplit_once('.') {
            Some((name, ending)) if PICTURES.contains(&ending.to_lowercase().as_str()) => name,
            // "1.8 Globus" has no ending.
            _ => name,
        };
        let path = match folder {
            "" => format!("{name}.{ending}"),
            folder => format!("{folder}/{name}.{ending}"),
        };
        if name.is_empty() || !is_plain_path(&path) {
            return Ok(Done::only(explain(Problem::NotAllowed(vec![
                arguments.file,
            ]))?));
        }
        if chat.work.contains_key(&path) {
            return Ok(Done::only(format!(
                "{path} already exists in your working folder."
            )));
        }
        let content = self.put(chat, &fetched.bytes)?;
        let mut work = chat.work.clone();
        work.insert(
            path.clone(),
            WorkFile::new(content, fetched.bytes.len() as u64, None),
        );
        if let Err(refusal) = check(&work) {
            return Ok(Done::only(format!("Nothing was fetched: {refusal}")));
        }
        Ok(Done {
            item: Some(Item::FetchedPicture {
                title: arguments.title,
            }),
            work: Some(work),
            ..Done::only(format!(
                "Saved as {path} in your working folder. Source line for the document:\n{}",
                fetched.source
            ))
        })
    }
}

/// Whether the workspace can hold these files. Otherwise no program would start any more.
pub fn check(work: &Work) -> Result<(), &'static str> {
    let bytes: u64 = work.values().map(|file| file.size).sum();
    if bytes > MAX_WORK_BYTES || work.len() > MAX_WORK_FILES {
        return Err(FULL);
    }
    let is_folder = |path: &String| {
        let mut parts = path.match_indices('/');
        parts.any(|(position, _)| work.contains_key(&path[..position]))
    };
    match work.keys().any(is_folder) {
        true => Err(
            "a file in your working folder has the name of a folder it needs. Rename that file.",
        ),
        false => Ok(()),
    }
}

/// The beginning and the end of a long text.
pub fn cut(text: &str, (beginning, end): (usize, usize)) -> String {
    let text = text.trim_end();
    let length = text.chars().count();
    if length <= beginning + end {
        return text.into();
    }
    let position = |number| {
        text.char_indices()
            .nth(number)
            .map_or(text.len(), |(position, _)| position)
    };
    let missing = length - beginning - end;
    format!(
        "{}\n[… {missing} characters left out …]\n{}",
        &text[..position(beginning)],
        &text[position(length - end)..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_shared_with_whom() {
        let with = |name: &str, part: Option<&str>| SharedWith {
            class: 1,
            name: name.into(),
            kind: match name {
                "Oberstufe" => ClassKind::Area,
                _ => ClassKind::Class,
            },
            part: part.map(Into::into),
        };
        let described = |shared: Vec<SharedWith>| {
            describe_sharing(&LinkedFolder {
                name: "Mathe".into(),
                path: "/Mathe".into(),
                shared,
            })
        };
        assert_eq!(described(vec![]), "");
        let several = vec![
            with("8a", None),
            with("9a", Some("Alt/9")),
            with("Oberstufe", None),
        ];
        assert_eq!(
            described(several),
            r#" (shared with the class "8a", the area "Oberstufe"; `Mathe/Alt/9/` in it is shared with the class "9a")"#
        );
    }

    #[test]
    fn keeps_the_beginning_and_the_end_of_a_long_text() {
        assert_eq!(cut("äöü\n", (1, 2)), "äöü");
        assert_eq!(cut("äöüß", (1, 2)), "ä\n[… 1 characters left out …]\nüß");
    }
}
