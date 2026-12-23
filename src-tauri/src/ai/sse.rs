//! Server-sent events, as both services stream them.
//!
//! Based on `src-tauri/src/coach/sse.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0.
//! Changed on 2026-12-23: limits for long programs from the model, also for the whole stream.

use std::collections::VecDeque;

use tokio_util::sync::CancellationToken;

use super::Problem;
use super::http::{Limits, log, unless_cancelled, unreachable};

/// The events of one answer.
pub(super) struct Events {
    response: reqwest::Response,
    limits: Limits,
    received: usize,
    decoder: Decoder,
}

impl Events {
    pub(super) fn new(response: reqwest::Response, limits: Limits) -> Self {
        Self {
            response,
            limits,
            received: 0,
            decoder: Decoder::new(limits.event),
        }
    }

    /// The content of the next event, or nothing at the end. An event that was cut off is left out.
    pub(super) async fn next(
        &mut self,
        cancellation: &CancellationToken,
    ) -> Result<Option<String>, Problem> {
        loop {
            if let Some(event) = self.decoder.events.pop_front() {
                return Ok(Some(event));
            }
            let chunk = unless_cancelled(cancellation, self.response.chunk()).await?;
            let chunk = chunk.map_err(|error| unreachable(&error))?;
            let Some(chunk) = chunk else {
                return Ok(None);
            };
            self.received += chunk.len();
            if self.received > self.limits.stream {
                log("an answer was longer than allowed", &[]);
                return Err(Problem::Failed);
            }
            if let Err(reason) = self.decoder.push(&chunk) {
                log(reason, &[]);
                return Err(Problem::Failed);
            }
        }
    }
}

/// Turns pieces of the answer into the `data` of complete events.
struct Decoder {
    limit: usize,
    line: Vec<u8>,
    data: Option<String>,
    events: VecDeque<String>,
}

impl Decoder {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            line: Vec::new(),
            data: None,
            events: VecDeque::new(),
        }
    }

    fn push(&mut self, chunk: &[u8]) -> Result<(), &'static str> {
        let mut rest = chunk;
        while let Some(end) = rest.iter().position(|&byte| byte == b'\n') {
            self.extend_line(&rest[..end])?;
            rest = &rest[end + 1..];
            let line = std::mem::take(&mut self.line);
            self.accept_line(line.strip_suffix(b"\r").unwrap_or(&line))?;
        }
        self.extend_line(rest)
    }

    fn extend_line(&mut self, bytes: &[u8]) -> Result<(), &'static str> {
        if self.line.len() + bytes.len() > self.limit {
            return Err("an event was longer than allowed");
        }
        self.line.extend_from_slice(bytes);
        Ok(())
    }

    fn accept_line(&mut self, line: &[u8]) -> Result<(), &'static str> {
        if line.is_empty() {
            self.events.extend(self.data.take());
            return Ok(());
        }
        // Comments and the fields `event`, `id` and `retry` say nothing that is needed.
        let Some(value) = line.strip_prefix(b"data:") else {
            return Ok(());
        };
        let value = value.strip_prefix(b" ").unwrap_or(value);
        let value = std::str::from_utf8(value).map_err(|_| "an event was not text")?;
        match &mut self.data {
            Some(data) if data.len() + value.len() >= self.limit => {
                return Err("an event was longer than allowed");
            }
            Some(data) => {
                data.push('\n');
                data.push_str(value);
            }
            None => self.data = Some(value.to_owned()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(chunks: &[&[u8]], limit: usize) -> Result<Vec<String>, &'static str> {
        let mut decoder = Decoder::new(limit);
        for chunk in chunks {
            decoder.push(chunk)?;
        }
        Ok(decoder.events.into())
    }

    #[test]
    fn events_are_the_same_however_they_are_cut() {
        let body = "data: {\"a\":\"ä\"}\n\nevent: x\ndata: zwei\r\ndata:drei\r\n\r\n: note\n\ndata: cut off\n"
            .as_bytes();
        let whole = decode(&[body], 100).unwrap();
        assert_eq!(whole, ["{\"a\":\"ä\"}", "zwei\ndrei"]);
        for split in 1..body.len() {
            let (head, tail) = body.split_at(split);
            assert_eq!(decode(&[head, tail], 100).unwrap(), whole, "{split}");
        }
    }

    #[test]
    fn an_event_that_is_too_long_or_not_text_is_refused() {
        assert!(decode(&[b"data: 12345"], 11).is_ok());
        assert!(decode(&[b"data: 12345", b"6"], 11).is_err());
        assert!(decode(&[b"data: 12345\ndata: 12345\n"], 11).is_ok());
        assert!(decode(&[b"data: 12345\ndata: 123456\n"], 12).is_ok());
        assert!(decode(&[b"data: 123456\ndata: 123456\n"], 12).is_err());
        assert!(decode(&[b"data: \xff\n\n"], 100).is_err());
    }
}
