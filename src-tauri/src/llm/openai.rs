use bytes::{BufMut, Bytes, BytesMut};
use reqwest::Body;
use serde::{
    Deserialize, Serialize,
    ser::{SerializeMap, Serializer},
};
use serde_with::serde_as;
use std::collections::VecDeque;
use std::pin::Pin;

use crate::{
    error::bail,
    llm::eventsource::EventSourceStream,
    llm::{
        LlmChatMessageBinaryContentPart, LlmChatMessageContent, LlmChatMessageContentPart,
        LlmChatMessageToolCallContentPart, LlmChatStreamDeltaResponse, LlmRole,
    },
};
use crate::llm::LlmChatMessage;

#[serde_as]
#[derive(Serialize)]
struct OpenAIChatCompletionRequest<T: Serialize> {
    model: String,
    messages: T,
    stream: bool,
}

fn role_to_openai(role: LlmRole) -> &'static str {
    match role {
        LlmRole::System => "system",
        LlmRole::User => "user",
        LlmRole::Assistant => "assistant",
        LlmRole::Tool => "tool",
    }
}

fn to_data_uri(mime_type: &str, base64_data: &str) -> String {
    format!("data:{};base64,{}", mime_type, base64_data)
}

fn openai_content_part_text(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "text", "text": text })
}

fn openai_content_part_binary(bin: &LlmChatMessageBinaryContentPart) -> serde_json::Value {
    let uri = to_data_uri(&bin.mime_type, &bin.base64_data);
    if bin.mime_type.starts_with("image/") {
        serde_json::json!({ "type": "image_url", "image_url": { "url": uri } })
    } else {
        serde_json::json!({
            "type": "file",
            "file": {
                "filename": bin.filename.clone().unwrap_or_else(|| "file".to_string()),
                "file_data": uri,
            }
        })
    }
}

fn flatten_ir_content_to_string(content: &LlmChatMessageContent) -> String {
    let mut out = String::new();
    for part in &content.parts {
        if !out.is_empty() {
            out.push('\n');
        }
        match part {
            LlmChatMessageContentPart::Text(text) => out.push_str(text),
            LlmChatMessageContentPart::Binary(bin) => out.push_str(&to_data_uri(
                &bin.mime_type,
                &bin.base64_data,
            )),
            LlmChatMessageContentPart::ToolCall(_) => {}
            LlmChatMessageContentPart::ToolResponse(_) => {}
        }
    }
    out
}

fn openai_tool_call(tc: &LlmChatMessageToolCallContentPart) -> crate::error::Result<serde_json::Value> {
    let args = match &tc.arguments {
        serde_json::Value::String(s) => s.clone(),
        other => serde_json::to_string(other)?,
    };

    Ok(serde_json::json!({
        "id": tc.call_id,
        "type": "function",
        "function": {
            "name": tc.tool_name,
            "arguments": args,
        }
    }))
}

fn ir_messages_to_openai_messages(
    msgs: impl IntoIterator<Item = LlmChatMessage>,
) -> crate::error::Result<Vec<serde_json::Value>> {
    let mut out = Vec::new();

    for msg in msgs {
        match msg.role {
            LlmRole::Tool => {
                let mut any = false;
                for part in msg.content.parts {
                    let LlmChatMessageContentPart::ToolResponse(tool_resp) = part else {
                        continue;
                    };
                    any = true;
                    out.push(serde_json::json!({
                        "role": "tool",
                        "tool_call_id": tool_resp.call_id,
                        "content": flatten_ir_content_to_string(&tool_resp.content),
                    }));
                }

                if !any {
                    bail!("Tool role message must contain a ToolResponse content part");
                }
            }
            other_role => {
                let role = role_to_openai(other_role);

                let mut tool_calls = Vec::new();
                let mut content_parts = Vec::new();

                for part in msg.content.parts {
                    match part {
                        LlmChatMessageContentPart::Text(text) => {
                            content_parts.push(openai_content_part_text(&text));
                        }
                        LlmChatMessageContentPart::Binary(bin) => {
                            content_parts.push(openai_content_part_binary(&bin));
                        }
                        LlmChatMessageContentPart::ToolCall(tc) => {
                            tool_calls.push(openai_tool_call(&tc)?);
                        }
                        LlmChatMessageContentPart::ToolResponse(_) => {
                            bail!("ToolResponse content part must be sent with role=Tool");
                        }
                    }
                }

                let content_value = match content_parts.len() {
                    0 => {
                        if role == "assistant" && !tool_calls.is_empty() {
                            serde_json::Value::Null
                        } else {
                            serde_json::Value::String(String::new())
                        }
                    }
                    1 => {
                        if let serde_json::Value::Object(obj) = &content_parts[0] {
                            if obj.get("type") == Some(&serde_json::Value::String("text".into())) {
                                if let Some(serde_json::Value::String(text)) = obj.get("text") {
                                    serde_json::Value::String(text.clone())
                                } else {
                                    serde_json::Value::Array(content_parts)
                                }
                            } else {
                                serde_json::Value::Array(content_parts)
                            }
                        } else {
                            serde_json::Value::Array(content_parts)
                        }
                    }
                    _ => serde_json::Value::Array(content_parts),
                };

                let mut obj = serde_json::Map::new();
                obj.insert("role".into(), serde_json::Value::String(role.into()));
                obj.insert("content".into(), content_value);
                if !tool_calls.is_empty() {
                    obj.insert("tool_calls".into(), serde_json::Value::Array(tool_calls));
                }
                out.push(serde_json::Value::Object(obj));
            }
        }
    }

    Ok(out)
}

