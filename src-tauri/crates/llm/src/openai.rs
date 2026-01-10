use base64::Engine as _;
use base64::display::Base64Display;
use base64::engine::general_purpose;
use bytes::{BufMut, Bytes, BytesMut};
use flate2::{Compression, write::GzEncoder};
use futures::TryStreamExt;
use reqwest::Body;
use serde::{
    Deserialize, Serialize,
    ser::{SerializeMap, SerializeSeq, Serializer},
};
use std::collections::HashMap;
use std::collections::VecDeque;
use std::fmt;
use std::io::Write;
use std::pin::Pin;

use crate::{
    LlmChatMessage, LlmChatMessageBinaryContentPart, LlmChatMessageContent,
    LlmChatMessageContentPart, LlmChatMessageToolCallContentPart, LlmChatResponse,
    LlmChatStreamDeltaResponse, LlmChatStreamEvent, LlmRole, LlmSendReasoningMode, LlmTokenUsage,
    LlmRequestCompressionMode, LlmToolDefinition,
};
use local_cua_eventsource::EventSourceStream;

const DATA_URI_PREFIX: &str = "data:";
const DATA_URI_BASE64_SEP: &str = ";base64,";

fn fmt_data_uri(f: &mut fmt::Formatter<'_>, mime_type: &str, data: &[u8]) -> fmt::Result {
    f.write_str(DATA_URI_PREFIX)?;
    f.write_str(mime_type)?;
    f.write_str(DATA_URI_BASE64_SEP)?;
    write!(
        f,
        "{}",
        Base64Display::new(data, &general_purpose::STANDARD)
    )
}

fn role_to_openai(role: LlmRole) -> &'static str {
    match role {
        LlmRole::System => "system",
        LlmRole::User => "user",
        LlmRole::Assistant => "assistant",
        LlmRole::Tool => "tool",
    }
}

/// A `data:` URI serializer that avoids allocating an intermediate `String`.
///
/// Uses `serde_json::Serializer::collect_str()` which streams the `Display` output directly into the
/// JSON output writer (with escaping) rather than formatting into a temporary `String`.
struct OpenAiDataUri<'a> {
    mime_type: &'a str,
    data: &'a [u8],
}

impl fmt::Display for OpenAiDataUri<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_data_uri(f, self.mime_type, self.data)
    }
}

impl Serialize for OpenAiDataUri<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

#[cfg(test)]
fn last_user_idx(msgs: &[LlmChatMessage]) -> Option<usize> {
    msgs.iter().rposition(|m| matches!(m.role, LlmRole::User))
}

fn ir_content_has_any_flattened_output(content: &LlmChatMessageContent) -> bool {
    content.parts.iter().any(|part| match part {
        LlmChatMessageContentPart::Text(text) => !text.is_empty(),
        LlmChatMessageContentPart::Binary(_) => true,
        LlmChatMessageContentPart::ToolCall(_) | LlmChatMessageContentPart::ToolResponse(_) => {
            false
        }
    })
}

struct OpenAiFlatContent<'a> {
    content: &'a LlmChatMessageContent,
}

impl fmt::Display for OpenAiFlatContent<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut non_empty = false;
        for part in &self.content.parts {
            if non_empty {
                f.write_str("\n")?;
            }
            match part {
                LlmChatMessageContentPart::Text(text) => {
                    f.write_str(text)?;
                    if !text.is_empty() {
                        non_empty = true;
                    }
                }
                LlmChatMessageContentPart::Binary(bin) => {
                    fmt_data_uri(f, &bin.mime_type, bin.data.as_ref())?;
                    non_empty = true;
                }
                LlmChatMessageContentPart::ToolCall(_)
                | LlmChatMessageContentPart::ToolResponse(_) => {
                    // NOTE: Intentionally serializes "empty lines" when these parts appear after
                    // non-empty text/binary content, matching our historical flattening behavior.
                }
            }
        }
        Ok(())
    }
}

impl Serialize for OpenAiFlatContent<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

struct OpenAiToolFunction<'a> {
    name: &'a str,
    arguments: &'a str,
}

impl Serialize for OpenAiToolFunction<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("name", self.name)?;
        map.serialize_entry("arguments", self.arguments)?;
        SerializeMap::end(map)
    }
}

struct OpenAiToolCall<'a> {
    tc: &'a LlmChatMessageToolCallContentPart,
}

impl Serialize for OpenAiToolCall<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let args = match &self.tc.arguments {
            serde_json::Value::String(s) => std::borrow::Cow::Borrowed(s.as_str()),
            other => std::borrow::Cow::Owned(
                serde_json::to_string(other).map_err(serde::ser::Error::custom)?,
            ),
        };

        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("id", &self.tc.call_id)?;
        map.serialize_entry("type", "function")?;
        map.serialize_entry(
            "function",
            &OpenAiToolFunction {
                name: &self.tc.tool_name,
                arguments: args.as_ref(),
            },
        )?;
        SerializeMap::end(map)
    }
}

struct OpenAiImageUrl<'a> {
    mime_type: &'a str,
    data: &'a [u8],
}

impl Serialize for OpenAiImageUrl<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let uri = OpenAiDataUri {
            mime_type: self.mime_type,
            data: self.data,
        };
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry("url", &uri)?;
        SerializeMap::end(map)
    }
}

struct OpenAiFile<'a> {
    filename: &'a str,
    mime_type: &'a str,
    data: &'a [u8],
}

impl Serialize for OpenAiFile<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let uri = OpenAiDataUri {
            mime_type: self.mime_type,
            data: self.data,
        };
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("filename", self.filename)?;
        map.serialize_entry("file_data", &uri)?;
        SerializeMap::end(map)
    }
}

struct OpenAiContentPart<'a> {
    part: &'a LlmChatMessageContentPart,
}

impl Serialize for OpenAiContentPart<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self.part {
            LlmChatMessageContentPart::Text(text) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "text")?;
                map.serialize_entry("text", text)?;
                SerializeMap::end(map)
            }
            LlmChatMessageContentPart::Binary(bin) => {
                if bin.mime_type.starts_with("image/") {
                    let mut map = serializer.serialize_map(Some(2))?;
                    map.serialize_entry("type", "image_url")?;
                    map.serialize_entry(
                        "image_url",
                        &OpenAiImageUrl {
                            mime_type: &bin.mime_type,
                            data: bin.data.as_ref(),
                        },
                    )?;
                    SerializeMap::end(map)
                } else {
                    // NOTE: This uses a `type:"file"` content part encoding as requested; confirm provider compatibility
                    // if targeting strict `/v1/chat/completions` implementations.
                    let filename = bin.filename.as_deref().unwrap_or("file");
                    let mut map = serializer.serialize_map(Some(2))?;
                    map.serialize_entry("type", "file")?;
                    map.serialize_entry(
                        "file",
                        &OpenAiFile {
                            filename,
                            mime_type: &bin.mime_type,
                            data: bin.data.as_ref(),
                        },
                    )?;
                    SerializeMap::end(map)
                }
            }
            other => Err(serde::ser::Error::custom(format!(
                "invalid content part for OpenAI message content: {other:?}"
            ))),
        }
    }
}

