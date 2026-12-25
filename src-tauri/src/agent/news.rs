//! What the teacher learns from a message of the computer while they do something else: which chats have ended. It says
//! nothing of what a chat contains, because others may see the screen.

use super::{Agent, ChatState};

/// A chat whose end the teacher has not seen.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub chat: u32,
    /// Nothing as long as the name is only the beginning of what the teacher wrote.
    pub name: Option<String>,
    pub state: ChatState,
}

impl Agent {
    /// Tells for ever which chats have ended that the teacher does not see, the newest first. Those that end at nearly the
    /// same time or soon after the last news come together, so that many chats do not cause a flood.
    pub async fn tell_news(&self, tell: impl Fn(Vec<News>)) {
        loop {
            self.state.has_ended.notified().await;
            // The window needs a moment to say that the teacher sees the chat.
            tokio::time::sleep(self.limits.before_news).await;
            match self.take_news() {
                Ok(news) if !news.is_empty() && !self.settings().silent => {
                    tell(news);
                    tokio::time::sleep(self.limits.after_news).await;
                }
                Ok(_) => {}
                Err(problem) => eprintln!("nobody learns which chats have ended: {problem:?}"),
            }
        }
    }
}
