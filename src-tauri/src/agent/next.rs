//! A message that the teacher writes while the agent still works in the chat. It waits for the end of that work and then goes
//! out by itself, also when the teacher stopped the work so that it goes out at once. When the work ends in another way, it
//! waits until the window takes it back into the message field. Like every message that was not sent, it is only in the
//! memory.

use serde::Serialize;
use specta::Type;

use super::added::MAX_FILES;
use super::places::MAX_PLACES;
use super::{Agent, MarkedPlace, Progress, WaitingFile};
use crate::ai::Choice;
use crate::files::Problem;

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NextMessage {
    pub text: String,
    /// What the agent works with from this message on.
    pub choice: Choice,
    pub places: Vec<MarkedPlace>,
    pub files: Vec<WaitingFile>,
    /// The work ended without it. From then on it never goes out by itself, only from the message field.
    pub is_returned: bool,
    /// Why it could not go out when its time had come.
    pub problem: Option<Problem>,
}

impl NextMessage {
    /// Both as one message. The choice for the later one counts, because the teacher made it last. One that has returned
    /// takes the later one along into the field.
    pub(super) fn followed_by(mut self, later: Self) -> Self {
        self.text = format!("{}\n\n{}", self.text, later.text);
        self.choice = later.choice;
        self.places.extend(later.places);
        self.files.extend(later.files);
        self
    }

    pub(super) fn check_size(&self) -> Result<(), Problem> {
        match self.files.len() > MAX_FILES || self.places.len() > MAX_PLACES {
            true => Err(Problem::MessageFull),
            false => Ok(()),
        }
    }

    pub(super) fn file_ids(&self) -> Vec<u32> {
        self.files.iter().map(|file| file.id).collect()
    }
}

impl Agent {
    /// Stops the work for which a message waits, so that it goes out at once. If it has just gone out, nothing is stopped: that
    /// would be the work on this message. Says whether the work stops.
    pub fn send_next_now(&self, chat: u32) -> bool {
        let shared = self.shared();
        let waits = shared.next.get(&chat).is_some_and(|it| !it.is_returned);
        if waits {
            shared.stop(chat);
        }
        waits
    }

    /// Takes back the message that waits in this chat. Nothing if it has just gone out. Its files go on waiting.
    pub fn take_next(&self, chat: u32) -> Option<NextMessage> {
        let mut shared = self.shared();
        let next = shared.next.remove(&chat)?;
        shared.tell(chat, Progress::Next(None));
        Some(next)
    }
}