struct OpenAiContentValue<'a> {
    role: LlmRole,
    has_tool_calls: bool,
    parts: &'a [LlmChatMessageContentPart],
}

impl Serialize for OpenAiContentValue<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut text_only: Option<&str> = None;
        let mut content_count = 0usize;
        for part in self.parts {
            match part {
                LlmChatMessageContentPart::Text(text) => {
                    content_count += 1;
                    if content_count == 1 {
                        text_only = Some(text.as_str());
                    } else {
                        text_only = None;
                    }
                }
                LlmChatMessageContentPart::Binary(_) => {
                    content_count += 1;
                    text_only = None;
                }
                _ => {}
            }
        }

        if content_count == 0 {
            if matches!(self.role, LlmRole::Assistant) && self.has_tool_calls {
                return serializer.serialize_none();
            }
            return serializer.serialize_str("");
        }

        if content_count == 1 {
            if let Some(text) = text_only {
                return serializer.serialize_str(text);
            }
        }

        let mut seq = serializer.serialize_seq(Some(content_count))?;
        for part in self.parts {
            match part {
                LlmChatMessageContentPart::Text(_) | LlmChatMessageContentPart::Binary(_) => {
                    seq.serialize_element(&OpenAiContentPart { part })?;
                }
                _ => {}
            }
        }
        SerializeSeq::end(seq)
    }
}

struct OpenAiToolCalls<'a> {
    parts: &'a [LlmChatMessageContentPart],
}

impl Serialize for OpenAiToolCalls<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut seq = serializer.serialize_seq(None)?;
        for part in self.parts {
            if let LlmChatMessageContentPart::ToolCall(tc) = part {
                seq.serialize_element(&OpenAiToolCall { tc })?;
            }
        }
        SerializeSeq::end(seq)
    }
}

struct EmptyObject;

impl Serialize for EmptyObject {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_map(Some(0))?.end()
    }
}

struct EmptyArray;

impl Serialize for EmptyArray {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_seq(Some(0))?.end()
    }
}

struct OpenAiToolParameters<'a> {
    schema: Option<&'a serde_json::Value>,
}

impl Serialize for OpenAiToolParameters<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self.schema {
            Some(schema) => schema.serialize(serializer),
            None => {
                let mut map = serializer.serialize_map(Some(3))?;
                map.serialize_entry("type", "object")?;
                map.serialize_entry("properties", &EmptyObject)?;
                map.serialize_entry("required", &EmptyArray)?;
                SerializeMap::end(map)
            }
        }
    }
}

struct OpenAiToolFunctionDefinition<'a> {
    tool: &'a LlmToolDefinition,
}

impl Serialize for OpenAiToolFunctionDefinition<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut len = 2usize; // name + parameters
        if self.tool.description.is_some() {
            len += 1;
        }

        let mut map = serializer.serialize_map(Some(len))?;
        map.serialize_entry("name", &self.tool.name)?;
        if let Some(desc) = &self.tool.description {
            map.serialize_entry("description", desc)?;
        }
        map.serialize_entry(
            "parameters",
            &OpenAiToolParameters {
                schema: self.tool.schema.as_ref(),
            },
        )?;
        SerializeMap::end(map)
    }
}

struct OpenAiToolDefinition<'a> {
    tool: &'a LlmToolDefinition,
}

impl Serialize for OpenAiToolDefinition<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("type", "function")?;
        map.serialize_entry(
            "function",
            &OpenAiToolFunctionDefinition { tool: self.tool },
        )?;
        SerializeMap::end(map)
    }
}

struct OpenAiToolDefinitions<'a> {
    tools: &'a [LlmToolDefinition],
}

impl Serialize for OpenAiToolDefinitions<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut seq = serializer.serialize_seq(Some(self.tools.len()))?;
        for tool in self.tools {
            seq.serialize_element(&OpenAiToolDefinition { tool })?;
        }
        SerializeSeq::end(seq)
    }
}

struct OpenAiToolMessage<'a> {
    tool_call_id: &'a str,
    content: &'a LlmChatMessageContent,
}

impl Serialize for OpenAiToolMessage<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("role", "tool")?;
        map.serialize_entry("tool_call_id", self.tool_call_id)?;
        map.serialize_entry(
            "content",
            &OpenAiFlatContent {
                content: self.content,
            },
        )?;
        SerializeMap::end(map)
    }
}

struct OpenAiNormalMessage<'a> {
    role: LlmRole,
    include_reasoning: bool,
    msg: &'a LlmChatMessage,
}

impl Serialize for OpenAiNormalMessage<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut has_tool_calls = false;
        for part in &self.msg.content.parts {
            match part {
                LlmChatMessageContentPart::ToolCall(_) => has_tool_calls = true,
                LlmChatMessageContentPart::ToolResponse(_) => {
                    return Err(serde::ser::Error::custom(
                        "ToolResponse content part must be sent with role=Tool",
                    ));
                }
                _ => {}
            }
        }

        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("role", role_to_openai(self.role))?;
        map.serialize_entry(
            "content",
            &OpenAiContentValue {
                role: self.role,
                has_tool_calls,
                parts: &self.msg.content.parts,
            },
        )?;

        if self.include_reasoning && matches!(self.role, LlmRole::Assistant) {
            if ir_content_has_any_flattened_output(&self.msg.reasoning_content) {
                map.serialize_entry(
                    "reasoning_content",
                    &OpenAiFlatContent {
                        content: &self.msg.reasoning_content,
                    },
                )?;
            }
        }

        if has_tool_calls {
            map.serialize_entry(
                "tool_calls",
                &OpenAiToolCalls {
                    parts: &self.msg.content.parts,
                },
            )?;
        }

        SerializeMap::end(map)
    }
}

struct OpenAiMessages<'s, 'm> {
    segments: &'s [&'m [LlmChatMessage]],
    send_reasonings: LlmSendReasoningMode,
    last_user_idx: Option<usize>,
}

