//! Searches all chats for the teacher (`texts.rs` searches in the files for the agent): their names, what the teacher wrote and what the agent answered. The agent does not
//! get this search: `earlier.rs` gives it only the chats of its own class.

use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Connection, Transaction, params};
use serde::Serialize;
use specta::Type;
use unicode_normalization::UnicodeNormalization;

use super::store::{Head, Store, damaged, from_json};
use super::{Agent, Item};
use crate::files::Problem;

/// What was said, as `searchable` writes it. The steps themselves would have to be taken apart for every search.
pub(super) const TABLE: &str = "
CREATE TABLE said (
    step INTEGER PRIMARY KEY REFERENCES steps (id), chat INTEGER NOT NULL, text TEXT NOT NULL
);
CREATE INDEX said_in_chat ON said (chat);";

/// More words than this make no search better.
const MAX_WORDS: usize = 16;
/// Nobody reads more results than this. A longer list says that another word is needed.
const MAX_FOUND: usize = 50;
/// Signs before and after the found word.
const BEFORE: usize = 40;
const AFTER: usize = 90;

/// A chat that contains all words.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FoundChat {
    pub chat: u32,
    /// The message with the words. Nothing if they are only in the name.
    pub message: Option<FoundMessage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct FoundMessage {
    /// Its place among everything said and done in the chat, counted from 0.
    pub item: u32,
    /// The text around the first word that was found.
    pub before: String,
    pub word: String,
    pub after: String,
}

/// The newest message of a chat with the most words.
struct Best {
    step: i64,
    words: u32,
}

impl Agent {
    /// All chats with these words, the best and newest first. Parts of words count.
    pub async fn search(self: &Arc<Self>, words: String) -> Result<Vec<FoundChat>, Problem> {
        self.enter().await?;
        let agent = self.clone();
        let search = move || agent.store(|store| store.search(&words));
        tokio::task::spawn_blocking(search).await.map_err(|error| {
            eprintln!("a search was interrupted: {error}");
            Problem::Failed
        })?
    }
}

impl Store {
    pub(super) fn search(&self, words: &str) -> Result<Vec<FoundChat>, Problem> {
        let text = searchable(words);
        let mut words: Vec<&str> = Vec::new();
        for word in text.split_whitespace() {
            // The same word twice says no more than once.
            if words.len() < MAX_WORDS && !words.contains(&word) {
                words.push(word);
            }
        }
        if words.is_empty() {
            return Ok(Vec::new());
        }
        // One bit for each word.
        let all = (1u32 << words.len()) - 1;
        let within = |text: &str| {
            let words = words.iter().enumerate();
            let found = words.filter(|(_, word)| text.contains(**word));
            found.fold(0u32, |found, (place, _)| found | 1 << place)
        };
        let mut said: HashMap<u32, (u32, Best)> = HashMap::new();
        let mut query =
            (self.database).prepare("SELECT chat, step, text FROM said ORDER BY step")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let text = row.get_ref(2)?.as_str();
            let found = within(text.map_err(rusqlite::Error::from)?);
            if found == 0 {
                continue;
            }
            let (chat, step) = (row.get(0)?, row.get(1)?);
            let new = Best {
                step,
                words: found.count_ones(),
            };
            let (seen, best) = said.entry(chat).or_insert((0, Best { step, words: 0 }));
            *seen |= found;
            if new.words >= best.words {
                *best = new;
            }
        }
        /// The better ones first.
        #[derive(PartialEq, Eq, PartialOrd, Ord)]
        enum Rank {
            InName,
            InOneMessage,
            Spread,
        }
        let mut found = Vec::new();
        for Head { id, name, .. } in self.heads()? {
            let in_name = within(&searchable(&name));
            let (in_messages, best) = match said.remove(&id) {
                Some((seen, best)) => (seen, Some(best)),
                None => (0, None),
            };
            if in_name | in_messages != all {
                continue;
            }
            let rank = match &best {
                _ if in_name == all => Rank::InName,
                Some(best) if best.words == all.count_ones() => Rank::InOneMessage,
                _ => Rank::Spread,
            };
            found.push((rank, id, best));
        }
        // The heads come with the newest first, and this keeps their order.
        found.sort_by(|(a, ..), (b, ..)| a.cmp(b));
        found.truncate(MAX_FOUND);
        let shown = found.into_iter().map(|(_, chat, best)| {
            Ok(FoundChat {
                chat,
                message: best
                    .map(|best| self.found_message(chat, best.step, &words))
                    .transpose()?,
            })
        });
        shown.collect()
    }

    fn found_message(&self, chat: u32, step: i64, words: &[&str]) -> Result<FoundMessage, Problem> {
        let query = "SELECT item, (SELECT count(*) FROM steps AS earlier
                                   WHERE earlier.chat = ? AND earlier.item IS NOT NULL AND earlier.id < steps.id)
                     FROM steps WHERE id = ?";
        let (item, place): (String, u32) =
            (self.database).query_row(query, params![chat, step], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let item = from_json(&item)?;
        let text = said(&item);
        let around = text.and_then(|text| around(text, words));
        let (before, word, after) = around.ok_or_else(|| damaged("the search"))?;
        Ok(FoundMessage {
            item: place,
            before,
            word,
            after,
        })
    }
}

