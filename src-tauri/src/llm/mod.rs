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
//!   [`LlmChatStreamDeltaResponse`] is for UI updates (append text / show tool calls).
//! - Tool-call argument fragments are provider-specific; adapters should aggregate internally and
//!   only emit a complete tool call to consumers.
//! - `reasoning_content` is modeled as full [`LlmChatMessageContent`] because some models require
//!   round-tripping reasoning and may include non-text data there.
//!
//! TODO: Consider adding a capability-aware validation layer (or per-provider builders) so
//! semantically invalid combinations can be rejected early without assuming every provider
//! supports every feature.
use serde::{Deserialize, Serialize};

pub mod openai;
pub(crate) mod eventsource;

/// The role of a message in the conversation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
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

/// A single chat message in IR form.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatMessage {
    /// The message role.
    pub role: LlmRole,
    /// The visible/user-facing content.
    pub content: LlmChatMessageContent,
    /// Optional "reasoning" content, if provided/required by a model.
    pub reasoning_content: LlmChatMessageContent,
}

impl LlmChatMessage {
    /// Construct a message with empty [`LlmChatMessage::reasoning_content`].
    pub fn new(role: LlmRole, content: LlmChatMessageContent) -> Self {
        Self {
            role,
            content,
            reasoning_content: Default::default(),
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
pub enum LlmChatMessageContentPart {
    /// Plain text.
    Text(String),
    /// Binary payload (e.g. image/file), base64-encoded.
    Binary(LlmChatMessageBinaryContentPart),
    /// A tool call request emitted by the assistant.
    ToolCall(LlmChatMessageToolCallContentPart),
    /// A tool response payload (usually used with [`LlmRole::Tool`]).
    ToolResponse(LlmChatMessageToolResponseContentPart),
}

impl LlmChatMessageContentPart {
    /// Construct a text part.
    pub fn text<S: Into<String>>(text: S) -> Self {
        LlmChatMessageContentPart::Text(text.into())
    }

    /// Construct a binary part.
    pub fn binary<S1: Into<String>, S2: Into<String>>(
        mime_type: S1,
        base64_data: S2,
        filename: Option<String>,
    ) -> Self {
        LlmChatMessageContentPart::Binary(LlmChatMessageBinaryContentPart {
            mime_type: mime_type.into(),
            base64_data: base64_data.into(),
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
    /// Base64-encoded payload (no data URI prefix).
    pub base64_data: String,
    /// Optional filename hint for display or provider adapters.
    pub filename: Option<String>,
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
}

/// Streaming delta response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmChatStreamDeltaResponse {
    /// A delta to apply to the in-progress assistant message.
    pub delta: LlmChatMessageContentPart,
    /// Whether this delta belongs to `reasoning_content` rather than `content`.
    pub is_reasoning: bool,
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
pub struct LlmClientConfig {
    /// Model identifier (provider-specific).
    pub model: String,
    /// Endpoint URL for the provider.
    pub endpoint: String,
    /// Provider kind / protocol family.
    pub provider: LlmProviderKind,
    /// Provider-specific extra request fields (must be a JSON object for providers that merge fields).
    pub extra_body: serde_json::Value,
}

impl Default for LlmClientConfig {
    fn default() -> Self {
        Self {
            model: String::new(),
            endpoint: String::new(),
            provider: LlmProviderKind::OpenAI,
            extra_body: serde_json::json!({}),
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

    pub async fn do_chat(
        &self,
        messages: Vec<LlmChatMessage>,
    ) -> crate::error::Result<LlmChatResponse> {
        // match self.config.provider {
        //     LlmProviderKind::OpenAI => {
        //         // Handle OpenAI chat
        //     }
        //     LlmProviderKind::OpenAIResponses => {
        //         // Handle OpenAI Responses chat
        //     }
        //     LlmProviderKind::Gemini => {
        //         // Handle Gemini chat
        //     }
        // }
        todo!()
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
