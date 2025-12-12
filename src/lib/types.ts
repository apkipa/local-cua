export interface ModelConfig {
  name: string;
  model_type: "Main" | "Ground";
  endpoint: string;
  api_key: string;
  system_prompt: string;
}

export interface AppPreferences {
  version: number;
  models: ModelConfig[];
}