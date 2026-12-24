//! What the agent only shows at first, and does when the teacher has agreed: a plan for the folders, or lines for its memory.

use super::Item;
use super::notes::has_words;

/// What an item of a chat means for a kind of proposal.
pub enum Stage<T> {
    Shown(T),
    /// The last one was carried out.
    Done,
}

/// The last proposal of its kind in a chat, and what happened after it.
pub struct Proposal<T> {
    pub what: T,
    pub is_done: bool,
    /// What the teacher wrote since then.
    said: Vec<String>,
}

impl<T> Proposal<T> {
    /// The items stay complete when a chat is shortened.
    pub fn last(items: Vec<Item>, stage: impl Fn(Item) -> Option<Stage<T>>) -> Option<Self> {
        let mut said = Vec::new();
        let mut is_done = false;
        for item in items.into_iter().rev() {
            if let Item::Teacher { text, .. } = item {
                said.push(text);
                continue;
            }
            match stage(item) {
                Some(Stage::Shown(what)) => {
                    return Some(Self {
                        what,
                        is_done,
                        said,
                    });
                }
                Some(Stage::Done) => is_done = true,
                None => {}
            }
        }
        None
    }

    /// Whether the teacher has written these words after they saw it.
    pub fn is_agreed(&self, teacher_words: &str) -> bool {
        self.said.iter().any(|text| has_words(text, teacher_words))
    }
}
