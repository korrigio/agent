//! The connections against simulated services on this computer.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::chat::Said;
use super::http::{LOGGED, Limits};
use super::*;
use crate::key_store::Memory;

fn refresh_token(keys: &Memory) -> Value {
    let kept = keys.get("chatgpt").expect("a stored sign-in");
    serde_json::from_str::<Value>(&kept).unwrap()["refresh_token"].clone()
}

#[derive(Clone)]
enum Answer {
    Json(u16, Value),
    /// Pieces of an answer, and how it ends.
    Stream(Vec<String>, End),
    /// HTTP 403, but its text never comes.
    SilentRefusal,
    /// Answers only after this was notified.
    After(Arc<Notify>, Box<Answer>),
    /// With these headers.
    With(Vec<(&'static str, &'static str)>, Box<Answer>),
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Complete,
    Lost,
    Silent,
}

#[derive(Clone, Debug)]
struct Seen {
    path: String,
    headers: HeaderMap,
    body: String,
}

impl Seen {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn form(&self) -> HashMap<String, String> {
        let form = url::form_urlencoded::parse(self.body.as_bytes());
        form.into_owned().collect()
    }

    fn bearer(&self) -> &str {
        self.headers["authorization"].to_str().unwrap()
    }
}

#[derive(Default)]
struct Script {
    answers: Mutex<HashMap<String, VecDeque<Answer>>>,
    seen: Mutex<Vec<Seen>>,
}

