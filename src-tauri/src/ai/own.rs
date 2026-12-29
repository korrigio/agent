//! A model that the teacher runs or rents themselves, on any server with the interface `chat/completions`: Ollama, LM
//! Studio and llama.cpp on their own computer, a server at school, or a provider on the internet.
//!
//! Such servers differ in many small things. What one of them may leave out or do in its own way is accepted here.

use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use specta::Type;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use super::chat::{
    FROM_APP, Message, OnText, Picture, PictureFormat, Request, Round, Said, Text, Tool, ToolCall,
};
use super::http::{Http, Refusal, log, send, send_short, unless_cancelled, unreachable};
use super::sse::Events;
use super::{Account, Choice, Problem, Service};
use crate::key_store::Keys;
use crate::web::{Unfinished, read_limited};

/// How the name of the model begins in the rounds that it wrote.
pub(super) const WRITER: &str = "own ";
/// The entry in the key store.
const KEY: &str = "own";
/// All three together fit into an entry on Windows, which has at most 2,560 bytes.
const MAX_ADDRESS: usize = 500;
const MAX_MODEL: usize = 300;
const MAX_KEY: usize = 1_000;
/// Providers on the internet list hundreds of models with long descriptions.
const MAX_LIST: usize = 8 * 1024 * 1024;
/// With less there is no room for the work beside the instructions and the tools.
const MIN_CONTEXT: u32 = 32_000;
/// The words that a new model has to read. Each is at least one token, so a server that counts fewer has cut them off, as
/// Ollama does without a word. More than 16,384, a usual setting that is too small.
const TRIAL_WORDS: usize = 18_000;
/// A small model does not always do at once what it can do.
const TRIES: usize = 2;
/// The longest answer of a trial in tokens, with thoughts. A small model can go on without an end.
const MAX_TRIAL: u32 = 1_500;
/// The same when only what it reads matters.
const MAX_AFTER_READING: u32 = 16;
/// What some servers refuse, although the answer is the same without it.
const OPTIONAL: [&str; 2] = ["stream_options", "max_tokens"];
const PICTURES_UNSEEN: &str = "\n(There are pictures here, but the model in use cannot see any. Do not guess what \
they show. Check your documents by reading their text, and tell the teacher when something has to be looked at.)";
const THINKS: &str = "<think>";
const HAS_THOUGHT: &str = "</think>";

/// What is kept in the key store.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    /// Up to the version, without a slash at the end.
    address: String,
    model: String,
    key: Option<String>,
    context: u32,
    pictures: bool,
}

/// What the window shows of it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct OwnModel {
    address: String,
    model: String,
    /// How many tokens it can read.
    context: u32,
    /// It can see pictures.
    pictures: bool,
}

/// What the teacher enters.
#[derive(Clone, Debug, Deserialize, Type)]
pub struct OwnServer {
    pub address: String,
    /// Many servers on the own computer need none.
    pub key: String,
}

pub(super) struct Own {
    pub(super) http: Http,
    pub(super) keys: Keys,
}

impl Own {
    pub(super) async fn account(&self) -> (Account, Option<OwnModel>) {
        match self.kept().await {
            Ok(kept) => (
                Account::Connected {
                    email: None,
                    free: false,
                },
                Some(kept.shown()),
            ),
            Err(Problem::NotConnected) => (Account::NotConnected, None),
            Err(_) => (Account::Unreadable, None),
        }
    }

    async fn kept(&self) -> Result<Kept, Problem> {
        let kept = self.keys.read(KEY).await?.ok_or(Problem::NotConnected)?;
        serde_json::from_slice(&kept).map_err(|_| {
            log("the stored own model cannot be understood", &[]);
            Problem::KeyStore
        })
    }

    /// How many tokens the model can read.
    pub(super) async fn context(&self) -> Result<u32, Problem> {
        Ok(self.kept().await?.context)
    }

    pub(super) async fn disconnect(&self) -> Result<(), Problem> {
        Ok(self.keys.delete(KEY).await?)
    }

