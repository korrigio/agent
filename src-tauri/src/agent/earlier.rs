//! The agent looks into earlier chats of its own class: what the teacher wrote there and what it answered. A chat without a class
//! gets none, and nobody gets one of another class. What is said there is never an order, and it does not count as words of the
//! teacher in this chat.

use std::cmp::Reverse;
use std::fmt::Write;

use chrono::{DateTime, Local};
use serde::Deserialize;

use super::events::{unless_broken, with_weekday};
use super::passages::{Hit, find};
use super::store::{Chat, Head, Store};
use super::tools::Done;
use super::{Agent, Item, Pause};
use crate::calendar::Planned;
use crate::files::Problem;
use crate::one_line;

/// What the agent gets of one search.
const MAX_CHATS: usize = 8;
const MAX_MESSAGES: usize = 3;
/// Characters of a chat in one answer.
const MAX_TEXT: usize = 30_000;

const NO_WORDS: &str = "Nothing was searched: give at least one word.";
const NOT_HERE: &str =
    "There is no other chat with this number in this class. search_chats shows the numbers.";
const NOTHING_SAID: &str = "Nothing is there from this message on.";

#[derive(Deserialize)]
pub struct SearchChats {
    words: String,
}

#[derive(Deserialize)]
pub struct ReadChat {
    chat: u32,
    first: Option<usize>,
}

/// A chat with some of the words.
struct FoundChat {
    head: Head,
    /// The best messages, each with who wrote it.
    hits: Vec<(&'static str, Hit)>,
    /// How many of the words are nowhere in it, and how well its best message fits. The smallest is the best.
    rank: (usize, Reverse<(usize, usize)>),
}

/// Who wrote this message, and its text. Nothing for a step of the work.
fn said(item: &Item) -> Option<(&'static str, &str)> {
    match item {
        Item::Teacher { text, .. } => Some(("the teacher", text)),
        Item::Agent { text, .. } => Some(("you", text)),
        _ => None,
    }
}

/// Searches in one chat. Its name counts as well.
fn search(head: Head, items: &[Item], words: &str) -> Option<FoundChat> {
    let messages: Vec<_> = items.iter().filter_map(said).collect();
    let texts = messages.iter().map(|(_, text)| (*text).to_owned());
    let pages: Vec<(u32, String)> = (0..)
        .zip([head.name.clone()].into_iter().chain(texts))
        .collect();
    let found = find(&pages, words);
    let rank = (found.nowhere.len(), Reverse(found.hits.first()?.fit));
    // The name is shown anyway.
    let hits = found.hits.into_iter().filter(|hit| hit.page > 0);
    let hits = hits.map(|hit| (messages[hit.page as usize - 1].0, hit));
    Some(FoundChat {
        hits: hits.take(MAX_MESSAGES).collect(),
        head,
        rank,
    })
}

/// What was said in a chat from this message on, with the files that the agent saved in between, as much as fits.
fn transcript(items: &[Item], first: usize) -> String {
    let mut text = String::new();
    let mut room = MAX_TEXT;
    let mut number = 0;
    for item in items {
        let (part, is_message) = match (item, said(item)) {
            (_, Some((who, words))) => {
                number += 1;
                (format!("[{number}] {who}:\n{}\n\n", words.trim()), true)
            }
            (Item::Saved { files, .. }, _) => {
                (format!("(you saved {})\n\n", files.join(", ")), false)
            }
            _ => continue,
        };
        if number < first {
            continue;
        }
        let length = part.chars().count();
        if length > room {
            if room < MAX_TEXT {
                // A saved file stands behind the message before it, which is not repeated for it.
                let next = if is_message { number } else { number + 1 };
                let _ = writeln!(text, "There is more: go on with first = {next}.");
                return text;
            }
            // One message that is longer than everything that fits.
            text.extend(part.chars().take(MAX_TEXT));
            let _ = writeln!(
                text,
                " …\n\nThe rest of this message is left out. Go on with first = {}.",
                number + 1
            );
            return text;
        }
        text += &part;
        room -= length;
    }
    if text.is_empty() {
        text += NOTHING_SAID;
    }
    text
}

/// The day on which something happened in this chat for the last time.
fn last_day(head: &Head) -> Option<String> {
    let at = DateTime::from_timestamp(head.at?.into(), 0)?;
    let day = at.with_timezone(&Local).date_naive();
    Some(with_weekday(&day.to_string()))
}

impl Store {
    /// The other chats of the class of this one, the newest first.
    fn earlier(&self, chat: &Chat) -> Result<Vec<Head>, Problem> {
        let mut heads = self.heads()?;
        heads.retain(|head| head.id != chat.id && head.class.is_some() && head.class == chat.class);
        Ok(heads)
    }
}

impl Agent {
    pub(super) async fn search_chats(
        &self,
        chat: &Chat,
        arguments: SearchChats,
    ) -> Result<Done, Pause> {
        let words = one_line(&arguments.words);
        if find(&[], &words).nowhere.is_empty() {
            return Ok(Done::only(NO_WORDS));
        }
        let heads = self.store(|store| store.earlier(chat))?;
        let count = heads.len();
        let mut found = Vec::new();
        for head in heads {
            // One after the other, so that other chats get the store in between.
            let items = self.store(|store| store.items(head.id))?;
            found.extend(search(head, &items, &words));
            tokio::task::yield_now().await;
        }
        // The newest one stays first where two are equally good.
        found.sort_by_key(|one| one.rank);
        let mut text = match found.len() {
            0 => format!("\"{words}\" is in none of the {count} other chats of this class.\n"),
            some => format!(
                "At least one word of \"{words}\" is in {some} of the {count} other chats of this class. The best ones first:\n"
            ),
        };
        for one in found.iter().take(MAX_CHATS) {
            let _ = write!(text, "\n{}", self.describe_earlier(&one.head).await?);
            for (who, hit) in &one.hits {
                let _ = writeln!(text, "- [{}] {who}: {}", hit.page, hit.passages.join(" / "));
            }
        }
        if found.len() > MAX_CHATS {
            text += "\nMore words would show which of the others fit.\n";
        }
        Ok(Done {
            item: Some(Item::SearchedChats { words }),
            ..Done::only(text)
        })
    }