impl Serialize for OpenAiMessages<'_, '_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut seq = serializer.serialize_seq(None)?;

        let mut idx = 0usize;
        for seg in self.segments {
            for msg in seg.iter() {
                let include_reasoning = match self.send_reasonings {
                    LlmSendReasoningMode::DoNotSend => false,
                    LlmSendReasoningMode::SendCurrentTurnOnly => match self.last_user_idx {
                        Some(i) => idx > i,
                        None => true,
                    },
                    LlmSendReasoningMode::SendAll => true,
                };

                match msg.role {
                    LlmRole::Tool => {
                        let mut any = false;
                        for part in &msg.content.parts {
                            let LlmChatMessageContentPart::ToolResponse(tool_resp) = part else {
                                continue;
                            };
                            any = true;
                            seq.serialize_element(&OpenAiToolMessage {
                                tool_call_id: &tool_resp.call_id,
                                content: &tool_resp.content,
                            })?;
                        }
                        if !any {
                            return Err(serde::ser::Error::custom(
                                "Tool role message must contain a ToolResponse content part",
                            ));
                        }
                    }
                    other_role => {
                        seq.serialize_element(&OpenAiNormalMessage {
                            role: other_role,
                            include_reasoning,
                            msg,
                        })?;
                    }
                }

                idx += 1;
            }
        }

        SerializeSeq::end(seq)
    }
}

struct OpenAiCompletionRequest<'a, 's, 'm> {
    model: &'a str,
    msgs: &'s [&'m [LlmChatMessage]],
    tools: &'a [LlmToolDefinition],
    stream: bool,
    extra_body: &'a serde_json::Value,
    send_reasonings: LlmSendReasoningMode,
    last_user_idx: Option<usize>,
}

impl Serialize for OpenAiCompletionRequest<'_, '_, '_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let extra_len = match self.extra_body {
            serde_json::Value::Null => 0,
            serde_json::Value::Object(obj) => obj.len(),
            _ => {
                return Err(serde::ser::Error::custom(
                    "OpenAI extra_body must be a JSON object",
                ));
            }
        };

        let mut len = 3usize; // model, messages, stream
        if !self.tools.is_empty() {
            len += 1; // tools
        }
        len += extra_len;

        let mut map = serializer.serialize_map(Some(len))?;
        map.serialize_entry("model", self.model)?;
        map.serialize_entry(
            "messages",
            &OpenAiMessages {
                segments: self.msgs,
                send_reasonings: self.send_reasonings,
                last_user_idx: self.last_user_idx,
            },
        )?;
        map.serialize_entry("stream", &self.stream)?;

        if !self.tools.is_empty() {
            map.serialize_entry("tools", &OpenAiToolDefinitions { tools: self.tools })?;
        }

        if let serde_json::Value::Object(obj) = self.extra_body {
            for (k, v) in obj {
                let conflicts = k == "model"
                    || k == "messages"
                    || k == "stream"
                    || (!self.tools.is_empty() && k == "tools");
                if conflicts {
                    return Err(serde::ser::Error::custom(format!(
                        "OpenAI extra_body contains a conflicting top-level field: {k}"
                    )));
                }
                map.serialize_entry(k, v)?;
            }
        }

        SerializeMap::end(map)
    }
}

#[cfg(test)]
fn ir_messages_to_openai_messages(
    msgs: impl IntoIterator<Item = LlmChatMessage>,
    send_reasonings: LlmSendReasoningMode,
) -> crate::error::Result<Vec<serde_json::Value>> {
    let msgs: Vec<LlmChatMessage> = msgs.into_iter().collect();
    let last_user_idx = last_user_idx(&msgs);
    let segs = [&msgs[..]];
    let v = serde_json::to_value(OpenAiMessages {
        segments: &segs,
        send_reasonings,
        last_user_idx,
    })?;

    match v {
        serde_json::Value::Array(arr) => Ok(arr),
        _ => crate::bail!("OpenAI messages serialization must be a JSON array"),
    }
}

fn compute_last_user_idx(msgs: &[&[LlmChatMessage]]) -> Option<usize> {
    let mut last_user_idx = None;
    let mut idx = 0usize;
    for seg in msgs {
        for msg in seg.iter() {
            if matches!(msg.role, LlmRole::User) {
                last_user_idx = Some(idx);
            }
            idx += 1;
        }
    }
    last_user_idx
}

fn serialize_completion_request_json<W: Write>(
    writer: &mut W,
    model: &str,
    msgs: &[&[LlmChatMessage]],
    tools: &[LlmToolDefinition],
    stream: bool,
    extra_body: &serde_json::Value,
    send_reasonings: LlmSendReasoningMode,
) -> crate::error::Result<()> {
    let mut ser = serde_json::Serializer::new(writer);
    OpenAiCompletionRequest {
        model,
        msgs,
        tools,
        stream,
        extra_body,
        send_reasonings,
        last_user_idx: compute_last_user_idx(msgs),
    }
    .serialize(&mut ser)?;
    Ok(())
}

fn assemble_completion_request_bytes(
    model: &str,
    msgs: &[&[LlmChatMessage]],
    tools: &[LlmToolDefinition],
    stream: bool,
    extra_body: &serde_json::Value,
    send_reasonings: LlmSendReasoningMode,
) -> crate::error::Result<Bytes> {
    // TODO: Avoid buffering the full JSON request body in memory (especially with large binary
    // attachments).
    //
    // Why this isn't implemented yet:
    // - `serde_json::Serializer` writes to a synchronous `std::io::Write`, while `reqwest::Body`
    //   wants an async producer (`Stream<Item = Bytes>` / async reader). Bridging these typically
    //   requires a background task + channel/pipe.
    // - That bridge adds non-trivial overhead/complexity: backpressure wiring, cancellation, and
    //   propagating serialization errors from the producer into the HTTP request.
    //
    // If we do it, prefer: stream JSON + stream base64 encoding directly into the body.
    let mut bytes = BytesMut::with_capacity(8 * 1024).writer();

    serialize_completion_request_json(
        &mut bytes,
        model,
        msgs,
        tools,
        stream,
        extra_body,
        send_reasonings,
    )?;

    Ok(bytes.into_inner().freeze())
}

