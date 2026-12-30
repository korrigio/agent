//! What the agent knows from one chat to the next: short lines about the teacher, a subject, a class and its series of
//! lessons. The agent keeps them up to date with a tool, and the teacher sees and changes all of them.
//!
//! Lines go into the instructions of every chat, so they are few and short, and a chat only gets those above it. What the
//! teacher wrote or deleted is stronger than what the agent wants to store.

use std::collections::BTreeSet;
use std::fmt::Write;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::proposal::{Proposal, Stage};
use super::search::searchable;
use super::store::{Chat, Store, short_name};
use super::tools::Done;
use super::{Agent, Item, Pause};
use crate::ai::Message;
use crate::calendar::{Day, Remark};
use crate::files::Problem;
use crate::one_line;

/// Characters of one line. The window knows it too, see `MAX_TEXT` in `src/Notes.tsx`.
const MAX_TEXT: usize = 200;
/// Lines in one place. The window knows it too, see `MAX_NOTES` in `src/Notes.tsx`.
const MAX_NOTES: usize = 15;
/// Series of lessons in one class.
const MAX_SERIES: usize = 5;

/// From format 3 to 4 of the chats. The place of a note follows from `class` and `name`: neither is the teacher, only a name
/// is a subject, only a class is this class, and both are a series of lessons in it.
pub const TABLES: &str = "
-- What the teacher deleted or changed stays as `deleted`, so that the agent does not store it again.
CREATE TABLE notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, class INTEGER, name TEXT, text TEXT NOT NULL,
    by_teacher INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, day TEXT NOT NULL, position INTEGER
);
CREATE TABLE subjects (class INTEGER PRIMARY KEY, name TEXT NOT NULL);
";

/// What a note is about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Place {
    Teacher,
    Subject { name: String },
    Class { class: u32 },
    Series { class: u32, name: String },
}

impl Place {
    fn new(class: Option<u32>, name: Option<String>) -> Self {
        match (class, name) {
            (None, None) => Self::Teacher,
            (None, Some(name)) => Self::Subject { name },
            (Some(class), None) => Self::Class { class },
            (Some(class), Some(name)) => Self::Series { class, name },
        }
    }

    pub fn class(&self) -> Option<u32> {
        match self {
            Self::Teacher | Self::Subject { .. } => None,
            Self::Class { class } | Self::Series { class, .. } => Some(*class),
        }
    }

    fn name(&self) -> Option<&str> {
        match self {
            Self::Teacher | Self::Class { .. } => None,
            Self::Subject { name } | Self::Series { name, .. } => Some(name),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// Every change gives a new one, so an old number never means another text.
    pub id: u32,
    pub text: String,
    /// Then the agent does not change it.
    pub by_teacher: bool,
    #[serde(skip)]
    day: String,
}

/// A place with its notes.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub place: Place,
    pub notes: Vec<Note>,
}

/// The arguments of the tool.
#[derive(Deserialize)]
pub struct Remember {
    about: About,
    name: Option<String>,
    text: Option<String>,
    #[serde(default)]
    replaces: Vec<u32>,
    teacher_words: String,
    #[serde(default)]
    is_new: bool,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum About {
    Teacher,
    Subject,
    Class,
    Series,
}

impl Remember {
    fn is_about_subject(&self) -> bool {
        matches!(self.about, About::Subject)
    }
}

/// A line that the agent would like to store, as the teacher sees it. It has gone through every check that storing it has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedNote {
    pub place: Place,
    /// Nothing if the others only go.
    pub text: Option<String>,
    pub replaces: Vec<ReplacedNote>,
    /// What the agent said about a similar line that the teacher deleted. It is checked again when this one is stored.
    is_new: bool,
}

/// A line that goes when the teacher agrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct ReplacedNote {
    pub id: u32,
    pub text: String,
}