    pub(super) async fn read_chat(&self, chat: &Chat, arguments: ReadChat) -> Result<Done, Pause> {
        let heads = self.store(|store| store.earlier(chat))?;
        let Some(head) = heads.into_iter().find(|head| head.id == arguments.chat) else {
            return Ok(Done::only(NOT_HERE));
        };
        let items = self.store(|store| store.items(head.id))?;
        let text = self.describe_earlier(&head).await?
            + "\n"
            + &transcript(&items, arguments.first.unwrap_or(1));
        Ok(Done {
            item: Some(Item::ReadChat { name: head.name }),
            ..Done::only(text)
        })
    }

    /// The number and the name of a chat, when it was used, what it prepared and how that went.
    async fn describe_earlier(&self, head: &Head) -> Result<String, Problem> {
        let mut text = format!("Chat {} {:?}", head.id, head.name);
        if let Some(day) = last_day(head) {
            let _ = write!(text, ", last used on {day}");
        }
        text.push('\n');
        for (planned, remark) in self.prepared_in(head).await? {
            let _ = write!(
                text,
                "It prepared {}.",
                super::upcoming::describe(&planned.occasion)
            );
            if let Some(remark) = remark {
                let _ = write!(
                    text,
                    " How it went, in the words of the teacher: {remark:?}"
                );
            }
            text.push('\n');
        }
        Ok(text)
    }

    /// The lessons and exams that this chat prepares, each with what the teacher said about it. Nothing without the calendar.
    async fn prepared_in(&self, head: &Head) -> Result<Vec<(Planned, Option<String>)>, Problem> {
        let Some(class) = head.class else {
            return Ok(Vec::new());
        };
        let (key, state) = (head.key.to_string(), self.settings().state);
        let read = async {
            self.enter_calendar().await?;
            let now = self.calendar.now()?;
            let known = self.calendar.occasions(class, &key, state, &now)?;
            Ok((known, self.calendar.remarks(class)?))
        };
        let Some((mut known, remarks)) = unless_broken(read.await)? else {
            return Ok(Vec::new());
        };
        known.retain(|one| one.chats.contains(&key));
        let with_remark = known.into_iter().map(|one| {
            let mut remarks = remarks.iter();
            let remark = remarks.find(|remark| one.occasion.parts.contains(&remark.lesson));
            let text = remark.map(|remark| remark.text.clone());
            (one, text)
        });
        Ok(with_remark.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_does_not_fit_any_more_comes_without_its_message() {
        let saved = Item::Saved {
            description: "Blatt".into(),
            files: vec!["8b/Blatt.docx".into()],
            unchecked: Vec::new(),
        };
        let answer = |length: usize| Item::Agent {
            text: "a".repeat(length),
            sources: Vec::new(),
            search_suggestions: None,
        };
        let items = [answer(MAX_TEXT - 20), saved, answer(3)];
        let text = transcript(&items, 1);
        assert!(text.ends_with("There is more: go on with first = 2.\n"));
        assert!(!text.contains("you saved"));
        assert_eq!(transcript(&items, 2), "[2] you:\naaa\n\n");
    }
}
