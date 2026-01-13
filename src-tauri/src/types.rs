use serde::{Deserialize, Serialize};

use crate::llm::{LlmChatMessage, LlmChatMessageContentPart, LlmChatStreamDeltaResponse};

#[derive(Serialize, Deserialize, Clone)]
pub struct ChatState {
    pub messages: Vec<LlmChatMessage>,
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

/// Messages sent from the backend to the frontend app
#[derive(Debug, Serialize, Clone)]
#[serde(tag = "type")]
pub enum AppMessageEvent {
    InitialChat {
        messages: Vec<LlmChatMessage>,
    },
    NewChat {
        message: LlmChatMessage,
    },
    ClearChat,
    ChatMessageDelta {
        delta: LlmChatStreamDeltaResponse,
    },
    ChatMessageAppendToLastUser {
        part: LlmChatMessageContentPart,
    },
    TruncateChatToMessageIndex {
        index: i64,
    },
    ChatAgentStatusUpdate {
        status: ChatAgentStatus,
        error_message: Option<String>,
    },
    CaptureTargetStatusChanged {
        is_active: bool,
        title: String,
    },
}