fn assemble_completion_request(
    model: &str,
    msgs: impl IntoIterator<Item = LlmChatMessage>,
    stream: bool,
    extra_body: &serde_json::Value,
) -> crate::error::Result<Body> {
    let openai_messages = ir_messages_to_openai_messages(msgs)?;

    let mut bytes = BytesMut::new().writer();
    let mut serializer = serde_json::Serializer::new(&mut bytes);
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("model", model)?;
    map.serialize_entry("messages", &openai_messages)?;
    map.serialize_entry("stream", &stream)?;

    match extra_body {
        serde_json::Value::Object(obj) => {
            for (k, v) in obj {
                map.serialize_entry(k, v)?;
            }
        }
        serde_json::Value::Null => {}
        _ => bail!("OpenAI extra_body must be a JSON object"),
    }

    map.end()?;

    Ok(bytes.into_inner().freeze().into())
}

fn disassemble_completion_response(resp_bytes: Bytes) -> crate::error::Result<LlmChatMessage> {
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
        choices: Option<Vec<Choice>>,
        error: Option<serde_json::Value>,
    }

    let resp: Response = serde_json::from_slice(&resp_bytes)?;
    if let Some(error) = resp.error {
        bail!("OpenAI API error: {}", error);
    }

    let Some(choice) = resp.choices.and_then(|x| x.into_iter().next()) else {
        bail!("OpenAI API response missing choices");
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
    };

    Ok(msg)
}

fn openai_content_to_ir_parts(
    content: serde_json::Value,
) -> crate::error::Result<Vec<LlmChatMessageContentPart>> {
    fn try_parse_data_uri(url: &str) -> Option<(String, String)> {
        let url = url.strip_prefix("data:")?;
        let (mime, rest) = url.split_once(";base64,")?;
        Some((mime.to_string(), rest.to_string()))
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
                                    base64_data,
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
                                    base64_data,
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

/// Parse a single OpenAI stream "data" payload (usually JSON) into one or more deltas.
///
/// Notes:
/// - `"[DONE]"` is an OpenAI-specific sentinel used by some streaming endpoints; it is treated as
///   "no output" here.
/// - This function parses *one* payload; framing/transport (SSE) is handled elsewhere.
/// - Some OpenAI-compatible providers stream `tool_calls.function.arguments` as *fragments*.
///   Ideally adapters should aggregate fragments and only emit complete tool calls to consumers.
fn disassemble_stream_completion_data(
    data: &str,
) -> crate::error::Result<Vec<LlmChatStreamDeltaResponse>> {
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
        choices: Option<Vec<Choice>>,
        error: Option<serde_json::Value>,
    }

    let data = data.trim();
    if data.is_empty() || data == "[DONE]" {
        return Ok(Vec::new());
    }

    let resp: Response = serde_json::from_str(data)?;
    if let Some(error) = resp.error {
        bail!("OpenAI API error: {}", error);
    }

    let Some(choice) = resp.choices.and_then(|x| x.into_iter().next()) else {
        return Ok(Vec::new());
    };

    let Some(delta) = choice.delta else {
        return Ok(Vec::new());
    };

    let mut deltas = Vec::new();
    if let Some(reasoning) = delta.reasoning_content {
        if !reasoning.is_empty() {
            deltas.push(LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::text(reasoning),
                is_reasoning: true,
            });
        }
    }

    if let Some(content) = delta.content {
        if !content.is_empty() {
            deltas.push(LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::text(content),
                is_reasoning: false,
            });
        }
    }

    if let Some(tool_calls) = delta.tool_calls {
        for tc in tool_calls {
            let call_id = tc
                .id
                .or_else(|| tc.index.map(|i| format!("index:{}", i)))
                .unwrap_or_default();
            let Some(func) = tc.function else {
                continue;
            };
            let tool_name = func.name.unwrap_or_default();
            let arguments = func
                .arguments
                .as_deref()
                .map(|s| serde_json::from_str(s).unwrap_or_else(|_| serde_json::Value::String(s.to_string())))
                .unwrap_or(serde_json::Value::Null);

            deltas.push(LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::ToolCall(LlmChatMessageToolCallContentPart {
                    call_id,
                    tool_name,
                    arguments,
                }),
                is_reasoning: false,
            });
        }
    }

    let _ = choice.finish_reason;
    Ok(deltas)
}

