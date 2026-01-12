//! LLM intermediate representation (IR).
//!
//! This module defines a provider-agnostic internal message format used throughout the app.
//! Provider adapters (OpenAI, Gemini, etc.) map between this IR and each provider's wire protocol
//! (request/response JSON, streaming formats, tool-call schemas).
//!
//! Key ideas:
//! - [`LlmChatMessage`] / [`LlmChatMessageContentPart`] are IR; they are not intended to be sent to
//!   providers as-is.
//! - Streaming is treated as incremental delivery of a final assistant message:
//!   [`LlmChatStreamEvent`] yields deltas and optional usage updates.
//! - Tool-call argument fragments are provider-specific; adapters should aggregate internally and
//!   only emit a complete tool call to consumers.
//! - `reasoning_content` is modeled as full [`LlmChatMessageContent`] because some models require
//!   round-tripping reasoning and may include non-text data there.
//!
//! TODO: Consider adding a capability-aware validation layer (or per-provider builders) so
//! semantically invalid combinations can be rejected early without assuming every provider
//! supports every feature.
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::pin::Pin;

pub mod error;
pub mod openai;
pub mod gemini;

/// How (and whether) to include assistant reasoning from previous turns when sending a request to a provider.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum LlmSendReasoningMode {
    /// Do not send any previously-recorded reasoning to the provider.
    DoNotSend,
    /// Send reasoning for assistant messages since the most recent user message.
    ///
    /// This is useful for providers/models that expect "reasoning" to be round-tripped, while keeping
    /// requests smaller than "send everything". Also known as "Interleaved Thinking".
    SendCurrentTurnOnly,
    /// Send all previously-recorded reasoning in the conversation history. Also known as
    /// "Preserved Thinking".
    SendAll,
}

/// Compression applied to outgoing provider requests (request body).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LlmRequestCompressionMode {
    Off,
    Gzip,
    Zstd,
}

impl Default for LlmRequestCompressionMode {
    fn default() -> Self {
        Self::Off
    }
}

/// Provider capability knobs that influence how IR is mapped into provider requests.
///
/// This is intentionally small; treat it as an adapter-facing config that can evolve over time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmClientCapabilities {
    /// Whether to include past assistant reasoning in outgoing requests.
    pub send_reasonings: LlmSendReasoningMode,
    /// Whether (and how) to compress outgoing request bodies.
    pub request_compression: LlmRequestCompressionMode,
}

impl Default for LlmClientCapabilities {
    fn default() -> Self {
        Self {
            send_reasonings: LlmSendReasoningMode::DoNotSend,
            request_compression: LlmRequestCompressionMode::Off,
        }
    }
}

/// The role of a message in the conversation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmRole {
    /// System instructions and context.
    System,
    /// User input.
    User,
    /// Assistant output.
    Assistant,
    /// Tool output (result of a tool call).
    Tool,
}

/// Token usage for a single provider request/response.
///
/// Design goals:
/// - Works for both non-streaming and streaming usage reporting.
/// - Supports partial/gradual updates (many providers only return usage at the end, some return
///   cumulative usage during streaming, and some omit usage entirely).
/// - Captures common cross-provider breakdowns (reasoning, cache, tools, thoughts) without
///   depending on any one provider's schema.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LlmTokenUsage {
    /// Prompt/input tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<u64>,
    /// Completion/output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u64>,
    /// Total tokens (prompt + completion, and provider-specific extras).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,

    /// Reasoning/thought tokens (e.g. OpenAI `completion_tokens_details.reasoning_tokens`,
    /// Gemini `thoughtsTokenCount`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,

    /// Tokens read from a prompt cache (e.g. OpenAI `prompt_tokens_details.cached_tokens`,
    /// Claude `cache_read_input_tokens`, Gemini `cachedContentTokenCount`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    /// Tokens written/created into a prompt cache (e.g. Claude `cache_creation_input_tokens`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,

    /// Tool-related tokens (e.g. Gemini `toolUsePromptTokenCount`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_tokens: Option<u64>,
    /// Model-reported "thoughts" tokens (Gemini-specific but kept as a generic field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thoughts_tokens: Option<u64>,

    /// Provider-specific raw usage payload (optional, for debugging/analytics).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<serde_json::Value>,
}

/// A single chat message in IR form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatMessage {
    /// The message role.
    pub role: LlmRole,
    /// The visible/user-facing content.
    pub content: LlmChatMessageContent,
    /// Optional "reasoning" content, if provided/required by a model.
    #[serde(default)]
    pub reasoning_content: LlmChatMessageContent,
    /// Optional reasoning signature (e.g. encrypted Gemini thoughts)
    /// for tracking round-tripped reasoning.
    #[serde(default, skip_serializing)]
    pub reasoning_signature: Option<String>,
}

