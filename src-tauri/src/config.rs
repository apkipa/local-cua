use serde::{Deserialize, Serialize};
use serde_with::serde_as;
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
pub struct ModelConfig {
    pub id: Uuid,
    pub model_id: String,
    pub name: String,
    pub model_type: ModelType,
    pub endpoint: String,
    pub api_key: String,
    pub system_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub exec_mode: AgentExecuteMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AgentExecuteMode {
    Solo {
        main_model: Uuid,
    },
    Dual {
        main_model: Uuid,
        ground_model: Uuid,
    },
}