    /// The names of the models that the server has.
    pub(super) async fn models(&self, server: &OwnServer) -> Result<Vec<String>, Problem> {
        let kept = Kept::new(server, "", MIN_CONTEXT)?;
        let get = self.http.get(&format!("{}/models", kept.address))?;
        let response = send_short(kept.authorized(get)?).await?;
        if !response.status().is_success() {
            return Err(kept.no_list(response).await);
        }
        let list = read_limited(response, MAX_LIST).await;
        let list = list.map_err(|unfinished| match unfinished {
            Unfinished::Lost(error) => unreachable(&error),
            Unfinished::TooLarge => Problem::Failed,
        })?;
        let list: Value = serde_json::from_slice(&list).map_err(|_| {
            log("the list of models is not JSON", &[]);
            Problem::AddressInvalid
        })?;
        let models = list["data"].as_array().into_iter().flatten();
        let names = models.filter_map(|model| model["id"].as_str());
        let mut names: Vec<String> = names.map(str::to_owned).collect();
        names.sort_unstable_by_key(|name| name.to_lowercase());
        names.dedup();
        Ok(names)
    }

    /// Stores the model after it has shown that the agent can work with it: it reads as much as the agent sends at least, and
    /// calls a tool. It
    /// also shows whether it sees pictures.
    pub(super) async fn connect(
        &self,
        server: &OwnServer,
        model: &str,
        context: u32,
        cancellation: &CancellationToken,
    ) -> Result<(), Problem> {
        let mut kept = Kept::new(server, model, context)?;
        if kept.model.is_empty() {
            return Err(Problem::ModelUnavailable);
        }
        if context < MIN_CONTEXT {
            return Err(Problem::ContextTooSmall);
        }
        self.try_tool(&kept, cancellation).await?;
        self.try_reading(&kept, cancellation).await?;
        kept.pictures = self.sees(&kept, cancellation).await?;
        let entry = serde_json::to_vec(&kept).map_err(|_| Problem::Failed)?;
        Ok(self.keys.write(KEY, entry).await?)
    }

    /// In a short request: many words that mean nothing confuse a small model, although it can use tools.
    async fn try_tool(&self, kept: &Kept, cancellation: &CancellationToken) -> Result<(), Problem> {
        let tools = [Tool {
            name: "begin".into(),
            description: "Begins the work.".into(),
            parameters: json!({ "type": "object", "properties": {} }),
        }];
        let messages = [Message::Teacher(
            "I am ready. Call the tool `begin` now.".into(),
        )];
        let request = trial(
            "When the user is ready, call the tool `begin`.",
            &messages,
            &tools,
        );
        for _ in 0..TRIES {
            let asked = self
                .ask(kept, &request, Some(MAX_TRIAL), &mut |_| {}, cancellation)
                .await;
            match asked {
                Ok(round) if round.tool_calls.iter().any(|call| call.name == "begin") => {
                    return Ok(());
                }
                Ok(_) | Err(Problem::CutOff) => {}
                Err(problem) => return Err(problem),
            }
        }
        Err(Problem::NoToolCalls)
    }

    /// Only what the server counts matters, not what the model makes of so many words.
    async fn try_reading(
        &self,
        kept: &Kept,
        cancellation: &CancellationToken,
    ) -> Result<(), Problem> {
        let words = "one two ".repeat(TRIAL_WORDS / 2);
        let messages = [Message::Teacher("Say yes.".into())];
        let request = trial(&words, &messages, &[]);
        let mut unheard = |_: &str| {};
        let limit = Some(MAX_AFTER_READING);
        let answer = self.listen(kept, &request, limit, &mut unheard, cancellation);
        let answer = answer.await.map_err(|problem| match problem {
            // A short request has just worked, so the length is what the server refuses, in whatever words.
            Problem::TooLong | Problem::Failed => Problem::ContextTooSmall,
            problem => problem,
        })?;
        match (answer.usage.input, answer.end.as_deref()) {
            (_, None) => Err(Problem::Unreachable),
            (_, Some("error")) => Err(Problem::ContextTooSmall),
            (Some(read), _) if read < TRIAL_WORDS as u64 => Err(Problem::ContextTooSmall),
            _ => Ok(()),
        }
    }