impl LlmChatMessage {
    /// Construct a message with empty [`LlmChatMessage::reasoning_content`].
    pub fn new(role: LlmRole, content: LlmChatMessageContent) -> Self {
        Self {
            role,
            content,
            reasoning_content: Default::default(),
            reasoning_signature: None,
        }
    }

    /// Attach reasoning content to an existing message.
    pub fn with_reasoning_content(mut self, reasoning_content: LlmChatMessageContent) -> Self {
        self.reasoning_content = reasoning_content;
        self
    }

    /// Convenience constructor for a system message containing plain text.
    pub fn system_text<S: Into<String>>(text: S) -> Self {
        Self::new(LlmRole::System, LlmChatMessageContent::text(text))
    }

    /// Convenience constructor for a user message containing plain text.
    pub fn user_text<S: Into<String>>(text: S) -> Self {
        Self::new(LlmRole::User, LlmChatMessageContent::text(text))
    }

    /// Convenience constructor for an assistant message containing plain text.
    pub fn assistant_text<S: Into<String>>(text: S) -> Self {
        Self::new(LlmRole::Assistant, LlmChatMessageContent::text(text))
    }

    /// Convenience constructor for a tool message containing a single tool response part.
    pub fn tool_response<S: Into<String>>(call_id: S, content: LlmChatMessageContent) -> Self {
        Self::new(
            LlmRole::Tool,
            LlmChatMessageContent {
                parts: vec![LlmChatMessageContentPart::ToolResponse(
                    LlmChatMessageToolResponseContentPart {
                        call_id: call_id.into(),
                        content,
                    },
                )],
            },
        )
    }

    /// Convenience constructor for an assistant message containing a single tool call part.
    pub fn assistant_tool_call<C: Into<String>, N: Into<String>>(
        call_id: C,
        tool_name: N,
        arguments: serde_json::Value,
    ) -> Self {
        Self::new(
            LlmRole::Assistant,
            LlmChatMessageContent {
                parts: vec![LlmChatMessageContentPart::ToolCall(
                    LlmChatMessageToolCallContentPart {
                        call_id: call_id.into(),
                        tool_name: tool_name.into(),
                        arguments,
                    },
                )],
            },
        )
    }
}

/// A message content container, represented as a list of typed parts.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LlmChatMessageContent {
    /// Ordered parts of the message.
    pub parts: Vec<LlmChatMessageContentPart>,
}

impl LlmChatMessageContent {
    /// Construct a text-only content.
    pub fn text<S: Into<String>>(text: S) -> Self {
        LlmChatMessageContent {
            parts: vec![LlmChatMessageContentPart::text(text)],
        }
    }

    /// Construct content from pre-built parts.
    pub fn from_parts(parts: Vec<LlmChatMessageContentPart>) -> Self {
        Self { parts }
    }

    /// Append a part to this content.
    pub fn push(&mut self, part: LlmChatMessageContentPart) {
        self.parts.push(part);
    }

    /// Apply a streamed delta to this content.
    ///
    /// This helper is optimized for the most common streaming case: incremental text chunks.
    /// If `delta` is [`LlmChatMessageContentPart::Text`], it will be appended to the last text
    /// part when possible, rather than creating a new part each time.
    pub fn apply_delta(&mut self, delta: LlmChatMessageContentPart) {
        match delta {
            LlmChatMessageContentPart::Text(text) => {
                if text.is_empty() {
                    return;
                }

                match self.parts.last_mut() {
                    Some(LlmChatMessageContentPart::Text(existing)) => existing.push_str(&text),
                    _ => self.parts.push(LlmChatMessageContentPart::Text(text)),
                }
            }
            other => self.parts.push(other),
        }
    }
}

/// A single content part inside a message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum LlmChatMessageContentPart {
    /// Plain text.
    Text(String),
    /// Binary payload (e.g. image/file).
    Binary(LlmChatMessageBinaryContentPart),
    /// A tool call request emitted by the assistant.
    ToolCall(LlmChatMessageToolCallContentPart),
    /// A tool response payload (usually used with [`LlmRole::Tool`]).
    ToolResponse(LlmChatMessageToolResponseContentPart),
}