impl SuggestedNote {
    /// The same change again. Its words of the teacher were found when it was suggested.
    fn change(&self) -> Remember {
        Remember {
            about: match self.place {
                Place::Teacher => About::Teacher,
                Place::Subject { .. } => About::Subject,
                Place::Class { .. } => About::Class,
                Place::Series { .. } => About::Series,
            },
            name: self.place.name().map(str::to_owned),
            text: self.text.clone(),
            replaces: self.replaces.iter().map(|note| note.id).collect(),
            teacher_words: String::new(),
            is_new: self.is_new,
        }
    }
}

#[derive(Deserialize)]
pub struct SuggestNotes {
    notes: Vec<Remember>,
}

#[derive(Deserialize)]
pub struct StoreNotes {
    teacher_words: String,
}

/// What became of a change.
struct Changed {
    place: Place,
    /// Nothing if notes were only deleted.
    text: Option<String>,
    replaced: Vec<Note>,
    /// Something is different now. Otherwise everything was like this already.
    is_different: bool,
}

/// Why the agent could not store something. Nothing was changed then.
enum NotStored {
    /// The model reads this and can do it better, sometimes only with the notes as they are now.
    Refused {
        reason: String,
        notes: Vec<Section>,
    },
    Failed(Problem),
}

impl<T: Into<Problem>> From<T> for NotStored {
    fn from(cause: T) -> Self {
        Self::Failed(cause.into())
    }
}

fn refused(reason: impl Into<String>) -> NotStored {
    refused_with(reason, Vec::new())
}

fn refused_with(reason: impl Into<String>, notes: Vec<Section>) -> NotStored {
    let reason = reason.into();
    NotStored::Refused { reason, notes }
}

/// A refusal as the model reads it.
fn with_notes(reason: &str, notes: &[Section]) -> String {
    match notes.is_empty() {
        true => reason.into(),
        false => format!("{reason} These are the notes now:\n{}", describe(notes)),
    }
}

impl Store {
    /// What a chat of this class gets, and nothing of another class.
    pub fn notes(&self, class: Option<u32>) -> Result<Vec<Section>, Problem> {
        let subject = self.subject(class)?;
        self.sections(subject.as_slice(), class.as_slice())
    }

    /// Everything about the teacher, all subjects and these classes.
    pub fn all_notes(&self, classes: &[u32]) -> Result<Vec<Section>, Problem> {
        self.sections(&self.subjects()?, classes)
    }

    fn sections(&self, subjects: &[String], classes: &[u32]) -> Result<Vec<Section>, Problem> {
        let notes = rows(&self.database, false)?;
        let mut places = vec![Place::Teacher];
        places.extend((subjects.iter().cloned()).map(|name| Place::Subject { name }));
        for &class in classes {
            places.push(Place::Class { class });
            for (place, _) in &notes {
                let is_series = matches!(place, Place::Series { class: of, .. } if *of == class);
                if is_series && !places.contains(place) {
                    places.push(place.clone());
                }
            }
        }
        let section = |place: Place| {
            let own = notes.iter().filter(|(of, _)| *of == place);
            let notes = own.map(|(_, note)| note.clone()).collect();
            Section { place, notes }
        };
        Ok(places.into_iter().map(section).collect())
    }

    pub fn subject(&self, class: Option<u32>) -> Result<Option<String>, Problem> {
        let query = "SELECT name FROM subjects WHERE class = ?";
        let subject = (self.database).query_row(query, [class], |row| row.get(0));
        Ok(subject.optional()?)
    }

    fn subjects(&self) -> Result<Vec<String>, Problem> {
        let query = "SELECT name FROM subjects UNION
                     SELECT name FROM notes WHERE class IS NULL AND name IS NOT NULL AND NOT deleted
                     ORDER BY name";
        let mut query = self.database.prepare(query)?;
        let names = query.query_map([], |row| row.get(0))?;
        Ok(names.collect::<Result<_, _>>()?)
    }

    /// Today where the teacher is.
    pub fn today(&self) -> Result<Day, Problem> {
        Day::today(&self.database)
    }