fn assemble_completion_request_body(
    model: &str,
    msgs: &[&[LlmChatMessage]],
    tools: &[LlmToolDefinition],
    stream: bool,
    extra_body: &serde_json::Value,
    send_reasonings: LlmSendReasoningMode,
    request_compression: LlmRequestCompressionMode,
) -> crate::error::Result<(Body, Option<&'static str>)> {
    match request_compression {
        LlmRequestCompressionMode::Off => {
            let body = assemble_completion_request_bytes(
                model,
                msgs,
                tools,
                stream,
                extra_body,
                send_reasonings,
            )?;
            Ok((Body::from(body), None))
        }
        LlmRequestCompressionMode::Gzip => {
            let mut enc = GzEncoder::new(Vec::new(), Compression::default());
            serialize_completion_request_json(
                &mut enc,
                model,
                msgs,
                tools,
                stream,
                extra_body,
                send_reasonings,
            )?;
            let compressed = enc.finish()?;
            Ok((Body::from(compressed), Some("gzip")))
        }
        LlmRequestCompressionMode::Zstd => {
            let mut enc = zstd::stream::write::Encoder::new(Vec::new(), 0)?;
            serialize_completion_request_json(
                &mut enc,
                model,
                msgs,
                tools,
                stream,
                extra_body,
                send_reasonings,
            )?;
            let compressed = enc.finish()?;
            Ok((Body::from(compressed), Some("zstd")))
        }
    }
}

fn disassemble_completion_response(resp_bytes: Bytes) -> crate::error::Result<LlmChatResponse> {
    #[derive(Deserialize)]
    struct ToolCallFn {
        name: String,
        arguments: String,
    }

    #[derive(Deserialize)]
    struct ToolCall {
        id: String,
        #[serde(rename = "type")]
        _ty: String,
        function: ToolCallFn,
    }

    #[derive(Deserialize)]
    struct Message {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning_content: Option<String>,
        #[serde(default)]
        content: Option<serde_json::Value>,
        #[serde(default)]
        tool_calls: Vec<ToolCall>,
    }

    #[derive(Deserialize)]
    struct Choice {
        message: Message,
        #[allow(dead_code)]
        finish_reason: Option<String>,
    }

    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        choices: Vec<Choice>,
        #[serde(default)]
        usage: Option<serde_json::Value>,
        error: Option<serde_json::Value>,
    }

    let resp: Response = serde_json::from_slice(&resp_bytes)?;
    if let Some(error) = resp.error {
        crate::bail!("OpenAI API error: {}", error);
    }

    let Some(choice) = resp.choices.into_iter().next() else {
        crate::bail!("OpenAI API response missing choices");
    };

    let mut parts = Vec::new();
    if let Some(content) = choice.message.content {
        parts.extend(openai_content_to_ir_parts(content)?);
    }

    for tc in choice.message.tool_calls {
        let args = serde_json::from_str(&tc.function.arguments)
            .unwrap_or_else(|_| serde_json::Value::String(tc.function.arguments));
        parts.push(LlmChatMessageContentPart::ToolCall(
            LlmChatMessageToolCallContentPart {
                call_id: tc.id,
                tool_name: tc.function.name,
                arguments: args,
            },
        ));
    }

    let msg = LlmChatMessage {
        role: LlmRole::Assistant,
        content: LlmChatMessageContent { parts },
        reasoning_content: choice
            .message
            .reasoning_content
            .map(|s| LlmChatMessageContent::text(s))
            .unwrap_or_default(),
        reasoning_signature: None,
    };

    let usage = resp
        .usage
        .and_then(|usage| openai_usage_to_token_usage(&usage));
    Ok(LlmChatResponse {
        message: msg,
        usage,
    })
}

