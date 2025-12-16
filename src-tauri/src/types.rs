use async_openai::types::chat::ChatCompletionRequestMessage;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
pub struct ChatState {
    pub messages: Vec<ChatCompletionRequestMessage>,
    pub agent_status: ChatAgentStatus,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            agent_status: ChatAgentStatus::default(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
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

#[derive(Debug, Serialize, Clone)]
#[serde(tag = "type")]
pub enum AppMessageEvent {
    InitialChat {
        messages: Vec<ChatCompletionRequestMessage>,
    },
    NewChat {
        mode: NewChatMode,
        message: ChatCompletionRequestMessage,
    },
    ClearChat,
    // ChatMessageDelta {
    //     delta: String,
    // },
    ChatAgentStatusUpdate {
        status: ChatAgentStatus,
    },
    CaptureTargetStatusChanged {
        is_active: bool,
        title: String,
    },
}