    /// Does what the agent wants to remember or forget in a chat of this class, or nothing at all. Doing it twice is
    /// harmless.
    fn remember(&self, class: Option<u32>, change: &Remember) -> Result<Done, NotStored> {
        let update = self.database.unchecked_transaction()?;
        let changed = self.apply(class, change)?;
        update.commit()?;
        let Some(text) = changed.text else {
            let texts: Vec<_> = changed.replaced.into_iter().map(|note| note.text).collect();
            return Ok(Done {
                item: (!texts.is_empty()).then_some(Item::Forgotten { texts }),
                ..Done::only("These notes are gone.")
            });
        };
        let now = self.notes(class)?;
        let here = now.iter().filter(|section| section.place == changed.place);
        let result = format!("Stored. Now there is:\n{}", describe(here));
        Ok(Done {
            item: Some(Item::Remembered { text }),
            ..Done::only(result)
        })
    }

    /// Which of these changes the teacher can be asked about: all of them, without those that change nothing. They are made
    /// one after the other and taken back, so everything that would be refused later is refused now.
    fn try_out(
        &self,
        chat: &Chat,
        remarks: &[Remark],
        changes: &[Remember],
    ) -> Result<Vec<SuggestedNote>, NotStored> {
        let class = chat.class;
        let mut subjects = Vec::from_iter(self.subject(class)?);
        let query = "SELECT coalesce(max(id), 0) FROM notes";
        let newest: u32 = (self.database).query_row(query, [], |row| row.get(0))?;
        let mut suggested = Vec::new();
        let mut refusals = String::new();
        let mut needs_notes = false;

        let trial = self.database.unchecked_transaction()?;
        for change in changes {
            let tried = if !has_said(&chat.messages, remarks, &change.teacher_words) {
                Err(refused(NOT_SAID))
            } else if change.replaces.iter().any(|id| *id > newest) {
                // Only the trial can have made it, and later the number can belong to something else.
                Err(refused(GONE))
            } else {
                self.apply(class, change)
            };
            match tried {
                Ok(changed) if !changed.is_different => {}
                Ok(changed) => suggested.push(SuggestedNote {
                    place: changed.place,
                    text: changed.text,
                    replaces: (changed.replaced.into_iter())
                        .map(|Note { id, text, .. }| ReplacedNote { id, text })
                        .collect(),
                    is_new: change.is_new,
                }),
                Err(NotStored::Refused { reason, notes }) => {
                    let what = change.text.as_deref().unwrap_or("(only deletes)");
                    let _ = writeln!(refusals, "- \"{what}\": {reason}");
                    needs_notes |= !notes.is_empty();
                    for section in notes {
                        if let Place::Subject { name } = section.place
                            && !subjects.contains(&name)
                        {
                            subjects.push(name);
                        }
                    }
                }
                Err(failed) => return Err(failed),
            }
        }
        trial.rollback()?;

        if refusals.is_empty() {
            return Ok(suggested);
        }
        let notes = match needs_notes {
            true => self.sections(&subjects, class.as_slice())?,
            false => Vec::new(),
        };
        Err(refused_with(refusals, notes))
    }

    /// Makes all of these changes or none. Doing it twice is harmless.
    fn store_suggested(
        &self,
        class: Option<u32>,
        notes: &[SuggestedNote],
    ) -> Result<Vec<Section>, NotStored> {
        let update = self.database.unchecked_transaction()?;
        for note in notes {
            self.apply(class, &note.change())?;
        }
        update.commit()?;
        Ok(self.notes(class)?)
    }