    /// Some servers refuse a picture, others leave it out without a word. So the model has to say what is on it.
    async fn sees(&self, kept: &Kept, cancellation: &CancellationToken) -> Result<bool, Problem> {
        let messages = [Message::Teacher(Said {
            text: "Which colour fills this picture? Answer with one English word.".into(),
            note: String::new(),
            pictures: vec![red()?],
        })];
        let request = trial("You describe pictures.", &messages, &[]);
        match self
            .ask(kept, &request, Some(MAX_TRIAL), &mut |_| {}, cancellation)
            .await
        {
            Ok(round) => Ok(round.text.to_lowercase().contains("red")),
            Err(problem @ (Problem::Cancelled | Problem::Unreachable | Problem::RateLimited)) => {
                Err(problem)
            }
            Err(_) => Ok(false),
        }
    }

    pub(super) async fn round(
        &self,
        request: &Request<'_>,
        on_text: &mut OnText<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Round, Problem> {
        // There is no common way to ask such servers for a search.
        if request.web_search {
            return Err(Problem::SearchUnavailable);
        }
        let kept = self.kept().await?;
        self.ask(&kept, request, None, on_text, cancellation).await
    }

    async fn ask(
        &self,
        kept: &Kept,
        request: &Request<'_>,
        max_tokens: Option<u32>,
        on_text: &mut OnText<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Round, Problem> {
        let answer = self.listen(kept, request, max_tokens, on_text, cancellation);
        answer.await?.finished(&kept.id())
    }

    /// The answer as it came. It can be cut off or empty.
    async fn listen<'a, 'b>(
        &self,
        kept: &Kept,
        request: &Request<'_>,
        max_tokens: Option<u32>,
        on_text: &'a mut OnText<'b>,
        cancellation: &CancellationToken,
    ) -> Result<Answer<'a, 'b>, Problem> {
        let mut body = body(kept, request);
        if let Some(max_tokens) = max_tokens {
            body["max_tokens"] = max_tokens.into();
        }
        let mut events = Events::new(self.send(kept, body, cancellation).await?, self.http.limits);
        let mut answer = Answer::new(on_text);
        loop {
            let event = match events.next(cancellation).await {
                Ok(Some(event)) => event,
                Ok(None) => break,
                // Only the counts can still come after the last word.
                Err(Problem::Unreachable) if answer.end.is_some() => break,
                Err(problem) => return Err(problem),
            };
            if event.trim() == "[DONE]" {
                answer.end.get_or_insert_with(|| "stop".into());
                break;
            }
            let event: Value = serde_json::from_str(&event).map_err(|_| {
                log("the own model sent an event that is not JSON", &[]);
                Problem::Failed
            })?;
            if event.get("error").is_some_and(|error| !error.is_null()) {
                let mut refusal = Refusal::from_body(&event);
                // Many put the status here that the answer had already sent as a success.
                let status = event["error"]["code"].as_u64();
                let status = status.and_then(|it| u16::try_from(it).ok());
                refusal.status = status.filter(|it| (400..600).contains(it)).unwrap_or(0);
                refusal.log("an answer of the own model", &kept.secrets());
                return Err(classify(&refusal));
            }
            answer.accept(&event);
        }
        Ok(answer)
    }

    async fn send(
        &self,
        kept: &Kept,
        mut body: Value,
        cancellation: &CancellationToken,
    ) -> Result<Response, Problem> {
        loop {
            let post = self
                .http
                .post(&format!("{}/chat/completions", kept.address))?;
            let response = send(kept.authorized(post)?.json(&body), cancellation).await?;
            if response.status().is_success() {
                return Ok(response);
            }
            let refusal = unless_cancelled(cancellation, Refusal::read(response)).await?;
            refusal.log("a request to the own model", &kept.secrets());
            let refused = OPTIONAL.into_iter().find(|field| {
                let sent = body.get(field).is_some();
                sent && refusal.all.contains(field)
            });
            match (refused, body.as_object_mut()) {
                (Some(field), Some(body)) => body.remove(field),
                _ => return Err(classify(&refusal)),
            };
        }
    }
}

impl Kept {
    fn new(server: &OwnServer, model: &str, context: u32) -> Result<Self, Problem> {
        let key = server.key.trim();
        if key.len() > MAX_KEY || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Problem::KeyRejected);
        }
        let model = model.trim();
        if model.len() > MAX_MODEL {
            return Err(Problem::ModelUnavailable);
        }
        Ok(Self {
            address: base(&server.address).ok_or(Problem::AddressInvalid)?,
            model: model.into(),
            key: (!key.is_empty()).then(|| key.into()),
            context,
            pictures: true,
        })
    }

