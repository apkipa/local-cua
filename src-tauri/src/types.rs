use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
pub struct ChatState {
    pub messages: Vec<ChatMessage>,
    pub agent_status: ChatAgentStatus,
    pub error_message: Option<String>,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            agent_status: ChatAgentStatus::default(),
            error_message: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum ChatAgentStatus {
    Idle,
    Thinking,
    Responding,
}

impl Default for ChatAgentStatus {
    fn default() -> Self {
        ChatAgentStatus::Idle
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub enum NewChatMode {
    New,
    Delta,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum ChatMessage {
    User(ChatMessageUser),
    Assistant(ChatMessageAssistant),
    Tool(ChatMessageTool),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessageUser {
    pub content: Vec<ChatMessagePart>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessageAssistant {
    pub parts: Vec<ChatMessageAssistantPart>,
    pub tools: Vec<ChatMessageToolCall>,
}

/// A tool that the assistant has called.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessageToolCall {
    pub call_id: String,
    pub fn_name: String,
    pub fn_arguments: serde_json::Value,
}

/// The output from a tool called by the assistant.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessageTool {
    pub tool_call_id: String,
    pub name: String,
    pub content: Vec<ChatMessagePart>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessageAssistantPart {
    pub content: Vec<ChatMessagePart>,
    pub is_reasoning: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatMessagePart {
    Text(ChatMessagePartText),
    ImageUrl(ChatMessagePartImageUrl),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessagePartText {
    pub text: String,
}

/// base64 encoded image
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChatMessagePartImageUrl {
    pub url: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(tag = "type")]
pub enum AppMessageEvent {
    InitialChat {
        messages: Vec<ChatMessage>,
    },
    NewChat {
        mode: NewChatMode,
        message: ChatMessage,
    },
    ClearChat,
    // ChatMessageDelta {
    //     delta: String,
    // },
    ChatAgentStatusUpdate {
        status: ChatAgentStatus,
        error_message: Option<String>,
    },
    CaptureTargetStatusChanged {
        is_active: bool,
        title: String,
    },
}