/// What the teacher or the agent said, as it was written. Results of tools and the content of files are not searched.
fn said(item: &Item) -> Option<&str> {
    match item {
        Item::Teacher { text, .. } | Item::Agent { text, .. } => Some(text),
        _ => None,
    }
}

/// How texts and words are compared: capital letters make no difference, and neither does the way in which an umlaut is
/// stored. Sign by sign, so that `around` finds the same places again.
pub(super) fn searchable(text: &str) -> String {
    text.nfc().flat_map(char::to_lowercase).collect()
}

/// Makes a step known to the search.
pub(super) fn add(
    change: &Transaction<'_>,
    chat: u32,
    step: i64,
    item: &Item,
) -> Result<(), Problem> {
    if let Some(text) = said(item) {
        let query = "INSERT INTO said (step, chat, text) VALUES (?, ?, ?)";
        change.execute(query, params![step, chat, searchable(text)])?;
    }
    Ok(())
}

/// Until format 6 nothing was prepared for the search.
pub(super) fn to_format_7(database: &mut Connection) -> Result<(), Problem> {
    let change = database.transaction()?;
    change.execute_batch(TABLE)?;
    {
        let mut query =
            change.prepare("SELECT id, chat, item FROM steps WHERE item IS NOT NULL")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            add(
                &change,
                row.get(1)?,
                row.get(0)?,
                &from_json(&row.get::<_, String>(2)?)?,
            )?;
        }
    }
    change.execute_batch("PRAGMA user_version = 7;")?;
    Ok(change.commit()?)
}

/// The first place where one of the words is, with some text before and after it, all in one line. Nothing if there is none.
pub(super) fn around(text: &str, words: &[&str]) -> Option<(String, String, String)> {
    let text: Vec<char> = text.nfc().collect();
    // The same as `searchable` writes it. Some signs become several ones, so each knows where it comes from.
    let small = text.iter().enumerate();
    let small = small.flat_map(|(at, sign)| sign.to_lowercase().map(move |small| (at, small)));
    let small: Vec<(usize, char)> = small.collect();
    let find = |word: &&str| {
        let word: Vec<char> = word.chars().collect();
        let mut places = small.windows(word.len());
        let place = places.position(|place| place.iter().map(|(_, sign)| sign).eq(&word))?;
        Some((small[place].0, small[place + word.len() - 1].0 + 1))
    };
    let (from, to) = words.iter().filter_map(find).min()?;
    Some(cut_out(&text, from, to))
}

/// The signs from here to there, with some text before and after them, all in one line.
pub(super) fn cut_out(text: &[char], from: usize, to: usize) -> (String, String, String) {
    // Signs that make a word bold in an answer say nothing here. The found word itself stays as it was written.
    let line = |signs: &[char]| {
        let line: String = signs.iter().collect();
        line.replace(['\n', '\t'], " ").replace("**", "")
    };
    let start = from.saturating_sub(BEFORE);
    let mut before = line(&text[start..from]);
    if start > 0 {
        // Not in the middle of a word.
        let whole = before.split_once(' ').map(|(_, whole)| whole.to_owned());
        before = format!("… {}", whole.unwrap_or(before));
    }
    let end = (to + AFTER).min(text.len());
    let mut after = line(&text[to..end]);
    if end < text.len() {
        let whole = after.rsplit_once(' ').map(|(whole, _)| whole.to_owned());
        after = format!("{} …", whole.unwrap_or(after));
    }
    (before, text[from..to].iter().collect(), after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_text_around_the_first_word() {
        let parts = |text: &str, words: &[&str]| {
            let (before, word, after) = around(text, words).unwrap();
            [before, word, after]
        };
        assert_eq!(
            parts("Eine **ÜBUNG**\nzum **Globus**", &["globus", "übung"]),
            ["Eine ", "ÜBUNG", " zum Globus"]
        );
        assert_eq!(parts("Rechne 2**3.", &["2**3"]), ["Rechne ", "2**3", "."]);
        // As macOS writes it, a sign that becomes two, and one whose small form depends on its place.
        assert_eq!(parts("U\u{308}bung", &["übung"])[1], "Übung");
        assert_eq!(parts("İ Ziel", &["ziel"]), ["İ ", "Ziel", ""]);
        let greek = "ΟΔΥΣΣΕΥΣ";
        assert_eq!(parts(greek, &[&searchable(greek)])[1], greek);
        let long = format!("{}Ziel{}", "Wort ".repeat(50), " Ende".repeat(50));
        let [before, word, after] = parts(&long, &["ziel"]);
        assert_eq!(word, "Ziel");
        assert_eq!(before, format!("… {}", "Wort ".repeat(7)));
        assert!(after.starts_with(" Ende Ende") && after.ends_with("Ende …"));
        assert_eq!(around("Kurz.", &["ziel"]), None);
    }
}