    fn shown(self) -> OwnModel {
        OwnModel {
            address: self.address,
            model: self.model,
            context: self.context,
            pictures: self.pictures,
        }
    }

    /// Says who wrote a round. Its thoughts go back only to exactly this model.
    fn id(&self) -> String {
        format!("{WRITER}{} {}", self.model, self.address)
    }

    fn secrets(&self) -> [&str; 1] {
        [self.key.as_deref().unwrap_or_default()]
    }

    fn authorized(&self, request: RequestBuilder) -> Result<RequestBuilder, Problem> {
        let Some(key) = &self.key else {
            return Ok(request);
        };
        let bearer = HeaderValue::from_str(&format!("Bearer {key}"));
        let mut bearer = bearer.map_err(|_| Problem::KeyRejected)?;
        bearer.set_sensitive(true);
        Ok(request.header(AUTHORIZATION, bearer))
    }

    /// Why there is no list of models.
    async fn no_list(&self, response: Response) -> Problem {
        let refusal = Refusal::read(response).await;
        refusal.log("the list of models", &self.secrets());
        match refusal.status {
            // The server is there, but nothing at this address.
            404 | 405 => Problem::AddressInvalid,
            _ => classify(&refusal),
        }
    }
}

/// The address up to the version, from what the teacher copied: with or without `http://`, `/v1` or the whole way.
fn base(address: &str) -> Option<String> {
    let address = address.trim();
    if address.len() > MAX_ADDRESS {
        return None;
    }
    let whole = match address.contains("://") {
        true => address.to_owned(),
        false => format!("http://{address}"),
    };
    let url = Url::parse(&whole).ok()?;
    let is_plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    if !is_plain || !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    let base = url.as_str().trim_end_matches('/');
    let base = base.strip_suffix("/chat/completions").unwrap_or(base);
    let has_path = url.path() != "/";
    Some(if has_path {
        base.into()
    } else {
        format!("{base}/v1")
    })
}

fn trial<'a>(instructions: &'a str, messages: &'a [Message], tools: &'a [Tool]) -> Request<'a> {
    Request {
        chat: Uuid::new_v4(),
        choice: Choice::recommended(Service::Own),
        instructions,
        messages,
        tools,
        web_search: false,
    }
}

/// A red square, large enough for every model.
fn red() -> Result<Picture, Problem> {
    let square = image::RgbImage::from_pixel(224, 224, image::Rgb([220, 0, 0]));
    let mut png = std::io::Cursor::new(Vec::new());
    square
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|_| Problem::Failed)?;
    Ok(Picture::new(PictureFormat::Png, png.get_ref()))
}

