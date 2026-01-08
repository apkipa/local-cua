//! Minimal Server-Sent Events (SSE) / EventSource decoder.
//!
//! This module is intentionally small and dependency-light:
//! - It works on top of `reqwest`'s byte stream (`Response::bytes_stream()`), so we only need
//!   `reqwest` with the `stream` feature enabled.
//! - It does *not* implement reconnection, `Last-Event-ID` replay, or HTTP request management.
//!   Those behaviors are best implemented by the caller (e.g. in a `do_stream_chat_completion_request`).
//!
//! ## What it decodes
//! SSE is a line-oriented format. An event is a sequence of `field:value` lines terminated by an
//! empty line. This decoder supports:
//! - `data:` (may appear multiple times; concatenated with `\n` per SSE spec)
//! - `event:` (optional event name)
//! - `id:` (optional event id)
//! - `retry:` (optional reconnection delay, in milliseconds)
//! - comment lines that start with `:` (ignored)
//!
//! Unknown fields are ignored.
//!
//! ## Usage
//! ```ignore
//! use futures::StreamExt;
//! use crate::llm::eventsource::EventSourceStream;
//!
//! let resp = client.post(url).body(body).send().await?;
//! let mut sse = EventSourceStream::new(resp.bytes_stream());
//!
//! while let Some(ev) = sse.next().await {
//!   let ev = ev?;
//!   // Most APIs put the payload in `ev.data`.
//!   //
//!   // Note: A `"[DONE]"` sentinel is *provider-specific* (e.g. OpenAI chat-completions streaming),
//!   // not part of the SSE spec. Keep this check in your provider adapter layer rather than in
//!   // this generic SSE decoder.
//!   if ev.data.trim() == "[DONE]" { break; } // only if your provider uses it
//! }
//! ```
//!
//! ## Efficiency notes
//! This implementation is optimized for typical API SSE payloads (many small events):
//! - It buffers incoming bytes into a `BytesMut` until it can split complete lines.
//! - It only attempts UTF-8 decoding on complete lines (so multi-byte code points spanning chunks
//!   are handled correctly).
//! - It still copies bytes from the HTTP stream into the internal buffer, and copies field values
//!   into owned `String`s. For OpenAI-like streams, the dominant cost is usually JSON parsing,
//!   not this framing step.
//!
//! Worst-case behavior to be aware of:
//! - If the server sends a very large line/event without newlines, the internal buffer will grow
//!   until it sees a newline (no hard limit is enforced here).
use bytes::{Bytes, BytesMut};
use futures::Stream;
use std::{
    pin::Pin,
    task::{Context, Poll},
};

/// A decoded SSE event.
///
/// For most LLM APIs, only [`EventSourceEvent::data`] is used (it usually contains a JSON blob).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventSourceEvent {
    /// Optional event name from `event: ...`.
    pub event: Option<String>,
    /// Event payload accumulated from one or more `data: ...` lines.
    ///
    /// Per SSE spec, multiple `data:` lines are joined with `\n`.
    pub data: String,
    /// Optional event id from `id: ...`.
    pub id: Option<String>,
    /// Optional reconnection delay (milliseconds) from `retry: ...`.
    pub retry: Option<u64>,
}

#[derive(Default)]
struct EventBuilder {
    event: Option<String>,
    data: String,
    id: Option<String>,
    retry: Option<u64>,
}

impl EventBuilder {
    fn clear(&mut self) {
        self.event = None;
        self.data.clear();
        self.id = None;
        self.retry = None;
    }

    fn has_anything(&self) -> bool {
        !self.data.is_empty() || self.event.is_some() || self.id.is_some() || self.retry.is_some()
    }

    fn finish(&mut self) -> Option<EventSourceEvent> {
        if !self.has_anything() {
            self.clear();
            return None;
        }

        if self.data.ends_with('\n') {
            self.data.pop();
        }

        let event = EventSourceEvent {
            event: self.event.take(),
            data: std::mem::take(&mut self.data),
            id: self.id.take(),
            retry: self.retry.take(),
        };
        self.clear();
        Some(event)
    }
}

/// Minimal SSE (EventSource) decoder for a `reqwest::Response::bytes_stream()`.
///
/// - Decodes SSE framing (`\\n` / `\\r\\n`, blank line terminates an event)
/// - Supports `data`, `event`, `id`, `retry` fields and ignores others
/// - Does not implement auto-reconnect (that can be built on top)
///
/// The input stream must yield raw byte chunks (e.g. `reqwest::Response::bytes_stream()`), and the
/// output stream yields fully-framed SSE events.
pub struct EventSourceStream<S> {
    inner: S,
    buf: BytesMut,
    cur: EventBuilder,
    eof: bool,
}

impl<S> EventSourceStream<S> {
    /// Wrap an incoming byte stream and decode it as SSE.
    ///
    /// This constructor does not validate response headers (e.g. `Content-Type:
    /// text/event-stream`). Validate those in the caller if needed.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            buf: BytesMut::with_capacity(8 * 1024),
            cur: EventBuilder::default(),
            eof: false,
        }
    }

    /// Try to split and return a single line (without `\r`/`\n`) from `self.buf`.
    ///
    /// Returns `None` if there isn't a complete line buffered yet.
    fn try_take_line_bytes(&mut self) -> Option<Bytes> {
        let newline_pos = self.buf.iter().position(|&b| b == b'\n')?;
        let mut line = self.buf.split_to(newline_pos + 1).freeze();
        if line.ends_with(b"\n") {
            line = line.slice(..line.len() - 1);
        }
        if line.ends_with(b"\r") {
            line = line.slice(..line.len() - 1);
        }
        Some(line)
    }

    /// Apply a single SSE `field:value` line to the current in-progress event.
    fn push_field_line(&mut self, line: &str) {
        if line.starts_with(':') {
            return;
        }

        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };

        match field {
            "data" => {
                self.cur.data.push_str(value);
                self.cur.data.push('\n');
            }
            "event" => self.cur.event = Some(value.to_string()),
            "id" => self.cur.id = Some(value.to_string()),
            "retry" => {
                if let Ok(v) = value.trim().parse::<u64>() {
                    self.cur.retry = Some(v);
                }
            }
            _ => {}
        }
    }

    fn try_parse_event(&mut self) -> crate::error::Result<Option<EventSourceEvent>> {
        while let Some(line_bytes) = self.try_take_line_bytes() {
            let line = std::str::from_utf8(&line_bytes)?;
            if line.is_empty() {
                if let Some(event) = self.cur.finish() {
                    return Ok(Some(event));
                }
                continue;
            }
            self.push_field_line(line);
        }

        Ok(None)
    }
}

impl<S, E> Stream for EventSourceStream<S>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    type Item = crate::error::Result<EventSourceEvent>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<<Self as Stream>::Item>> {
        loop {
            match self.try_parse_event() {
                Ok(Some(ev)) => return Poll::Ready(Some(Ok(ev))),
                Ok(None) => {}
                Err(e) => return Poll::Ready(Some(Err(e))),
            }

            if self.eof {
                return Poll::Ready(self.cur.finish().map(Ok));
            }

            match Pin::new(&mut self.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    self.buf.extend_from_slice(&chunk);
                }
                Poll::Ready(Some(Err(e))) => {
                    return Poll::Ready(Some(Err(crate::error::Error::new(e))));
                }
                Poll::Ready(None) => {
                    self.eof = true;
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
