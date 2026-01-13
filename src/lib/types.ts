export type ModelPreserveReasoningMode = "Never" | "CurrentOnly" | "All";
export type ModelRequestCompressionMode = "off" | "gzip" | "zstd";

export interface ModelCapabilities {
  stream: boolean;
  preserve_reasoning: ModelPreserveReasoningMode;
  request_compression: ModelRequestCompressionMode;
}

export interface ModelConfig {
  id: string;
  model_id: string;
  name: string;
  model_type: "Main" | "Ground";
  endpoint: string;
  api_key: string;
  system_prompt: string;
  capabilities: ModelCapabilities;
  extra_body?: Record<string, any> | null;
  extra_headers?: Record<string, string> | null;
}

export type AgentModelExecuteMode =
  | { Solo: { main_model: string } }
  | { Dual: { main_model: string; ground_model: string } };

export type AgentChatMode = "ChatOnly" | "ProactiveInput";

export interface AgentConfig {
  id: string;
  name: string;
  description: string;
  model_exec_mode: AgentModelExecuteMode;
  chat_mode: AgentChatMode;
  max_history_images?: number | null;
}

export type ProxyMode = "off" | "manual" | "system";

export interface ProxyConfig {
  mode: ProxyMode;
  address?: string;
}

export interface AppPreferences {
  version: number;
  models: ModelConfig[];
  agents: AgentConfig[];
  active_agent: string;
  proxy: ProxyConfig | null;
}

export interface StickyScrollApi {
  reset: () => void;
  scrollToBottom: () => void;
}

export type ChatAgentStatus = "Idle" | "Thinking" | "Responding";

export type LlmRole = "system" | "user" | "assistant" | "tool";

export interface LlmChatMessageContent {
  parts: LlmChatMessageContentPart[];
}

export interface LlmChatMessageBinaryContentPart {
  mime_type: string;
  base64_data: string;
  filename?: string | null;
}

export interface LlmChatMessageToolCallContentPart {
  call_id: string;
  tool_name: string;
  arguments: any;
}

export interface LlmChatMessageToolResponseContentPart {
  call_id: string;
  content: LlmChatMessageContent;
}

export type LlmChatMessageContentPart =
  | { type: "text"; data: string }
  | { type: "binary"; data: LlmChatMessageBinaryContentPart }
  | { type: "tool_call"; data: LlmChatMessageToolCallContentPart }
  | { type: "tool_response"; data: LlmChatMessageToolResponseContentPart };

export interface ChatMessage {
  role: LlmRole;
  content: LlmChatMessageContent;
  reasoning_content: LlmChatMessageContent;
}

export interface InitialChatMessage {
  type: "InitialChat";
  messages: ChatMessage[];
}

export interface NewChatMessage {
  type: "NewChat";
  message: ChatMessage;
}

export interface ChatMessageDeltaMessage {
  type: "ChatMessageDelta";
  delta: {
    delta: LlmChatMessageContentPart;
    is_reasoning: boolean;
  };
}

export interface ChatMessageAppendToLastUserMessage {
  type: "ChatMessageAppendToLastUser";
  part: LlmChatMessageContentPart;
}

export interface ClearChatMessage {
  type: "ClearChat";
}

export interface TruncateChatToMessageIndexMessage {
  type: "TruncateChatToMessageIndex";
  /** 0-based index; -1 means truncate to empty */
  index: number;
}

export interface ChatAgentStatusUpdateMessage {
  type: "ChatAgentStatusUpdate";
  status: ChatAgentStatus;
  error_message: string | null;
}

export interface CaptureTargetStatusChangedMessage {
  type: "CaptureTargetStatusChanged";
  is_active: boolean;
  title: string;
}

export type AppMessageEvent =
  | InitialChatMessage
  | NewChatMessage
  | ChatMessageDeltaMessage
  | ChatMessageAppendToLastUserMessage
  | ClearChatMessage
  | TruncateChatToMessageIndexMessage
  | ChatAgentStatusUpdateMessage
  | CaptureTargetStatusChangedMessage;