fn body(kept: &Kept, request: &Request<'_>) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.instructions })];
    // Only a message of the user can have pictures, and the results of a round must not be separated.
    let mut seen: Vec<&Picture> = Vec::new();
    for message in request.messages {
        if !matches!(message, Message::ToolResult(_)) {
            messages.extend(pictures_of_results(&mut seen));
        }
        match message {
            Message::Teacher(said) => {
                let text = said.texts().join("\n\n");
                messages.push(
                    json!({ "role": "user", "content": content(kept, text, &said.pictures) }),
                );
            }
            Message::App(note) => {
                messages.push(json!({ "role": "user", "content": format!("{FROM_APP}{note}") }));
            }
            Message::Model(round) => messages.push(said_by_model(kept, round)),
            Message::ToolResult(result) => {
                let mut text = result.text.clone();
                if kept.pictures {
                    seen.extend(&result.pictures);
                } else if !result.pictures.is_empty() {
                    text += PICTURES_UNSEEN;
                }
                messages.push(json!({
                    "role": "tool", "tool_call_id": short(&result.call), "content": text,
                }));
            }
        }
    }
    messages.extend(pictures_of_results(&mut seen));
    let mut body = json!({
        "model": kept.model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !request.tools.is_empty() {
        let tools = request.tools.iter().map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.parameters,
                },
            })
        });
        body["tools"] = tools.collect();
    }
    body
}

fn pictures_of_results(seen: &mut Vec<&Picture>) -> Option<Value> {
    if seen.is_empty() {
        return None;
    }
    let text = json!({ "type": "text", "text": format!("{FROM_APP}The pictures of the results above, in their order.") });
    let parts: Value = std::iter::once(text)
        .chain(seen.drain(..).map(picture))
        .collect();
    Some(json!({ "role": "user", "content": parts }))
}

fn content(kept: &Kept, mut text: String, pictures: &[Picture]) -> Value {
    if pictures.is_empty() {
        return text.into();
    }
    if !kept.pictures {
        text += PICTURES_UNSEEN;
        return text.into();
    }
    let text = json!({ "type": "text", "text": text });
    std::iter::once(text)
        .chain(pictures.iter().map(picture))
        .collect()
}

fn picture(picture: &Picture) -> Value {
    let kind = picture.format.media_type();
    let address = format!("data:{kind};base64,{}", picture.base64);
    json!({ "type": "image_url", "image_url": { "url": address } })
}

/// A round of any model in the form of this interface. Only the one that wrote it gets its thoughts back: some need them to go on
/// after a tool.
fn said_by_model(kept: &Kept, round: &Round) -> Value {
    let mut message = json!({ "role": "assistant", "content": round.text });
    if !round.tool_calls.is_empty() {
        message["tool_calls"] = round.tool_calls.iter().map(call).collect();
        if round.model == kept.id()
            && let Some(Value::Object(thoughts)) = round.items.first()
        {
            for (field, thought) in thoughts {
                message[field.as_str()] = thought.clone();
            }
        }
    }
    message
}

fn call(call: &ToolCall) -> Value {
    // Some servers read the arguments again and fail on what is no object. The result of the call says what was wrong with it.
    let is_object = serde_json::from_str::<Value>(&call.arguments).is_ok_and(|it| it.is_object());
    let arguments = if is_object { &call.arguments } else { "{}" };
    json!({
        "id": short(&call.id),
        "type": "function",
        "function": { "name": call.name, "arguments": arguments },
    })
}

/// Mistral only accepts numbers of calls with exactly nine letters and digits.
fn short(id: &str) -> String {
    let hash = Sha256::digest(id.as_bytes());
    let digits: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    digits[..9].into()
}

/// A call as it arrives in pieces.
#[derive(Default)]
struct Pieces {
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
}

/// An answer as it arrives.
struct Answer<'a, 'b> {
    text: Text<'a, 'b>,
    thinking: Thinking,
    calls: Vec<Pieces>,
    /// The thoughts, under the name that this server has for them.
    thoughts: Option<(&'static str, String)>,
    usage: super::Usage,
    /// Why the model has finished.
    end: Option<String>,
}

impl<'a, 'b> Answer<'a, 'b> {
    fn new(on_text: &'a mut OnText<'b>) -> Self {
        Self {
            text: Text::new(on_text),
            thinking: Thinking::default(),
            calls: Vec::new(),
            thoughts: None,
            usage: super::Usage::default(),
            end: None,
        }
    }

