use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub version: i32,
    pub models: Vec<ModelConfig>,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            version: 1,
            models: Vec::new(),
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
    pub name: String,
    pub model_type: ModelType,
    pub endpoint: String,
    pub api_key: String,
    pub system_prompt: String,
}
