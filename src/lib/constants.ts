import type { ModelConfig, AgentConfig } from "./types";

export const DEFAULT_NEW_AGENT: AgentConfig = {
  id: "",
  name: "",
  description: "",
  model_exec_mode: { Solo: { main_model: "" } },
  chat_mode: "ChatOnly",
  max_history_images: null,
};

export const DEFAULT_NEW_MODEL: ModelConfig = {
  id: "",
  model_id: "",
  name: "",
  model_type: "Main",
  endpoint: "",
  api_key: "",
  system_prompt: "{{instruction}}",
  capabilities: { stream: true, preserve_reasoning: "Never", request_compression: "off" },
  extra_body: null,
  extra_headers: null,
};

export const EMPTY_NEW_MODEL: ModelConfig = {
  id: "",
  model_id: "",
  name: "",
  model_type: "Main",
  endpoint: "",
  api_key: "",
  system_prompt: "",
  capabilities: { stream: true, preserve_reasoning: "Never", request_compression: "off" },
  extra_body: null,
  extra_headers: null,
};

export const MODEL_TEMPLATES: Record<string, Omit<ModelConfig, "id">> = {
  "ui-tars-1.5-7b": {
    model_id: "ui-tars-1.5-7b",
    name: "UI-TARS-1.5-7B",
    model_type: "Main",
    endpoint: "http://localhost:1234/v1/chat/completions",
    api_key: "",
    system_prompt: String.raw`You are a GUI agent. You are given a task and your action history, with screenshots. You need to perform the next action to complete the task.

## Output Format
${"```"}
Thought: ...
Action: ...
${"```"}

## Action Space

click(point='<point>x1 y1</point>')
left_double(point='<point>x1 y1</point>')
right_single(point='<point>x1 y1</point>')
drag(start_point='<point>x1 y1</point>', end_point='<point>x2 y2</point>')
hotkey(key='ctrl c') # Split keys with a space and use lowercase. Also, do not use more than 3 keys in one hotkey action.
type(content='xxx') # Use escape characters \\', \\\", and \\n in content part to ensure we can parse the content in normal python string format. If you want to submit your input, use \\n at the end of content. 
scroll(point='<point>x1 y1</point>', direction='down or up or right or left') # Show more information on the ${"`"}direction${"`"} side.
wait() #Sleep for 5s and take a screenshot to check for any changes.
finished(content='xxx') # Use escape characters \\', \\\", and \\n in content part to ensure we can parse the content in normal python string format.


## Note
- Use {{language}} in ${"`"}Thought${"`"} part.
- Write a small plan and finally summarize your next action (with its target element) in one sentence in ${"`"}Thought${"`"} part.

## User Instruction
{{instruction}}`,
    capabilities: { stream: true, preserve_reasoning: "Never", request_compression: "off" },
    extra_body: null,
    extra_headers: null,
  },
  "glm-4.6v-flash": {
    model_id: "glm-4.6v-flash",
    name: "GLM-4.6V-Flash",
    model_type: "Main",
    endpoint: "https://open.bigmodel.cn/api/paas/v4/chat/completions",
    api_key: "",
    system_prompt: String.raw`You are GLM-4.6V-Flash, a multimodal AI model capable of processing text and images. Assist users with various tasks including image analysis and text generation.

## User Instruction
{{instruction}}`,
    capabilities: { stream: true, preserve_reasoning: "Never", request_compression: "off" },
    extra_body: { "thinking": { "type": "enabled" } },
    extra_headers: null,
  },
  "gemini-3-flash-preview": {
    model_id: "gemini-3-flash-preview",
    name: "Gemini-3-Flash-Preview",
    model_type: "Main",
    endpoint:
      "https://generativelanguage.googleapis.com/v1beta/models/:streamGenerateContent",
    api_key: "",
    system_prompt: String.raw`You are Gemini-3-Flash-Preview, Google's advanced AI model. Provide helpful, accurate, and comprehensive responses to user queries.

## User Instruction
{{instruction}}`,
    capabilities: { stream: true, preserve_reasoning: "Never", request_compression: "off" },
    extra_body: null,
    extra_headers: null,
  },
};
