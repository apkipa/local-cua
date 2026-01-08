export interface ModelConfig {
  id: string;
  model_id: string;
  name: string;
  model_type: "Main" | "Ground";
  endpoint: string;
  api_key: string;
  system_prompt: string;
}

export type AgentExecuteMode =
  | { Solo: { main_model: string } }
  | { Dual: { main_model: string; ground_model: string } };

export interface AgentConfig {
  id: string;
  name: string;
  description: string;
  exec_mode: AgentExecuteMode;
}

export interface AppPreferences {
  version: number;
  models: ModelConfig[];
  agents: AgentConfig[];
  active_agent: string;
  proxy: string | null;
}

export type ChatAgentStatus = "Idle" | "Thinking" | "Responding";

export interface TextContent {
  type: "text";
  text: string;
}

export interface ImageUrlContent {
  type: "image_url";
  url: string;
}

export type ChatMessagePart = TextContent | ImageUrlContent;

export interface ChatMessageUser {
  content: ChatMessagePart[];
}

export interface ChatMessageAssistantPart {
  content: ChatMessagePart[];
  is_reasoning: boolean;
}

export interface ToolCall {
  call_id: string;
  fn_name: string;
  fn_arguments: any;
}

export interface ChatMessageTool {
  tool_call_id: string;
  name: string;
  content: ChatMessagePart[];
}

export type ChatMessage =
  | { role: "user"; content: ChatMessagePart[] }
  | { role: "assistant"; parts: ChatMessageAssistantPart[]; tools: ToolCall[] }
  | { role: "tool"; tool_call_id: string; name: string; content: ChatMessagePart[] };

export interface InitialChatMessage {
  type: "InitialChat";
  messages: ChatMessage[];
}

export interface NewChatMessage {
  type: "NewChat";
  mode: "New" | "Delta";
  message: ChatMessage;
}

export interface ClearChatMessage {
  type: "ClearChat";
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
  | ClearChatMessage
  | ChatAgentStatusUpdateMessage
  | CaptureTargetStatusChangedMessage;