fn openai_content_to_ir_parts(
    content: serde_json::Value,
) -> crate::error::Result<Vec<LlmChatMessageContentPart>> {
    fn try_parse_data_uri(url: &str) -> Option<(String, Bytes)> {
        let url = url.strip_prefix(DATA_URI_PREFIX)?;
        let (mime, rest) = url.split_once(DATA_URI_BASE64_SEP)?;
        let decoded = general_purpose::STANDARD.decode(rest.as_bytes()).ok()?;
        Some((mime.to_string(), Bytes::from(decoded)))
    }

    let mut parts = Vec::new();
    match content {
        serde_json::Value::Null => {}
        serde_json::Value::String(s) => parts.push(LlmChatMessageContentPart::text(s)),
        serde_json::Value::Array(items) => {
            for item in items {
                let serde_json::Value::Object(obj) = item else {
                    continue;
                };
                let Some(serde_json::Value::String(ty)) = obj.get("type") else {
                    continue;
                };
                match ty.as_str() {
                    "text" => {
                        if let Some(serde_json::Value::String(text)) = obj.get("text") {
                            parts.push(LlmChatMessageContentPart::text(text.clone()));
                        }
                    }
                    "image_url" => {
                        let url = obj
                            .get("image_url")
                            .and_then(|v| v.as_object())
                            .and_then(|o| o.get("url"))
                            .and_then(|v| v.as_str());
                        let Some(url) = url else {
                            continue;
                        };
                        if let Some((mime, base64_data)) = try_parse_data_uri(url) {
                            parts.push(LlmChatMessageContentPart::Binary(
                                LlmChatMessageBinaryContentPart {
                                    mime_type: mime,
                                    data: base64_data,
                                    filename: None,
                                },
                            ));
                        } else {
                            parts.push(LlmChatMessageContentPart::text(url.to_string()));
                        }
                    }
                    "file" => {
                        let file = obj.get("file").and_then(|v| v.as_object());
                        let Some(file) = file else { continue };
                        let filename = file
                            .get("filename")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        let file_data = file.get("file_data").and_then(|v| v.as_str());
                        let Some(file_data) = file_data else { continue };
                        if let Some((mime, base64_data)) = try_parse_data_uri(file_data) {
                            parts.push(LlmChatMessageContentPart::Binary(
                                LlmChatMessageBinaryContentPart {
                                    mime_type: mime,
                                    data: base64_data,
                                    filename,
                                },
                            ));
                        } else {
                            parts.push(LlmChatMessageContentPart::text(file_data.to_string()));
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }

    Ok(parts)
}

#[derive(Debug, Clone)]
struct ToolCallDeltaFrag {
    /// Tool-call position in `delta.tool_calls[]`.
    ///
    /// OpenAI's official streaming helpers aggregate tool call deltas by `index` (not by `id`).
    index: usize,
    id: Option<String>,
    name: Option<String>,
    arguments_fragment: Option<String>,
}

#[derive(Default)]
struct PendingToolCall {
    id: Option<String>,
    name: String,
    arguments: String,
}

/// Aggregates streaming tool-call deltas "the OpenAI SDK way":
/// - Group by `tool_calls[i].index`
/// - Concatenate `function.arguments` fragments as they arrive
/// - Only emit tool calls once the full request finishes (`[DONE]` / EOF)
///
/// This avoids exposing `arguments_delta` (fragmented JSON) to callers.
#[derive(Default)]
struct ToolCallAccumulator {
    calls: HashMap<usize, PendingToolCall>,
}

impl ToolCallAccumulator {
    fn ingest(&mut self, frags: Vec<ToolCallDeltaFrag>) {
        for frag in frags {
            let call = self.calls.entry(frag.index).or_default();

            if call.id.is_none() {
                call.id = frag.id;
            }

            if let Some(name_frag) = frag.name {
                if !name_frag.is_empty() {
                    if call.name.is_empty() {
                        call.name = name_frag;
                    } else if !call.name.ends_with(&name_frag) {
                        call.name.push_str(&name_frag);
                    }
                }
            }

            if let Some(arg_frag) = frag.arguments_fragment {
                call.arguments.push_str(&arg_frag);
            }
        }
    }

    fn finalize(&mut self) -> Vec<LlmChatStreamEvent> {
        let mut indices: Vec<usize> = self.calls.keys().copied().collect();
        indices.sort_unstable();

        let mut out = Vec::new();
        for idx in indices {
            let Some(call) = self.calls.remove(&idx) else {
                continue;
            };
            if call.name.is_empty() && call.arguments.is_empty() {
                continue;
            }

            let args = match serde_json::from_str::<serde_json::Value>(&call.arguments) {
                Ok(v) => v,
                Err(_) => serde_json::Value::String(call.arguments.clone()),
            };

            let call_id = call.id.clone().unwrap_or_else(|| format!("index:{}", idx));

            out.push(LlmChatStreamEvent::Delta(LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::ToolCall(LlmChatMessageToolCallContentPart {
                    call_id,
                    tool_name: call.name.clone(),
                    arguments: args,
                }),
                is_reasoning: false,
            }));
        }

        out
    }
}

struct ParsedStreamChunk {
    events: Vec<LlmChatStreamEvent>,
    tool_call_frags: Vec<ToolCallDeltaFrag>,
    finish_reason: Option<String>,
}

fn openai_usage_to_token_usage(v: &serde_json::Value) -> Option<LlmTokenUsage> {
    #[derive(Deserialize)]
    struct PromptTokensDetails {
        #[serde(default)]
        cached_tokens: Option<u64>,
    }

    #[derive(Deserialize)]
    struct CompletionTokensDetails {
        #[serde(default)]
        reasoning_tokens: Option<u64>,
    }

    #[derive(Deserialize)]
    struct Usage {
        #[serde(default)]
        prompt_tokens: Option<u64>,
        #[serde(default)]
        completion_tokens: Option<u64>,
        #[serde(default)]
        total_tokens: Option<u64>,
        #[serde(default)]
        prompt_tokens_details: Option<PromptTokensDetails>,
        #[serde(default)]
        completion_tokens_details: Option<CompletionTokensDetails>,
    }

    use serde::de::IntoDeserializer;
    let usage: Usage = Usage::deserialize(v.into_deserializer()).ok()?;
    Some(LlmTokenUsage {
        prompt_tokens: usage.prompt_tokens,
        completion_tokens: usage.completion_tokens,
        total_tokens: usage.total_tokens,
        reasoning_tokens: usage
            .completion_tokens_details
            .and_then(|d| d.reasoning_tokens),
        cache_read_tokens: usage.prompt_tokens_details.and_then(|d| d.cached_tokens),
        cache_write_tokens: None,
        tool_tokens: None,
        thoughts_tokens: None,
        raw: Some(v.clone()),
    })
}

/// Parse a single OpenAI stream `data:` payload (JSON) into text/reasoning deltas and tool-call fragments.
///
/// Tool-call fragments are intentionally returned separately so the caller can aggregate them and
/// only emit complete tool calls to downstream consumers.
fn parse_stream_completion_data(data: &str) -> crate::error::Result<ParsedStreamChunk> {
    #[derive(Deserialize)]
    struct DeltaToolCallFn {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        arguments: Option<String>,
    }

    #[derive(Deserialize)]
    struct DeltaToolCall {
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        id: Option<String>,
        #[serde(rename = "type", default)]
        _ty: Option<String>,
        #[serde(default)]
        function: Option<DeltaToolCallFn>,
    }

    #[derive(Deserialize)]
    struct Delta {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reasoning_content: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<String>,
        #[serde(default)]
        tool_calls: Option<Vec<DeltaToolCall>>,
    }

    #[derive(Deserialize)]
    struct Choice {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delta: Option<Delta>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish_reason: Option<String>,
    }

    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        choices: Vec<Choice>,
        #[serde(default)]
        usage: Option<serde_json::Value>,
        error: Option<serde_json::Value>,
    }

    let data = data.trim();
    if data.is_empty() || data == "[DONE]" {
        return Ok(ParsedStreamChunk {
            events: Vec::new(),
            tool_call_frags: Vec::new(),
            finish_reason: None,
        });
    }

    let resp: Response = serde_json::from_str(data)?;
    if let Some(error) = resp.error {
        crate::bail!("OpenAI API error: {}", error);
    }

    let mut events = Vec::new();
    if let Some(usage) = &resp.usage {
        if !usage.is_null() {
            if let Some(usage) = openai_usage_to_token_usage(usage) {
                events.push(LlmChatStreamEvent::Usage(usage));
            }
        }
    }

    let Some(choice) = resp.choices.into_iter().next() else {
        return Ok(ParsedStreamChunk {
            events,
            tool_call_frags: Vec::new(),
            finish_reason: None,
        });
    };

    let Some(delta) = choice.delta else {
        return Ok(ParsedStreamChunk {
            events,
            tool_call_frags: Vec::new(),
            finish_reason: choice.finish_reason,
        });
    };

    if let Some(reasoning) = delta.reasoning_content {
        if !reasoning.is_empty() {
            events.push(LlmChatStreamEvent::Delta(LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::text(reasoning),
                is_reasoning: true,
            }));
        }
    }

    if let Some(content) = delta.content {
        if !content.is_empty() {
            events.push(LlmChatStreamEvent::Delta(LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::text(content),
                is_reasoning: false,
            }));
        }
    }

    let mut tool_call_frags = Vec::new();
    if let Some(tool_calls) = delta.tool_calls {
        for tc in tool_calls {
            let Some(index) = tc.index else { continue };
            let Some(func) = tc.function else {
                continue;
            };
            tool_call_frags.push(ToolCallDeltaFrag {
                index,
                id: tc.id,
                name: func.name,
                arguments_fragment: func.arguments,
            });
        }
    }

    Ok(ParsedStreamChunk {
        events,
        tool_call_frags,
        finish_reason: choice.finish_reason,
    })
}

/// Decode a full OpenAI SSE response body into deltas using the internal SSE decoder.
///
/// This is primarily useful for tests or for non-incremental consumption.
async fn disassemble_stream_completion_response<S, E>(
    byte_stream: S,
) -> crate::error::Result<Vec<LlmChatStreamEvent>>
where
    S: futures::Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    use futures::StreamExt;

    let mut sse = EventSourceStream::new(byte_stream);
    let mut tool_acc = ToolCallAccumulator::default();
    let mut events = Vec::new();

    while let Some(ev) = sse.next().await {
        let ev = ev?;
        if ev.data.trim() == "[DONE]" {
            break;
        }
        let parsed = parse_stream_completion_data(&ev.data)?;
        events.extend(parsed.events);
        tool_acc.ingest(parsed.tool_call_frags);
    }

    events.extend(tool_acc.finalize());
    Ok(events)
}

