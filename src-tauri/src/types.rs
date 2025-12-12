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

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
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

#[derive(Serialize, Clone)]
#[serde(tag = "type")]
pub enum AppMessageEvent {
    InitialChat {
        messages: Vec<ChatCompletionRequestMessage>,
    },
    NewChat {
        message: ChatCompletionRequestMessage,
    },
    ClearChat,
    ChatAgentStatusUpdate {
        status: ChatAgentStatus,
    },
    // ChatMessageDelta {
    //     delta: String,
    // },
}