/// A chat request passed to an LLM provider.
///
/// Internally represented as a "rope of slices" (`&[&[LlmChatMessage]]`) so callers can stitch
/// together existing message slices (history, ephemeral prefix, etc.) without building a new
/// `Vec<LlmChatMessage>`.
#[derive(Debug, Clone)]
pub struct LlmRequest<'a> {
    segments: SmallVec<[&'a [LlmChatMessage]; 2]>,
}

impl<'a> LlmRequest<'a> {
    /// Create a request from a single message slice.
    pub fn new(messages: &'a [LlmChatMessage]) -> Self {
        let mut segments: SmallVec<[&'a [LlmChatMessage]; 2]> = SmallVec::new();
        segments.push(messages);
        Self { segments }
    }

    /// Return the message rope as a slice-of-slices.
    pub fn segments(&self) -> &[&'a [LlmChatMessage]] {
        self.segments.as_slice()
    }

    /// Prepend a message slice to the request.
    pub fn prepend(self, prefix: &'a [LlmChatMessage]) -> Self {
        if prefix.is_empty() {
            return self;
        }
        let mut segments = self.segments;
        segments.insert(0, prefix);
        Self { segments }
    }

    /// Prepend a single message to the request.
    pub fn prepend_one(self, prefix: &'a LlmChatMessage) -> Self {
        self.prepend(std::slice::from_ref(prefix))
    }

    /// Append a message slice to the request.
    pub fn append(self, suffix: &'a [LlmChatMessage]) -> Self {
        if suffix.is_empty() {
            return self;
        }
        let mut segments = self.segments;
        segments.push(suffix);
        Self { segments }
    }

    /// Append a single message to the request.
    pub fn append_one(self, suffix: &'a LlmChatMessage) -> Self {
        self.append(std::slice::from_ref(suffix))
    }
}

impl<'a> From<&'a [LlmChatMessage]> for LlmRequest<'a> {
    fn from(messages: &'a [LlmChatMessage]) -> Self {
        Self::new(messages)
    }
}

impl<'a, const N: usize> From<&'a [LlmChatMessage; N]> for LlmRequest<'a> {
    fn from(messages: &'a [LlmChatMessage; N]) -> Self {
        Self::new(messages.as_slice())
    }
}

impl<'a> From<&'a Vec<LlmChatMessage>> for LlmRequest<'a> {
    fn from(messages: &'a Vec<LlmChatMessage>) -> Self {
        Self::new(messages.as_slice())
    }
}

impl LlmChatMessageContentPart {
    /// Construct a text part.
    pub fn text<S: Into<String>>(text: S) -> Self {
        LlmChatMessageContentPart::Text(text.into())
    }

    /// Construct a binary part.
    pub fn binary<S: Into<String>, B: Into<Bytes>>(
        mime_type: S,
        data: B,
        filename: Option<String>,
    ) -> Self {
        LlmChatMessageContentPart::Binary(LlmChatMessageBinaryContentPart {
            mime_type: mime_type.into(),
            data: data.into(),
            filename,
        })
    }

    /// Construct a tool call part.
    pub fn tool_call<S1: Into<String>, S2: Into<String>>(
        call_id: S1,
        tool_name: S2,
        arguments: serde_json::Value,
    ) -> Self {
        LlmChatMessageContentPart::ToolCall(LlmChatMessageToolCallContentPart {
            call_id: call_id.into(),
            tool_name: tool_name.into(),
            arguments,
        })
    }