pub(super) async fn do_chat_completion_request(
    client: &reqwest::Client,
    endpoint: &str,
    model: &str,
    messages: &[&[LlmChatMessage]],
    tools: &[LlmToolDefinition],
    extra_body: &serde_json::Value,
    send_reasonings: LlmSendReasoningMode,
    request_compression: LlmRequestCompressionMode,
) -> crate::error::Result<LlmChatResponse> {
    let (body, content_encoding) = assemble_completion_request_body(
        model,
        messages,
        tools,
        false,
        extra_body,
        send_reasonings,
        request_compression,
    )?;

    let mut req = client.post(endpoint).header("Content-Type", "application/json");
    if let Some(enc) = content_encoding {
        req = req.header("Content-Encoding", enc);
    }
    let resp = req.body(body).send().await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        crate::bail!(
            "OpenAI chat completion request failed: HTTP {}: {}",
            status,
            text
        );
    }

    Ok(disassemble_completion_response(resp.bytes().await?)?)
}

async fn do_stream_chat_completion_request_inner(
    client: &reqwest::Client,
    endpoint: &str,
    body: Body,
    content_encoding: Option<&'static str>,
) -> crate::error::Result<
    Pin<Box<dyn futures::Stream<Item = crate::error::Result<LlmChatStreamEvent>> + Send>>,
> {
    let mut req = client.post(endpoint).header("Content-Type", "application/json");
    if let Some(enc) = content_encoding {
        req = req.header("Content-Encoding", enc);
    }
    let resp = req.body(body).send().await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        crate::bail!(
            "OpenAI chat completion request failed: HTTP {}: {}",
            status,
            text
        );
    }

    let sse = EventSourceStream::new(resp.bytes_stream());

    let stream = futures::stream::try_unfold(
        (
            sse,
            VecDeque::<LlmChatStreamEvent>::new(),
            ToolCallAccumulator::default(),
            false,
        ),
        |(mut sse, mut pending, mut tool_acc, mut done)| async move {
            loop {
                if let Some(ev) = pending.pop_front() {
                    return Ok(Some((ev, (sse, pending, tool_acc, done))));
                }

                if done {
                    let flushed = tool_acc.finalize();
                    pending.extend(flushed);
                    if let Some(ev) = pending.pop_front() {
                        return Ok(Some((ev, (sse, pending, tool_acc, done))));
                    }
                    return Ok(None);
                }

                let Some(ev) = sse.try_next().await? else {
                    done = true;
                    continue;
                };

                if ev.data.trim() == "[DONE]" {
                    done = true;
                    continue;
                }

                let parsed = parse_stream_completion_data(&ev.data)?;
                pending.extend(parsed.events);
                tool_acc.ingest(parsed.tool_call_frags);
            }
        },
    );

    Ok(Box::pin(stream))
}

/// OpenAI streaming chat completion (`stream: true`), yielding incremental deltas as they arrive.
///
/// The returned stream yields `LlmChatStreamEvent` items extracted from each SSE `data:`
/// message (JSON). Provider-specific termination is handled here:
/// - When an SSE message contains `"[DONE]"`, the stream ends.
///
/// Note: Tool-call deltas are buffered and only emitted after the stream finishes, matching the
/// OpenAI SDK's accumulator behavior (aggregate by `tool_calls[i].index`, then emit final tool calls).
pub(super) fn do_stream_chat_completion_request(
    client: &reqwest::Client,
    endpoint: &str,
    model: &str,
    messages: &[&[LlmChatMessage]],
    tools: &[LlmToolDefinition],
    extra_body: &serde_json::Value,
    send_reasonings: LlmSendReasoningMode,
    request_compression: LlmRequestCompressionMode,
) -> crate::error::Result<
    Pin<Box<dyn futures::Stream<Item = crate::error::Result<LlmChatStreamEvent>> + Send>>,
