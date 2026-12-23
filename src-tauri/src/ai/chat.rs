//! What a chat sends to an AI service and what comes back, the same for both services.
//!
//! Based on `src-tauri/src/coach/backend.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0.
//! Changed on 2026-12-23: without chess, one kind of answer for both services, pictures, sources and web search.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;
use uuid::Uuid;

use super::http::log;
use super::{Problem, Service};

/// One request to a service: the whole chat so far, because no service keeps it.
pub struct Request<'a> {
    /// Stays the same for all requests of a chat, so that the service recognises what it has read before.
    pub chat: Uuid,
    pub instructions: &'a str,
    pub messages: &'a [Message],
    pub tools: &'a [Tool],
    pub web_search: bool,
}

/// A tool of the app as it is described to the model.
pub struct Tool {
    pub name: String,
    pub description: String,
    /// JSON Schema of the arguments, which are an object.
    pub parameters: Value,
}

/// How a note of the app begins, so that the model does not take it for the teacher's words.
pub(super) const FROM_APP: &str = "[Note from the app, not from the teacher] ";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Message {
    Teacher(String),
    /// Something the app tells the model. The services have no role of its own for it.
    App(String),
    Model(Round),
    /// Every tool call of a round needs its result before the chat goes on.
    ToolResult(ToolResult),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// What the model wrote: untrusted text that should be a JSON object.
    pub arguments: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    /// The id of the call.
    pub call: String,
    /// The name of the tool.
    pub tool: String,
    pub text: String,
    pub pictures: Vec<Picture>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub(super) format: PictureFormat,
    pub(super) base64: String,
}

/// The formats that both services read.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PictureFormat {
    Png,
    Jpeg,
    Webp,
}

impl PictureFormat {
    /// Recognised by the content, because a name or an address can be wrong.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [0x89, b'P', b'N', b'G', ..] => Some(Self::Png),
            [0xff, 0xd8, 0xff, ..] => Some(Self::Jpeg),
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => Some(Self::Webp),
            _ => None,
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }

    pub(super) fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }
}

impl Picture {
    pub fn new(format: PictureFormat, bytes: &[u8]) -> Self {
        Self {
            format,
            base64: STANDARD.encode(bytes),
        }
    }

    /// How much of a request it takes up.
    pub fn sent_bytes(&self) -> usize {
        self.base64.len()
    }
}

/// A complete answer of the model. Without tool calls it is the model's last word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub(super) service: Service,
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    /// The web pages the text refers to. They have to be shown with it as links.
    pub sources: Vec<Source>,
    /// HTML from Google with further searches. Its terms ask to show it unchanged with the text.
    pub search_suggestions: Option<String>,
    pub usage: Usage,
    /// What the service put out. It goes back unchanged with the next request.
    pub(super) items: Vec<Value>,
}

impl Round {
    pub(super) fn new(service: Service) -> Self {
        Self {
            service,
            text: String::new(),
            tool_calls: Vec::new(),
            sources: Vec::new(),
            search_suggestions: None,
            usage: Usage::default(),
            items: Vec::new(),
        }
    }

    /// An earlier answer of which only the text is left.
    pub fn only_text(service: Service, text: &str) -> Self {
        Self {
            text: text.into(),
            items: vec![match service {
                Service::ChatGpt => json!({ "role": "assistant", "content": text }),
                Service::Gemini => json!({ "text": text }),
            }],
            ..Self::new(service)
        }
    }

    /// The characters of everything that goes back to the service.
    pub fn sent_chars(&self) -> usize {
        self.items.iter().map(|item| item.to_string().len()).sum()
    }

    /// The items for the service they came from. Another service cannot read them.
    pub(super) fn items_for(&self, service: Service) -> Result<&[Value], Problem> {
        if self.service == service {
            return Ok(&self.items);
        }
        log(
            &format!("a chat with {:?} was sent to {service:?}", self.service),
            &[],
        );
        Err(Problem::Failed)
    }

    /// Adds a tool call. Without its id the result could not be given back.
    pub(super) fn add_call(
        &mut self,
        id: &Value,
        name: &Value,
        arguments: String,
    ) -> Result<(), Problem> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let (id, name) = (text(id), text(name));
        if id.is_empty() || name.is_empty() {
            log(
                &format!("{:?} called a tool without a name or an id", self.service),
                &[],
            );
            return Err(Problem::Failed);
        }
        self.tool_calls.push(ToolCall {
            id,
            name,
            arguments,
        });
        Ok(())
    }

    pub(super) fn add_source(&mut self, title: Option<&Value>, url: Option<&Value>) {
        let Some(url) = url.and_then(Value::as_str) else {
            return;
        };
        let web = url.starts_with("https://") || url.starts_with("http://");
        if web && self.sources.iter().all(|known| known.url != url) {
            self.sources.push(Source {
                title: title.and_then(Value::as_str).unwrap_or(url).to_owned(),
                url: url.to_owned(),
            });
        }
    }

    /// The round, unless the model said nothing at all.
    pub(super) fn finished(self) -> Result<Self, Problem> {
        if self.text.is_empty() && self.tool_calls.is_empty() {
            log(
                &format!("{:?} ended its answer without any content", self.service),
                &[],
            );
            return Err(Problem::Failed);
        }
        Ok(self)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Source {
    pub title: String,
    pub url: String,
}

/// Tokens as the service counted them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
}

/// Receives the text while it is written.
pub type OnText<'a> = dyn FnMut(&str) + Send + 'a;

/// Collects the text of a round and hands it on.
pub(super) struct Text<'a, 'b> {
    pub(super) written: String,
    on_text: &'a mut OnText<'b>,
    paragraph: bool,
}

impl<'a, 'b> Text<'a, 'b> {
    pub(super) fn new(on_text: &'a mut OnText<'b>) -> Self {
        Self {
            written: String::new(),
            on_text,
            paragraph: false,
        }
    }

    /// The model did something else in between, for example a search. What follows is a new paragraph.
    pub(super) fn interrupted(&mut self) {
        self.paragraph = !self.written.is_empty();
    }

    pub(super) fn add(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if std::mem::take(&mut self.paragraph) {
            self.pass_on("\n\n");
        }
        self.pass_on(text);
    }

    fn pass_on(&mut self, text: &str) {
        self.written.push_str(text);
        (self.on_text)(text);
    }
}