/// All services on this computer. They answer in the order of the script and note every request.
struct Simulated {
    ai: Arc<Ai>,
    keys: Arc<Memory>,
    script: Arc<Script>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Simulated {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn answer(script: State<Arc<Script>>, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let path = uri.path().to_owned();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let seen = Seen {
        path: uri.to_string(),
        headers,
        body,
    };
    script.seen.lock().unwrap().push(seen);
    let next = {
        let mut answers = script.answers.lock().unwrap();
        answers.get_mut(&path).and_then(VecDeque::pop_front)
    };
    let mut next = next.unwrap_or(Answer::Json(410, json!("nothing planned")));
    if let Answer::After(notify, answer) = next {
        notify.notified().await;
        next = *answer;
    }
    let mut more = Vec::new();
    if let Answer::With(headers, answer) = next {
        more = headers;
        next = *answer;
    }
    let mut response = match next {
        Answer::Json(status, body) => Response::builder()
            .status(StatusCode::from_u16(status).unwrap())
            .header("x-request-id", "request-7")
            .body(Body::from(body.to_string()))
            .unwrap(),
        Answer::Stream(pieces, end) => {
            let (sender, receiver) = mpsc::channel::<Result<String, std::io::Error>>(1);
            tokio::spawn(async move {
                for piece in pieces {
                    let _ = sender.send(Ok(piece)).await;
                }
                match end {
                    End::Complete => {}
                    End::Lost => {
                        // The pieces before have to arrive first.
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        let _ = sender.send(Err(std::io::Error::other("lost"))).await;
                    }
                    End::Silent => sender.closed().await,
                }
            });
            let pieces = futures_util::stream::unfold(receiver, async |mut receiver| {
                Some((receiver.recv().await?, receiver))
            });
            Response::new(Body::from_stream(pieces))
        }
        Answer::SilentRefusal => {
            let never = futures_util::stream::pending::<Result<String, std::io::Error>>();
            let mut response = Response::new(Body::from_stream(never));
            *response.status_mut() = StatusCode::FORBIDDEN;
            response
        }
        Answer::After(..) | Answer::With(..) => unreachable!("first After, then With, each once"),
    };
    for (name, value) in more {
        let value = HeaderValue::from_static(value);
        response.headers_mut().insert(name, value);
    }
    response
}

const TOKEN: &str = "/token";
const REVOKE: &str = "/revoke";
const RESPONSES: &str = "/responses";
const GROK_CODE: &str = "/grok/code";
const GROK_TOKEN: &str = "/grok/token";
const GROK_REVOKE: &str = "/grok/revoke";
const GROK: &str = "/grok/responses";
const CONNECT: &str = "/models/gemini-4-neon:generateContent";
const NEON: &str = "/models/gemini-4-neon:streamGenerateContent";
const CONNECT_FREE: &str = "/models/gemini-helium:generateContent";
const GEMINI: &str = "/models/gemini-helium:streamGenerateContent";

/// What the key store has for a Gemini key.
fn gemini_entry(key: &str, free: bool) -> String {
    format!(r#"{{"key":"{key}","free":{free}}}"#)
}

/// What the key store has for a sign-in with Grok.
fn grok_entry(subject: &str) -> String {
    json!({
        "client_id": GROK_CLIENT, "subject": subject, "email": "lehrkraft@example.org", "refresh_token": "refresh-0",
    })
    .to_string()
}

const GROK_CLIENT: &str = "b1a00492-073a-47ea-816f-4c329264a828";

impl Simulated {
    async fn start() -> Self {
        Self::with(Limits::default()).await
    }

    async fn with(limits: Limits) -> Self {
        let script = Arc::new(Script::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new()
            .fallback(answer)
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(script.clone());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let keys = Arc::new(Memory::default());
        let endpoints = Endpoints::at(&origin);
        Self {
            ai: Arc::new(Ai::with(keys.clone(), endpoints, limits)),
            keys,
            script,
            server,
        }
    }

    /// With all accounts. The first rounds with ChatGPT and Grok need an access token.
    async fn connected() -> Self {
        Self::connected_with(Limits::default()).await
    }

    async fn connected_with(limits: Limits) -> Self {
        let simulated = Self::with(limits).await;
        let kept = json!({
            "client_id": "oaiapp_1",
            "subject": "user-1",
            "email": "lehrkraft@example.org",
            "refresh_token": "refresh-0",
        });
        simulated.keys.put("chatgpt", &kept.to_string());
        simulated
            .keys
            .put("gemini", &gemini_entry("gemini-key", false));
        simulated.plan(TOKEN, tokens(1));
        simulated.keys.put("grok", &grok_entry("user-3"));
        simulated.plan(GROK_TOKEN, tokens(1));
        simulated
    }

    fn plan(&self, path: &str, answer: Answer) {
        let mut answers = self.script.answers.lock().unwrap();
        answers.entry(path.into()).or_default().push_back(answer);
    }

    fn seen(&self, path: &str) -> Vec<Seen> {
        let seen = self.script.seen.lock().unwrap();
        let matching = seen.iter().filter(|seen| {
            let end = seen.path.strip_prefix(path);
            end.is_some_and(|end| end.is_empty() || end.starts_with('?'))
        });
        matching.cloned().collect()
    }

    /// One round with tools and web search. Also returns the text that arrived on the way.
    async fn ask(
        &self,
        service: Service,
        messages: &[Message],
    ) -> (Result<Round, Problem>, String) {
        self.ask_until(service, messages, &CancellationToken::new())
            .await
    }

    async fn ask_until(
        &self,
        service: Service,
        messages: &[Message],
        cancellation: &CancellationToken,
    ) -> (Result<Round, Problem>, String) {
        let choice = Choice::recommended(service);
        self.ask_with_choice(choice, messages, cancellation).await
    }

    /// One round with this model and thoroughness.
    async fn ask_for(&self, choice: Choice, messages: &[Message]) -> Result<Round, Problem> {
        let cancellation = CancellationToken::new();
        let asked = self.ask_with_choice(choice, messages, &cancellation);
        asked.await.0
    }

    async fn ask_with_choice(
        &self,
        choice: Choice,
        messages: &[Message],
        cancellation: &CancellationToken,
    ) -> (Result<Round, Problem>, String) {
        let tools = [run_python()];
        let request = Request {
            chat: CHAT,
            choice,
            instructions: "Du planst Unterricht.",
            messages,
            tools: &tools,
            web_search: true,
        };
        let mut arrived = String::new();
        let mut on_text = |text: &str| arrived.push_str(text);
        let round = self.ai.round(&request, &mut on_text, cancellation).await;
        (round, arrived)
    }
}

const CHAT: Uuid = Uuid::from_u128(7);
/// The services that everybody can connect.
const HOSTED: [Service; 3] = [Service::ChatGpt, Service::Gemini, Service::Grok];

fn path_of(service: Service) -> &'static str {
    match service {
        Service::Own => unreachable!("it has tests of its own"),
        Service::ChatGpt => RESPONSES,
        Service::Grok => GROK,
        Service::Gemini => GEMINI,
    }
}

fn run_python() -> Tool {
    Tool {
        name: "run_python".into(),
        description: "Runs Python.".into(),
        parameters: json!({ "type": "object", "properties": { "code": { "type": "string" } } }),
    }
}

fn question() -> Vec<Message> {
    vec![Message::Teacher("Plane eine Stunde zum Globus.".into())]
}

fn tokens(number: u32) -> Answer {
    Answer::Json(
        200,
        json!({
            "access_token": format!("access-{number}"),
            "refresh_token": format!("refresh-{number}"),
            "expires_in": 3600,
            "token_type": "Bearer",
        }),
    )
}

fn event(value: &Value) -> String {
    format!("data: {value}\n\n")
}

fn stream(events: &[Value]) -> Answer {
    Answer::Stream(events.iter().map(event).collect(), End::Complete)
}

fn delta(text: &str) -> Value {
    json!({ "type": "response.output_text.delta", "delta": text })
}

fn done(item: &Value) -> Value {
    json!({ "type": "response.output_item.done", "item": item })
}

fn completed() -> Value {
    let usage = json!({ "input_tokens": 120, "output_tokens": 30 });
    json!({ "type": "response.completed", "response": { "usage": usage } })
}

fn candidate(parts: &Value) -> Value {
    json!({ "candidates": [{ "content": { "role": "model", "parts": parts } }] })
}

fn stopped(parts: &Value, reason: &str) -> Value {
    let content = json!({ "role": "model", "parts": parts });
    json!({ "candidates": [{ "content": content, "finishReason": reason }] })
}

/// The beginning of an answer, and a whole one.
fn begin(service: Service, text: &str) -> Value {
    match service {
        Service::Own => unreachable!("it has tests of its own"),
        Service::ChatGpt | Service::Grok => delta(text),
        Service::Gemini => candidate(&json!([{ "text": text }])),
    }
}

fn whole(service: Service, text: &str) -> Answer {
    match service {
        Service::Own => unreachable!("it has tests of its own"),
        Service::ChatGpt | Service::Grok => stream(&[delta(text), completed()]),
        Service::Gemini => stream(&[stopped(&json!([{ "text": text }]), "STOP")]),
    }
}

/// A program of 2 MiB, longer than Studio's limit of 64 KiB.
fn long_program() -> String {
    "print('Längengrad')\n".repeat(110_000)
}

#[tokio::test]
async fn chatgpt_searches_calls_a_tool_and_reads_its_picture() {
    let simulated = Simulated::connected().await;
    let arguments = json!({ "code": long_program() }).to_string();
    let reasoning =
        json!({ "type": "reasoning", "id": "rs_1", "encrypted_content": "e", "summary": [] });
    let search = json!({ "type": "web_search_call", "id": "ws_1", "action": { "type": "search" } });
    let message = json!({
        "type": "message", "id": "msg_1", "role": "assistant",
        "content": [{ "type": "output_text", "text": "Laut Lehrplan gilt das.", "annotations": [
            { "type": "url_citation", "url": "https://lehrplan.example/8", "title": "Lehrplan" },
            { "type": "url_citation", "url": "https://lehrplan.example/8", "title": "Lehrplan" },
            { "type": "url_citation", "url": "javascript:alert(1)", "title": "Falle" },
        ] }],
    });
    let call = json!({
        "type": "function_call", "id": "fc_1", "call_id": "call_1", "namespace": "app",
        "name": "run_python", "arguments": arguments,
    });
    let mut finished = message.clone();
    finished["status"] = "completed".into();
    let added = json!({ "type": "response.output_item.added", "item": {} });
    simulated.plan(
        RESPONSES,
        stream(&[
            json!({ "type": "response.created", "response": {} }),
            added.clone(),
            delta("Ich suche."),
            done(&reasoning),
            done(&search),
            added,
            delta("Laut "),
            delta("Lehrplan \u{E200}ci"),
            delta("te\u{E202}turn1view0\u{E201}."),
            done(&finished),
            done(&call),
            completed(),
        ]),
    );
    let (round, arrived) = simulated.ask(Service::ChatGpt, &question()).await;
    let round = round.unwrap();
    assert_eq!(round.text, "Ich suche.\n\nLaut Lehrplan.");
    assert_eq!(arrived, round.text);
    let expected = ToolCall {
        id: "call_1".into(),
        name: "run_python".into(),
        arguments,
    };
    assert!(round.tool_calls == [expected]);
    let source = Source {
        title: "Lehrplan".into(),
        url: "https://lehrplan.example/8".into(),
    };
    assert_eq!(round.sources, [source]);
    assert_eq!(
        (round.usage.input, round.usage.output),
        (Some(120), Some(30))
    );

    // The chat is stored in between, and the answer goes back with the result of the tool.
    let result = ToolResult {
        problem: None,
        call: "call_1".into(),
        tool: "run_python".into(),
        text: "Seite 1".into(),
        pictures: vec![Picture::new(PictureFormat::Png, b"png")],
    };
    let mut messages = question();
    messages.extend([Message::Model(round), Message::ToolResult(result)]);
    let stored = serde_json::to_string(&messages).unwrap();
    let messages: Vec<Message> = serde_json::from_str(&stored).unwrap();
    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Fertig."));
    let (round, _) = simulated.ask(Service::ChatGpt, &messages).await;
    assert_eq!(round.unwrap().text, "Fertig.");

    let requests = simulated.seen(RESPONSES);
    let tools = json!([
        { "type": "web_search" },
        { "type": "namespace", "name": "app", "description": "Work with the teacher's files.", "tools": [{
            "type": "function", "name": "run_python", "description": "Runs Python.",
            "parameters": run_python().parameters, "strict": false,
        }] },
    ]);
    let first = requests[0].json();
    let instructions = json!({ "role": "developer", "content": "Du planst Unterricht." });
    let teacher = json!({ "role": "user", "content": "Plane eine Stunde zum Globus." });
    assert_eq!(
        first,
        json!({
            "model": "gpt-6.3-astra", "reasoning": { "effort": "medium" }, "input": [instructions, teacher], "store": false, "stream": true,
            "include": ["reasoning.encrypted_content"], "prompt_cache_key": CHAT, "tools": tools,
        })
    );
    for request in &requests {
        assert_eq!(request.bearer(), "Bearer access-1");
        assert_eq!(request.headers["session-id"], CHAT.to_string().as_str());
        assert_eq!(request.headers["thread-id"], CHAT.to_string().as_str());
    }
    let output = json!([
        { "type": "input_text", "text": "Seite 1" },
        { "type": "input_image", "image_url": "data:image/png;base64,cG5n" },
    ]);
    let output = json!({ "type": "function_call_output", "call_id": "call_1", "output": output });
    let sent = json!([
        instructions,
        teacher,
        reasoning,
        search,
        message,
        call,
        output
    ]);
    assert!(requests[1].json()["input"] == sent);
}

#[tokio::test]
async fn gemini_searches_calls_tools_and_reads_their_pictures() {
    let simulated = Simulated::connected().await;
    let code = long_program();
    let search = json!({ "toolCall": { "toolType": "GOOGLE_SEARCH_WEB", "id": "s1" }, "thoughtSignature": "a" });
    let found = json!({
        "toolResponse": { "id": "s1", "response": { "search_suggestions": "<b>Globus</b>" } },
        "thoughtSignature": "b",
    });
    let call = json!({
        "functionCall": { "id": "c1", "name": "run_python", "args": { "code": code } },
        "thoughtSignature": "c",
    });
    let second = json!({ "functionCall": { "id": "c2", "name": "run_python" } });
    let mut last = stopped(&json!([{ "text": "", "thoughtSignature": "d" }]), "STOP");
    last["candidates"][0]["groundingMetadata"] = json!({ "groundingChunks": [
        { "web": { "uri": "https://lehrplan.example/8", "title": "Lehrplan" } },
        { "web": { "uri": "file:///etc/passwd", "title": "Falle" } },
    ] });
    last["usageMetadata"] = json!({ "promptTokenCount": 90, "candidatesTokenCount": 12 });
    simulated.plan(
        GEMINI,
        stream(&[
            candidate(&json!([{ "text": "Ich " }])),
            candidate(&json!([{ "text": "suche." }, { "text": "geheim", "thought": true }])),
            candidate(&json!([search, found])),
            candidate(&json!([{ "text": "Gefunden." }, call, second])),
            last,
        ]),
    );
    let (round, arrived) = simulated.ask(Service::Gemini, &question()).await;
    let round = round.unwrap();
    assert_eq!(round.text, "Ich suche.\n\nGefunden.");
    assert_eq!(arrived, round.text);
    let calls: Vec<_> = round
        .tool_calls
        .iter()
        .map(|call| (call.id.as_str(), call.arguments.clone()))
        .collect();
    assert!(
        calls
            == [
                ("c1", json!({ "code": code }).to_string()),
                ("c2", "{}".into())
            ]
    );
    assert_eq!(round.search_suggestions.as_deref(), Some("<b>Globus</b>"));
    assert_eq!(round.sources.len(), 1);
    assert_eq!(
        (round.usage.input, round.usage.output),
        (Some(90), Some(12))
    );

    let result = |call: &str, pictures| {
        Message::ToolResult(ToolResult {
            problem: None,
            call: call.into(),
            tool: "run_python".into(),
            text: "Seite 1".into(),
            pictures,
        })
    };
    let picture = Picture::new(PictureFormat::Jpeg, b"jpg");
    let mut messages = question();
    messages.extend([
        Message::Model(round),
        result("c1", vec![picture]),
        result("c2", vec![]),
    ]);
    messages.push(Message::Teacher("Und kürzer.".into()));
    simulated.plan(GEMINI, whole(Service::Gemini, "Fertig."));
    let (round, _) = simulated.ask(Service::Gemini, &messages).await;
    assert_eq!(round.unwrap().text, "Fertig.");

    let requests = simulated.seen(GEMINI);
    let teacher = json!({ "role": "user", "parts": [{ "text": "Plane eine Stunde zum Globus." }] });
    let tools = json!([
        { "googleSearch": {} },
        { "functionDeclarations": [{
            "name": "run_python", "description": "Runs Python.",
            "parametersJsonSchema": run_python().parameters,
        }] },
    ]);
    assert_eq!(
        requests[0].json(),
        json!({
            "systemInstruction": { "parts": [{ "text": "Du planst Unterricht." }] },
            "contents": [teacher], "tools": tools,
            "generationConfig": { "thinkingConfig": { "thinkingLevel": "medium" } },
            "toolConfig": { "includeServerSideToolInvocations": true },
        })
    );
    assert_eq!(requests[0].path, format!("{GEMINI}?alt=sse"));
    assert_eq!(requests[0].headers["x-goog-api-key"], "gemini-key");
    // Everything goes back as it came, and both results lie in one content.
    let model = json!({ "role": "model", "parts": [
        { "text": "Ich suche." }, { "text": "geheim", "thought": true }, search, found,
        { "text": "Gefunden." }, call, second, { "text": "", "thoughtSignature": "d" },
    ] });
    let answered =
        |id: &str| json!({ "id": id, "name": "run_python", "response": { "output": "Seite 1" } });
    let mut with_picture = answered("c1");
    with_picture["parts"] = json!([{ "inlineData": { "mimeType": "image/jpeg", "data": "anBn" } }]);
    let results = json!({ "role": "user", "parts": [
        { "functionResponse": with_picture }, { "functionResponse": answered("c2") },
    ] });
    let shorter = json!({ "role": "user", "parts": [{ "text": "Und kürzer." }] });
    assert!(requests[1].json()["contents"] == json!([teacher, model, results, shorter]));
}

#[tokio::test]
async fn without_tools_and_search_nothing_of_them_is_sent() {
    let simulated = Simulated::connected().await;
    for service in HOSTED {
        simulated.plan(path_of(service), whole(service, "Ja."));
        let messages = question();
        let request = Request {
            chat: CHAT,
            choice: Choice::recommended(service),
            instructions: "Kurz.",
            messages: &messages,
            tools: &[],
            web_search: false,
        };
        let cancellation = CancellationToken::new();
        let round = simulated
            .ai
            .round(&request, &mut |_| {}, &cancellation)
            .await;
        assert_eq!(round.unwrap().text, "Ja.");
        let sent = simulated.seen(path_of(service))[0].json();
        assert!(sent.get("tools").is_none() && sent.get("toolConfig").is_none());
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Only {
    Search,
    Tool,
}

/// Asks with either the web search or the app's tool.
async fn ask_with(simulated: &Simulated, service: Service, with: Only) -> Result<Round, Problem> {
    let tools = [run_python()];
    let messages = question();
    let request = Request {
        chat: CHAT,
        choice: Choice::recommended(service),
        instructions: "Kurz.",
        messages: &messages,
        tools: if with == Only::Tool { &tools } else { &[] },
        web_search: with == Only::Search,
    };
    let cancellation = CancellationToken::new();
    let ai = &simulated.ai;
    ai.round(&request, &mut |_| {}, &cancellation).await
}

#[tokio::test]
async fn tools_and_search_also_work_alone() {
    let simulated = Simulated::connected().await;
    for service in HOSTED {
        for with in [Only::Search, Only::Tool] {
            simulated.plan(path_of(service), whole(service, "Ja."));
            ask_with(&simulated, service, with).await.unwrap();
        }
    }
    let sent = |path: &str| {
        simulated
            .seen(path)
            .iter()
            .map(Seen::json)
            .collect::<Vec<_>>()
    };
    let chatgpt = sent(RESPONSES);
    assert_eq!(chatgpt[0]["tools"], json!([{ "type": "web_search" }]));
    assert_eq!(chatgpt[1]["tools"][0]["type"], "namespace");
    assert_eq!(chatgpt[1]["tools"].as_array().unwrap().len(), 1);
    let gemini = sent(GEMINI);
    assert_eq!(gemini[0]["tools"], json!([{ "googleSearch": {} }]));
    assert_eq!(
        gemini[0]["toolConfig"]["includeServerSideToolInvocations"],
        true
    );
    assert_eq!(gemini[1]["tools"].as_array().unwrap().len(), 1);
    assert!(gemini[1]["tools"][0].get("functionDeclarations").is_some());
    assert!(gemini[1].get("toolConfig").is_none());
}

/// The service gets back what it wrote, everybody else a text without its marks.
#[tokio::test]
async fn the_marks_for_sources_stay_in_what_goes_back_to_chatgpt() {
    let simulated = Simulated::connected().await;
    let mark = "\u{E200}cite\u{E202}turn1view0\u{E201}";
    let call = json!({
        "type": "function_call", "call_id": "c", "name": "write",
        "arguments": json!({ "text": format!("Laut Lehrplan {mark}.") }).to_string(),
    });
    let added = json!({ "type": "response.output_item.added", "item": {} });
    simulated.plan(
        RESPONSES,
        stream(&[
            delta("Ich suche  "),
            added.clone(),
            delta("Das gilt \u{E200}cite\u{E202}turn"),
            added,
            delta("Ende "),
            done(&call),
            completed(),
        ]),
    );
    let (round, arrived) = simulated.ask(Service::ChatGpt, &question()).await;
    let round = round.unwrap();
    assert_eq!(round.text, "Ich suche  \n\nDas gilt\n\nEnde ");
    assert_eq!(arrived, round.text);
    let written = json!({ "text": "Laut Lehrplan." }).to_string();
    assert_eq!(round.tool_calls[0].arguments, written);

    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Fertig."));
    let messages = [question(), vec![Message::Model(round)]].concat();
    simulated.ask(Service::ChatGpt, &messages).await.0.unwrap();
    let sent = simulated.seen(RESPONSES)[1].json();
    assert_eq!(sent["input"].as_array().unwrap().last(), Some(&call));
}

#[tokio::test]
async fn a_tool_call_without_arguments_has_an_empty_object() {
    let simulated = Simulated::connected().await;
    let mut call =
        json!({ "type": "function_call", "call_id": "c", "name": "list", "arguments": "" });
    let empty = call.clone();
    call.as_object_mut().unwrap().remove("arguments");
    for item in [empty, call] {
        simulated.plan(RESPONSES, stream(&[done(&item), completed()]));
        let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
        assert_eq!(round.unwrap().tool_calls[0].arguments, "{}");
    }
}

#[tokio::test]
async fn a_refusal_is_about_the_search_only_if_it_was_asked_for() {
    let simulated = Simulated::connected().await;
    let tools = openai("subscription_sharing_unsupported_capability", "tools[0]");
    let search = google("INVALID_ARGUMENT", "search is not supported.", "");
    let refused = json!({ "code": "invalid-argument", "error": "web_search is not supported" });
    for (service, body) in [
        (Service::ChatGpt, tools),
        (Service::Gemini, search),
        (Service::Grok, refused),
    ] {
        for (with, problem) in [
            (Only::Search, Problem::SearchUnavailable),
            (Only::Tool, Problem::Failed),
        ] {
            simulated.plan(path_of(service), Answer::Json(400, body.clone()));
            assert_eq!(ask_with(&simulated, service, with).await, Err(problem));
        }
    }
}

#[tokio::test]
async fn an_answer_that_does_not_come_to_its_end_is_no_answer() {
    let limits = Limits {
        event: 1000,
        stream: 3000,
        silence: Duration::from_millis(700),
    };
    let simulated = Simulated::connected_with(limits).await;
    for service in HOSTED {
        let first = event(&begin(service, "Halb"));
        let long = event(&begin(service, &"x".repeat(1000)));
        let many = vec![event(&begin(service, &"x".repeat(500))); 7];
        for (pieces, end, problem) in [
            (vec![first.clone()], End::Lost, Problem::Unreachable),
            (vec![first.clone()], End::Silent, Problem::Unreachable),
            (vec![first.clone()], End::Complete, Problem::Unreachable),
            (vec![first.clone(), long], End::Silent, Problem::Failed),
            (many, End::Silent, Problem::Failed),
            (vec!["data: {\n\n".into()], End::Silent, Problem::Failed),
        ] {
            simulated.plan(path_of(service), Answer::Stream(pieces, end));
            let (round, arrived) = simulated.ask(service, &question()).await;
            assert_eq!(round, Err(problem), "{service:?}");
            assert!(problem == Problem::Failed || arrived == "Halb");
        }
    }
}

#[tokio::test]
async fn gemini_is_complete_after_its_last_word_even_if_the_connection_is_lost() {
    let simulated = Simulated::connected().await;
    let last = event(&stopped(&json!([{ "text": "Ganz." }]), "STOP"));
    simulated.plan(GEMINI, Answer::Stream(vec![last], End::Lost));
    let (round, _) = simulated.ask(Service::Gemini, &question()).await;
    assert_eq!(round.unwrap().text, "Ganz.");
}

#[tokio::test]
async fn a_service_that_cannot_be_reached_is_told_apart() {
    let simulated = Simulated::connected().await;
    simulated.server.abort();
    // The port is free again as soon as the server is gone.
    tokio::time::sleep(Duration::from_millis(100)).await;
    for service in HOSTED {
        let (round, _) = simulated.ask(service, &question()).await;
        assert_eq!(round, Err(Problem::Unreachable), "{service:?}");
    }
    assert_eq!(
        simulated.ai.connect_gemini("key").await,
        Err(Problem::Unreachable)
    );
    assert_eq!(
        simulated.keys.get("gemini"),
        Some(gemini_entry("gemini-key", false))
    );
}

#[tokio::test]
async fn cancelling_ends_a_round_at_once() {
    let simulated = Simulated::connected().await;
    for service in HOSTED {
        let pieces = vec![event(&begin(service, "Halb"))];
        for answer in [
            Answer::Stream(pieces, End::Silent),
            Answer::SilentRefusal,
            Answer::After(Arc::default(), Box::new(whole(service, "Nie."))),
        ] {
            simulated.plan(path_of(service), answer);
            let cancellation = CancellationToken::new();
            let later = cancellation.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(200)).await;
                later.cancel();
            });
            let messages = question();
            let round = simulated.ask_until(service, &messages, &cancellation);
            let (round, _) = tokio::time::timeout(Duration::from_secs(5), round)
                .await
                .unwrap();
            assert_eq!(round, Err(Problem::Cancelled), "{service:?}");
        }
    }
}

const MODELS: [Model; 6] = [
    Model::Astra,
    Model::Sol,
    Model::Helium,
    Model::Neon,
    Model::Grok46,
    Model::Grok47,
];

fn path_of_model(model: Model) -> &'static str {
    match model {
        Model::Neon => NEON,
        other => path_of(other.service()),
    }
}

#[tokio::test]
async fn each_model_is_asked_with_the_chosen_level() {
    let simulated = Simulated::connected().await;
    let names = [
        "gpt-6.3-astra",
        "gpt-6.2-sol",
        "gemini-helium",
        "gemini-4-neon",
        "grok-4.6",
        "grok-4.7",
    ];
    for (model, name) in MODELS.into_iter().zip(names) {
        for (effort, level) in [
            (Effort::Fast, "low"),
            (Effort::Balanced, "medium"),
            (Effort::Thorough, "high"),
        ] {
            let path = path_of_model(model);
            simulated.plan(path, whole(model.service(), "Ja."));
            let choice = Choice { model, effort };
            let round = simulated.ask_for(choice, &question()).await;
            assert_eq!(round.unwrap().model, name);
            let sent = simulated.seen(path).pop().unwrap().json();
            let place = match model.service() {
                Service::Own => unreachable!("it has tests of its own"),
                Service::ChatGpt | Service::Grok => {
                    assert_eq!(sent["model"], name);
                    "/reasoning/effort"
                }
                Service::Gemini => "/generationConfig/thinkingConfig/thinkingLevel",
            };
            assert_eq!(sent.pointer(place).unwrap(), level, "{name}");
        }
    }
}

/// Signs that only the service that wrote them can read.
const SECRETS: [&str; 4] = [
    "secret-thought",
    "secret-search",
    "secret-id",
    "secret-html",
];

/// An answer with thoughts, a search, a text and two calls, the second one with arguments that are no JSON if the service
/// can write that.
fn busy(service: Service) -> Answer {
    let [thought, search, id, html] = SECRETS;
    match service {
        Service::Own => unreachable!("it has tests of its own"),
        Service::ChatGpt | Service::Grok => {
            let call = |number: u32, arguments: &str| {
                let mut call = json!({
                    "type": "function_call", "id": format!("{id}-{number}"), "call_id": format!("c{number}"),
                    "name": "run_python", "arguments": arguments,
                });
                if service == Service::ChatGpt {
                    call["namespace"] = "app".into();
                }
                done(&call)
            };
            let content = json!([{ "type": "output_text", "text": "Ich rechne." }]);
            stream(&[
                done(&json!({ "type": "reasoning", "id": id, "encrypted_content": thought })),
                done(&json!({ "type": "web_search_call", "id": search })),
                delta("Ich rechne."),
                done(
                    &json!({ "type": "message", "id": id, "role": "assistant", "content": content }),
                ),
                call(1, r#"{"code":"1"}"#),
                call(2, "{ half"),
                completed(),
            ])
        }
        Service::Gemini => {
            let found = json!({ "id": search, "response": { "search_suggestions": html } });
            let call = |number: u32| json!({ "id": format!("c{number}"), "name": "run_python", "args": { "code": "1" } });
            stream(&[stopped(
                &json!([
                    { "text": thought, "thought": true },
                    { "toolCall": { "id": search }, "thoughtSignature": thought },
                    { "toolResponse": found, "thoughtSignature": thought },
                    { "text": "Ich rechne." },
                    { "functionCall": call(1), "thoughtSignature": thought },
                    { "functionCall": call(2) },
                ]),
                "STOP",
            )])
        }
    }
}

/// A model that takes over in the middle of a task gets what was said, called and found out, in the form of its own service,
/// and nothing that only the model before can read. That one gets its own round back as it was.
#[tokio::test]
async fn another_model_gets_the_steps_in_its_own_form() {
    let simulated = Simulated::connected().await;
    let ask = async |model: Model, messages: &[Message]| {
        let effort = Effort::Balanced;
        let round = simulated.ask_for(Choice { model, effort }, messages).await;
        let sent = simulated.seen(path_of_model(model)).pop().unwrap().json();
        (round.unwrap(), sent)
    };
    for from in MODELS {
        simulated.plan(path_of_model(from), busy(from.service()));
        let (round, _) = ask(from, &question()).await;
        let own = round.items.clone();
        let result = |call: &str, pictures| {
            Message::ToolResult(ToolResult {
                problem: None,
                call: call.into(),
                tool: "run_python".into(),
                text: "Seite 1".into(),
                pictures,
            })
        };
        let mut messages = question();
        messages.extend([
            Message::Model(round),
            result("c1", vec![Picture::new(PictureFormat::Png, b"png")]),
            result("c2", vec![]),
        ]);
        // As it is stored.
        let stored = serde_json::to_string(&messages).unwrap();
        let messages: Vec<Message> = serde_json::from_str(&stored).unwrap();
        for to in MODELS {
            simulated.plan(path_of_model(to), whole(to.service(), "Fertig."));
            let (_, sent) = ask(to, &messages).await;
            let steps = match to.service() {
                Service::Own => unreachable!("it has tests of its own"),
                Service::ChatGpt | Service::Grok => &sent["input"].as_array().unwrap()[2..],
                Service::Gemini => &sent["contents"].as_array().unwrap()[1..],
            };
            if from == to {
                match to.service() {
                    Service::Own => unreachable!("it has tests of its own"),
                    Service::ChatGpt | Service::Grok => assert_eq!(steps[..own.len()], own),
                    Service::Gemini => assert_eq!(steps[0]["parts"], json!(own)),
                }
                continue;
            }
            let text = sent.to_string();
            for secret in SECRETS {
                assert!(!text.contains(secret), "{from:?} to {to:?}: {text}");
            }
            let is_broken = from.service() != Service::Gemini;
            let expected = match to.service() {
                Service::Own => unreachable!("it has tests of its own"),
                Service::ChatGpt | Service::Grok => {
                    let second = if is_broken {
                        "{ half"
                    } else {
                        r#"{"code":"1"}"#
                    };
                    let call = |id: &str, arguments: &str| {
                        let mut call = json!({
                            "type": "function_call", "call_id": id, "name": "run_python", "arguments": arguments,
                        });
                        if to.service() == Service::ChatGpt {
                            call["namespace"] = "app".into();
                        }
                        call
                    };
                    let picture = json!([
                        { "type": "input_text", "text": "Seite 1" },
                        { "type": "input_image", "image_url": "data:image/png;base64,cG5n" },
                    ]);
                    json!([
                        { "role": "assistant", "content": "Ich rechne." },
                        call("c1", r#"{"code":"1"}"#),
                        call("c2", second),
                        { "type": "function_call_output", "call_id": "c1", "output": picture },
                        { "type": "function_call_output", "call_id": "c2", "output": "Seite 1" },
                    ])
                }
                Service::Gemini => {
                    let second = if is_broken {
                        json!({})
                    } else {
                        json!({ "code": "1" })
                    };
                    let answered = |id: &str| json!({ "id": id, "name": "run_python", "response": { "output": "Seite 1" } });
                    let mut first = answered("c1");
                    first["parts"] =
                        json!([{ "inlineData": { "mimeType": "image/png", "data": "cG5n" } }]);
                    json!([
                        { "role": "model", "parts": [
                            { "text": "Ich rechne." },
                            {
                                "functionCall": { "id": "c1", "name": "run_python", "args": { "code": "1" } },
                                "thoughtSignature": "skip_thought_signature_validator",
                            },
                            { "functionCall": { "id": "c2", "name": "run_python", "args": second } },
                        ] },
                        { "role": "user", "parts": [
                            { "functionResponse": first }, { "functionResponse": answered("c2") },
                        ] },
                    ])
                }
            };
            assert_eq!(json!(steps), expected, "{from:?} to {to:?}");
        }
    }
}

/// A long chat is shortened by this size.
#[tokio::test]
async fn a_round_without_its_own_items_counts_as_what_is_sent_for_it() {
    assert_eq!(Round::only_text("Fertig.").sent_chars(), 7);
    let mut round = Round::only_text("Ich rechne.");
    let call = json!("c1");
    round.add_call(&call, &call, "{}".into()).unwrap();
    assert_eq!(round.sent_chars(), 13);
    round.items.push(json!("x".repeat(98)));
    assert_eq!(round.sent_chars(), 100);
}

/// Before there was a choice, a round only named its service, and nobody knows its model any more.
#[tokio::test]
async fn rounds_from_before_the_choice_can_be_read_by_every_model() {
    let simulated = Simulated::connected().await;
    let round = |service: &str, item: Value| {
        let round = json!({
            "service": service, "text": "Ja.", "tool_calls": [], "sources": [], "search_suggestions": null,
            "usage": { "input": 1, "output": 1 }, "items": [item],
        });
        serde_json::from_value::<Message>(json!({ "Model": round })).unwrap()
    };
    let [thought, ..] = SECRETS;
    let mut messages = question();
    messages.extend([
        round("chatGpt", json!({ "encrypted_content": thought })),
        round(
            "gemini",
            json!({ "text": "Ja.", "thoughtSignature": thought }),
        ),
    ]);
    for model in MODELS {
        simulated.plan(path_of_model(model), whole(model.service(), "Fertig."));
        let effort = Effort::Balanced;
        let asked = simulated.ask_for(Choice { model, effort }, &messages).await;
        assert_eq!(asked.unwrap().text, "Fertig.");
        let sent = simulated.seen(path_of_model(model)).pop().unwrap().json();
        assert!(!sent.to_string().contains(thought));
        let (steps, expected) = match model.service() {
            Service::Own => unreachable!("it has tests of its own"),
            Service::ChatGpt | Service::Grok => (
                &sent["input"].as_array().unwrap()[2..],
                json!({ "role": "assistant", "content": "Ja." }),
            ),
            Service::Gemini => (
                &sent["contents"].as_array().unwrap()[1..],
                json!({ "role": "model", "parts": [{ "text": "Ja." }] }),
            ),
        };
        assert_eq!(steps, [expected.clone(), expected]);
    }
}

fn openai(code: &str, param: &str) -> Value {
    json!({ "error": { "code": code, "param": param, "message": "No." } })
}

#[tokio::test]
async fn refusals_of_chatgpt_are_told_apart() {
    let simulated = Simulated::connected().await;
    let unsupported = "subscription_sharing_unsupported_capability";
    for (status, body, problem) in [
        (
            429,
            openai("subscription_sharing_usage_limit_exceeded", ""),
            Problem::LimitReached,
        ),
        (429, openai("rate_limit_exceeded", ""), Problem::RateLimited),
        (429, json!({ "detail": "slow down" }), Problem::RateLimited),
        (
            403,
            openai("subscription_sharing_user_not_eligible", ""),
            Problem::NotEligible,
        ),
        (403, json!({ "detail": "region" }), Problem::NotEligible),
        (
            403,
            openai("subscription_sharing_route_not_supported", ""),
            Problem::Failed,
        ),
        (
            503,
            openai("subscription_sharing_usage_unavailable", ""),
            Problem::Overloaded,
        ),
        (502, json!("<html>"), Problem::Overloaded),
        (
            400,
            openai(unsupported, "tools[0]"),
            Problem::SearchUnavailable,
        ),
        (
            400,
            openai(unsupported, "tools[0].type"),
            Problem::SearchUnavailable,
        ),
        (
            403,
            json!({ "error": { "message": "web_search is disabled" } }),
            Problem::SearchUnavailable,
        ),
        (
            400,
            openai(unsupported, "reasoning.effort"),
            Problem::EffortUnavailable,
        ),
        (
            400,
            openai("unsupported_value", "reasoning"),
            Problem::EffortUnavailable,
        ),
        (400, openai(unsupported, "tools[1]"), Problem::Failed),
        (400, openai(unsupported, "model"), Problem::ModelUnavailable),
        (
            404,
            openai("model_not_found", "model"),
            Problem::ModelUnavailable,
        ),
        (400, openai("invalid_request", "input"), Problem::Failed),
        (
            400,
            openai("context_length_exceeded", "input"),
            Problem::TooLong,
        ),
        (413, json!("too large"), Problem::TooLong),
    ] {
        simulated.plan(RESPONSES, Answer::Json(status, body.clone()));
        let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
        assert_eq!(round, Err(problem), "{status} {body}");
    }
    let limit = json!({ "code": "subscription_sharing_usage_limit_exceeded", "message": "No." });
    let incomplete = |reason: &str| {
        let details = json!({ "incomplete_details": { "reason": reason } });
        json!({ "type": "response.incomplete", "response": details })
    };
    for (last, problem) in [
        (
            json!({ "type": "response.failed", "response": { "error": limit } }),
            Problem::LimitReached,
        ),
        (
            json!({ "type": "error", "code": "server_error", "message": "No." }),
            Problem::Overloaded,
        ),
        (
            json!({ "type": "error", "code": "invalid_value", "param": "reasoning.effort" }),
            Problem::EffortUnavailable,
        ),
        (
            json!({ "type": "error", "code": "invalid_value", "param": "model" }),
            Problem::ModelUnavailable,
        ),
        (incomplete("max_output_tokens"), Problem::CutOff),
        (incomplete("content_filter"), Problem::Blocked),
        (completed(), Problem::Failed),
        (
            done(&json!({ "type": "function_call", "name": "run_python" })),
            Problem::Failed,
        ),
    ] {
        simulated.plan(RESPONSES, stream(std::slice::from_ref(&last)));
        let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
        assert_eq!(round, Err(problem), "{last}");
    }
}

fn google(status: &str, message: &str, detail: &str) -> Value {
    let details = json!([{ "violations": [{ "quotaMetric": detail }], "reason": detail }]);
    json!({ "error": { "code": 400, "status": status, "message": message, "details": details } })
}

#[tokio::test]
async fn refusals_of_gemini_are_told_apart() {
    let simulated = Simulated::connected().await;
    let exhausted = |detail: &str| google("RESOURCE_EXHAUSTED", "Quota exceeded.", detail);
    let free = "generate_content_free_tier_requests";
    let searches = "generate_content_search_request_paid";
    for (status, body, problem) in [
        (429, exhausted(free), Problem::BillingNeeded),
        (429, exhausted(searches), Problem::SearchUnavailable),
        (
            429,
            exhausted("GenerateRequestsPerDayPerProject"),
            Problem::LimitReached,
        ),
        (
            429,
            exhausted("GenerateRequestsPerMinute"),
            Problem::RateLimited,
        ),
        (
            402,
            google("", "Your credits are used up.", ""),
            Problem::CreditsUsedUp,
        ),
        (
            400,
            google("INVALID_ARGUMENT", "API key not valid.", "API_KEY_INVALID"),
            Problem::KeyRejected,
        ),
        (
            400,
            google("FAILED_PRECONDITION", "Enable billing.", ""),
            Problem::BillingNeeded,
        ),
        (
            400,
            google("INVALID_ARGUMENT", "google_search is not supported.", ""),
            Problem::SearchUnavailable,
        ),
        (
            400,
            google("INVALID_ARGUMENT", "Bad field.", ""),
            Problem::Failed,
        ),
        (
            400,
            google(
                "INVALID_ARGUMENT",
                "Thinking level HIGH is not supported for this model.",
                "",
            ),
            Problem::EffortUnavailable,
        ),
        (
            400,
            google(
                "INVALID_ARGUMENT",
                "The input token count (9) exceeds the maximum number of tokens allowed (8).",
                "",
            ),
            Problem::TooLong,
        ),
        (413, google("", "Too large.", ""), Problem::TooLong),
        (
            403,
            google("PERMISSION_DENIED", "Key was reported as leaked.", ""),
            Problem::KeyRejected,
        ),
        (
            403,
            google(
                "PERMISSION_DENIED",
                "No.",
                "FREE_TIER_VERIFICATION_REQUIRED",
            ),
            Problem::BillingNeeded,
        ),
        (
            404,
            google("NOT_FOUND", "No model.", ""),
            Problem::ModelUnavailable,
        ),
        (
            503,
            google("UNAVAILABLE", "High demand.", ""),
            Problem::Overloaded,
        ),
    ] {
        simulated.plan(GEMINI, Answer::Json(status, body.clone()));
        let (round, _) = simulated.ask(Service::Gemini, &question()).await;
        assert_eq!(round, Err(problem), "{status} {body}");
    }
    for (last, problem) in [
        (
            stopped(&json!([{ "text": "Halb" }]), "MAX_TOKENS"),
            Problem::CutOff,
        ),
        (stopped(&json!([]), "SAFETY"), Problem::Blocked),
        (
            stopped(&json!([]), "MALFORMED_FUNCTION_CALL"),
            Problem::Failed,
        ),
        (stopped(&json!([]), "STOP"), Problem::Failed),
        (
            stopped(
                &json!([{ "functionCall": { "name": "run_python" } }]),
                "STOP",
            ),
            Problem::Failed,
        ),
        (
            json!({ "promptFeedback": { "blockReason": "SAFETY" } }),
            Problem::Blocked,
        ),
        (
            google("INVALID_ARGUMENT", "Unsupported thinking_level.", ""),
            Problem::EffortUnavailable,
        ),
        (
            json!([google("UNAVAILABLE", "High demand.", "")]),
            Problem::Overloaded,
        ),
    ] {
        simulated.plan(GEMINI, stream(std::slice::from_ref(&last)));
        let (round, _) = simulated.ask(Service::Gemini, &question()).await;
        assert_eq!(round, Err(problem), "{last}");
    }
}

#[tokio::test]
async fn a_new_refresh_token_is_stored_before_its_access_token_is_used() {
    let simulated = Simulated::connected().await;
    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Ja."));
    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Ja."));
    simulated
        .ask(Service::ChatGpt, &question())
        .await
        .0
        .unwrap();
    assert_eq!(refresh_token(&simulated.keys), "refresh-1");
    // The access token is still good for the next round.
    simulated
        .ask(Service::ChatGpt, &question())
        .await
        .0
        .unwrap();
    let exchanges = simulated.seen(TOKEN);
    assert_eq!(exchanges.len(), 1);
    let form = exchanges[0].form();
    assert_eq!(form["grant_type"], "refresh_token");
    assert_eq!(form["refresh_token"], "refresh-0");
    assert_eq!(form["client_id"], "oaiapp_1");
    assert_eq!(form["resource"], "https://api.openai.com/v1");
}

#[tokio::test]
async fn a_refresh_token_that_could_not_be_stored_is_stored_later() {
    let simulated = Simulated::connected().await;
    assert!(matches!(
        simulated.ai.accounts().await.chat_gpt,
        Account::Connected { .. }
    ));
    simulated.keys.locked.store(true, Ordering::SeqCst);
    let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
    assert_eq!(round, Err(Problem::KeyStore));
    assert!(simulated.seen(RESPONSES).is_empty());

    simulated.keys.locked.store(false, Ordering::SeqCst);
    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Ja."));
    simulated
        .ask(Service::ChatGpt, &question())
        .await
        .0
        .unwrap();
    assert_eq!(refresh_token(&simulated.keys), "refresh-1");
    assert_eq!(simulated.seen(TOKEN).len(), 1);
}

#[tokio::test]
async fn a_refused_access_token_is_replaced_once() {
    let simulated = Simulated::connected().await;
    simulated.plan(RESPONSES, Answer::Json(401, json!({ "detail": "expired" })));
    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Ja."));
    simulated.plan(TOKEN, tokens(2));
    simulated
        .ask(Service::ChatGpt, &question())
        .await
        .0
        .unwrap();
    let requests = simulated.seen(RESPONSES);
    assert_eq!(requests[0].bearer(), "Bearer access-1");
    assert_eq!(requests[1].bearer(), "Bearer access-2");

    // A second refusal is not about the token, and the sign-in stays.
    simulated.plan(TOKEN, tokens(3));
    for _ in 0..2 {
        simulated.plan(RESPONSES, Answer::Json(401, json!({ "detail": "no" })));
    }
    let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
    assert_eq!(round, Err(Problem::Failed));
    assert_eq!(simulated.seen(RESPONSES).len(), 4);
    assert_eq!(simulated.seen(TOKEN).len(), 3);
    assert_eq!(refresh_token(&simulated.keys), "refresh-3");
}

#[tokio::test]
async fn two_rounds_refused_with_the_same_token_refresh_it_once() {
    let simulated = Simulated::connected().await;
    let both_sent = Arc::new(Notify::new());
    for _ in 0..2 {
        let refusal = Answer::Json(401, json!({ "detail": "expired" }));
        simulated.plan(
            RESPONSES,
            Answer::After(both_sent.clone(), Box::new(refusal)),
        );
    }
    for _ in 0..2 {
        simulated.plan(RESPONSES, whole(Service::ChatGpt, "Ja."));
    }
    simulated.plan(TOKEN, tokens(2));
    simulated.plan(TOKEN, tokens(3));
    let messages = question();
    let release = async {
        while simulated.seen(RESPONSES).len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        both_sent.notify_waiters();
    };
    let (first, second, ()) = tokio::join!(
        simulated.ask(Service::ChatGpt, &messages),
        simulated.ask(Service::ChatGpt, &messages),
        release,
    );
    assert_eq!(
        (first.0.unwrap().text, second.0.unwrap().text),
        ("Ja.".into(), "Ja.".into())
    );
    // One for the start and one for both refusals.
    assert_eq!(simulated.seen(TOKEN).len(), 2);
}

#[tokio::test]
async fn a_cancelled_round_does_not_lose_the_new_refresh_token() {
    let simulated = Simulated::with(Limits::default()).await;
    simulated.keys.put(
        "chatgpt",
        r#"{"client_id":"oaiapp_1","subject":"user-1","email":null,"refresh_token":"refresh-0"}"#,
    );
    let answer = Arc::new(Notify::new());
    simulated.plan(TOKEN, Answer::After(answer.clone(), Box::new(tokens(1))));
    let cancellation = CancellationToken::new();
    let messages = question();
    let cancel = async {
        while simulated.seen(TOKEN).is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        cancellation.cancel();
    };
    let round = simulated.ask_until(Service::ChatGpt, &messages, &cancellation);
    let ((round, _), ()) = tokio::join!(round, cancel);
    assert_eq!(round, Err(Problem::Cancelled));
    answer.notify_one();
    // Waits for the exchange, which goes on.
    simulated.ai.accounts().await;
    assert_eq!(refresh_token(&simulated.keys), "refresh-1");
}

#[tokio::test]
async fn an_expired_sign_in_asks_for_a_new_one_and_other_refusals_do_not() {
    let simulated = Simulated::with(Limits::default()).await;
    let kept = r#"{"client_id":"oaiapp_1","subject":"user-1","email":"a@b.de","refresh_token":"refresh-0"}"#;
    simulated.keys.put("chatgpt", kept);
    simulated.plan(TOKEN, Answer::Json(500, json!("down")));
    simulated.plan(
        TOKEN,
        Answer::Json(401, json!({ "error": "invalid_client" })),
    );
    for problem in [Problem::Overloaded, Problem::Failed] {
        assert_eq!(
            simulated.ask(Service::ChatGpt, &question()).await.0,
            Err(problem)
        );
        assert_eq!(refresh_token(&simulated.keys), "refresh-0");
    }
    simulated.plan(
        TOKEN,
        Answer::Json(400, json!({ "error": { "code": "refresh_token_reused" } })),
    );
    for _ in 0..2 {
        let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
        assert_eq!(round, Err(Problem::SignInAgain));
    }
    assert_eq!(simulated.seen(TOKEN).len(), 3);
    assert_eq!(refresh_token(&simulated.keys), Value::Null);
    let expired = Account::Expired {
        email: Some("a@b.de".into()),
    };
    assert_eq!(simulated.ai.accounts().await.chat_gpt, expired);

    // The same person signs in again and stays the same client. Somebody else has to disconnect first.
    let other = browser("user-2", None);
    assert_eq!(
        sign_in(&simulated, other).await.0,
        Err(Problem::OtherAccount)
    );
    assert_eq!(simulated.ai.accounts().await.chat_gpt, expired);
    let (signed_in, address) = sign_in(&simulated, browser("user-1", None)).await;
    signed_in.unwrap();
    assert_eq!(address["client_id"], "oaiapp_1");
    assert!(!address.contains_key("agent_name_hint"));
    assert_eq!(refresh_token(&simulated.keys), "refresh-9");
}

/// What the browser does with the address: it answers to the app with these fields.
struct Browser {
    subject: &'static str,
    client_id: Option<&'static str>,
    scope: &'static str,
    /// Replaces the correct answer of the token endpoint.
    exchange: Option<Answer>,
    /// Replaces the correct fields of the way back.
    query: Option<Vec<(&'static str, &'static str)>>,
}

fn browser(subject: &'static str, client_id: Option<&'static str>) -> Browser {
    Browser {
        subject,
        client_id,
        scope: "openid email chatgpt.tokens.use.direct",
        exchange: None,
        query: None,
    }
}

/// Signs in with this browser. Also returns what the address contained.
async fn sign_in(
    simulated: &Simulated,
    browser: Browser,
) -> (Result<(), Problem>, HashMap<String, String>) {
    let mut opened = HashMap::new();
    let result = simulated
        .ai
        .sign_in(|address| {
            let address = url::Url::parse(address).unwrap();
            assert_eq!(address.host_str(), Some("auth.openai.com"));
            let fields: HashMap<String, String> = address.query_pairs().into_owned().collect();
            opened = fields.clone();
            let claims = json!({
                "iss": "https://auth.openai.com",
                "aud": browser.client_id.unwrap_or("oaiapp_1"),
                "nonce": fields["nonce"],
                "sub": browser.subject,
                "email": "lehrkraft@example.org",
            });
            let id_token = format!("e30.{}.x", URL_SAFE_NO_PAD.encode(claims.to_string()));
            let tokens = json!({
                "access_token": "access-9", "refresh_token": "refresh-9", "expires_in": 3600,
                "id_token": id_token, "scope": browser.scope,
            });
            simulated.plan(TOKEN, browser.exchange.unwrap_or(Answer::Json(200, tokens)));
            let mut back = url::Url::parse(&fields["redirect_uri"]).unwrap();
            if let Some(query) = browser.query {
                back.query_pairs_mut().extend_pairs(query);
            } else {
                back.query_pairs_mut().append_pair("code", "code-9");
            }
            if let Some(client_id) = browser.client_id {
                back.query_pairs_mut().append_pair("client_id", client_id);
            }
            tokio::spawn(async move {
                // Other pages and programs can call the address too, but they do not know the state.
                let mut strange = url::Url::parse(&fields["redirect_uri"]).unwrap();
                strange.set_query(Some("code=strange&client_id=oaiapp_1&state=guessed"));
                let strange = reqwest::get(strange).await.unwrap();
                assert_eq!(strange.status(), 400);
                back.query_pairs_mut()
                    .append_pair("state", &fields["state"]);
                let page = reqwest::get(back).await.unwrap().text().await.unwrap();
                assert!(page.contains("Wechsle zurück zu Korrigio Agent."));
            });
        })
        .await;
    (result, opened)
}

#[tokio::test]
async fn the_first_sign_in_registers_the_app_and_keeps_only_what_is_needed() {
    let simulated = Simulated::start().await;
    assert_eq!(
        simulated.ai.accounts().await,
        Accounts {
            chat_gpt: Account::NotConnected,
            gemini: Account::NotConnected,
            grok: Account::NotConnected,
            own: Account::NotConnected,
            own_model: None,
        }
    );
    for service in HOSTED {
        let (round, _) = simulated.ask(service, &question()).await;
        assert_eq!(round, Err(Problem::NotConnected));
    }

    let (result, address) = sign_in(&simulated, browser("user-1", Some("oaiapp_1"))).await;
    result.unwrap();
    assert_eq!(address["client_id"], "dynamic_agent_client");
    assert_eq!(address["agent_name_hint"], "Korrigio Agent");
    assert_eq!(address["code_challenge_method"], "S256");
    let host = simulated.keys.get("host").unwrap();
    assert_eq!(address["ext_agent_host_id"], format!("urn:uuid:{host}"));
    let form = simulated.seen(TOKEN)[0].form();
    assert_eq!(form["client_id"], "oaiapp_1");
    assert_eq!(form["code"], "code-9");
    assert_eq!(form["redirect_uri"], address["redirect_uri"]);
    let challenge = {
        use sha2::Digest;
        URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(&form["code_verifier"]))
    };
    assert_eq!(address["code_challenge"], challenge);

    let connected = Account::Connected {
        email: Some("lehrkraft@example.org".into()),
        free: false,
    };
    assert_eq!(simulated.ai.accounts().await.chat_gpt, connected);
    let kept = simulated.keys.get("chatgpt").unwrap();
    assert!(kept.contains("refresh-9") && !kept.contains("access-9"));

    // The tokens of the sign-in are used without another exchange.
    simulated.plan(RESPONSES, whole(Service::ChatGpt, "Ja."));
    simulated
        .ask(Service::ChatGpt, &question())
        .await
        .0
        .unwrap();
    assert_eq!(simulated.seen(RESPONSES)[0].bearer(), "Bearer access-9");
    assert_eq!(simulated.seen(TOKEN).len(), 1);
}

#[tokio::test]
async fn a_sign_in_that_was_not_completed_leaves_nothing_behind() {
    let new = || browser("user-1", Some("oaiapp_1"));
    let refused = |code: &str| Some(Answer::Json(400, json!({ "error": code })));
    let without_id = json!({
        "access_token": "a", "refresh_token": "r", "expires_in": 3600,
        "scope": "chatgpt.tokens.use.direct",
    });
    let mut foreign = without_id.clone();
    let claims = json!({ "iss": "https://auth.openai.com", "aud": "oaiapp_1", "nonce": "other", "sub": "u" });
    foreign["id_token"] = format!("e30.{}.x", URL_SAFE_NO_PAD.encode(claims.to_string())).into();
    for (browser, problem) in [
        (
            Browser {
                query: Some(vec![("error", "access_denied")]),
                ..new()
            },
            Problem::SignInFailed,
        ),
        (browser("user-1", None), Problem::SignInFailed),
        (
            browser("user-1", Some("dynamic_agent_client")),
            Problem::SignInFailed,
        ),
        (
            Browser {
                scope: "openid email",
                ..new()
            },
            Problem::NotEligible,
        ),
        (
            Browser {
                exchange: refused("invalid_grant"),
                ..new()
            },
            Problem::NotEligible,
        ),
        (
            Browser {
                exchange: refused("invalid_request"),
                ..new()
            },
            Problem::SignInFailed,
        ),
        (
            Browser {
                exchange: Some(Answer::Json(200, without_id)),
                ..new()
            },
            Problem::SignInFailed,
        ),
        (
            Browser {
                exchange: Some(Answer::Json(200, foreign)),
                ..new()
            },
            Problem::SignInFailed,
        ),
        (
            Browser {
                exchange: Some(Answer::Json(503, json!("down"))),
                ..new()
            },
            Problem::Overloaded,
        ),
    ] {
        let simulated = Simulated::start().await;
        assert_eq!(sign_in(&simulated, browser).await.0, Err(problem));
        assert_eq!(simulated.keys.get("chatgpt"), None);
        assert_eq!(
            simulated.ai.accounts().await.chat_gpt,
            Account::NotConnected
        );
    }
}

#[test]
fn an_id_token_has_to_be_for_this_app_and_this_attempt() {
    let check = |field: &str, value: Value| {
        let mut claims = json!({ "iss": "issuer", "aud": "app", "nonce": "n", "sub": "user-1" });
        claims[field] = value;
        let token = format!("e30.{}.x", URL_SAFE_NO_PAD.encode(claims.to_string()));
        sign_in::identity(&token, "issuer", "app", Some("n")).map(|who| who.subject)
    };
    assert_eq!(check("aud", json!("app")).as_deref(), Ok("user-1"));
    assert_eq!(
        check("aud", json!(["other", "app"])).as_deref(),
        Ok("user-1")
    );
    assert_eq!(check("aud", json!(["other"])), Err("audience"));
    assert_eq!(check("aud", json!("other")), Err("audience"));
    assert_eq!(check("iss", json!("other")), Err("issuer"));
    assert_eq!(check("nonce", Value::Null), Err("nonce"));
    assert_eq!(check("sub", Value::Null), Err("subject"));
    assert!(sign_in::identity("nonsense", "issuer", "app", Some("n")).is_err());
}

#[tokio::test]
async fn a_sign_in_does_not_wait_for_ever() {
    let endpoints = Endpoints {
        chatgpt: chatgpt::Endpoints {
            ports: &[0],
            patience: Duration::from_millis(100),
            ..chatgpt::Endpoints::default()
        },
        ..Endpoints::default()
    };
    let ai = Ai::with(Arc::new(Memory::default()), endpoints, Limits::default());
    let signed_in = tokio::time::timeout(Duration::from_secs(10), ai.sign_in(|_| {})).await;
    assert_eq!(signed_in.unwrap(), Err(Problem::SignInFailed));
}

#[tokio::test]
async fn a_waiting_sign_in_ends_when_it_is_cancelled_or_started_again() {
    let simulated = Simulated::start().await;
    for again in [false, true] {
        let (sender, opened) = tokio::sync::oneshot::channel();
        let ai = simulated.ai.clone();
        let waiting = tokio::spawn(async move {
            ai.sign_in(|address| sender.send(address.to_owned()).unwrap())
                .await
        });
        opened.await.unwrap();
        if again {
            sign_in(&simulated, browser("user-1", Some("oaiapp_1")))
                .await
                .0
                .unwrap();
        } else {
            simulated.ai.cancel_connecting();
        }
        assert_eq!(waiting.await.unwrap(), Err(Problem::Cancelled));
    }
}

#[tokio::test]
async fn a_gemini_key_is_stored_only_after_it_has_worked() {
    let simulated = Simulated::start().await;
    let wrong = google("INVALID_ARGUMENT", "API key not valid.", "");
    for (status, body, problem) in [
        (400, wrong, Problem::KeyRejected),
        (503, json!("down"), Problem::Overloaded),
    ] {
        simulated.plan(CONNECT, Answer::Json(status, body));
        assert_eq!(simulated.ai.connect_gemini("new-key").await, Err(problem));
        assert_eq!(simulated.keys.get("gemini"), None);
    }
    for nonsense in ["", "  ", "two words", "schlüssel", "line\nline"] {
        assert_eq!(
            simulated.ai.connect_gemini(nonsense).await,
            Err(Problem::KeyRejected)
        );
    }
    assert_eq!(simulated.seen(CONNECT).len(), 2);
    assert!(simulated.seen(CONNECT_FREE).is_empty());

    simulated.plan(CONNECT, Answer::Json(200, json!({})));
    let connected = Account::Connected {
        email: None,
        free: false,
    };
    assert_eq!(
        simulated.ai.connect_gemini(" new-key\n").await,
        Ok(connected.clone())
    );
    assert_eq!(
        simulated.seen(CONNECT)[2].headers["x-goog-api-key"],
        "new-key"
    );
    assert_eq!(
        simulated.keys.get("gemini"),
        Some(gemini_entry("new-key", false))
    );
    assert_eq!(simulated.ai.accounts().await.gemini, connected);
    assert_eq!(simulated.ai.disconnect(Service::Gemini).await, Ok(true));
    assert_eq!(simulated.keys.get("gemini"), None);
}

/// How Google refuses a key without billing. The limit is zero for models that are not in the free plan.
fn free_limit(limit: u32, quota: &str) -> Value {
    let metric = "generativelanguage.googleapis.com/generate_content_free_tier_requests";
    let message = format!("Quota exceeded for metric: {metric}, limit: {limit}, model: gemini");
    google("RESOURCE_EXHAUSTED", &message, quota)
}

const PER_DAY: &str = "GenerateRequestsPerDayPerProjectPerModel-FreeTier";
const PER_MINUTE: &str = "GenerateRequestsPerMinutePerProjectPerModel-FreeTier";

#[tokio::test]
async fn a_key_without_billing_uses_the_free_model_without_web_search() {
    let simulated = Simulated::start().await;
    simulated.plan(CONNECT, Answer::Json(429, free_limit(0, PER_DAY)));
    simulated.plan(CONNECT_FREE, Answer::Json(200, json!({})));
    let connected = Account::Connected {
        email: None,
        free: true,
    };
    assert_eq!(
        simulated.ai.connect_gemini("free-key").await,
        Ok(connected.clone())
    );
    assert_eq!(simulated.ai.accounts().await.gemini, connected);
    let headers = &simulated.seen(CONNECT_FREE)[0].headers;
    assert_eq!(headers["x-goog-api-key"], "free-key");

    // The agent then asks again without the search. Google does not have to refuse it first.
    let searching = ask_with(&simulated, Service::Gemini, Only::Search).await;
    assert_eq!(searching, Err(Problem::SearchNotInPlan));
    assert!(simulated.seen(GEMINI).is_empty());
    simulated.plan(GEMINI, whole(Service::Gemini, "Ja."));
    let round = ask_with(&simulated, Service::Gemini, Only::Tool).await;
    assert_eq!(round.unwrap().text, "Ja.");
    // A chat can still have the other model from the time of another key. Google does not have to refuse that either.
    let neon = Choice {
        model: Model::Neon,
        effort: Effort::Balanced,
    };
    let round = simulated.ask_for(neon, &question()).await;
    assert_eq!(round, Err(Problem::BillingNeeded));
    assert!(simulated.seen(NEON).is_empty());

    // Reaching a limit is normal here and does not mean that billing is needed.
    for (limit, quota, problem) in [
        (20, PER_DAY, Problem::LimitReached),
        (5, PER_MINUTE, Problem::RateLimited),
        (0, PER_DAY, Problem::BillingNeeded),
    ] {
        simulated.plan(GEMINI, Answer::Json(429, free_limit(limit, quota)));
        let round = ask_with(&simulated, Service::Gemini, Only::Tool).await;
        assert_eq!(round, Err(problem), "{limit} {quota}");
    }
}

#[tokio::test]
async fn a_key_that_the_free_plan_refuses_as_well_is_not_stored() {
    let simulated = Simulated::start().await;
    let refused = google(
        "PERMISSION_DENIED",
        "No.",
        "FREE_TIER_VERIFICATION_REQUIRED",
    );
    for (status, body, problem) in [
        (403, refused, Problem::BillingNeeded),
        (429, free_limit(20, PER_DAY), Problem::LimitReached),
    ] {
        simulated.plan(CONNECT, Answer::Json(429, free_limit(0, PER_DAY)));
        simulated.plan(CONNECT_FREE, Answer::Json(status, body));
        let connected = simulated.ai.connect_gemini("free-key").await;
        assert_eq!(connected, Err(problem));
        assert_eq!(simulated.keys.get("gemini"), None);
    }
}

#[tokio::test]
async fn disconnecting_deletes_the_sign_in_here_and_ends_it_at_openai() {
    for (status, confirmed) in [(200, true), (500, false)] {
        let simulated = Simulated::connected().await;
        simulated.plan(REVOKE, Answer::Json(status, json!({})));
        assert_eq!(
            simulated.ai.disconnect(Service::ChatGpt).await,
            Ok(confirmed)
        );
        assert_eq!(simulated.keys.get("chatgpt"), None);
        let form = simulated.seen(REVOKE)[0].form();
        assert_eq!(form["token"], "refresh-0");
        assert_eq!(form["client_id"], "oaiapp_1");
        let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
        assert_eq!(round, Err(Problem::NotConnected));
    }

    // An expired sign-in has nothing left to end.
    let simulated = Simulated::start().await;
    let expired =
        r#"{"client_id":"oaiapp_1","subject":"user-1","email":null,"refresh_token":null}"#;
    simulated.keys.put("chatgpt", expired);
    assert_eq!(simulated.ai.disconnect(Service::ChatGpt).await, Ok(true));
    assert_eq!(simulated.keys.get("chatgpt"), None);
    assert!(simulated.seen(REVOKE).is_empty());
}

#[tokio::test]
async fn a_key_store_that_cannot_be_read_never_looks_like_no_account() {
    let simulated = Simulated::connected().await;
    simulated.keys.locked.store(true, Ordering::SeqCst);
    let unreadable = Accounts {
        chat_gpt: Account::Unreadable,
        gemini: Account::Unreadable,
        grok: Account::Unreadable,
        own: Account::Unreadable,
        own_model: None,
    };
    assert_eq!(simulated.ai.accounts().await, unreadable);
    for service in HOSTED {
        let (round, _) = simulated.ask(service, &question()).await;
        assert_eq!(round, Err(Problem::KeyStore));
        assert_eq!(
            simulated.ai.disconnect(service).await,
            Err(Problem::KeyStore)
        );
    }
    assert_eq!(simulated.ai.sign_in(|_| {}).await, Err(Problem::KeyStore));
    assert!(simulated.script.seen.lock().unwrap().is_empty());

    // Damaged entries can be removed.
    simulated.keys.locked.store(false, Ordering::SeqCst);
    simulated.keys.put("chatgpt", "{}");
    simulated
        .keys
        .entries
        .lock()
        .unwrap()
        .insert("gemini".into(), vec![0xff]);
    simulated.keys.put("own", "{}");
    simulated.keys.put("grok", "{}");
    assert_eq!(simulated.ai.accounts().await, unreadable);
    assert_eq!(simulated.ai.disconnect(Service::ChatGpt).await, Ok(false));
    assert_eq!(simulated.ai.disconnect(Service::Gemini).await, Ok(true));
    assert_eq!(simulated.ai.disconnect(Service::Own).await, Ok(true));
    assert_eq!(simulated.ai.disconnect(Service::Grok).await, Ok(false));
    assert_eq!(simulated.ai.accounts().await.own, Account::NotConnected);
    assert_eq!(
        simulated.ai.accounts().await.chat_gpt,
        Account::NotConnected
    );
}

#[tokio::test]
async fn logs_what_chatgpt_says_about_the_plan() {
    let simulated = Simulated::connected().await;
    let with = |headers: &[(&'static str, &'static str)], answer| {
        Answer::With(headers.to_vec(), Box::new(answer))
    };
    let answered = [
        ("x-codex-primary-used-percent", "plan-41"),
        ("X-RateLimit-Remaining", "plan-42 access-1"),
        ("openai-model", "plan-43"),
    ];
    let whole = whole(Service::ChatGpt, "Ja.");
    simulated.plan(RESPONSES, with(&answered, whole));
    let refused = [("x-primary-reset-at", "plan-44"), ("x-usage", "plan-45")];
    let refusal = Answer::Json(429, openai("usage_limit_reached", ""));
    simulated.plan(RESPONSES, with(&refused, refusal));
    for finished in [true, false] {
        let (round, _) = simulated.ask(Service::ChatGpt, &question()).await;
        assert_eq!(round.is_ok(), finished);
    }
    let logged = LOGGED.lock().unwrap();
    let mut lines: Vec<_> = logged
        .iter()
        .filter(|line| line.contains("plan-4"))
        .collect();
    lines.sort();
    assert_eq!(
        lines,
        [
            "ChatGPT answered with x-codex-primary-used-percent: plan-41",
            "ChatGPT answered with x-primary-reset-at: plan-44",
            "ChatGPT answered with x-ratelimit-remaining: plan-42 [secret]",
            "ChatGPT answered with x-usage: plan-45",
        ]
    );
}

#[tokio::test]
async fn no_secret_reaches_the_log() {
    let simulated = Simulated::start().await;
    simulated.keys.put(
        "chatgpt",
        r#"{"client_id":"c","subject":"s","email":null,"refresh_token":"SECRET-refresh"}"#,
    );
    simulated
        .keys
        .put("gemini", &gemini_entry("SECRET-gemini", false));
    let echo = |status, secret: &str| {
        let message = format!("not \n accepted: {secret} {}", "x".repeat(2000));
        Answer::Json(
            status,
            json!({ "error": { "code": "echo", "message": message } }),
        )
    };
    let access = json!({ "access_token": "SECRET-access", "expires_in": 3600 });
    simulated.plan(TOKEN, echo(400, "SECRET-refresh"));
    simulated.plan(TOKEN, Answer::Json(200, access));
    simulated.plan(RESPONSES, echo(400, "SECRET-access"));
    let error = json!({ "type": "error", "code": "echo", "message": "SECRET-access" });
    simulated.plan(RESPONSES, stream(&[error]));
    simulated.plan(REVOKE, echo(400, "SECRET-refresh"));
    simulated.plan(CONNECT, echo(400, "SECRET-new"));
    simulated.plan(GEMINI, echo(400, "SECRET-gemini"));
    let error = json!({ "error": { "status": "echo", "message": "SECRET-gemini" } });
    simulated.plan(GEMINI, stream(&[error]));
    for service in [HOSTED[0], HOSTED[0], HOSTED[0], HOSTED[1], HOSTED[1]] {
        assert_eq!(
            simulated.ask(service, &question()).await.0,
            Err(Problem::Failed)
        );
    }
    simulated.put_own(true);
    let kept = simulated.keys.get("own").unwrap();
    simulated
        .keys
        .put("own", &kept.replace("own-key", "SECRET-own"));
    simulated.plan(COMPLETIONS, echo(400, "SECRET-own"));
    let error = json!({ "error": { "code": "echo", "message": "SECRET-own" } });
    simulated.plan(COMPLETIONS, stream(&[error]));
    for _ in 0..2 {
        let asked = simulated.ask_own(&question()).await.0;
        assert_eq!(asked, Err(Problem::Failed));
    }
    simulated.plan("/v1/models", echo(400, "SECRET-own"));
    let mut server = simulated.own_server();
    server.key = "SECRET-own".into();
    let _ = simulated.ai.own_models(&server).await;
    let _ = simulated.ai.connect_gemini("SECRET-new").await;
    let _ = simulated.ai.disconnect(Service::ChatGpt).await;
    let code = Browser {
        exchange: Some(echo(400, "code-9")),
        ..browser("user-1", Some("oaiapp_1"))
    };
    assert_eq!(
        sign_in(&simulated, code).await.0,
        Err(Problem::SignInFailed)
    );

    let logged = LOGGED.lock().unwrap();
    let echoed: Vec<_> = logged
        .iter()
        .filter(|line| line.contains("code echo"))
        .collect();
    // Every refusal above was logged with its request, on one line of limited length.
    assert_eq!(echoed.len(), 11);
    for line in echoed {
        assert!(
            line.contains("[secret]") && line.chars().count() <= http::MAX_LOGGED_CHARS,
            "{line}"
        );
        assert!(line.contains("request request-7") || line.contains("HTTP 0"));
        assert!(!line.contains('\n'));
    }
    assert!(
        logged
            .iter()
            .all(|line| !line.contains("SECRET") && !line.contains("code-9"))
    );
}

#[tokio::test]
async fn every_service_gets_pictures_with_a_message_of_the_teacher() {
    let simulated = Simulated::connected().await;
    let said = Said {
        text: "Hier größer.".into(),
        note: "Seite 2".into(),
        pictures: vec![Picture::new(PictureFormat::Jpeg, b"jpg")],
    };
    // As it comes back from the store. Before there were pictures, only the text was stored.
    let stored = json!([{ "Teacher": "Hallo." }, { "Teacher": said }]).to_string();
    let messages: Vec<Message> = serde_json::from_str(&stored).unwrap();
    assert_eq!(
        messages,
        [Message::Teacher("Hallo.".into()), Message::Teacher(said)]
    );
    let note = format!("{}Seite 2", chat::FROM_APP);
    for service in HOSTED {
        simulated.plan(path_of(service), whole(service, "Ja."));
        simulated.ask(service, &messages).await.0.unwrap();
        let sent = simulated.seen(path_of(service))[0].json();
        match service {
            Service::Own => unreachable!("it has tests of its own"),
            Service::ChatGpt | Service::Grok => {
                assert_eq!(sent["input"][1]["content"], "Hallo.");
                let content = json!([
                    { "type": "input_text", "text": "Hier größer." },
                    { "type": "input_text", "text": note },
                    { "type": "input_image", "image_url": "data:image/jpeg;base64,anBn" },
                ]);
                assert_eq!(
                    sent["input"][2],
                    json!({ "role": "user", "content": content })
                );
            }
            Service::Gemini => {
                assert_eq!(sent["contents"][0]["parts"], json!([{ "text": "Hallo." }]));
                let parts = json!([
                    { "text": "Hier größer." }, { "text": note },
                    { "inlineData": { "mimeType": "image/jpeg", "data": "anBn" } },
                ]);
                assert_eq!(
                    sent["contents"][1],
                    json!({ "role": "user", "parts": parts })
                );
            }
        }
    }
}

const COMPLETIONS: &str = "/v1/chat/completions";
const WORDS: u64 = 18_000;

impl Simulated {
    /// The address of the simulated server, as the teacher enters it.
    fn own_server(&self) -> OwnServer {
        OwnServer {
            address: self.ai.gemini.api.clone(),
            key: "own-key".into(),
        }
    }

    async fn connect_own(&self) -> Result<(), Problem> {
        let server = self.own_server();
        self.ai.connect_own(&server, "ministral", 40_000).await
    }

    /// With an own model.
    fn put_own(&self, pictures: bool) {
        let address = format!("{}/v1", self.ai.gemini.api);
        let kept = json!({
            "address": address, "model": "ministral", "key": "own-key", "context": 40_000, "pictures": pictures,
        });
        self.keys.put("own", &kept.to_string());
    }

    /// One round of the own model without web search.
    async fn ask_own(&self, messages: &[Message]) -> (Result<Round, Problem>, String) {
        let tools = [run_python()];
        let request = Request {
            chat: CHAT,
            choice: Choice::recommended(Service::Own),
            instructions: "Du planst Unterricht.",
            messages,
            tools: &tools,
            web_search: false,
        };
        let mut arrived = String::new();
        let mut on_text = |text: &str| arrived.push_str(text);
        let cancellation = CancellationToken::new();
        let round = self.ai.round(&request, &mut on_text, &cancellation).await;
        (round, arrived)
    }
}

fn piece(delta: &Value) -> Value {
    json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": null }] })
}

fn end(reason: &str) -> Value {
    json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": reason }] })
}

fn counted(input: u64) -> Value {
    json!({ "choices": [], "usage": { "prompt_tokens": input, "completion_tokens": 5 } })
}

/// Calls the tool of the trial.
fn begins() -> Answer {
    let call = json!({ "index": 0, "id": "a", "function": { "name": "begin", "arguments": "{}" } });
    stream(&[
        piece(&json!({ "tool_calls": [call] })),
        end("tool_calls"),
        counted(80),
    ])
}

/// So many tokens have arrived at the model, which says nothing.
fn read(input: u64) -> Answer {
    stream(&[end("stop"), counted(input)])
}

fn says(text: &str) -> Answer {
    stream(&[piece(&json!({ "content": text })), end("stop")])
}

#[tokio::test]
async fn an_own_model_is_stored_after_it_has_read_enough_and_called_a_tool() {
    let simulated = Simulated::start().await;
    let refusal = json!({ "error": { "message": "Unsupported parameter: 'max_tokens'" } });
    simulated.plan(COMPLETIONS, Answer::Json(400, refusal));
    simulated.plan(COMPLETIONS, says("Gern!"));
    simulated.plan(COMPLETIONS, begins());
    simulated.plan(COMPLETIONS, read(WORDS));
    simulated.plan(COMPLETIONS, says("Red."));
    assert_eq!(simulated.connect_own().await, Ok(()));
    let accounts = serde_json::to_value(simulated.ai.accounts().await).unwrap();
    let address = format!("{}/v1", simulated.ai.gemini.api);
    assert_eq!(
        accounts["ownModel"],
        json!({ "address": address, "model": "ministral", "context": 40_000, "pictures": true })
    );
    assert_eq!(simulated.ai.context(Model::Own).await, Ok(Some(40_000)));
    assert_eq!(simulated.ai.context(Model::Astra).await, Ok(None));
    let seen = simulated.seen(COMPLETIONS);
    assert_eq!(seen[0].bearer(), "Bearer own-key");
    let sent = seen[0].json();
    // A small model forgets the tool behind so many words.
    assert!(seen[0].body.len() < 2_000);
    let reading = seen[3].json();
    let words = reading["messages"][0]["content"].as_str().unwrap();
    assert!(words.split_whitespace().count() as u64 >= WORDS);
    assert_eq!(sent["max_tokens"], 1_500);
    assert!(seen[1].json().get("max_tokens").is_none());
    let picture = &seen[4].json()["messages"][1]["content"][1]["image_url"]["url"];
    assert!(
        picture
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
}

#[tokio::test]
async fn an_own_model_that_the_agent_cannot_work_with_is_not_stored() {
    let too_long =
        json!({ "error": { "message": "the request exceeds the available context size" } });
    let no_tools = json!({ "error": { "message": "registry/ministral does not support tools" } });
    let unknown = json!({ "error": { "message": "model \"ministral\" not found" } });
    for (answers, problem) in [
        // Ollama leaves out what does not fit, and only the count shows it.
        (vec![begins(), read(2_051)], Problem::ContextTooSmall),
        (vec![begins(), read(16_384)], Problem::ContextTooSmall),
        (
            vec![begins(), Answer::Json(400, too_long)],
            Problem::ContextTooSmall,
        ),
        // Refused in words that nobody foresaw.
        (
            vec![
                begins(),
                Answer::Json(400, json!({ "error": "18005 tokens, limit is 4096" })),
            ],
            Problem::ContextTooSmall,
        ),
        (
            vec![begins(), stream(&[end("error")])],
            Problem::ContextTooSmall,
        ),
        (
            vec![begins(), Answer::Stream(Vec::new(), End::Complete)],
            Problem::Unreachable,
        ),
        // This says nothing about the length.
        (
            vec![begins(), Answer::Json(429, json!({}))],
            Problem::RateLimited,
        ),
        // It goes on without an end.
        (
            vec![stream(&[end("length")]), stream(&[end("length")])],
            Problem::NoToolCalls,
        ),
        (vec![says("Ja."), says("Ja.")], Problem::NoToolCalls),
        (vec![Answer::Json(400, no_tools)], Problem::NoToolCalls),
        (vec![Answer::Json(404, unknown)], Problem::ModelUnavailable),
        (vec![Answer::Json(401, json!({}))], Problem::KeyRejected),
    ] {
        let simulated = Simulated::start().await;
        for answer in answers {
            simulated.plan(COMPLETIONS, answer);
        }
        assert_eq!(simulated.connect_own().await, Err(problem));
        assert_eq!(simulated.keys.get("own"), None);
    }
}

#[tokio::test]
async fn an_own_model_that_does_not_see_the_picture_gets_none() {
    let refused = json!({ "error": { "message": "missing data required for image input" } });
    for answer in [Answer::Json(500, refused), says("It is blue.")] {
        let simulated = Simulated::start().await;
        // Not every server counts.
        let call = json!({ "id": "a", "function": { "name": "begin", "arguments": "" } });
        let begins = stream(&[piece(&json!({ "tool_calls": [call] })), end("stop")]);
        // The first try goes on without an end.
        simulated.plan(COMPLETIONS, stream(&[end("length")]));
        simulated.plan(COMPLETIONS, begins);
        // The answer is cut off, which says nothing about the reading.
        simulated.plan(COMPLETIONS, stream(&[end("length")]));
        simulated.plan(COMPLETIONS, answer);
        assert_eq!(simulated.connect_own().await, Ok(()));
        let kept: Value = serde_json::from_str(&simulated.keys.get("own").unwrap()).unwrap();
        assert_eq!(kept["pictures"], false);
    }
}

#[tokio::test]
async fn the_models_of_an_own_server_are_listed() {
    let simulated = Simulated::start().await;
    let list = json!({ "data": [{ "id": "qwen" }, { "id": "Ministral" }, { "id": "qwen" }] });
    simulated.plan("/v1/models", Answer::Json(200, list));
    simulated.plan("/v1/models", Answer::Json(404, json!("404 page not found")));
    let mut server = simulated.own_server();
    let models = simulated.ai.own_models(&server).await;
    assert_eq!(models, Ok(vec!["Ministral".into(), "qwen".into()]));
    let nothing = simulated.ai.own_models(&server).await;
    assert_eq!(nothing, Err(Problem::AddressInvalid));
    server.address = "ftp://ki.example".into();
    let wrong = simulated.ai.own_models(&server).await;
    assert_eq!(wrong, Err(Problem::AddressInvalid));
}

#[tokio::test]
async fn an_own_model_calls_tools_however_its_server_sends_them() {
    let whole = |index: Option<u32>, id: Option<&str>, code: &str| {
        let arguments = json!({ "code": code }).to_string();
        let mut call = json!({ "function": { "name": "run_python", "arguments": arguments } });
        call["index"] = json!(index);
        call["id"] = json!(id);
        json!({ "tool_calls": [call] })
    };
    let part = |id: Option<&str>, name: Option<&str>, arguments: &str| {
        let function = json!({ "name": name, "arguments": arguments });
        json!({ "tool_calls": [{ "index": 0, "id": id, "function": function }] })
    };
    let second = |mut delta: Value| {
        delta["tool_calls"][0]["index"] = 1.into();
        delta
    };
    let name = Some("run_python");
    for deltas in [
        // In pieces, as OpenAI does it.
        vec![
            part(Some("a"), name, ""),
            part(None, None, "{\"code\":"),
            part(None, None, "\"1\"}"),
            second(part(Some("b"), name, "{\"code\":")),
            second(part(None, None, "\"2\"}")),
        ],
        // The id and the name with every piece.
        vec![
            part(Some("a"), name, "{\"code\":"),
            part(Some("a"), name, "\"1\"}"),
            second(part(Some("b"), name, "{\"code\":\"2\"}")),
        ],
        // Whole, but all counted as the first one, or without a number or an id.
        vec![
            whole(Some(0), Some("a"), "1"),
            whole(Some(0), Some("b"), "2"),
        ],
        vec![whole(None, Some("a"), "1"), whole(None, Some("b"), "2")],
        vec![whole(None, None, "1"), whole(None, None, "2")],
        vec![whole(Some(0), None, "1"), whole(Some(1), None, "2")],
    ] {
        let simulated = Simulated::start().await;
        simulated.put_own(true);
        let mut events: Vec<Value> = deltas.iter().map(piece).collect();
        events.extend([end("tool_calls"), counted(7)]);
        simulated.plan(COMPLETIONS, stream(&events));
        let round = simulated.ask_own(&question()).await.0.unwrap();
        let arguments = |call: &ToolCall| serde_json::from_str::<Value>(&call.arguments).unwrap();
        let codes: Vec<Value> = round.tool_calls.iter().map(arguments).collect();
        assert_eq!(
            codes,
            [json!({ "code": "1" }), json!({ "code": "2" })],
            "{deltas:?}"
        );
        assert_ne!(round.tool_calls[0].id, round.tool_calls[1].id);
        assert_eq!(round.usage.input, Some(7));
    }
}

#[tokio::test]
async fn an_own_model_gets_the_chat_in_the_form_of_its_server() {
    let simulated = Simulated::start().await;
    simulated.put_own(true);
    let call =
        json!({ "index": 0, "id": "a", "function": { "name": "run_python", "arguments": "{}" } });
    simulated.plan(
        COMPLETIONS,
        stream(&[
            piece(&json!({ "reasoning_content": "Erst " })),
            piece(&json!({ "reasoning_content": "rechnen." })),
            piece(&json!({ "content": "Ich rechne." })),
            piece(&json!({ "tool_calls": [call] })),
            end("tool_calls"),
        ]),
    );
    let (round, arrived) = simulated.ask_own(&question()).await;
    let round = round.unwrap();
    assert_eq!(arrived, "Ich rechne.");
    assert!(round.sent_chars() > "Ich rechne.Erst rechnen.".len());
    let result = Message::ToolResult(ToolResult {
        problem: None,
        call: round.tool_calls[0].id.clone(),
        tool: "run_python".into(),
        text: "42".into(),
        pictures: vec![Picture::new(PictureFormat::Png, b"png")],
    });
    // Another model has written this call, and not as an object.
    let mut foreign = Round::new("gpt-6.3-astra");
    foreign.items = vec![json!({ "type": "secret thoughts" })];
    foreign.tool_calls = vec![ToolCall {
        id: "call_far_too_long_for_mistral".into(),
        name: "run_python".into(),
        arguments: "[1".into(),
    }];
    let refused = Message::ToolResult(ToolResult {
        problem: None,
        call: "call_far_too_long_for_mistral".into(),
        tool: "run_python".into(),
        text: "no object".into(),
        pictures: Vec::new(),
    });
    let mut messages = question();
    messages.extend([
        Message::Model(foreign),
        refused,
        Message::Model(round),
        result,
    ]);

    simulated.plan(COMPLETIONS, says("Fertig."));
    simulated.ask_own(&messages).await.0.unwrap();
    let sent = simulated.seen(COMPLETIONS)[1].json();
    let sent = sent["messages"].as_array().unwrap();
    let roles: Vec<_> = sent.iter().map(|it| it["role"].as_str().unwrap()).collect();
    assert_eq!(
        roles,
        [
            "system",
            "user",
            "assistant",
            "tool",
            "assistant",
            "tool",
            "user"
        ]
    );
    assert_eq!(sent[2]["tool_calls"][0]["function"]["arguments"], "{}");
    assert!(!sent[2].to_string().contains("secret thoughts"));
    assert_eq!(sent[4]["reasoning_content"], "Erst rechnen.");
    for (call, result) in [(2, 3), (4, 5)] {
        let id = &sent[call]["tool_calls"][0]["id"];
        assert_eq!(id, &sent[result]["tool_call_id"]);
        let id = id.as_str().unwrap();
        assert!(id.len() == 9 && id.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    }
    assert_eq!(
        sent[6]["content"][1]["image_url"]["url"],
        "data:image/png;base64,cG5n"
    );

    // Another model neither gets these thoughts nor, if it is blind, the picture.
    simulated.put_own(false);
    let kept = simulated.keys.get("own").unwrap();
    simulated
        .keys
        .put("own", &kept.replace("ministral", "other"));
    simulated.plan(COMPLETIONS, says("Fertig."));
    simulated.ask_own(&messages).await.0.unwrap();
    let sent = simulated.seen(COMPLETIONS)[2].json().to_string();
    assert!(!sent.contains("Erst rechnen.") && !sent.contains("image_url"));
    assert!(sent.contains("cannot see any"));
}

#[tokio::test]
async fn an_own_server_can_refuse_to_count_and_leave_out_the_end() {
    let simulated = Simulated::start().await;
    simulated.put_own(true);
    let refusal = json!({ "detail": "Extra inputs are not permitted: stream_options" });
    simulated.plan(COMPLETIONS, Answer::Json(422, refusal));
    let text = event(&piece(&json!({ "content": "<think>Hm.</think>Ganz." })));
    let done = "data: [DONE]\n\n".to_owned();
    simulated.plan(
        COMPLETIONS,
        Answer::Stream(vec![text.clone(), done], End::Complete),
    );
    let (round, arrived) = simulated.ask_own(&question()).await;
    assert_eq!(
        (round.unwrap().text, arrived),
        ("Ganz.".into(), "Ganz.".into())
    );
    let seen = simulated.seen(COMPLETIONS);
    assert!(seen[0].json().get("stream_options").is_some());
    assert!(seen[1].json().get("stream_options").is_none());

    for (answer, problem) in [
        (
            Answer::Stream(vec![text], End::Complete),
            Problem::Unreachable,
        ),
        (
            stream(&[piece(&json!({ "content": "Halb" })), end("length")]),
            Problem::CutOff,
        ),
        (
            stream(&[json!({ "error": { "message": "maximum context length exceeded" } })]),
            Problem::TooLong,
        ),
    ] {
        simulated.plan(COMPLETIONS, answer);
        assert_eq!(simulated.ask_own(&question()).await.0, Err(problem));
    }
    // The chat goes on without the search.
    let (round, _) = simulated.ask(Service::Own, &question()).await;
    assert_eq!(round, Err(Problem::SearchUnavailable));
}

/// A trial that did not come to its end says nothing about the model.
#[tokio::test]
async fn an_own_model_is_not_stored_when_its_trial_is_stopped_or_disturbed() {
    let simulated = Simulated::start().await;
    simulated.plan(COMPLETIONS, begins());
    simulated.plan(COMPLETIONS, read(WORDS));
    simulated.plan(COMPLETIONS, Answer::Json(429, json!({})));
    assert_eq!(simulated.connect_own().await, Err(Problem::RateLimited));

    simulated.plan(COMPLETIONS, begins());
    simulated.plan(COMPLETIONS, read(WORDS));
    let half = event(&piece(&json!({ "content": "Re" })));
    simulated.plan(COMPLETIONS, Answer::Stream(vec![half], End::Silent));
    let stop = async {
        while simulated.seen(COMPLETIONS).len() < 6 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        simulated.ai.cancel_connecting();
    };
    let (connected, ()) = tokio::join!(simulated.connect_own(), stop);
    assert_eq!(connected, Err(Problem::Cancelled));
    assert_eq!(simulated.keys.get("own"), None);
}

#[test]
fn a_message_to_felix_names_no_level_that_an_own_model_never_got() {
    let words = |service| Choice::recommended(service).for_felix();
    assert_eq!(words(Service::ChatGpt), "gpt-6.3-astra (medium)");
    assert_eq!(words(Service::Own), "own model");
}

#[tokio::test]
async fn what_cannot_be_an_own_model_is_not_even_tried() {
    let simulated = Simulated::start().await;
    let server = simulated.own_server();
    let with_key = |key: &str| OwnServer {
        key: key.into(),
        ..server.clone()
    };
    for (server, model, context, problem) in [
        (server.clone(), " ", 40_000, Problem::ModelUnavailable),
        (server.clone(), "a", 31_999, Problem::ContextTooSmall),
        (with_key("zwei Wörter"), "a", 40_000, Problem::KeyRejected),
        (
            with_key(&"x".repeat(1_001)),
            "a",
            40_000,
            Problem::KeyRejected,
        ),
    ] {
        let connected = simulated.ai.connect_own(&server, model, context).await;
        assert_eq!(connected, Err(problem));
    }
    assert!(simulated.script.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_error_within_an_answer_of_an_own_model_keeps_its_status() {
    let simulated = Simulated::start().await;
    simulated.put_own(true);
    for (code, problem) in [
        (429, Problem::RateLimited),
        (503, Problem::Overloaded),
        (402, Problem::CreditsUsedUp),
        // A number of the server's own.
        (1001, Problem::Failed),
    ] {
        let error = json!({ "error": { "code": code, "message": "no" } });
        simulated.plan(COMPLETIONS, stream(&[error]));
        assert_eq!(simulated.ask_own(&question()).await.0, Err(problem));
    }
}

/// Against a real server, by hand: `OWN_SERVER=localhost:11434 OWN_MODEL=ministral-3 OWN_CONTEXT=32000 cargo test --lib
/// real_own_server -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs a server with a model"]
async fn real_own_server() {
    let simulated = Simulated::start().await;
    let set = |name: &str| std::env::var(name).unwrap_or_default();
    let server = OwnServer {
        address: set("OWN_SERVER"),
        key: set("OWN_KEY"),
    };
    println!("{:?}", simulated.ai.own_models(&server).await);
    let context = set("OWN_CONTEXT").parse().unwrap();
    let connected = simulated
        .ai
        .connect_own(&server, &set("OWN_MODEL"), context)
        .await;
    assert_eq!(connected, Ok(()));
    println!("{:?}", simulated.ai.accounts().await.own_model);
    let mut messages = vec![Message::Teacher(
        "Rechne 1234 * 5678 mit run_python und sage mir das Ergebnis.".into(),
    )];
    let round = simulated.ask_own(&messages).await.0.unwrap();
    println!("{round:?}");
    let call = round.tool_calls[0].clone();
    messages.push(Message::Model(round));
    messages.push(Message::ToolResult(ToolResult {
        problem: None,
        call: call.id,
        tool: call.name,
        text: "7006652".into(),
        pictures: vec![Picture::new(
            PictureFormat::Png,
            include_bytes!("../../icons/128x128.png"),
        )],
    }));
    let round = simulated.ask_own(&messages).await.0.unwrap();
    println!("{round:?}");
    assert!(round.text.contains("652"));
}

/// With a real plan, by hand: `cargo test --lib real_grok -- --ignored --nocapture`. It prints the page on which to agree. The
/// sign-in is only in the memory and ends with the test.
#[tokio::test]
#[ignore = "needs a Grok plan and somebody who agrees in the browser"]
async fn real_grok() {
    let keys = Arc::new(Memory::default());
    let new = || Ai::with(keys.clone(), Endpoints::default(), Limits::default());
    let ai = new();
    ai.sign_in_grok(|shown| println!("{shown:?}"))
        .await
        .unwrap();
    assert!(matches!(
        ai.accounts().await.grok,
        Account::Connected { .. }
    ));
    // Only the refresh token is stored, so after a start of the app there has to be a new access token.
    let ai = new();
    let asked = ask_real_grok(&ai).await;
    // First of all the sign-in ends, whatever came out.
    assert_eq!(ai.disconnect(Service::Grok).await, Ok(true));
    let (found, answer) = asked.unwrap();
    assert!(!found.sources.is_empty() && !found.text.contains("[["));
    assert!(answer.text.contains("652"));
}

/// The answer after a search, and the one after a tool with a picture.
async fn ask_real_grok(ai: &Ai) -> Result<(Round, Round), Problem> {
    let tools = [run_python()];
    let ask = async |messages: &[Message]| {
        let request = Request {
            chat: CHAT,
            choice: Choice::recommended(Service::Grok),
            instructions: "Du hilfst einer Lehrkraft. Antworte kurz.",
            messages,
            tools: &tools,
            web_search: true,
        };
        let round = ai
            .round(&request, &mut |_| {}, &CancellationToken::new())
            .await;
        println!("{round:?}");
        round
    };
    let found = ask(&[Message::Teacher(
        "Suche im Internet: Wann beginnen die Sommerferien 2027 in Bayern?".into(),
    )])
    .await?;
    let mut messages = vec![Message::Teacher(
        "Rechne 1234 * 5678 mit run_python und sage mir das Ergebnis und was das Bild dazu zeigt."
            .into(),
    )];
    let round = ask(&messages).await?;
    let call = round
        .tool_calls
        .first()
        .cloned()
        .ok_or(Problem::NoToolCalls)?;
    messages.push(Message::Model(round));
    messages.push(Message::ToolResult(ToolResult {
        problem: None,
        call: call.id,
        tool: call.name,
        text: "7006652".into(),
        pictures: vec![Picture::new(
            PictureFormat::Png,
            include_bytes!("../../icons/128x128.png"),
        )],
    }));
    Ok((found, ask(&messages).await?))
}

/// A sign-in with Grok that waits for the teacher.
fn device(interval: &Value) -> Answer {
    Answer::Json(
        200,
        json!({
            "device_code": "SECRET-device", "user_code": "4FAN-GG6W", "expires_in": 1800, "interval": interval,
            "verification_uri": "https://accounts.x.ai/oauth2/device",
            "verification_uri_complete": "https://accounts.x.ai/oauth2/device?user_code=4FAN-GG6W",
        }),
    )
}

/// The tokens after this person has agreed.
fn agreed(subject: &str) -> Answer {
    let claims = json!({
        "iss": "https://auth.x.ai", "aud": GROK_CLIENT, "sub": subject, "email": "lehrkraft@example.org",
    });
    let id_token = format!("e30.{}.x", URL_SAFE_NO_PAD.encode(claims.to_string()));
    Answer::Json(
        200,
        json!({
            "access_token": "access-9", "refresh_token": "refresh-9", "expires_in": 21600, "id_token": id_token,
            "scope": "openid", "token_type": "Bearer",
        }),
    )
}

fn waits(code: &str) -> Answer {
    Answer::Json(400, json!({ "error": code, "error_description": "No." }))
}

/// Signs in with Grok. Also returns what the window showed.
async fn sign_in_grok(simulated: &Simulated) -> (Result<(), Problem>, Option<SignInCode>) {
    let mut shown = None;
    let result = simulated.ai.sign_in_grok(|code| shown = Some(code)).await;
    (result, shown)
}

#[tokio::test]
async fn a_sign_in_with_grok_waits_until_the_teacher_has_agreed() {
    // A pace of 0 must not ask without a pause, and a service without one gets the usual pace.
    for interval in [json!(0), json!(5), Value::Null] {
        let simulated = Simulated::start().await;
        simulated.plan(GROK_CODE, device(&interval));
        for answer in [
            waits("authorization_pending"),
            waits("slow_down"),
            Answer::Json(503, json!("down")),
            Answer::Json(429, json!({ "error": "busy" })),
            Answer::Stream(vec!["{".into()], End::Lost),
            agreed("user-3"),
        ] {
            simulated.plan(GROK_TOKEN, answer);
        }
        let started = std::time::Instant::now();
        let (result, shown) = sign_in_grok(&simulated).await;
        result.unwrap();
        let seconds = interval.as_u64().unwrap_or(5).max(1);
        // Twice at the first pace, then slower after "slow_down", 429 and the lost connection. A second lasts two milliseconds
        // here, and the connection is lost after 100.
        let least = Duration::from_millis(2) * u32::try_from(6 * seconds + 35).unwrap();
        let least = least + Duration::from_millis(100);
        assert!(started.elapsed() >= least, "{interval}");
        let address = "https://accounts.x.ai/oauth2/device?user_code=4FAN-GG6W";
        assert_eq!(
            shown,
            Some(SignInCode {
                code: "4FAN-GG6W".into(),
                address: address.into()
            })
        );
        let form = simulated.seen(GROK_CODE)[0].form();
        assert_eq!(form["client_id"], GROK_CLIENT);
        assert!(form["scope"].contains("offline_access") && form["scope"].contains("api:access"));
        let asked = simulated.seen(GROK_TOKEN);
        assert_eq!(asked.len(), 6);
        assert_eq!(asked[0].form()["device_code"], "SECRET-device");
        assert_eq!(
            simulated.ai.accounts().await.grok,
            Account::Connected {
                email: Some("lehrkraft@example.org".into()),
                free: false
            }
        );
        let kept = simulated.keys.get("grok").unwrap();
        assert!(kept.contains("refresh-9") && !kept.contains("access-9"));

        // The tokens of the sign-in are used without another exchange.
        simulated.plan(GROK, whole(Service::Grok, "Ja."));
        let (round, _) = simulated.ask(Service::Grok, &question()).await;
        round.unwrap();
        assert_eq!(simulated.seen(GROK)[0].bearer(), "Bearer access-9");
        assert_eq!(simulated.seen(GROK_TOKEN).len(), 6);
    }
}

#[tokio::test]
async fn a_sign_in_with_grok_that_was_not_completed_leaves_nothing_behind() {
    let named = |field: &str, value: &str| {
        let Answer::Json(status, mut body) = device(&json!(1)) else {
            unreachable!()
        };
        body[field] = value.into();
        Answer::Json(status, body)
    };
    let without = |field: &str| {
        let Answer::Json(status, mut body) = agreed("user-3") else {
            unreachable!()
        };
        body.as_object_mut().unwrap().remove(field);
        Answer::Json(status, body)
    };
    let at_once = || {
        let Answer::Json(status, mut body) = device(&json!(1)) else {
            unreachable!()
        };
        body["expires_in"] = json!(0);
        Answer::Json(status, body)
    };
    let page = "verification_uri_complete";
    let fine = || device(&json!(1));
    for (code, token, problem, is_shown) in [
        (
            Answer::Json(403, json!({})),
            None,
            Problem::NotEligible,
            false,
        ),
        (
            Answer::Json(429, json!({})),
            None,
            Problem::RateLimited,
            false,
        ),
        (
            Answer::Json(503, json!({})),
            None,
            Problem::Overloaded,
            false,
        ),
        (
            Answer::Json(400, json!({})),
            None,
            Problem::SignInFailed,
            false,
        ),
        (
            Answer::Json(200, json!({})),
            None,
            Problem::SignInFailed,
            false,
        ),
        (
            named(page, "https://x.ai.example.org/"),
            None,
            Problem::SignInFailed,
            false,
        ),
        (
            named(page, "https://notx.ai/"),
            None,
            Problem::SignInFailed,
            false,
        ),
        (
            named(page, "http://accounts.x.ai/"),
            None,
            Problem::SignInFailed,
            false,
        ),
        (
            named("user_code", "ruf 0900 an"),
            None,
            Problem::SignInFailed,
            false,
        ),
        (named("device_code", ""), None, Problem::SignInFailed, false),
        (at_once(), None, Problem::SignInFailed, false),
        (named("user_code", ""), None, Problem::SignInFailed, false),
        (
            fine(),
            Some(waits("access_denied")),
            Problem::SignInFailed,
            true,
        ),
        (
            fine(),
            Some(Answer::Json(
                400,
                json!({ "error": "expired_token", "error_description": "SECRET-device is over" }),
            )),
            Problem::SignInFailed,
            true,
        ),
        (
            fine(),
            Some(without("refresh_token")),
            Problem::SignInFailed,
            true,
        ),
        (
            fine(),
            Some(without("id_token")),
            Problem::SignInFailed,
            true,
        ),
        (
            fine(),
            Some(without("access_token")),
            Problem::SignInFailed,
            true,
        ),
    ] {
        let simulated = Simulated::start().await;
        simulated.plan(GROK_CODE, code);
        if let Some(token) = token {
            simulated.plan(GROK_TOKEN, token);
        }
        let (result, shown) = sign_in_grok(&simulated).await;
        assert_eq!((result, shown.is_some()), (Err(problem), is_shown));
        assert_eq!(simulated.keys.get("grok"), None);
    }

    // Nobody agrees as long as the code is valid.
    let simulated = Simulated::start().await;
    let Answer::Json(_, mut short) = device(&json!(1)) else {
        unreachable!()
    };
    short["expires_in"] = json!(5);
    simulated.plan(GROK_CODE, Answer::Json(200, short));
    for _ in 0..20 {
        simulated.plan(GROK_TOKEN, waits("authorization_pending"));
    }
    assert_eq!(sign_in_grok(&simulated).await.0, Err(Problem::SignInFailed));

    let logged = LOGGED.lock().unwrap();
    assert!(
        logged
            .iter()
            .any(|line| line.contains("expired_token") && line.contains("[secret] is over"))
    );
    assert!(logged.iter().all(|line| !line.contains("SECRET-device")));
}

#[tokio::test]
async fn a_waiting_sign_in_with_grok_can_be_cancelled() {
    let simulated = Simulated::start().await;
    simulated.plan(GROK_CODE, device(&json!(30)));
    let ai = simulated.ai.clone();
    let cancel = simulated.ai.clone();
    let result = ai.sign_in_grok(|_| cancel.cancel_connecting()).await;
    assert_eq!(result, Err(Problem::Cancelled));
    assert_eq!(simulated.keys.get("grok"), None);
}

#[tokio::test]
async fn grok_searches_calls_a_tool_and_reads_its_picture() {
    let simulated = Simulated::connected().await;
    let arguments = json!({ "code": long_program() }).to_string();
    // As the real service sent them on 2027-01-02.
    let reasoning =
        json!({ "type": "reasoning", "id": "rs_1", "encrypted_content": "e", "summary": [] });
    let search = json!({ "type": "web_search_call", "id": "ws_1", "action": { "type": "search", "query": "Globus" } });
    let page = "https://www.km.bayern.de/termine";
    let message = json!({
        "type": "message", "id": "msg_1", "role": "assistant",
        "content": [{ "type": "output_text", "text": "Am 2. August.", "logprobs": [], "annotations": [
            { "type": "url_citation", "url": page, "title": page, "start_index": 0, "end_index": 0 },
        ] }],
    });
    let call = json!({
        "type": "function_call", "id": "fc_1", "call_id": "call-1", "name": "run_python", "arguments": arguments,
    });
    let mut finished = message.clone();
    finished["status"] = "completed".into();
    simulated.plan(
        GROK,
        stream(&[
            json!({ "type": "response.created", "response": {} }),
            done(&reasoning),
            done(&search),
            delta("Am 2. "),
            delta("August."),
            done(&finished),
            done(&call),
            completed(),
        ]),
    );
    let (round, arrived) = simulated.ask(Service::Grok, &question()).await;
    let round = round.unwrap();
    assert_eq!(
        (round.text.as_str(), arrived.as_str()),
        ("Am 2. August.", "Am 2. August.")
    );
    assert_eq!(
        round.sources,
        [Source {
            title: page.into(),
            url: page.into()
        }]
    );
    assert_eq!(round.tool_calls[0].arguments, arguments);
    let sent = simulated.seen(GROK)[0].json();
    assert_eq!(sent["model"], "grok-4.6");
    assert_eq!(sent["store"], false);
    assert_eq!(sent["prompt_cache_key"], CHAT.to_string());
    assert_eq!(
        sent["include"],
        json!(["reasoning.encrypted_content", "no_inline_citations"])
    );
    let tools = sent["tools"].as_array().unwrap();
    assert_eq!(tools[0], json!({ "type": "web_search" }));
    // The service refuses tools in a namespace.
    assert_eq!(
        (&tools[1]["type"], &tools[1]["name"]),
        (&json!("function"), &json!("run_python"))
    );
    assert_eq!(tools.len(), 2);

    let result = ToolResult {
        problem: None,
        call: "call-1".into(),
        tool: "run_python".into(),
        text: "Seite 1".into(),
        pictures: vec![Picture::new(PictureFormat::Png, b"png")],
    };
    let mut messages = question();
    messages.extend([Message::Model(round), Message::ToolResult(result)]);
    simulated.plan(GROK, whole(Service::Grok, "Fertig."));
    simulated.ask(Service::Grok, &messages).await.0.unwrap();
    let sent = simulated.seen(GROK)[1].json();
    let output = json!([
        { "type": "input_text", "text": "Seite 1" },
        { "type": "input_image", "image_url": "data:image/png;base64,cG5n" },
    ]);
    assert_eq!(
        json!(sent["input"].as_array().unwrap()[2..]),
        json!([reasoning, search, message, call,
            { "type": "function_call_output", "call_id": "call-1", "output": output }])
    );
}

/// How Grok refuses: the code stands beside the text.
fn xai(code: &str, text: &str) -> Value {
    json!({ "code": code, "error": text })
}

#[tokio::test]
async fn refusals_of_grok_are_told_apart() {
    let simulated = Simulated::connected().await;
    let invalid = "invalid-argument";
    let old =
        "The OAuth2 access token could not be validated. [WKE=unauthenticated:bad-credentials]";
    for (status, body, problem) in [
        (
            400,
            xai(
                invalid,
                "Failed to start sampling: [input_too_large] The prompt is too long",
            ),
            Problem::TooLong,
        ),
        (413, json!("too large"), Problem::TooLong),
        (
            404,
            xai(
                "not-found",
                "The model grok-4.6 does not exist or your team does not have access to it.",
            ),
            Problem::ModelUnavailable,
        ),
        (
            400,
            xai(invalid, "Invalid reasoning effort."),
            Problem::EffortUnavailable,
        ),
        (
            403,
            xai("permission-denied", "web_search is not allowed"),
            Problem::SearchUnavailable,
        ),
        (
            403,
            xai("permission-denied", "You have run out of credits"),
            Problem::LimitReached,
        ),
        (
            429,
            xai(
                "resource-exhausted",
                "Your team has used all available credits",
            ),
            Problem::LimitReached,
        ),
        (
            429,
            xai("resource-exhausted", "Too many requests"),
            Problem::RateLimited,
        ),
        (
            403,
            xai("permission-denied", "Your plan has no access"),
            Problem::NotEligible,
        ),
        (503, json!("down"), Problem::Overloaded),
        (400, xai(invalid, "Something else"), Problem::Failed),
        (422, json!({ "error": "unknown variant" }), Problem::Failed),
    ] {
        simulated.plan(GROK, Answer::Json(status, body.clone()));
        let (round, _) = simulated.ask(Service::Grok, &question()).await;
        assert_eq!(round, Err(problem), "{status} {body}");
    }
    let error = json!({ "type": "error", "code": invalid, "message": "[input_too_large]" });
    simulated.plan(GROK, stream(&[error]));
    assert_eq!(
        simulated.ask(Service::Grok, &question()).await.0,
        Err(Problem::TooLong)
    );

    // An old token is replaced once. When the new one is refused as well, it is not the plan.
    let exchanges = simulated.seen(GROK_TOKEN).len();
    for status in [401, 403] {
        simulated.plan(GROK, Answer::Json(status, xai("permission-denied", old)));
        simulated.plan(GROK_TOKEN, tokens(2));
        simulated.plan(GROK, whole(Service::Grok, "Ja."));
        simulated.ask(Service::Grok, &question()).await.0.unwrap();
        assert_eq!(
            simulated.seen(GROK).pop().unwrap().bearer(),
            "Bearer access-2"
        );

        simulated.plan(GROK_TOKEN, tokens(3));
        for _ in 0..2 {
            simulated.plan(GROK, Answer::Json(status, xai("permission-denied", old)));
        }
        assert_eq!(
            simulated.ask(Service::Grok, &question()).await.0,
            Err(Problem::Failed)
        );
    }
    assert_eq!(simulated.seen(GROK_TOKEN).len(), exchanges + 4);

    // What the service said is in the log, not only its code.
    let logged = LOGGED.lock().unwrap();
    assert!(
        logged
            .iter()
            .any(|line| line.contains("code invalid-argument")
                && line.contains("Invalid reasoning effort."))
    );
}

#[tokio::test]
async fn a_sign_in_with_grok_ends_only_when_its_token_is_refused() {
    let simulated = Simulated::start().await;
    for status in [400, 401] {
        simulated.keys.put("grok", &grok_entry("user-3"));
        for (other, problem) in [
            (403, Problem::NotEligible),
            (429, Problem::RateLimited),
            (503, Problem::Overloaded),
        ] {
            simulated.plan(GROK_TOKEN, Answer::Json(other, json!({ "error": "no" })));
            assert_eq!(
                simulated.ask(Service::Grok, &question()).await.0,
                Err(problem)
            );
            assert!(simulated.keys.get("grok").unwrap().contains("refresh-0"));
        }
        simulated.plan(GROK_TOKEN, Answer::Json(status, json!({ "error": "any" })));
        for _ in 0..2 {
            let (round, _) = simulated.ask(Service::Grok, &question()).await;
            assert_eq!(round, Err(Problem::SignInAgain));
        }
        let expired = Account::Expired {
            email: Some("lehrkraft@example.org".into()),
        };
        assert_eq!(simulated.ai.accounts().await.grok, expired);
        assert!(simulated.seen(GROK).is_empty());
        let form = simulated.seen(GROK_TOKEN)[0].form();
        assert_eq!(
            (form["client_id"].as_str(), form.contains_key("resource")),
            (GROK_CLIENT, false)
        );

        // Only the same person can go on with it. Somebody else has to disconnect first.
        simulated.plan(GROK_CODE, device(&json!(1)));
        simulated.plan(GROK_TOKEN, agreed("user-4"));
        assert_eq!(sign_in_grok(&simulated).await.0, Err(Problem::OtherAccount));
        assert_eq!(simulated.ai.accounts().await.grok, expired);
        simulated.plan(GROK_CODE, device(&json!(1)));
        simulated.plan(GROK_TOKEN, agreed("user-3"));
        sign_in_grok(&simulated).await.0.unwrap();

        simulated.plan(GROK_REVOKE, Answer::Json(200, json!({})));
        assert_eq!(simulated.ai.disconnect(Service::Grok).await, Ok(true));
        assert_eq!(
            simulated.seen(GROK_REVOKE).pop().unwrap().form()["token"],
            "refresh-9"
        );
        assert_eq!(simulated.keys.get("grok"), None);
    }
}
