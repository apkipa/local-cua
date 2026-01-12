//! Gemini (Google) provider wire protocol notes (streaming + non-streaming).
//!
//! 本文件暂不实现任何代码，仅用注释记录 Gemini 的请求/响应（含流式与非流式）格式，作为后续适配器实现参考。
//!
//! # 1) 两套常见“Gemini 接口”
//!
//! Gemini 目前常见有两套等价能力但不同入口的 HTTP API：
//!
//! 1. Google AI Studio / Generative Language API（常见 `generativelanguage.googleapis.com`）
//! 2. Vertex AI Gemini（常见 `aiplatform.googleapis.com`，走 GCP OAuth2）
//!
//! 两者核心 RPC 名称通常一致：
//! - `:generateContent`（非流式，一次性返回完整结果）
//! - `:streamGenerateContent`（流式，按增量返回多个片段）
//!
//! 主要区别在于：
//! - 认证方式：AI Studio 常用 API Key；Vertex AI 常用 Bearer Token（OAuth2）
//! - URL 结构：Vertex AI 需要 `projects/.../locations/.../publishers/google/models/...`
//! - 少量字段命名/可用特性可能随版本（v1 / v1beta）不同而略有差异
//!
//! # 2) 非流式：`generateContent`
//!
//! ## 2.1 请求（概念结构）
//!
//! - HTTP：`POST ...:generateContent`
//! - `Content-Type: application/json`
//! - Body 常用字段（不同环境/版本略有差异）：
//!   - `contents`: 对话历史（数组），每条为一个 `Content { role, parts }`
//!   - `systemInstruction` / `system_instruction`: 系统提示（通常放顶层，而不是塞进 `contents`）
//!   - `generationConfig`: 生成参数（温度、max tokens、stop 等）
//!   - `safetySettings`: 安全设置
//!   - `tools`: 工具/函数声明（function calling）
//!   - `toolConfig`: 工具调用策略（如强制/自动/禁用等，按版本可能不同）
//!   - `cachedContent`: 缓存提示（Vertex/部分版本支持）
//!
//! ### `contents` / `Content`
//!
//! 典型形态：
//! - `role`: 一般为 `"user"` 或 `"model"`
//! - `parts`: 数组，按顺序拼接构成该条消息的多模态内容/工具调用
//!
//! `parts` 的常见成员类型：
//! - 文本：`{ "text": "..." }`
//! - 图片/二进制（inline）：`{ "inlineData": { "mimeType": "image/png", "data": "<base64>" } }`
//! - 文件引用（file_data）：`{ "fileData": { "mimeType": "...", "fileUri": "..." } }`
//! - 函数调用（模型 -> 客户端）：`{ "functionCall": { "name": "...", "args": { ... } } }`
//! - 函数返回（客户端 -> 模型）：`{ "functionResponse": { "name": "...", "response": { ... } } }`
//!
//! 注意：
//! - Gemini 的 tool call 通常不携带显式 `call_id`；如本项目 IR 需要 `call_id`，适配器可能需要
//!   自行生成（例如基于 name+args 的 hash 或单调计数器），并在后续 tool response 中保持一致。
//! - `system` 角色通常不在 `contents` 里出现，而是用顶层 `systemInstruction` 表达（不同版本例外）。
//!
//! ## 2.2 响应（概念结构）
//!
//! `generateContent` 返回一个 JSON 对象，常见字段：
//! - `candidates`: 候选数组（通常取第 0 个）
//!   - `content`: `{ role: "model", parts: [...] }`
//!   - `finishReason`: 结束原因（如 `STOP` / `MAX_TOKENS` / `SAFETY` / ...，枚举依版本）
//!   - `safetyRatings`: 安全评级（可选）
//! - `usageMetadata`: token 统计（命名依版本）
//!   - `promptTokenCount`
//!   - `candidatesTokenCount`
//!   - `totalTokenCount`
//!   - 以及更细的字段（例如 thoughts / tool / cache 等，依模型/版本返回）
//!
//! 响应中的“最终文本”通常位于：
//! - `candidates[0].content.parts[*].text` 的拼接结果
//! 工具调用时则可能在 `parts[*].functionCall` 中出现。
//!
//! # 3) 流式：`streamGenerateContent`
//!
//! ## 3.1 传输形态（SSE / chunked）
//!
//! 许多官方示例与 SDK 会以 SSE（`text/event-stream`）方式返回流式结果。
//! 常见做法（按环境不同）：
//! - `POST ...:streamGenerateContent`
//! - 或 `POST ...:generateContent?alt=sse`
//!
//! SSE 基本格式（概念）：
//! - 服务端会连续发送多条事件
//! - 每条事件通常包含 `data: <json>\n\n`
//! - 客户端需要按 SSE 帧边界解析出每个 JSON，再逐条处理
//!
//! 结束条件通常是：
//! - 连接关闭，或
//! - 最后一帧中 `candidates[*].finishReason` 出现（并且后续不再有增量）
//! （不建议假设一定存在 OpenAI 风格的 `data: [DONE]`）
//!
//! ## 3.2 每一帧的 JSON（增量语义）
//!
//! 流式接口通常每次返回一个“部分的 GenerateContentResponse”，其结构与非流式响应相似：
//! - 仍然是 `candidates[0].content.parts[...]`
//! - 但 `parts` 里的 `text` 往往只是“新增片段”（delta），也可能是“到目前为止的累计文本”
//!   - 具体是 delta 还是累计，依模型/SDK/版本实现差异；适配器需要以“可重复处理”为目标设计：
//!     - 若是累计：需要做 diff 得到 delta
//!     - 若是 delta：直接透传即可
//! - 工具调用也可能以流式方式出现：
//!   - `functionCall.args` 可能分多帧逐步补全；适配器应在内部聚合，直到形成完整 JSON 参数后再
//!     对外（IR）发出一次“完整工具调用”
//!
//! usage 统计（`usageMetadata`）的流式行为：
//! - 有些模型只在最后一帧给 usage
//! - 有些可能在流中给“累计值”
//! 适配器应把它当作“可选、可能重复、可能累计”的信息更新。
//!
//! # 4) 认证与 URL（实用备忘）
//!
//! ## 4.1 AI Studio / Generative Language API（API Key）
//!
//! 常见：
//! - Host：`https://generativelanguage.googleapis.com`
//! - 路径：`/v1beta/models/{model}:generateContent`
//! - 流式：`/v1beta/models/{model}:streamGenerateContent`（或 `?alt=sse` 变体）
//! - 认证：query `?key=...` 或 header `x-goog-api-key: ...`（取决于具体示例/SDK）
//!
//! ## 4.2 Vertex AI Gemini（OAuth2）
//!
//! 常见：
//! - Host：`https://{location}-aiplatform.googleapis.com`
//! - 路径：
//!   `/v1/projects/{project}/locations/{location}/publishers/google/models/{model}:generateContent`
//!   `/v1/projects/{project}/locations/{location}/publishers/google/models/{model}:streamGenerateContent`
//! - 认证：`Authorization: Bearer <access_token>`
//!
//! # 5) 与本项目 IR（`local_cua_llm`）的映射提示
//!
//! - IR `LlmRole::System`：优先映射到顶层 `systemInstruction`。
//! - IR `LlmRole::Assistant`：映射到 Gemini `role: "model"`。
//! - IR `LlmRole::Tool`：Gemini 往往把 tool response 作为 `role: "user"` 的 `functionResponse` part；
//!   适配器需要在语义上保持一致。
//! - IR `LlmChatMessageContentPart::Binary`：映射为 `inlineData`（base64）或 `fileData`（如果实现上传）。
//! - 流式 IR `LlmChatStreamEvent`：
//!   - 文本 delta：来自每帧 `parts[*].text`（delta 或累计 diff）
//!   - 工具调用：对 `functionCall` 做聚合后再发出
//!   - usage：来自 `usageMetadata` 的可选更新
//!
//! # 6) 错误处理（HTTP 层）
//!
//! Google 风格错误通常是标准结构（概念）：
//! - 非 2xx：JSON `{ "error": { "code": <int>, "message": "...", "status": "..." } }`
//! - 常见状态：400（参数/格式）、401/403（认证/权限）、404（模型名/路径）、429（配额/限流）、5xx
//!
//! 流式场景下：
//! - 可能在建立连接时直接返回非 2xx JSON 错误
//! - 也可能先返回部分数据后中断连接；客户端应把“中断”视为错误或可重试（由上层策略决定）