    /// Makes a change, or nothing when it is refused. The caller has begun a transaction for it, with `unchecked_transaction`
    /// because this reads the store as well.
    fn apply(&self, class: Option<u32>, change: &Remember) -> Result<Changed, NotStored> {
        let known_subject = self.subject(class)?;
        let place = self.place(class, known_subject.as_deref(), change)?;
        let subject = match &place {
            Place::Subject { name } => Some(name.clone()),
            _ => known_subject.clone(),
        };
        let sections = self.sections(subject.as_slice(), class.as_slice())?;
        let is_replaced = |note: &&Note| change.replaces.contains(&note.id);
        let notes = sections.iter().flat_map(|section| &section.notes);
        let replaced: Vec<Note> = notes.filter(is_replaced).cloned().collect();
        if let Some(note) = replaced.iter().find(|note| note.by_teacher) {
            return Err(refused(format!(
                "The teacher wrote [{}] and only they can change it. If it is out of date, tell them.",
                note.id
            )));
        }
        let Some(text) = change.text.as_deref().map(one_line) else {
            if change.replaces.is_empty() {
                return Err(refused("Give a text or the numbers of notes to delete."));
            }
            remove(&self.database, &replaced)?;
            return Ok(Changed {
                place,
                text: None,
                is_different: !replaced.is_empty(),
                replaced,
            });
        };
        let length = text.chars().count();
        if words(&text).is_empty() || length > MAX_TEXT {
            return Err(refused(format!(
                "A note has 1 to {MAX_TEXT} characters, this one has {length}. Keep what helps the next time."
            )));
        }

        let here = sections.iter().filter(|section| section.place == place);
        let mut others = here.flat_map(|section| &section.notes);
        let is_same = |note: &Note| !is_replaced(&note) && words(&note.text) == words(&text);
        // Another chat was faster, or the app ended before the result was stored.
        let was_there = others.any(is_same);
        if !was_there {
            let wanted: BTreeSet<_> = change.replaces.iter().collect();
            if replaced.len() < wanted.len() {
                return Err(refused_with(GONE, sections));
            }
            self.check_deleted(subject.as_deref(), class, &text, change.is_new)?;
            check_room(&sections, &place, &change.replaces)?;
        }

        let position = replaced_position(&self.database, &place, &change.replaces)?;
        remove(&self.database, &replaced)?;
        if !was_there {
            insert(&self.database, &place, &text, false, position)?;
        }
        let mut is_different = !was_there || !replaced.is_empty();
        if let (Some(class), Place::Subject { name }, None) = (class, &place, &known_subject) {
            store_subject(&self.database, class, name)?;
            is_different = true;
        }
        Ok(Changed {
            place,
            text: Some(text),
            replaced,
            is_different,
        })
    }

    /// Where the agent wants to store something.
    fn place(
        &self,
        class: Option<u32>,
        subject: Option<&str>,
        change: &Remember,
    ) -> Result<Place, NotStored> {
        let name = short_name(change.name.as_deref().unwrap_or_default());
        let Some(class) = class else {
            return match change.about {
                About::Teacher => Ok(Place::Teacher),
                _ => Err(refused(NO_CLASS)),
            };
        };
        match (change.about, subject) {
            (About::Teacher, _) => Ok(Place::Teacher),
            (About::Class, _) => Ok(Place::Class { class }),
            (About::Subject, Some(known)) if name.is_empty() || same_name(known, &name) => {
                let name = known.to_owned();
                Ok(Place::Subject { name })
            }
            (About::Subject, Some(known)) => Err(refused(format!(
                "The subject of this class is \"{known}\". Only the teacher can change that."
            ))),
            _ if name.is_empty() => Err(refused(NO_NAME)),
            (About::Subject, None) => Ok(Place::Subject {
                name: known_as(self.subjects()?, name),
            }),
            (About::Series, _) => {
                let sections = self.notes(Some(class))?.into_iter();
                let known = sections.filter_map(|section| match section.place {
                    Place::Series { name, .. } => Some(name),
                    _ => None,
                });
                let name = known_as(known.collect(), name);
                Ok(Place::Series { class, name })
            }
        }
    }

