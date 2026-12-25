//! Messages of the computer: they say that a chat has ended while the teacher does something else. When the system refuses
//! them, nothing else changes.

#[cfg_attr(target_os = "linux", path = "messages/linux.rs")]
#[cfg_attr(target_os = "macos", path = "messages/macos.rs")]
#[cfg_attr(windows, path = "messages/windows.rs")]
mod system;

use std::sync::{Arc, Mutex, PoisonError};

use tauri::ipc::Channel;
use tauri::{Manager, WebviewWindow};

use crate::agent::{Agent, ChatState, News};

/// So many chats are named in one message. The systems do not show many lines.
const NAMED: usize = 3;

#[derive(Debug, PartialEq)]
struct Text {
    title: String,
    body: String,
    /// What a click opens. Nothing for the list of all chats.
    chat: Option<u32>,
}

/// Who learns that the teacher has clicked a message.
#[derive(Default)]
pub struct Clicks(Mutex<Option<Channel<Option<u32>>>>);

impl Clicks {
    pub fn watch(&self, watcher: Channel<Option<u32>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(watcher);
    }

    fn tell(&self, chat: Option<u32>) {
        let watcher = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(watcher) = &*watcher
            && let Err(error) = watcher.send(chat)
        {
            eprintln!("the window did not learn about a click: {error}");
        }
    }
}

/// Shows messages as long as the app runs.
pub async fn tell(window: WebviewWindow, agent: Arc<Agent>) {
    let show = |news: Vec<News>| {
        let text = text(&news);
        let (shown, chat) = (window.clone(), text.chat);
        system::show(&window, text, move || shown.state::<Clicks>().tell(chat));
    };
    agent.tell_news(show).await;
}

/// Linux needs a permission for it.
#[cfg(not(target_os = "linux"))]
fn come_to_front(window: &WebviewWindow) {
    let done = window.unminimize().and_then(|()| window.set_focus());
    if let Err(error) = done {
        eprintln!("the window does not come to the front: {error}");
    }
}

fn text(news: &[News]) -> Text {
    let name = |news: &News| news.name.clone().unwrap_or("Ein neuer Chat".into());
    if let [one] = news {
        let body = match one.state {
            ChatState::Asks => "Der Agent hat eine Frage an dich.",
            ChatState::Paused => "Der Agent kommt gerade nicht weiter. Im Chat steht, warum.",
            ChatState::Finished => "Der Agent ist fertig.",
            ChatState::Working => unreachable!("only a chat that has ended is news"),
        };
        return Text {
            title: name(one),
            body: body.into(),
            chat: Some(one.chat),
        };
    }
    // The words are those of `STATES` in `src/ChatList.tsx`.
    let line = |one: &News| {
        let state = match one.state {
            ChatState::Asks => "Wartet auf dich",
            ChatState::Paused => "Angehalten",
            ChatState::Finished => "Fertig",
            ChatState::Working => unreachable!("only a chat that has ended is news"),
        };
        format!("{}: {state}", name(one))
    };
    let mut lines: Vec<_> = news.iter().take(NAMED).map(line).collect();
    match news.len().saturating_sub(NAMED) {
        0 => {}
        1 => lines.push("und 1 weiterer Chat".into()),
        more => lines.push(format!("und {more} weitere Chats")),
    }
    Text {
        title: format!("In {} Chats gibt es etwas Neues", news.len()),
        body: lines.join("\n"),
        chat: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn news(chat: u32, name: Option<&str>, state: ChatState) -> News {
        News {
            chat,
            name: name.map(Into::into),
            state,
        }
    }

    fn says(news: &[News]) -> [String; 2] {
        let Text { title, body, .. } = text(news);
        [title, body]
    }

    #[test]
    fn a_click_opens_one_chat_or_the_list_of_several() {
        let [one, two] = [4, 5].map(|chat| news(chat, None, ChatState::Finished));
        assert_eq!(text(std::slice::from_ref(&one)).chat, Some(4));
        assert_eq!(text(&[one, two]).chat, None);
    }

    #[test]
    fn names_the_chat_and_what_is_going_on() {
        for (state, body) in [
            (ChatState::Finished, "Der Agent ist fertig."),
            (ChatState::Asks, "Der Agent hat eine Frage an dich."),
            (
                ChatState::Paused,
                "Der Agent kommt gerade nicht weiter. Im Chat steht, warum.",
            ),
        ] {
            let one = news(4, Some("Einstieg mit Globus"), state);
            assert_eq!(says(&[one]), ["Einstieg mit Globus", body]);
        }
        let unnamed = news(4, None, ChatState::Finished);
        assert_eq!(says(&[unnamed])[0], "Ein neuer Chat");
    }

    #[test]
    fn the_window_learns_what_a_click_opens() {
        let clicks = Clicks::default();
        clicks.tell(Some(3));
        let told = Arc::new(Mutex::new(Vec::<Option<u32>>::new()));
        let kept = told.clone();
        clicks.watch(Channel::new(move |chat| {
            kept.lock().unwrap().push(chat.deserialize().unwrap());
            Ok(())
        }));
        clicks.tell(Some(4));
        clicks.tell(None);
        assert_eq!(*told.lock().unwrap(), [Some(4), None]);
    }

    #[test]
    fn several_chats_share_one_message() {
        let mut all = vec![
            news(3, Some("Globus"), ChatState::Asks),
            news(2, None, ChatState::Finished),
            news(1, Some("Prüfung"), ChatState::Paused),
        ];
        let lines = "Globus: Wartet auf dich\nEin neuer Chat: Fertig\nPrüfung: Angehalten";
        assert_eq!(says(&all), ["In 3 Chats gibt es etwas Neues", lines]);
        all.push(news(5, Some("Vier"), ChatState::Finished));
        assert_eq!(says(&all)[1], format!("{lines}\nund 1 weiterer Chat"));
        all.push(news(6, Some("Fünf"), ChatState::Finished));
        assert_eq!(
            says(&all),
            [
                "In 5 Chats gibt es etwas Neues".into(),
                format!("{lines}\nund 2 weitere Chats")
            ]
        );
    }
}