/// Decode a full OpenAI SSE response body into deltas using the internal SSE decoder.
///
/// This is primarily useful for tests or for non-incremental consumption.
async fn disassemble_stream_completion_response<S, E>(
    byte_stream: S,
) -> crate::error::Result<Vec<LlmChatStreamDeltaResponse>>
where
    S: futures::Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::error::Error + Send + Sync + 'static,
{
    use futures::StreamExt;

    let mut sse = EventSourceStream::new(byte_stream);
    let mut deltas = Vec::new();

    while let Some(ev) = sse.next().await {
        let ev = ev?;
        if ev.data.trim() == "[DONE]" {
            break;
        }
        deltas.extend(disassemble_stream_completion_data(&ev.data)?);
    }

    Ok(deltas)
}

pub(super) async fn do_chat_completion_request(
    client: &reqwest::Client,
    endpoint: &str,
    model: &str,
    messages: impl IntoIterator<Item = LlmChatMessage>,
    extra_body: &serde_json::Value,
) -> crate::error::Result<LlmChatMessage> {
    let body = assemble_completion_request(model, messages, false, extra_body)?;

    let resp = client
        .post(endpoint)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!(
            "OpenAI chat completion request failed: HTTP {}: {}",
            status,
            text
        );
    }

    Ok(disassemble_completion_response(resp.bytes().await?)?)
}

/// OpenAI streaming chat completion (`stream: true`), yielding incremental deltas as they arrive.
///
/// The returned stream yields `LlmChatStreamDeltaResponse` items extracted from each SSE `data:`
/// message (JSON). Provider-specific termination is handled here:
/// - When an SSE message contains `"[DONE]"`, the stream ends.
pub(super) async fn do_stream_chat_completion_request(
    client: &reqwest::Client,
    endpoint: &str,
    model: &str,
    messages: impl IntoIterator<Item = LlmChatMessage>,
    extra_body: &serde_json::Value,
) -> crate::error::Result<
    Pin<Box<dyn futures::Stream<Item = crate::error::Result<LlmChatStreamDeltaResponse>> + Send>>,