    /// Refuses what the teacher deleted or changed in a place that this chat gets, and at first also what is only like it.
    fn check_deleted(
        &self,
        subject: Option<&str>,
        class: Option<u32>,
        text: &str,
        is_new: bool,
    ) -> Result<(), NotStored> {
        let is_near = |place: &Place| match place {
            Place::Teacher => true,
            Place::Subject { name } => subject.is_some_and(|subject| same_name(name, subject)),
            Place::Class { .. } | Place::Series { .. } => place.class() == class,
        };
        let deleted = rows(&self.database, true)?.into_iter();
        let near = deleted.filter(|(place, _)| is_near(place));
        let near: Vec<String> = near.map(|(_, note)| note.text).collect();
        if near.iter().any(|old| words(old) == words(text)) {
            return Err(refused(DELETED));
        }
        match near.iter().find(|old| !is_new && is_similar(old, text)) {
            None => Ok(()),
            Some(old) => Err(refused(format!(
                "The teacher deleted or changed this note: \"{old}\". If yours says the same in other words, leave it. If \
                 it says something else, call again with is_new."
            ))),
        }
    }

    /// Stores what the teacher wrote, in place of another note or as a new one. If the other one is gone meanwhile, the
    /// text is stored all the same.
    pub fn write_note(
        &mut self,
        place: &Place,
        replaces: Option<u32>,
        text: &str,
    ) -> Result<(), Problem> {
        let text: String = one_line(text).chars().take(MAX_TEXT).collect();
        if text.is_empty() {
            return Ok(());
        }
        let notes = rows(&self.database, false)?;
        let own = notes.iter().filter(|(of, _)| of == place);
        let (replaced, others): (Vec<_>, Vec<_>) =
            own.partition(|(_, note)| Some(note.id) == replaces);
        if replaced.iter().any(|(_, note)| note.text == text) {
            return Ok(());
        }
        let series = |(of, _): &(Place, Note)| match of {
            Place::Series { class, name } if Some(*class) == place.class() => Some(name.clone()),
            _ => None,
        };
        let is_new_series =
            matches!(place, Place::Series { .. }) && replaced.is_empty() && others.is_empty();
        let series_names = notes.iter().filter_map(series).collect::<BTreeSet<_>>();
        if others.len() >= MAX_NOTES || (is_new_series && series_names.len() >= MAX_SERIES) {
            return Err(Problem::NotesFull);
        }
        let update = self.database.transaction()?;
        let position = replaced_position(&update, place, replaces.as_slice())?;
        for (_, note) in replaced {
            update.execute(DELETE, [note.id])?;
        }
        insert(&update, place, &text, true, position)?;
        Ok(update.commit()?)
    }

    /// The teacher deletes a note. That it is gone already is no problem.
    pub fn delete_note(&self, id: u32) -> Result<(), Problem> {
        self.database.execute(DELETE, [id])?;
        Ok(())
    }

    /// The teacher says which subject a class has. Without a name it has none any more, and the notes about its old one stay.
    pub fn set_subject(&mut self, class: u32, name: &str) -> Result<(), Problem> {
        let name = short_name(name);
        if name.is_empty() {
            let query = "DELETE FROM subjects WHERE class = ?";
            self.database.execute(query, [class])?;
            return Ok(());
        }
        let name = known_as(self.subjects()?, name);
        store_subject(&self.database, class, &name)
    }
}

const DELETE: &str = "UPDATE notes SET deleted = 1 WHERE id = ?";
const NO_CLASS: &str =
    "This chat belongs to no class, so you can only remember something about the teacher.";
const NO_SUBJECT: &str = "Nothing was stored or shown. This chat belongs to an area, which has no subject. What is true for all of \
the teacher's work is about the teacher, everything else about this area (\"class\") or one of its projects (\"series\").";
const NO_NAME: &str = "The name is missing: which subject, or which series?";
const DELETED: &str = "The teacher deleted or changed exactly this note. It must not come back. If they want it back, \
they can write it themselves under \"Gedächtnis\".";
const GONE: &str = "Some of these numbers are gone: the teacher or another chat changed or deleted the notes. Do not store \
again what the teacher removed.";
const NO_SUGGESTION: &str = "Nothing was stored: there is no suggestion in this chat that waits. Make one with suggest_notes.";
const NOT_AGREED: &str = "Nothing was stored: `teacher_words` is in no message that the teacher wrote after your last \
suggestion. Ask them whether it is right like this, and wait for the answer.";
const NOTHING_NEW: &str = "There is nothing to suggest: your notes already say all of this.";
const SUGGESTED: &str = "The teacher sees the whole suggestion in the chat now. Do not repeat it. Ask whether you may \
remember it like this. Nothing is stored yet.";
const NOT_SAID: &str = "Nothing was stored: `teacher_words` is not in any message of the teacher in this chat, nor in what they \
said about a lesson. Copy their own words exactly. What only a file or a web page says is not remembered: ask the teacher whether it is right.";

