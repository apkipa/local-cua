use serde::{Deserialize, Serialize};
use serde_json;
use serde_with::serde_as;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    Off,
    Manual,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

#[serde_as]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub version: i32,
    pub models: Vec<ModelConfig>,
    pub agents: Vec<AgentConfig>,
    pub active_agent: Uuid,
    pub language: String,
    #[serde_as(as = "serde_with::DefaultOnError")]
    pub proxy: Option<ProxyConfig>,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            version: 1,
            models: Vec::new(),
            agents: Vec::new(),
            active_agent: Uuid::nil(),
            language: "zh-CN".to_string(),
            proxy: Some(ProxyConfig {
                mode: ProxyMode::Off,
                address: None,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ModelType {
    Main,
    Ground,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ModelPreserveReasoningMode {
    /// Do not preserve reasoning in the conversation history.
    Never,
    /// Preserve reasoning only for the current conversation turn.
    CurrentOnly,
    /// Preserve all reasoning in the conversation history.
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelRequestCompressionMode {
    Off,
    Gzip,
    Zstd,
}

impl Default for ModelRequestCompressionMode {
    fn default() -> Self {
        Self::Off
    }
}

/// Capabilities of the model.
/// Note: There is no `enable_thinking` option because the controlling switch
/// varies per model. Users should manually configure `extra_body` or
/// `extra_headers` in `ModelConfig` to enable or disable thinking features.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelCapabilities {
    /// Whether to enable streaming responses.
    pub stream: bool,
    /// Whether to preserve reasoning in the conversation history. Also known as
    /// "Interleaved thinking" or "Preserved thinking".
    pub preserve_reasoning: ModelPreserveReasoningMode,
    /// Whether to compress outgoing provider requests (request body).
    pub request_compression: ModelRequestCompressionMode,
}

impl Default for ModelCapabilities {
    fn default() -> Self {
        Self {
            stream: true,
            preserve_reasoning: ModelPreserveReasoningMode::Never,
            request_compression: ModelRequestCompressionMode::Off,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    pub id: Uuid,
    pub model_id: String,
    pub name: String,
    pub model_type: ModelType,
    pub endpoint: String,
    pub api_key: String,
    pub system_prompt: String,
    pub capabilities: ModelCapabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_body: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_headers: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub model_exec_mode: AgentModelExecuteMode,
    pub chat_mode: AgentChatMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_history_images: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AgentModelExecuteMode {
    Solo {
        main_model: Uuid,
    },
    Dual {
        main_model: Uuid,
        ground_model: Uuid,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum AgentChatMode {
    ChatOnly,
    ProactiveInput,
}

impl Default for AgentChatMode {
    fn default() -> Self {
        Self::ChatOnly
    }
}