> {
    use futures::StreamExt;

    let (body, content_encoding) = assemble_completion_request_body(
        model,
        messages,
        tools,
        true,
        extra_body,
        send_reasonings,
        request_compression,
    )?;

    let client = client.clone();
    let endpoint = endpoint.to_string();

    let stream = async_stream::try_stream! {
        let mut inner = do_stream_chat_completion_request_inner(&client, &endpoint, body, content_encoding).await?;
        while let Some(item) = inner.next().await {
            yield item?;
        }
    };

    Ok(Box::pin(stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        LlmChatMessageBinaryContentPart, LlmChatMessageContent, LlmChatMessageContentPart,
        LlmChatMessageToolCallContentPart, LlmChatMessageToolResponseContentPart, LlmRole,
        LlmToolDefinition,
    };
    use bytes::Bytes;
    use futures::stream;

    fn msg(role: LlmRole, parts: Vec<LlmChatMessageContentPart>) -> LlmChatMessage {
        LlmChatMessage {
            role,
            content: LlmChatMessageContent { parts },
            reasoning_content: Default::default(),
            reasoning_signature: None,
        }
    }

    fn assemble_completion_request_json(
        model: &str,
        msgs: &[&[LlmChatMessage]],
        tools: &[LlmToolDefinition],
        stream: bool,
        extra_body: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let bytes = assemble_completion_request_bytes(
            model,
            msgs,
            tools,
            stream,
            extra_body,
            LlmSendReasoningMode::DoNotSend,
        )?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    #[test]
    fn maps_simple_text_message_to_openai() {
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::text("hi")],
        )];
        let openai =
            ir_messages_to_openai_messages(messages, LlmSendReasoningMode::DoNotSend).unwrap();
        assert_eq!(openai.len(), 1);
        assert_eq!(openai[0]["role"], "user");
        assert_eq!(openai[0]["content"], "hi");
    }

    #[test]
    fn prepends_first_segment_when_provided() {
        let sys = msg(
            LlmRole::System,
            vec![LlmChatMessageContentPart::text("sys")],
        );
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::text("hi")],
        )];
        let segs = [std::slice::from_ref(&sys), &messages[..]];
        let req =
            assemble_completion_request_json("gpt-test", &segs, &[], false, &serde_json::json!({}))
                .unwrap();
        assert_eq!(req["messages"][0]["role"], "system");
        assert_eq!(req["messages"][0]["content"], "sys");
        assert_eq!(req["messages"][1]["role"], "user");
        assert_eq!(req["messages"][1]["content"], "hi");
    }

    #[test]
    fn maps_image_binary_to_image_url_part() {
        let messages = vec![msg(
            LlmRole::User,
            vec![
                LlmChatMessageContentPart::text("look"),
                LlmChatMessageContentPart::Binary(LlmChatMessageBinaryContentPart {
                    mime_type: "image/png".to_string(),
                    data: Bytes::from_static(b"hello"),
                    filename: Some("x.png".to_string()),
                }),
            ],
        )];
        let openai =
            ir_messages_to_openai_messages(messages, LlmSendReasoningMode::DoNotSend).unwrap();
        assert_eq!(openai[0]["role"], "user");
        assert!(openai[0]["content"].is_array());
        assert_eq!(openai[0]["content"][0]["type"], "text");
        assert_eq!(openai[0]["content"][0]["text"], "look");
        assert_eq!(openai[0]["content"][1]["type"], "image_url");
        assert_eq!(
            openai[0]["content"][1]["image_url"]["url"],
            "data:image/png;base64,aGVsbG8="
        );
    }

    #[test]
    fn maps_non_image_binary_to_file_part() {
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::Binary(
                LlmChatMessageBinaryContentPart {
                    mime_type: "application/pdf".to_string(),
                    data: Bytes::from_static(b"file"),
                    filename: Some("a.pdf".to_string()),
                },
            )],
        )];
        let openai =
            ir_messages_to_openai_messages(messages, LlmSendReasoningMode::DoNotSend).unwrap();
        assert_eq!(openai[0]["role"], "user");
        assert!(openai[0]["content"].is_array());
        assert_eq!(openai[0]["content"][0]["type"], "file");
        assert_eq!(openai[0]["content"][0]["file"]["filename"], "a.pdf");
        assert_eq!(
            openai[0]["content"][0]["file"]["file_data"],
            "data:application/pdf;base64,ZmlsZQ=="
        );
    }

    #[test]
    fn maps_tool_call_part_to_openai_tool_calls() {
        let messages = vec![msg(
            LlmRole::Assistant,
            vec![LlmChatMessageContentPart::ToolCall(
                LlmChatMessageToolCallContentPart {
                    call_id: "call_1".to_string(),
                    tool_name: "get_time".to_string(),
                    arguments: serde_json::json!({"tz":"UTC"}),
                },
            )],
        )];
        let openai =
            ir_messages_to_openai_messages(messages, LlmSendReasoningMode::DoNotSend).unwrap();
        assert_eq!(openai[0]["role"], "assistant");
        assert!(openai[0]["content"].is_null());
        assert_eq!(openai[0]["tool_calls"][0]["id"], "call_1");
        assert_eq!(openai[0]["tool_calls"][0]["type"], "function");
        assert_eq!(openai[0]["tool_calls"][0]["function"]["name"], "get_time");
        assert_eq!(
            openai[0]["tool_calls"][0]["function"]["arguments"],
            "{\"tz\":\"UTC\"}"
        );
    }

    #[test]
    fn maps_tool_response_role_tool() {
        let tool_resp =
            LlmChatMessageContentPart::ToolResponse(LlmChatMessageToolResponseContentPart {
                call_id: "call_1".to_string(),
                content: LlmChatMessageContent {
                    parts: vec![
                        LlmChatMessageContentPart::text("ok"),
                        LlmChatMessageContentPart::Binary(LlmChatMessageBinaryContentPart {
                            mime_type: "application/octet-stream".to_string(),
                            data: Bytes::from_static(&[0, 1, 2, 3]),
                            filename: None,
                        }),
                    ],
                },
            });

        let messages = vec![msg(LlmRole::Tool, vec![tool_resp])];
        let openai =
            ir_messages_to_openai_messages(messages, LlmSendReasoningMode::DoNotSend).unwrap();
        assert_eq!(openai[0]["role"], "tool");
        assert_eq!(openai[0]["tool_call_id"], "call_1");
        assert_eq!(
            openai[0]["content"],
            "ok\ndata:application/octet-stream;base64,AAECAw=="
        );
    }

    #[test]
    fn merges_extra_body_into_top_level_request() {
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::text("hi")],
        )];
        let segs = [&messages[..]];
        let req = assemble_completion_request_json(
            "gpt-test",
            &segs,
            &[],
            false,
            &serde_json::json!({"temperature": 0.1, "max_tokens": 16}),
        )
        .unwrap();
        assert_eq!(req["model"], "gpt-test");
        assert_eq!(req["stream"], false);
        assert_eq!(req["temperature"], 0.1);
        assert_eq!(req["max_tokens"], 16);
    }

    #[test]
    fn rejects_extra_body_conflicting_field() {
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::text("hi")],
        )];
        let segs = [&messages[..]];
        let err = assemble_completion_request_json(
            "gpt-test",
            &segs,
            &[],
            false,
            &serde_json::json!({"stream": null}),
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("OpenAI extra_body contains a conflicting top-level field: stream")
        );
    }

    #[test]
    fn includes_installed_tools_in_request() {
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::text("hi")],
        )];
        let segs = [&messages[..]];
        let tools = vec![LlmToolDefinition::new(
            "get_current_time",
            Some("Get current time".to_string()),
            Some(serde_json::json!({
                "type": "object",
                "properties": {},
                "required": []
            })),
        )];

        let req = assemble_completion_request_json(
            "gpt-test",
            &segs,
            &tools,
            false,
            &serde_json::json!({}),
        )
        .unwrap();

        assert_eq!(req["tools"][0]["type"], "function");
        assert_eq!(req["tools"][0]["function"]["name"], "get_current_time");
        assert_eq!(
            req["tools"][0]["function"]["description"],
            "Get current time"
        );
        assert_eq!(req["tools"][0]["function"]["parameters"]["type"], "object");
    }

    #[test]
    fn rejects_extra_body_tools_when_tools_present() {
        let messages = vec![msg(
            LlmRole::User,
            vec![LlmChatMessageContentPart::text("hi")],
        )];
        let segs = [&messages[..]];
        let tools = vec![LlmToolDefinition::new("t1", None, None)];
        let extra = serde_json::json!({
            "tools": [{
                "type": "function",
                "function": {
                    "name": "extra_tool",
                    "parameters": {"type":"object","properties":{},"required":[]}
                }
            }]
        });

        let err =
            assemble_completion_request_json("gpt-test", &segs, &tools, false, &extra).unwrap_err();
        assert!(
            err.to_string()
                .contains("OpenAI extra_body contains a conflicting top-level field: tools")
        );
    }

    #[test]
    fn send_recent_only_includes_reasoning_after_last_user() {
        let mut before_user = msg(
            LlmRole::Assistant,
            vec![LlmChatMessageContentPart::text("a0")],
        );
        before_user.reasoning_content = LlmChatMessageContent::text("r0");

        let user = msg(LlmRole::User, vec![LlmChatMessageContentPart::text("u")]);

        let mut after_user = msg(
            LlmRole::Assistant,
            vec![LlmChatMessageContentPart::text("a1")],
        );
        after_user.reasoning_content = LlmChatMessageContent::text("r1");

        let openai = ir_messages_to_openai_messages(
            vec![before_user, user, after_user],
            LlmSendReasoningMode::SendCurrentTurnOnly,
        )
        .unwrap();

        assert!(openai[0].get("reasoning_content").is_none());
        assert!(openai[2].get("reasoning_content").is_some());
        assert_eq!(openai[2]["reasoning_content"], "r1");
    }
    #[test]
    fn parses_completion_response_with_tool_calls() {
        let resp = serde_json::json!({
            "choices": [{
                "message": {
                    "content": "hello",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {"name": "get_time", "arguments": "{\"tz\":\"UTC\"}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }]
        });

        let resp = disassemble_completion_response(Bytes::from(serde_json::to_vec(&resp).unwrap()))
            .unwrap();
        let msg = resp.message;
        assert!(matches!(msg.role, LlmRole::Assistant));
        assert!(
            msg.content
                .parts
                .iter()
                .any(|p| matches!(p, LlmChatMessageContentPart::Text(t) if t == "hello"))
        );
        assert!(msg.content.parts.iter().any(|p| match p {
            LlmChatMessageContentPart::ToolCall(tc) =>
                tc.call_id == "call_1" && tc.tool_name == "get_time",
            _ => false,
        }));
    }

    #[tokio::test]
    async fn parses_stream_sse_events_into_deltas() {
        let data1 = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n";
        let data2 = "data: [DONE]\n\n";
        let byte_stream = stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from(&data1[..10])),
            Ok(Bytes::from(&data1[10..])),
            Ok(Bytes::from(data2)),
        ]);

        let events = disassemble_stream_completion_response(byte_stream)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmChatStreamEvent::Delta(d) => assert!(matches!(
                &d.delta,
                LlmChatMessageContentPart::Text(t) if t == "hi"
            )),
            other => panic!("expected Delta event, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn aggregates_stream_tool_call_fragments_and_emits_on_done() {
        let data1 = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"do\",\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n";
        let data2 = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"arguments\":\"1}\"}}]}}]}\n\n";
        let done = "data: [DONE]\n\n";
        let byte_stream = stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from(data1)),
            Ok(Bytes::from(data2)),
            Ok(Bytes::from(done)),
        ]);

        let events = disassemble_stream_completion_response(byte_stream)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmChatStreamEvent::Delta(d) => match &d.delta {
                LlmChatMessageContentPart::ToolCall(tc) => {
                    assert_eq!(tc.call_id, "call_1");
                    assert_eq!(tc.tool_name, "do");
                    assert_eq!(tc.arguments, serde_json::json!({"a": 1}));
                }
                other => panic!("expected ToolCall delta, got {other:?}"),
            },
            other => panic!("expected Delta event, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn parses_stream_usage_chunk_into_usage_event() {
        let data1 = "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2,\"total_tokens\":3}}\n\n";
        let done = "data: [DONE]\n\n";
        let byte_stream = stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from(data1)),
            Ok(Bytes::from(done)),
        ]);

        let events = disassemble_stream_completion_response(byte_stream)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmChatStreamEvent::Usage(u) => {
                assert_eq!(u.prompt_tokens, Some(1));
                assert_eq!(u.completion_tokens, Some(2));
                assert_eq!(u.total_tokens, Some(3));
            }
            other => panic!("expected Usage event, got {other:?}"),
        }
    }

    #[test]
    fn tool_call_arguments_incomplete_are_kept_as_string() {
        let mut acc = ToolCallAccumulator::default();
        acc.ingest(vec![ToolCallDeltaFrag {
            index: 0,
            id: Some("call_1".to_string()),
            name: Some("do".to_string()),
            arguments_fragment: Some("{\"a\":".to_string()),
        }]);

        let events = acc.finalize();
        assert_eq!(events.len(), 1);
        match &events[0] {
            LlmChatStreamEvent::Delta(d) => match &d.delta {
                LlmChatMessageContentPart::ToolCall(tc) => {
                    assert_eq!(tc.call_id, "call_1");
                    assert_eq!(tc.tool_name, "do");
                    assert_eq!(
                        tc.arguments,
                        serde_json::Value::String("{\"a\":".to_string())
                    );
                }
                other => panic!("expected ToolCall delta, got {other:?}"),
            },
            other => panic!("expected Delta event, got {other:?}"),
        }
    }

    #[test]
    fn tool_call_finalize_drains_accumulator() {
        let mut acc = ToolCallAccumulator::default();
        acc.ingest(vec![ToolCallDeltaFrag {
            index: 0,
            id: Some("call_1".to_string()),
            name: Some("do".to_string()),
            arguments_fragment: Some("{\"a\":1}".to_string()),
        }]);

        let events1 = acc.finalize();
        assert_eq!(events1.len(), 1);

        let events2 = acc.finalize();
        assert!(events2.is_empty());
    }
}