/// All notes that the teacher deleted, or all others, in their order.
fn rows(database: &Connection, deleted: bool) -> Result<Vec<(Place, Note)>, Problem> {
    let query = "SELECT class, name, id, text, by_teacher, day FROM notes WHERE deleted = ?
                 ORDER BY coalesce(position, id), id";
    let mut query = database.prepare_cached(query)?;
    let notes = query.query_map([deleted], |row| {
        let note = Note {
            id: row.get(2)?,
            text: row.get(3)?,
            by_teacher: row.get(4)?,
            day: row.get(5)?,
        };
        Ok((Place::new(row.get(0)?, row.get(1)?), note))
    })?;
    Ok(notes.collect::<Result<_, _>>()?)
}

/// Whether one more note fits into a place when these are gone.
fn check_room(sections: &[Section], place: &Place, replaced: &[u32]) -> Result<(), NotStored> {
    let left = |section: &Section| {
        let notes = section.notes.iter();
        notes.filter(|note| !replaced.contains(&note.id)).count()
    };
    let here = || sections.iter().filter(|section| section.place == *place);
    if here().any(|section| left(section) >= MAX_NOTES) {
        let reason = format!(
            "There is only room for {MAX_NOTES} notes here. Put several together in one, or replace what no longer helps."
        );
        return Err(refused_with(reason, here().cloned().collect()));
    }
    let is_series = |place: &Place| matches!(place, Place::Series { .. });
    let other_series = sections.iter().filter(|section| {
        is_series(&section.place) && section.place != *place && left(section) > 0
    });
    if is_series(place) && other_series.count() >= MAX_SERIES {
        let reason = format!(
            "There is only room for {MAX_SERIES} series in this class. Replace the notes of one that is over by one note \
             about the class."
        );
        return Err(refused_with(reason, sections.to_vec()));
    }
    Ok(())
}

/// Where a note belongs that comes in place of these.
fn replaced_position(
    change: &Connection,
    place: &Place,
    replaced: &[u32],
) -> Result<Option<u32>, Problem> {
    let query = "SELECT coalesce(position, id) FROM notes
                 WHERE id = ? AND class IS ? AND name IS ? AND NOT deleted";
    let mut first = None;
    for id in replaced {
        let values = params![id, place.class(), place.name()];
        let position = change.query_row(query, values, |row| row.get(0));
        let position: Option<u32> = position.optional()?;
        first = first.into_iter().chain(position).min();
    }
    Ok(first)
}

fn insert(
    change: &Connection,
    place: &Place,
    text: &str,
    by_teacher: bool,
    position: Option<u32>,
) -> Result<(), Problem> {
    let query = "INSERT INTO notes (class, name, text, by_teacher, day, position)
                 VALUES (?, ?, ?, ?, date('now', 'localtime'), ?)";
    let values = params![place.class(), place.name(), text, by_teacher, position];
    change.execute(query, values)?;
    Ok(())
}

/// What the agent replaces itself is no longer needed.
fn remove(change: &Connection, notes: &[Note]) -> Result<(), Problem> {
    for note in notes {
        change.execute("DELETE FROM notes WHERE id = ?", [note.id])?;
    }
    Ok(())
}

fn store_subject(database: &Connection, class: u32, name: &str) -> Result<(), Problem> {
    let query = "INSERT INTO subjects (class, name) VALUES (?, ?)
                 ON CONFLICT (class) DO UPDATE SET name = excluded.name";
    database.execute(query, params![class, name])?;
    Ok(())
}