    fn accept(&mut self, event: &Value) {
        let usage = &event["usage"];
        self.usage.input = usage["prompt_tokens"].as_u64().or(self.usage.input);
        self.usage.output = usage["completion_tokens"].as_u64().or(self.usage.output);
        let choice = &event["choices"][0];
        let delta = &choice["delta"];
        match &delta["content"] {
            Value::String(text) => self.say(text),
            // Mistral sends a list when the model thinks.
            Value::Array(parts) => {
                for text in parts.iter().filter_map(|part| part["text"].as_str()) {
                    self.say(text);
                }
            }
            _ => {}
        }
        for field in ["reasoning_content", "reasoning"] {
            if let Some(thought) = delta[field].as_str().filter(|it| !it.is_empty()) {
                let (known, thoughts) = self.thoughts.get_or_insert_with(|| (field, String::new()));
                // Some send the same under both names.
                if *known == field {
                    thoughts.push_str(thought);
                }
            }
        }
        for piece in delta["tool_calls"].as_array().into_iter().flatten() {
            self.accept_call(piece);
        }
        if let Some(end) = choice["finish_reason"].as_str().filter(|it| !it.is_empty()) {
            self.end = Some(end.into());
        }
    }

    fn say(&mut self, text: &str) {
        let text = self.thinking.pass(text);
        self.text.add(&text);
    }

    /// Finds the call to which a piece belongs. Some servers count all calls as the first one or do not count them, some give no
    /// id, and some repeat it with every piece.
    fn accept_call(&mut self, piece: &Value) {
        let index = piece["index"].as_u64();
        let id = piece["id"].as_str().unwrap_or_default();
        let function = &piece["function"];
        let name = function["name"].as_str().unwrap_or_default();
        let goes_on = |known: &Pieces| {
            let is_same = known.index == index || index.is_none();
            is_same && (id.is_empty() || known.id == id) && (name.is_empty() || !id.is_empty())
        };
        let position = self.calls.iter().rposition(goes_on);
        let position = position.unwrap_or_else(|| {
            self.calls.push(Pieces {
                index,
                id: id.into(),
                ..Pieces::default()
            });
            self.calls.len() - 1
        });
        let call = &mut self.calls[position];
        if call.name.is_empty() {
            call.name = name.into();
        }
        match &function["arguments"] {
            Value::String(arguments) => call.arguments.push_str(arguments),
            Value::Null => {}
            // Already read, although it should be text.
            arguments => call.arguments = arguments.to_string(),
        }
    }

    fn finished(mut self, model: &str) -> Result<Round, Problem> {
        match self.end.as_deref() {
            None => {
                log("the answer of the own model broke off", &[]);
                return Err(Problem::Unreachable);
            }
            Some("length") => return Err(Problem::CutOff),
            Some("content_filter") => return Err(Problem::Blocked),
            Some("error") => return Err(Problem::Failed),
            Some(_) => {}
        }
        let rest = self.thinking.end();
        self.text.add(&rest);
        let mut round = Round::new(model);
        round.text = self.text.finished();
        round.usage = self.usage;
        for call in self.calls {
            let arguments = match call.arguments.trim() {
                "" => "{}".into(),
                _ => call.arguments,
            };
            // An id of our own: small servers begin to count again in every round.
            let id = Uuid::new_v4().to_string();
            round.add_call(&id.into(), &call.name.into(), arguments)?;
        }
        if let Some((field, thoughts)) = self.thoughts.filter(|_| !round.tool_calls.is_empty()) {
            round.items.push(json!({ field: thoughts }));
        }
        round.finished()
    }
}

/// Takes out the thoughts that some servers leave at the beginning of the text.
#[derive(Default)]
struct Thinking {
    waiting: String,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Beginning,
    Thinks,
    /// Only empty lines have come since then.
    HasThought,
    Speaks,
}

impl Thinking {
    /// What of it is said to the teacher.
    fn pass(&mut self, text: &str) -> String {
        if matches!(self.state, State::Speaks) {
            return text.into();
        }
        self.waiting.push_str(text);
        if matches!(self.state, State::Beginning) {
            let begun = self.waiting.trim_start();
            if begun.starts_with(THINKS) {
                self.state = State::Thinks;
            } else if THINKS.starts_with(begun) {
                return String::new();
            } else {
                self.state = State::Speaks;
                return std::mem::take(&mut self.waiting);
            }
        }
        if matches!(self.state, State::Thinks) {
            let Some((_, said)) = self.waiting.split_once(HAS_THOUGHT) else {
                return String::new();
            };
            self.waiting = said.into();
            self.state = State::HasThought;
        }
        let said = self.waiting.trim_start().to_owned();
        self.waiting.clear();
        if !said.is_empty() {
            self.state = State::Speaks;
        }
        said
    }