> {
    use futures::StreamExt;

    let body = assemble_completion_request(model, messages, true, extra_body)?;

    let resp = client
        .post(endpoint)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!(
            "OpenAI chat completion request failed: HTTP {}: {}",
            status,
            text
        );
    }

    let sse = EventSourceStream::new(resp.bytes_stream());

    let stream = futures::stream::try_unfold(
        (sse, VecDeque::<LlmChatStreamDeltaResponse>::new()),
        |(mut sse, mut pending)| async move {
            loop {
                if let Some(delta) = pending.pop_front() {
                    return Ok(Some((delta, (sse, pending))));
                }

                let Some(ev) = sse.next().await else {
                    return Ok(None);
                };
                let ev = ev?;

                if ev.data.trim() == "[DONE]" {
                    return Ok(None);
                }

                for delta in disassemble_stream_completion_data(&ev.data)? {
                    pending.push_back(delta);
                }
            }
        },
    );

    Ok(Box::pin(stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{
        LlmChatMessageBinaryContentPart, LlmChatMessageContent, LlmChatMessageContentPart,
        LlmChatMessageToolCallContentPart, LlmChatMessageToolResponseContentPart, LlmRole,
    };
    use bytes::Bytes;
    use futures::stream;

    fn msg(role: LlmRole, parts: Vec<LlmChatMessageContentPart>) -> LlmChatMessage {
        LlmChatMessage {
            role,
            content: LlmChatMessageContent { parts },
            reasoning_content: Default::default(),
        }
    }

    fn assemble_completion_request_json(
        model: &str,
        msgs: impl IntoIterator<Item = LlmChatMessage>,
        stream: bool,
        extra_body: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let openai_messages = ir_messages_to_openai_messages(msgs)?;
        let mut obj = serde_json::Map::new();
        obj.insert("model".into(), serde_json::Value::String(model.to_string()));
        obj.insert("messages".into(), serde_json::Value::Array(openai_messages));
        obj.insert("stream".into(), serde_json::Value::Bool(stream));

        match extra_body {
            serde_json::Value::Object(map) => {
                for (k, v) in map {
                    obj.insert(k.clone(), v.clone());
                }
            }
            serde_json::Value::Null => {}
            _ => bail!("OpenAI extra_body must be a JSON object"),
        }

        Ok(serde_json::Value::Object(obj))
    }

    #[test]
    fn maps_simple_text_message_to_openai() {
        let messages = vec![msg(LlmRole::User, vec![LlmChatMessageContentPart::text("hi")])];
        let openai = ir_messages_to_openai_messages(messages).unwrap();
        assert_eq!(openai.len(), 1);
        assert_eq!(openai[0]["role"], "user");
        assert_eq!(openai[0]["content"], "hi");
    }

    #[test]
    fn maps_image_binary_to_image_url_part() {
        let messages = vec![msg(
            LlmRole::User,
            vec![
                LlmChatMessageContentPart::text("look"),
                LlmChatMessageContentPart::Binary(LlmChatMessageBinaryContentPart {
                    mime_type: "image/png".to_string(),
                    base64_data: "aGVsbG8=".to_string(),
                    filename: Some("x.png".to_string()),
                }),
            ],
        )];
        let openai = ir_messages_to_openai_messages(messages).unwrap();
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
                    base64_data: "ZmlsZQ==".to_string(),
                    filename: Some("a.pdf".to_string()),
                },
            )],
        )];
        let openai = ir_messages_to_openai_messages(messages).unwrap();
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
        let openai = ir_messages_to_openai_messages(messages).unwrap();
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
        let tool_resp = LlmChatMessageContentPart::ToolResponse(LlmChatMessageToolResponseContentPart {
            call_id: "call_1".to_string(),
            content: LlmChatMessageContent {
                parts: vec![
                    LlmChatMessageContentPart::text("ok"),
                    LlmChatMessageContentPart::Binary(LlmChatMessageBinaryContentPart {
                        mime_type: "application/octet-stream".to_string(),
                        base64_data: "AAECAw==".to_string(),
                        filename: None,
                    }),
                ],
            },
        });

        let messages = vec![msg(LlmRole::Tool, vec![tool_resp])];
        let openai = ir_messages_to_openai_messages(messages).unwrap();
        assert_eq!(openai[0]["role"], "tool");
        assert_eq!(openai[0]["tool_call_id"], "call_1");
        assert_eq!(
            openai[0]["content"],
            "ok\ndata:application/octet-stream;base64,AAECAw=="
        );
    }

    #[test]
    fn merges_extra_body_into_top_level_request() {
        let messages = vec![msg(LlmRole::User, vec![LlmChatMessageContentPart::text("hi")])];
        let req = assemble_completion_request_json(
            "gpt-test",
            messages,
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

        let msg = disassemble_completion_response(Bytes::from(serde_json::to_vec(&resp).unwrap()))
            .unwrap();
        assert!(matches!(msg.role, LlmRole::Assistant));
        assert!(msg
            .content
            .parts
            .iter()
            .any(|p| matches!(p, LlmChatMessageContentPart::Text(t) if t == "hello")));
        assert!(msg.content.parts.iter().any(|p| match p {
            LlmChatMessageContentPart::ToolCall(tc) => tc.call_id == "call_1" && tc.tool_name == "get_time",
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

        let deltas = disassemble_stream_completion_response(byte_stream).await.unwrap();
        assert_eq!(deltas.len(), 1);
        assert!(matches!(
            &deltas[0].delta,
            LlmChatMessageContentPart::Text(t) if t == "hi"
        ));
    }

    #[tokio::test]
    async fn parses_stream_tool_call_delta_arguments_as_string_when_partial() {
        let data = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"do\",\"arguments\":\"{\"}}]}}]}\n\n";
        let done = "data: [DONE]\n\n";
        let byte_stream = stream::iter(vec![
            Ok::<Bytes, std::io::Error>(Bytes::from(data)),
            Ok(Bytes::from(done)),
        ]);

        let deltas = disassemble_stream_completion_response(byte_stream).await.unwrap();
        assert_eq!(deltas.len(), 1);
        match &deltas[0].delta {
            LlmChatMessageContentPart::ToolCall(tc) => {
                assert_eq!(tc.call_id, "call_1");
                assert_eq!(tc.tool_name, "do");
                assert_eq!(tc.arguments, serde_json::Value::String("{".to_string()));
            }
            other => panic!("expected ToolCall delta, got {other:?}"),
        }
    }
}