pub fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// The name as it is already used, if only capital letters are different.
fn known_as(known: Vec<String>, name: String) -> String {
    let mut known = known.into_iter();
    known.find(|one| same_name(one, &name)).unwrap_or(name)
}

/// The words of a text as they are compared.
pub fn words(text: &str) -> Vec<String> {
    let text = searchable(text);
    let words = text.split(|sign: char| !sign.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_owned).collect()
}

/// Half of the words of the shorter one are also in the other one.
fn is_similar(one: &str, other: &str) -> bool {
    let set = |text| words(text).into_iter().collect::<BTreeSet<_>>();
    let (one, other) = (set(one), set(other));
    let common = one.intersection(&other).count();
    common > 0 && common * 2 >= one.len().min(other.len())
}

/// Whether the teacher wrote these words in this order, in a message or about a past lesson.
pub fn has_said(messages: &[Message], remarks: &[Remark], passage: &str) -> bool {
    let in_message = |message: &Message| match message {
        Message::Teacher(said) => has_words(&said.text, passage),
        _ => false,
    };
    messages.iter().any(in_message) || remarks.iter().any(|it| has_words(&it.text, passage))
}

/// Whether a text contains these words in this order. No words are in no text.
pub fn has_words(text: &str, passage: &str) -> bool {
    let passage = words(passage);
    !passage.is_empty() && (words(text).windows(passage.len())).any(|part| part == passage)
}

/// The notes as the model reads them.
pub fn describe<'a>(sections: impl IntoIterator<Item = &'a Section>) -> String {
    let mut text = String::new();
    for Section { place, notes } in sections {
        let _ = match place {
            Place::Teacher => writeln!(text, "The teacher:"),
            Place::Subject { name } => writeln!(text, "The subject \"{name}\":"),
            Place::Class { .. } => writeln!(text, "This class:"),
            Place::Series { name, .. } => writeln!(text, "The series \"{name}\" of this class:"),
        };
        if notes.is_empty() {
            text += "(nothing yet)\n";
        }
        for note in notes {
            let by_teacher = match note.by_teacher {
                true => ", written by the teacher",
                false => "",
            };
            let _ = writeln!(
                text,
                "[{}] {} ({}{by_teacher})",
                note.id, note.text, note.day
            );
        }
    }
    text
}

impl Agent {
    /// The tool with which the agent keeps its memory up to date.
    pub(super) fn remember(&self, chat: &Chat, change: &Remember) -> Result<Done, Pause> {
        if chat.is_area && change.is_about_subject() {
            return Ok(Done::only(NO_SUBJECT));
        }
        let remarks = self.remarks_for(chat)?;
        if !has_said(&chat.messages, &remarks, &change.teacher_words) {
            return Ok(Done::only(NOT_SAID));
        }
        match self.store(|store| Ok(store.remember(chat.class, change)))? {
            Ok(done) => Ok(done),
            Err(NotStored::Refused { reason, notes }) => {
                Ok(Done::only(with_notes(&reason, &notes)))
            }
            Err(NotStored::Failed(problem)) => Err(problem.into()),
        }
    }

    /// Shows the teacher what the agent would like to remember. For every line there are words of the teacher.
    pub(super) fn suggest_notes(
        &self,
        chat: &Chat,
        arguments: &SuggestNotes,
    ) -> Result<Done, Pause> {
        if chat.is_area && arguments.notes.iter().any(Remember::is_about_subject) {
            return Ok(Done::only(NO_SUBJECT));
        }
        let remarks = self.remarks_for(chat)?;
        match self.store(|store| Ok(store.try_out(chat, &remarks, &arguments.notes)))? {
            Ok(notes) if notes.is_empty() => Ok(Done::only(NOTHING_NEW)),
            Ok(notes) => Ok(Done {
                item: Some(Item::SuggestedNotes { notes }),
                ..Done::only(SUGGESTED)
            }),
            Err(NotStored::Refused { reason, notes }) => Ok(Done::only(format!(
                "The teacher sees no new suggestion. Correct these, and call again with all notes:\n{}",
                with_notes(&reason, &notes)
            ))),
            Err(NotStored::Failed(problem)) => Err(problem.into()),
        }
    }

