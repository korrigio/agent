//! Shortens a long chat. The conversation stays word for word: what the teacher wrote, and what the agent answered. The
//! work in between goes: calls of tools, their results, pictures. In its place come notes that the model writes for
//! itself, and the state of the files, which the app takes from its own store. So neither the goal, nor a decision of
//! the teacher, nor the state of a file depends on a summary.

use super::store::{Chat, Work};
use crate::ai::{Message, Round, Usage};

/// What the model is asked for. Its answer is not part of the chat.
pub const NOTES_REQUEST: &str = "This chat has become long. The app will now remove all calls of tools, their \
results and all pictures from it. The messages of the teacher and your answers to them stay word for word, and the \
app lists the files of your working folder itself. Write notes for yourself with everything else you need to go on \
without a break: what you are doing right now and what the next steps are; decisions of the teacher and what \
exactly they refer to; facts, numbers and sources from files and web pages that you still need; what you found out \
about the teacher's files and style; mistakes you have already seen or corrected. Take over what still matters \
from earlier notes. Only write the notes.";

const TITLE: &str = "The chat was shortened: calls of tools and their results are gone.";
const NOTES: &str = "\n\nYour notes:\n";
const FILES: &str = "\n\nYour working folder now:\n";

/// Roughly how many characters make a token. Less than in English, so that the estimate is rather too high.
const CHARS_PER_TOKEN: usize = 3;
const TOKENS_PER_PICTURE: u64 = 1_500;

/// The agent's own answers stay up to this length, the newest first. Older ones are only left in the notes.
const MAX_ANSWERS: usize = 100_000;

/// What stands where pictures were.
const PICTURES_GONE: &str =
    "\n(The pictures were removed to keep the chat short. Look again if you need them.)";

/// Tokens of the next request: counted by the service up to the last round, estimated for what came after it.
pub fn tokens(messages: &[Message]) -> u64 {
    let counted = messages
        .iter()
        .enumerate()
        .rev()
        .find_map(|(position, message)| match message {
            Message::Model(Round {
                usage:
                    Usage {
                        input: Some(input),
                        output,
                    },
                ..
            }) => Some((position + 1, input + output.unwrap_or(0))),
            _ => None,
        });
    let (start, counted) = counted.unwrap_or((0, 0));
    counted + messages[start..].iter().map(estimate).sum::<u64>()
}

/// Tokens that shortening would remove.
pub fn removable(messages: &[Message]) -> u64 {
    messages
        .iter()
        .filter(|message| !is_conversation(message))
        .map(estimate)
        .sum()
}

fn estimate(message: &Message) -> u64 {
    let (chars, pictures) = match message {
        Message::Teacher(text) | Message::App(text) => (text.len(), 0),
        Message::Model(round) => (round.sent_chars(), 0),
        Message::ToolResult(result) => (result.text.len(), result.pictures.len()),
    };
    (chars / CHARS_PER_TOKEN) as u64 + pictures as u64 * TOKENS_PER_PICTURE
}

fn is_conversation(message: &Message) -> bool {
    match message {
        Message::Teacher(_) => true,
        Message::Model(round) => round.tool_calls.is_empty(),
        Message::App(_) | Message::ToolResult(_) => false,
    }
}

/// The messages after shortening. Without new notes the last ones stay.
pub fn shortened(chat: &Chat, notes: Option<&str>) -> Vec<Message> {
    let mut room = MAX_ANSWERS;
    let mut kept: Vec<Message> = Vec::new();
    for message in chat.messages.iter().rev() {
        match message {
            Message::Teacher(_) => kept.push(message.clone()),
            Message::Model(round) if is_conversation(message) => {
                // The first answer that does not fit ends the list, so that there is no gap in the middle.
                let length = round.text.len();
                let fits = length <= room;
                room = if fits { room - length } else { 0 };
                if fits {
                    kept.push(Message::Model(Round::only_text(chat.service, &round.text)));
                }
            }
            _ => {}
        }
    }
    kept.reverse();
    let earlier = chat
        .messages
        .iter()
        .rev()
        .find_map(|message| match message {
            Message::App(text) if text.starts_with(TITLE) => {
                Some(text.split_once(NOTES)?.1.rsplit_once(FILES)?.0)
            }
            _ => None,
        });
    let mut state = TITLE.to_owned();
    if let Some(notes) = notes.or(earlier) {
        state += NOTES;
        state += notes;
    }
    state += FILES;
    state += &describe(&chat.work);
    kept.push(Message::App(state));
    kept
}

/// The files of the working folder and how they relate to the teacher's folders.
pub fn describe(work: &Work) -> String {
    if work.is_empty() {
        return "(empty)".into();
    }
    let lines = work.iter().map(|(path, file)| {
        let state = match &file.base {
            None => "new, not saved",
            Some(_) if file.is_saved() => "the same in the teacher's folders",
            Some(_) => "changed by you, not saved",
        };
        format!("{path} ({state})")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Removes the oldest pictures if all together are larger than `limit`, down to half of it. The model has not seen the ones after its last
/// round yet, so they stay. Returns the messages that changed.
pub fn drop_pictures(messages: &mut [Message], limit: usize) -> Vec<usize> {
    let size = |message: &Message| match message {
        Message::ToolResult(result) => result.pictures.iter().map(|one| one.sent_bytes()).sum(),
        _ => 0,
    };
    if messages.iter().map(size).sum::<usize>() <= limit {
        return Vec::new();
    }
    let last_round = messages
        .iter()
        .rposition(|message| matches!(message, Message::Model(_)));
    let mut kept = 0;
    let mut changed = Vec::new();
    for (position, message) in messages.iter_mut().enumerate().rev() {
        let bytes = size(message);
        kept += bytes;
        let is_new = last_round.is_none_or(|last| position > last);
        if bytes > 0
            && !is_new
            && kept > limit / 2
            && let Message::ToolResult(result) = message
        {
            result.pictures.clear();
            result.text += PICTURES_GONE;
            changed.push(position);
        }
    }
    changed
}