    /// Construct a tool response part.
    pub fn tool_response<S: Into<String>>(call_id: S, content: LlmChatMessageContent) -> Self {
        LlmChatMessageContentPart::ToolResponse(LlmChatMessageToolResponseContentPart {
            call_id: call_id.into(),
            content,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatMessageBinaryContentPart {
    /// MIME type of the payload (e.g. `image/png`).
    pub mime_type: String,
    /// Raw binary payload.
    ///
    /// Serialized to/from JSON as base64 to keep the frontend wire format stable.
    #[serde(rename = "base64_data", with = "serde_base64_bytes")]
    pub data: Bytes,
    /// Optional filename hint for display or provider adapters.
    pub filename: Option<String>,
}

mod serde_base64_bytes {
    use base64::Engine;
    use base64::display::Base64Display;
    use base64::engine::general_purpose;
    use bytes::Bytes;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(bytes: &Bytes, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(&Base64Display::new(
            bytes.as_ref(),
            &general_purpose::STANDARD,
        ))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Bytes, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let decoded = general_purpose::STANDARD
            .decode(s.as_bytes())
            .map_err(serde::de::Error::custom)?;
        Ok(Bytes::from(decoded))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatMessageToolCallContentPart {
    /// Unique identifier for the tool call (provider-generated or adapter-generated).
    pub call_id: String,
    /// Tool name (function name).
    pub tool_name: String,
    /// Tool arguments (best-effort JSON). Adapters may store a string when arguments are not yet valid JSON.
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatMessageToolResponseContentPart {
    /// Tool call id that this response corresponds to.
    pub call_id: String,
    /// Tool output content.
    pub content: LlmChatMessageContent,
}

/// Non-streaming chat response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatResponse {
    /// The assistant message produced by the model.
    pub message: LlmChatMessage,
    /// Token usage (provider-specific; may be missing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<LlmTokenUsage>,
}

/// Streaming delta response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatStreamDeltaResponse {
    /// A delta to apply to the in-progress assistant message.
    pub delta: LlmChatMessageContentPart,
    /// Whether this delta belongs to `reasoning_content` rather than `content`.
    pub is_reasoning: bool,
}

/// Streaming event emitted by a provider adapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LlmChatStreamEvent {
    /// Content/tool deltas (append text, add tool calls, etc.).
    Delta(LlmChatStreamDeltaResponse),
    /// Provider-specific reasoning signature (e.g. Gemini encrypted thoughts signature).
    ///
    /// This is emitted as a separate event because it is metadata attached to the in-progress
    /// assistant message, not a content delta.
    ReasoningSignature(String),
    /// Token usage update (typically cumulative; may only appear at the end).
    Usage(LlmTokenUsage),
}

/// The kind of LLM provider. Determines the request and response formats.
#[derive(Debug, Clone, Copy)]
pub enum LlmProviderKind {
    /// OpenAI provider (`/v1/chat/completions`).
    OpenAI,
    /// OpenAI Responses provider (`/v1/responses`).
    OpenAIResponses,
    /// Gemini provider (`/v1beta/models/{model}:generateContent`).
    Gemini,
}

#[derive(Debug, Clone)]
pub struct LlmToolDefinition {
    /// Tool name.
    pub name: String,
    /// Tool description.
    pub description: Option<String>,
    /// Tool parameter schema.
    pub schema: Option<serde_json::Value>,
}

impl LlmToolDefinition {
    /// Create a new tool definition.
    pub fn new(
        name: impl Into<String>,
        description: Option<String>,
        schema: Option<serde_json::Value>,
    ) -> Self {
        Self {
            name: name.into(),
            description,
            schema,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LlmClientConfig {
    /// Model identifier (provider-specific).
    pub model: String,
    /// Endpoint URL for the provider.
    pub endpoint: String,
    /// Provider kind / protocol family.
    pub provider: LlmProviderKind,
    /// Tools to expose to the model (provider-specific tool definition mapping handled by adapters).
    pub tools: Vec<LlmToolDefinition>,
    /// Provider-specific extra request fields merged into the outgoing request by the adapter.
    ///
    /// Note: merge semantics are provider-specific. The OpenAI adapter currently does a shallow
    /// top-level merge and rejects any conflicting fields (e.g. `model`, `messages`, `stream`,
    /// and `tools` when tools are configured).
    pub extra_body: serde_json::Value,
    /// Provider capability knobs that affect request mapping.
    pub capabilities: LlmClientCapabilities,
}

impl Default for LlmClientConfig {
    fn default() -> Self {
        Self {
            model: String::new(),
            endpoint: String::new(),
            provider: LlmProviderKind::OpenAI,
            tools: Vec::new(),
            extra_body: serde_json::json!({}),
            capabilities: LlmClientCapabilities::default(),
        }
    }
}

pub struct LlmClient {
    /// Active config used for requests.
    config: LlmClientConfig,
    /// Underlying HTTP client.
    client: reqwest::Client,
}

/// Builder for [LlmClient]. To configure extra headers, provide a custom [reqwest::Client].
pub struct LlmClientBuilder {
    config: LlmClientConfig,
    client: Option<reqwest::Client>,
}

impl LlmClientBuilder {
    /// Create a builder with default config.
    pub fn new() -> Self {
        Self {
            config: LlmClientConfig::default(),
            client: None,
        }
    }

    /// Use a full config.
    pub fn with_config(mut self, config: LlmClientConfig) -> Self {
        self.config = config;
        self
    }

    /// Provide tools to expose to the model.
    pub fn with_tools(mut self, tools: impl IntoIterator<Item = LlmToolDefinition>) -> Self {
        self.config.tools = tools.into_iter().collect();
        self
    }

    /// Provide a custom HTTP client (for headers/proxy/etc.).
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = Some(client);
        self
    }

    /// Build a client instance.
    pub fn build(self) -> LlmClient {
        LlmClient {
            config: self.config,
            client: self.client.unwrap_or_else(|| reqwest::Client::new()),
        }
    }
}

impl LlmClient {
    /// Replace the active config.
    pub fn set_config(&mut self, config: LlmClientConfig) {
        self.config = config;
    }

    /// Get the active config.
    pub fn get_config(&self) -> &LlmClientConfig {
        &self.config
    }

    /// Get installed tools.
    pub fn tools(&self) -> &[LlmToolDefinition] {
        &self.config.tools
    }

    /// Replace installed tools.
    pub fn set_tools(&mut self, tools: impl IntoIterator<Item = LlmToolDefinition>) {
        self.config.tools = tools.into_iter().collect();
    }

    /// Install (upsert) a tool by name.
    pub fn install_tool(&mut self, tool: LlmToolDefinition) {
        if let Some(existing) = self.config.tools.iter_mut().find(|t| t.name == tool.name) {
            *existing = tool;
            return;
        }
        self.config.tools.push(tool);
    }

    /// Install (upsert) tools by name.
    pub fn install_tools(&mut self, tools: impl IntoIterator<Item = LlmToolDefinition>) {
        for tool in tools {
            self.install_tool(tool);
        }
    }

    /// Remove an installed tool by name.
    pub fn uninstall_tool(&mut self, name: &str) -> Option<LlmToolDefinition> {
        let idx = self.config.tools.iter().position(|t| t.name == name)?;
        Some(self.config.tools.remove(idx))
    }

    /// Remove all installed tools.
    pub fn clear_tools(&mut self) {
        self.config.tools.clear();
    }

    pub async fn do_chat<'a, R>(&self, request: R) -> crate::error::Result<LlmChatResponse>
    where
        R: Into<LlmRequest<'a>>,
    {
        let request: LlmRequest<'a> = request.into();
        let segments = request.segments();
        let resp = match self.config.provider {
            LlmProviderKind::OpenAI => {
                openai::do_chat_completion_request(
                    &self.client,
                    &self.config.endpoint,
                    &self.config.model,
                    segments,
                    &self.config.tools,
                    &self.config.extra_body,
                    self.config.capabilities.send_reasonings,
                    self.config.capabilities.request_compression,
                )
                .await?
            }
            // TODO: Implement Responses API request/response mapping and Gemini support.
            LlmProviderKind::OpenAIResponses | LlmProviderKind::Gemini => {
                crate::bail!("LLM provider not implemented: {:?}", self.config.provider)
            }
        };
        Ok(resp)
    }

    pub fn do_stream_chat<'a, R>(
        &self,
        request: R,
    ) -> crate::error::Result<
        Pin<Box<dyn futures::Stream<Item = crate::error::Result<LlmChatStreamEvent>> + Send>>,
    >
    where
        R: Into<LlmRequest<'a>>,
    {
        let request: LlmRequest<'a> = request.into();
        let segments = request.segments();

        match self.config.provider {
            LlmProviderKind::OpenAI => openai::do_stream_chat_completion_request(
                &self.client,
                &self.config.endpoint,
                &self.config.model,
                segments,
                &self.config.tools,
                &self.config.extra_body,
                self.config.capabilities.send_reasonings,
                self.config.capabilities.request_compression,
            ),
            // TODO: Implement Responses API request/response mapping and Gemini support.
            LlmProviderKind::OpenAIResponses | LlmProviderKind::Gemini => {
                crate::bail!("LLM provider not implemented: {:?}", self.config.provider)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_delta_merges_text_parts() {
        let mut content = LlmChatMessageContent::default();
        content.apply_delta(LlmChatMessageContentPart::text("he"));
        content.apply_delta(LlmChatMessageContentPart::text("llo"));

        assert_eq!(content.parts.len(), 1);
        match &content.parts[0] {
            LlmChatMessageContentPart::Text(s) => assert_eq!(s, "hello"),
            other => panic!("expected text part, got {other:?}"),
        }
    }

    #[test]
    fn apply_delta_does_not_merge_non_text() {
        let mut content = LlmChatMessageContent::default();
        content.apply_delta(LlmChatMessageContentPart::text("a"));
        content.apply_delta(LlmChatMessageContentPart::ToolCall(
            LlmChatMessageToolCallContentPart {
                call_id: "c1".to_string(),
                tool_name: "t".to_string(),
                arguments: serde_json::json!({}),
            },
        ));
        content.apply_delta(LlmChatMessageContentPart::text("b"));

        assert_eq!(content.parts.len(), 3);
    }
}