    /// Stores what the agent has suggested, once the teacher has agreed.
    pub(super) fn store_notes(&self, chat: &Chat, arguments: &StoreNotes) -> Result<Done, Pause> {
        let items = self.store(|store| store.items(chat.id))?;
        let last = Proposal::last(items, |item| match item {
            Item::SuggestedNotes { notes } => Some(Stage::Shown(notes)),
            Item::StoredNotes => Some(Stage::Done),
            _ => None,
        });
        let Some(last) = last.filter(|last| !last.is_done) else {
            return Ok(Done::only(NO_SUGGESTION));
        };
        if !last.is_agreed(&arguments.teacher_words) {
            return Ok(Done::only(NOT_AGREED));
        }
        match self.store(|store| Ok(store.store_suggested(chat.class, &last.what)))? {
            Ok(now) => Ok(Done {
                item: Some(Item::StoredNotes),
                ..Done::only(format!("Stored. Now there is:\n{}", describe(&now)))
            }),
            Err(NotStored::Refused { reason, notes }) => Ok(Done::only(format!(
                "Nothing was stored, because something has changed since your suggestion. Make a new one and ask the teacher \
                 again. {}",
                with_notes(&reason, &notes)
            ))),
            Err(NotStored::Failed(problem)) => Err(problem.into()),
        }
    }

    /// What the chats of a class know, or everything.
    pub async fn notes(&self, class: Option<u32>) -> Result<Vec<Section>, Problem> {
        let classes = self.enter().await?;
        let classes: Vec<u32> = classes.iter().map(|class| class.id).collect();
        match class {
            Some(class) if !classes.contains(&class) => Err(Problem::Unknown),
            Some(class) => self.store(|store| store.notes(Some(class))),
            None => self.store(|store| store.all_notes(&classes)),
        }
    }

    /// Stores a line of the teacher, in place of another one or as a new one.
    pub async fn write_note(
        &self,
        place: &Place,
        replaces: Option<u32>,
        text: &str,
    ) -> Result<(), Problem> {
        match place.class() {
            Some(class) => self.check_known(class).await?,
            None => drop(self.enter().await?),
        }
        self.store(|store| store.write_note(place, replaces, text))
    }

    pub async fn delete_note(&self, id: u32) -> Result<(), Problem> {
        self.enter().await?;
        self.store(|store| store.delete_note(id))
    }

    pub async fn set_subject(&self, class: u32, name: &str) -> Result<(), Problem> {
        self.check_teaching(class).await?;
        self.store(|store| store.set_subject(class, name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_notes_by_their_words() {
        assert_eq!(
            words("Buch: „Terra 8“, S. 1.8"),
            ["buch", "terra", "8", "s", "1", "8"]
        );
        // macOS often writes "ä" as "a" and two dots.
        assert_eq!(words("La\u{308}nge"), words("Länge"));
        assert!(is_similar(
            "Buch: Terra 8 (Klett)",
            "Schulbuch Terra 8 von Klett"
        ));
        assert!(!is_similar("---", "Buch: Terra 8"));
        assert!(!is_similar(
            "Buch: Terra 8",
            "Mag Rollenspiele und Stationen"
        ));
    }

    #[test]
    fn only_what_the_teacher_wrote_counts_as_said() {
        let messages = [
            Message::Teacher("Wir haben Terra 8,\nKapitel 1.7 ist fertig.".into()),
            Message::App("Datei geändert".into()),
        ];
        for said in ["terra 8, Kapitel 1.7", "fertig", "„Wir haben Terra 8“"] {
            assert!(has_said(&messages, &[], said), "{said}");
        }
        for not_said in [
            "",
            " … ",
            "Terra Kapitel",
            "Kapitel 1.8",
            "geändert",
            "fert",
        ] {
            assert!(!has_said(&messages, &[], not_said), "{not_said}");
        }
    }
}