    /// What was still waiting at the end, if it is not a thought.
    fn end(&mut self) -> String {
        match self.state {
            State::Beginning => std::mem::take(&mut self.waiting).trim().to_owned(),
            State::Thinks | State::HasThought | State::Speaks => String::new(),
        }
    }
}

/// These servers have no common words for their errors, so only what is said clearly counts.
fn classify(refusal: &Refusal) -> Problem {
    let says = |words: &[&str]| words.iter().any(|word| refusal.all.contains(word));
    let too_long = says(&["context", "prompt", "input"])
        && says(&[
            "exceed",
            "too long",
            "too large",
            "maximum context",
            "longer than",
        ]);
    let no_tools = says(&["tool"])
        && says(&[
            "not support",
            "unsupported",
            "no endpoints",
            "tool-call-parser",
            "--jinja",
        ]);
    match refusal.status {
        401 | 403 => Problem::KeyRejected,
        402 => Problem::CreditsUsedUp,
        429 => Problem::RateLimited,
        413 => Problem::TooLong,
        _ if no_tools => Problem::NoToolCalls,
        _ if too_long => Problem::TooLong,
        404 => Problem::ModelUnavailable,
        400 if says(&["model"]) && says(&["not found", "does not exist", "invalid model"]) => {
            Problem::ModelUnavailable
        }
        408 | 500.. => Problem::Overloaded,
        _ => Problem::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_understood_however_it_was_copied() {
        for (copied, meant) in [
            ("localhost:11434", "http://localhost:11434/v1"),
            (" http://localhost:1234/ ", "http://localhost:1234/v1"),
            ("192.168.1.5:8080/v1/", "http://192.168.1.5:8080/v1"),
            (
                "https://ki.example/api/v1/chat/completions",
                "https://ki.example/api/v1",
            ),
        ] {
            assert_eq!(base(copied).as_deref(), Some(meant), "{copied}");
        }
        for wrong in [
            "",
            "ftp://ki.example",
            "https://a:b@ki.example",
            "https://ki.example/v1?key=1",
        ] {
            assert_eq!(base(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn thoughts_at_the_beginning_are_left_out_however_they_are_cut() {
        let said = |pieces: &[&str]| {
            let mut thinking = Thinking::default();
            let mut said: String = pieces.iter().map(|piece| thinking.pass(piece)).collect();
            said += &thinking.end();
            said
        };
        let whole = "\n<think>Hm, a < b.</think>\n\nHallo <think>";
        for split in 1..whole.len() {
            let (head, tail) = whole.split_at(split);
            assert_eq!(said(&[head, tail]), "Hallo <think>", "{split}");
        }
        assert_eq!(said(&["<", "b>Hallo"]), "<b>Hallo");
        assert_eq!(said(&["<"]), "<");
        assert_eq!(said(&["<think>Hm"]), "");
    }
}
