// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
pub mod agent;
pub mod capture;
pub mod config;
pub mod error;
pub mod llm;
pub mod platform;
pub mod types;
pub mod util;
pub mod watch;

use std::fmt::Write;

use crate::agent::tool::AgentToolCategory;
use crate::error::*;
use crate::{
    config::AppPreferences,
    llm::{
        LlmChatMessage, LlmChatMessageContent, LlmChatMessageContentPart,
        LlmChatMessageToolCallContentPart, LlmChatStreamDeltaResponse, LlmChatStreamEvent,
        LlmClientBuilder, LlmClientConfig, LlmProviderKind, LlmRequest, LlmRole, LlmToolDefinition,
    },
    platform::win32::{Win32NativeHandle, Win32WindowHandle},
    types::{AppMessageEvent, ChatState},
    watch::win32::Win32WindowWatcherBuilder,
};
use anyhow_serde::Context;
use bytes::Bytes;
use futures::TryStreamExt;
use minijinja::{Environment, Value};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{Manager, State, ipc::Channel};
use tauri_plugin_store::StoreExt;
use uuid::Uuid;

#[derive(Default)]
pub struct CaptureState {
    pub target: Option<Arc<dyn capture::Win32CaptureSource>>,
    pub watcher: Option<watch::win32::Win32WindowWatcher>,
    pub session: Option<Arc<capture::Win32CaptureSession>>,
}

#[derive(Default)]
pub struct AppStateInner {
    pub chat_state: ChatState,
    pub channel: Option<Channel<AppMessageEvent>>,
    pub capture: CaptureState,
    pub agent_task: Option<tauri::async_runtime::JoinHandle<()>>,
}

pub type AppState = Mutex<AppStateInner>;

fn report(mut err: &(dyn std::error::Error + 'static)) -> String {
    let mut s = format!("{}", err);
    while let Some(src) = err.source() {
        let _ = write!(s, "\n\nCaused by: {}", src);
        err = src;
    }
    s
}

fn send_agent_status_update(state: &AppStateInner) {
    if let Some(channel) = &state.channel {
        channel
            .send(AppMessageEvent::ChatAgentStatusUpdate {
                status: state.chat_state.agent_status,
                error_message: state.chat_state.error_message.clone(),
            })
            .unwrap();
    }
}

fn update_agent_status(
    state: &mut AppStateInner,
    status: types::ChatAgentStatus,
    error_message: Option<String>,
) {
    state.chat_state.agent_status = status;
    state.chat_state.error_message = error_message;
    send_agent_status_update(state);
}

fn spawn_agent_task(app: tauri::AppHandle) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let state = scopeguard::guard(state, |state| {
            let mut state = state.lock().unwrap();
            state.agent_task = None;
            state.chat_state.agent_status = types::ChatAgentStatus::Idle;
            send_agent_status_update(&state);
        });

        let res = agent_worker(app.clone(), &state).await;
        let mut state = state.lock().unwrap();
        state.chat_state.error_message = res.err().map(|e| report(e.as_ref()));
    })
}

pub fn get_app_config(app: &tauri::AppHandle) -> error::Result<AppPreferences> {
    let store = app.store("app-store.json")?;
    let value = store.get("app_preferences").unwrap_or_default();
    Ok(serde_json::from_value(value)?)
}

fn trigger_capture_target_update_event(state: &AppStateInner) {
    if let Some(channel) = &state.channel {
        let title = state
            .capture
            .target
            .as_ref()
            .map(|target| target.display_name())
            .unwrap_or_default();
        let msg_event = AppMessageEvent::CaptureTargetStatusChanged {
            is_active: state.capture.target.is_some(),
            title,
        };
        dbg!(&msg_event);
        channel.send(msg_event).unwrap();
    }
}

fn append_message(state: &mut AppStateInner, message: LlmChatMessage) {
    state.chat_state.messages.push(message.clone());
    if let Some(channel) = &state.channel {
        channel.send(AppMessageEvent::NewChat { message }).unwrap();
    }
}

fn append_part_to_last_user_message(state: &mut AppStateInner, part: LlmChatMessageContentPart) {
    if let Some(last_user) = state
        .chat_state
        .messages
        .iter_mut()
        .rev()
        .find(|m| matches!(m.role, LlmRole::User))
    {
        last_user.content.push(part.clone());
        if let Some(channel) = &state.channel {
            channel
                .send(AppMessageEvent::ChatMessageAppendToLastUser { part })
                .unwrap();
        }
        return;
    }

    // Fallback: no user message yet, create one so the UI stays consistent.
    append_message(
        state,
        LlmChatMessage::new(LlmRole::User, LlmChatMessageContent::from_parts(vec![part])),
    );
}

fn append_empty_assistant_message(state: &mut AppStateInner) {
    let message = LlmChatMessage::new(LlmRole::Assistant, LlmChatMessageContent::default());
    append_message(state, message);
}

fn truncate_chat_to_message_index(state: &mut AppStateInner, index: i64) {
    let new_len = if index < 0 {
        0usize
    } else {
        (index as usize).saturating_add(1)
    };

    if new_len < state.chat_state.messages.len() {
        state.chat_state.messages.truncate(new_len);
    }

    if let Some(channel) = &state.channel {
        let actual_index = state.chat_state.messages.len() as i64 - 1;
        channel
            .send(AppMessageEvent::TruncateChatToMessageIndex {
                index: actual_index,
            })
            .unwrap();
    }
}

fn count_history_images_in_content(content: &LlmChatMessageContent) -> usize {
    content
        .parts
        .iter()
        .map(|p| match p {
            LlmChatMessageContentPart::Binary(_) => 1,
            LlmChatMessageContentPart::ToolResponse(tr) => {
                count_history_images_in_content(&tr.content)
            }
            _ => 0,
        })
        .sum()
}

fn trim_old_history_images_in_content(
    content: &mut LlmChatMessageContent,
    keep_remaining: &mut i64,
) {
    let mut i = content.parts.len();
    while i > 0 {
        i -= 1;
        match &mut content.parts[i] {
            LlmChatMessageContentPart::Binary(_) => {
                if *keep_remaining > 0 {
                    *keep_remaining -= 1;
                } else {
                    content.parts.remove(i);
                }
            }
            LlmChatMessageContentPart::ToolResponse(tr) => {
                trim_old_history_images_in_content(&mut tr.content, keep_remaining);
            }
            _ => {}
        }
    }
}

fn filter_messages_by_max_history_images(
    messages: &[LlmChatMessage],
    max_history_images: Option<u32>,
) -> Option<Vec<LlmChatMessage>> {
    let Some(max) = max_history_images else {
        return None;
    };
    let max = (max.max(1)) as i64;

    let total_images: usize = messages
        .iter()
        .map(|m| {
            count_history_images_in_content(&m.content)
                + count_history_images_in_content(&m.reasoning_content)
        })
        .sum();
    if (total_images as i64) <= max {
        return None;
    }

    let mut keep_remaining = max;
    let mut out_rev: Vec<LlmChatMessage> = Vec::with_capacity(messages.len());
    for msg in messages.iter().rev() {
        let mut msg = msg.clone();
        trim_old_history_images_in_content(&mut msg.content, &mut keep_remaining);
        trim_old_history_images_in_content(&mut msg.reasoning_content, &mut keep_remaining);
        out_rev.push(msg);
    }
    out_rev.reverse();
    Some(out_rev)
}

fn append_message_delta(state: &mut AppStateInner, delta: LlmChatStreamDeltaResponse) {
    let part = delta.delta.clone();
    let is_reasoning = delta.is_reasoning;

    let needs_new_assistant = match state.chat_state.messages.last() {
        Some(last) => !matches!(last.role, LlmRole::Assistant),
        None => true,
    };
    if needs_new_assistant {
        append_empty_assistant_message(state);
    }

    if let Some(last_message) = state.chat_state.messages.last_mut() {
        if matches!(last_message.role, LlmRole::Assistant) {
            let dst = if is_reasoning {
                &mut last_message.reasoning_content
            } else {
                &mut last_message.content
            };
            dst.apply_delta(part);
        }
    }

    if let Some(channel) = &state.channel {
        channel
            .send(AppMessageEvent::ChatMessageDelta { delta })
            .unwrap();
    }
}

fn build_llm_client(
    primary_model: &config::ModelConfig,
    app_config: &AppPreferences,
    tools: Vec<LlmToolDefinition>,
) -> crate::error::Result<llm::LlmClient> {
    let mut headers = HeaderMap::new();
    if !primary_model.api_key.is_empty() {
        let value = format!("Bearer {}", primary_model.api_key.trim());
        headers.insert(AUTHORIZATION, HeaderValue::from_str(&value)?);
    }
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

    // Add extra headers from model config
    if let Some(extra_headers) = &primary_model.extra_headers {
        for (key, value) in extra_headers {
            headers.insert(
                reqwest::header::HeaderName::try_from(key.clone())?,
                reqwest::header::HeaderValue::try_from(value.clone())?,
            );
        }
    }

    let mut http = reqwest::Client::builder().default_headers(headers);
    if let Some(proxy_config) = &app_config.proxy {
        match proxy_config.mode {
            crate::config::ProxyMode::Manual => {
                if let Some(address) = &proxy_config.address {
                    http = http.proxy(reqwest::Proxy::all(address)?);
                }
            }
            crate::config::ProxyMode::System => {
                // TODO: Implement system proxy detection
                // For now, fall back to no proxy
            }
            crate::config::ProxyMode::Off => {
                // No proxy
            }
        }
    }
    let http = http.build()?;

    let extra_body = primary_model
        .extra_body
        .clone()
        .unwrap_or(serde_json::json!({}));

    // Convert ModelCapabilities to LlmClientCapabilities
    let send_reasonings = match primary_model.capabilities.preserve_reasoning {
        crate::config::ModelPreserveReasoningMode::Never => llm::LlmSendReasoningMode::DoNotSend,
        crate::config::ModelPreserveReasoningMode::CurrentOnly => {
            llm::LlmSendReasoningMode::SendCurrentTurnOnly
        }
        crate::config::ModelPreserveReasoningMode::All => llm::LlmSendReasoningMode::SendAll,
    };

    let request_compression = match primary_model.capabilities.request_compression {
        crate::config::ModelRequestCompressionMode::Off => llm::LlmRequestCompressionMode::Off,
        crate::config::ModelRequestCompressionMode::Gzip => llm::LlmRequestCompressionMode::Gzip,
        crate::config::ModelRequestCompressionMode::Zstd => llm::LlmRequestCompressionMode::Zstd,
    };

    let config = LlmClientConfig {
        model: primary_model.model_id.clone(),
        endpoint: primary_model.endpoint.clone(),
        provider: LlmProviderKind::OpenAI,
        tools: Vec::new(),
        extra_body,
        capabilities: llm::LlmClientCapabilities {
            send_reasonings,
            request_compression,
        },
    };
    let client = LlmClientBuilder::new()
        .with_config(config)
        .with_tools(tools)
        .with_client(http)
        .build();

    Ok(client)
}

async fn agent_worker(app: tauri::AppHandle, state: &AppState) -> crate::error::Result<()> {
    // Get app config first to set proxy
    let app_config = get_app_config(&app)?;

    {
        let mut state = state.lock().unwrap();
        update_agent_status(&mut state, types::ChatAgentStatus::Responding, None);
    }

    // Build chatbot client
    // let app_config = get_app_config(&app)?;
    let current_agent = app_config
        .agents
        .iter()
        .find(|a| a.id == app_config.active_agent)
        .context("Failed to get current agent from config")?;
    let resolve_model = |model_id: Uuid| {
        app_config
            .models
            .iter()
            .find(|m| m.id == model_id)
            .cloned()
            .context(format!("Failed to resolve model with ID {}", model_id))
    };
    let (primary_model, secondary_model) = match current_agent.model_exec_mode {
        crate::config::AgentModelExecuteMode::Solo { main_model } => {
            let primary_model = resolve_model(main_model)?;
            (primary_model, None)
        }
        crate::config::AgentModelExecuteMode::Dual {
            main_model,
            ground_model,
        } => {
            let primary_model = resolve_model(main_model)?;
            let secondary_model = resolve_model(ground_model)?;
            (primary_model, Some(secondary_model))
        }
    };

    // NOTE: The new `llm` module currently supports a single provider per request.
    // Keep the secondary model for future work.
    let _secondary_model = secondary_model;

    let mock = primary_model.model_id == "*mock*";
    if mock {
        append_empty_assistant_message(&mut state.lock().unwrap());
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        append_message_delta(
            &mut state.lock().unwrap(),
            LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::text("Hello"),
                is_reasoning: false,
            },
        );
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        append_message_delta(
            &mut state.lock().unwrap(),
            LlmChatStreamDeltaResponse {
                delta: LlmChatMessageContentPart::text(", world!"),
                is_reasoning: false,
            },
        );
        return Ok(());
    }

    let primary_system_prompt_template = primary_model.system_prompt.clone();

    // 使用 minijinja 渲染 system_prompt
    let env = Environment::new();
    let template = env.template_from_str(&primary_system_prompt_template)?;
    let mut context = HashMap::new();
    context.insert("language".to_string(), app_config.language.clone());

    // NOTE: `instruction` is intentionally ignored. User messages should never be merged into
    // system prompt / prefix.
    context.insert("instruction".to_string(), "".to_string());
    let primary_system_prompt = template.render(Value::from(context))?;

    // If system prompt renders to empty, omit the system message.
    let system_message_prefix = if primary_system_prompt.trim().is_empty() {
        Vec::new()
    } else {
        vec![LlmChatMessage::system_text(primary_system_prompt)]
    };

    let agent_chat_mode = current_agent.chat_mode;
    let max_history_images = current_agent.max_history_images.map(|n| n.max(1));

    let native_handle = state
        .lock()
        .unwrap()
        .capture
        .target
        .as_ref()
        .map(|t| t.native_handle());

    // ProactiveInput 模式下，agent 生命周期内维持一个 capture session，并在返回时 drop。
    let capture_target = state.lock().unwrap().capture.target.clone();
    let capture_session = match agent_chat_mode {
        crate::config::AgentChatMode::ChatOnly => None,
        crate::config::AgentChatMode::ProactiveInput => {
            let target = capture_target.context("ProactiveInput requires a capture target")?;
            Some(
                target
                    .start_capture()
                    .context("Failed to start capture session")?,
            )
        }
    };
    let mut needs_new_user_message_for_proactive_image = false;
    let mut did_append_first_proactive_image = false;

    let agent_tools = match agent_chat_mode {
        crate::config::AgentChatMode::ChatOnly => vec![],
        crate::config::AgentChatMode::ProactiveInput => {
            let mut tools: Vec<Box<dyn agent::tool::AgentTool>> = vec![
                Box::new(agent::tool::GetTimeTool),
                Box::new(agent::tool::DelayTool),
            ];
            if let Some(handle) = native_handle {
                tools.push(Box::new(agent::tool::ClickTool::new(handle)));
                tools.push(Box::new(agent::tool::LeftDoubleTool::new(handle)));
                tools.push(Box::new(agent::tool::RightSingleTool::new(handle)));
                tools.push(Box::new(agent::tool::HotkeyTool::new(handle)));
                tools.push(Box::new(agent::tool::TypeTool::new(handle)));
                tools.push(Box::new(agent::tool::DragTool::new(handle)));
                tools.push(Box::new(agent::tool::ScrollTool::new(handle)));
            }
            tools
        }
    };

    let client = build_llm_client(
        &primary_model,
        &app_config,
        agent_tools
            .iter()
            .map(|t| LlmToolDefinition {
                name: t.name().to_string(),
                description: Some(t.description().to_string()),
                schema: Some(t.parameters_schema()),
            })
            .collect(),
    )?;

    // Tool call loop
    loop {
        // 每轮开始：ProactiveInput 主动截屏并注入到 user。
        if matches!(
            agent_chat_mode,
            crate::config::AgentChatMode::ProactiveInput
        ) {
            if let Some(sess) = capture_session.as_ref() {
                let frame = sess.safe_get_latest_frame()?;
                let jpeg = frame.to_jpeg(80)?;

                let image_part = LlmChatMessageContentPart::binary(
                    "image/jpeg",
                    Bytes::from(jpeg),
                    Some("capture.jpg".to_string()),
                );

                let mut state_guard = state.lock().unwrap();
                if !did_append_first_proactive_image {
                    // 第一次：把截图 part 追加到现有的最后一条 user 消息。
                    append_part_to_last_user_message(&mut state_guard, image_part);
                    did_append_first_proactive_image = true;
                } else if needs_new_user_message_for_proactive_image {
                    // 工具调用之后：新增一条 user 消息承载新截图。
                    let content = LlmChatMessageContent::from_parts(vec![
                        // LlmChatMessageContentPart::text("Current screen."),
                        image_part,
                    ]);
                    append_message(
                        &mut state_guard,
                        LlmChatMessage::new(LlmRole::User, content),
                    );
                }
            }
        }

        let mut was_reasoning = false;
        let mut tool_calls: Vec<LlmChatMessageToolCallContentPart> = Vec::new();

        let mut stream = {
            let state = state.lock().unwrap();
            let messages = &state.chat_state.messages;

            let history_messages: &[LlmChatMessage] = messages.as_slice();
            let filtered =
                filter_messages_by_max_history_images(history_messages, max_history_images);
            let request = if let Some(filtered_messages) = &filtered {
                LlmRequest::from(filtered_messages.as_slice())
                    .prepend(system_message_prefix.as_slice())
            } else {
                LlmRequest::from(history_messages).prepend(system_message_prefix.as_slice())
            };

            client.do_stream_chat(request)?
        };

        // Every request produces exactly one assistant message (possibly tool calls only).
        append_empty_assistant_message(&mut state.lock().unwrap());

        while let Some(event) = stream.try_next().await? {
            match event {
                LlmChatStreamEvent::Delta(delta) => {
                    if let LlmChatMessageContentPart::ToolCall(tc) = &delta.delta {
                        tool_calls.push(tc.clone());
                    }

                    let should_update_status = delta.is_reasoning != was_reasoning;
                    if should_update_status {
                        was_reasoning = delta.is_reasoning;
                    }

                    let mut state_guard = state.lock().unwrap();
                    if should_update_status {
                        update_agent_status(
                            &mut state_guard,
                            if was_reasoning {
                                types::ChatAgentStatus::Thinking
                            } else {
                                types::ChatAgentStatus::Responding
                            },
                            None,
                        );
                    }
                    append_message_delta(&mut state_guard, delta);
                }
                LlmChatStreamEvent::ReasoningSignature(sig) => {
                    let mut state_guard = state.lock().unwrap();
                    if let Some(last_message) = state_guard.chat_state.messages.last_mut() {
                        if matches!(last_message.role, LlmRole::Assistant) {
                            last_message.reasoning_signature = Some(sig);
                        }
                    }
                }
                LlmChatStreamEvent::Usage(_usage) => {}
            }
        }

        if tool_calls.is_empty() {
            return Ok(());
        }

        // 工具调用可能很耗时：在不持有锁的情况下执行，完成后再加锁写入消息
        for tool_call in tool_calls {
            let result = match agent_tools.iter().find(|t| t.name() == tool_call.tool_name) {
                Some(t) => {
                    // Security checks for Win32 window handle tools
                    if let AgentToolCategory::Input = t.category()
                        && let Some(window_handle) =
                            native_handle.and_then(|h| h.as_window_handle())
                    {
                        if !window_handle.is_valid() {
                            bail!("Window handle is not valid");
                        }
                        if !window_handle.is_foreground() {
                            bail!("Window is not in the foreground");
                        }
                    }

                    match t.execute(&tool_call.arguments).await {
                        Ok(res) => res.to_string(),
                        Err(e) => serde_json::json!({"error": format!("{}", e)}).to_string(),
                    }
                }
                None => format!("Tool not found: `{}`", tool_call.tool_name),
            };
            let tool_resp = LlmChatMessage::tool_response(
                tool_call.call_id,
                LlmChatMessageContent::text(result),
            );

            append_message(&mut state.lock().unwrap(), tool_resp);
        }

        // Delay 1 second to ensure the operations have taken effect visually
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;

        // 下一轮开始时需要新增 user 消息注入截图。
        needs_new_user_message_for_proactive_image = true;
    }
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
fn subscribe_to_chat(on_message: Channel<AppMessageEvent>, state: State<AppState>) {
    let mut state = state.lock().unwrap();

    // println!(
    //     "Subscribing to chat messages, initial {} messages",
    //     state.chat_state.messages.len()
    // );

    on_message
        .send(AppMessageEvent::InitialChat {
            messages: state.chat_state.messages.clone(),
        })
        .unwrap();
    state.channel = Some(on_message);

    send_agent_status_update(&state);
    if state.capture.target.is_some() {
        trigger_capture_target_update_event(&state);
    }
}

#[tauri::command]
fn add_message(
    app: tauri::AppHandle,
    message: LlmChatMessage,
    state: State<AppState>,
) -> error::Result<()> {
    let mut state = state.lock().unwrap();

    if state.agent_task.is_some() {
        error::bail!("Agent is already running");
    }

    append_message(&mut state, message);

    // update_agent_status(&mut state, types::ChatAgentStatus::Thinking, None);
    state.agent_task = Some(spawn_agent_task(app));

    // Add agent status update
    update_agent_status(&mut state, types::ChatAgentStatus::Thinking, None);

    Ok(())
}

#[tauri::command]
fn clear_chat(state: State<AppState>) {
    let mut state = state.lock().unwrap();

    state.chat_state.messages.clear();

    if let Some(agent_task) = state.agent_task.take() {
        agent_task.abort();
    }

    if let Some(channel) = &state.channel {
        channel.send(AppMessageEvent::ClearChat).unwrap();
    }
}

#[tauri::command]
fn stop_chat(state: State<AppState>) {
    let mut state = state.lock().unwrap();

    if let Some(agent_task) = state.agent_task.take() {
        agent_task.abort();
    }

    // state.chat_state.agent_status = types::ChatAgentStatus::Idle;
    // send_agent_status_update(&state);
}

#[tauri::command]
fn retry_chat(app: tauri::AppHandle, state: State<AppState>) -> error::Result<()> {
    let mut state = state.lock().unwrap();

    // NOTE (design assumption): A "valid" chat history in this project should not end up with
    // multiple consecutive assistant messages.
    // - Each LLM request starts by appending exactly one assistant message
    //   (see `append_empty_assistant_message`).
    // - Tool execution results are persisted as standalone `role=tool` messages
    //   (via `LlmChatMessage::tool_response`), so the tail pattern becomes
    //   `assistant -> tool -> assistant` rather than `assistant -> assistant`.
    // Therefore, retry rollback only needs to remove trailing `tool` messages and then at most
    // one trailing `assistant` message. If the message model changes in the future (e.g. tool
    // results embedded into assistant-only parts), revisit this rollback logic.

    if state.agent_task.is_some() {
        error::bail!("Agent is already running");
    }

    // Rollback tail messages so retry starts from the last user turn.
    // - If tail has tool messages, drop them all (a failed tool execution often appends these).
    // - Then if tail is assistant, drop it as well.
    let mut changed = false;
    while matches!(
        state.chat_state.messages.last().map(|m| m.role),
        Some(LlmRole::Tool)
    ) {
        state.chat_state.messages.pop();
        changed = true;
    }
    if matches!(
        state.chat_state.messages.last().map(|m| m.role),
        Some(LlmRole::Assistant)
    ) {
        state.chat_state.messages.pop();
        changed = true;
    }
    if changed {
        let idx = state.chat_state.messages.len() as i64 - 1;
        truncate_chat_to_message_index(&mut state, idx);
    }

    // Clear previous error and restart agent loop.
    state.agent_task = Some(spawn_agent_task(app));

    update_agent_status(&mut state, types::ChatAgentStatus::Thinking, None);
    Ok(())
}

#[tauri::command]
async fn select_capture_target(
    window: tauri::Window,
    app: tauri::AppHandle,
    // state: State<'_, AppState>,
) -> error::Result<()> {
    let hwnd = window.hwnd()?;
    let hwnd = Win32WindowHandle::try_new(hwnd.0 as _)
        .ok_or_else(|| error::anyhow!("Invalid window handle"))?;

    let fut = async move {
        let picker = capture::Win32CapturePicker::from_window(hwnd)?;
        picker.pick_source().await
    };

    // let Some(target) = util::run_on_tauri_main(app.clone(), fut).await? else {
    let Some(target) = fut.await? else {
        let state = app.state::<AppState>();
        let mut state = state.lock().unwrap();
        state.capture = Default::default();
        trigger_capture_target_update_event(&state);

        return Ok(());
    };

    app.clone().run_on_main_thread(move || {
        let watcher = match target.native_handle() {
            Win32NativeHandle::Window(hwnd) => {
                let app = app.clone();
                let watcher = Win32WindowWatcherBuilder::new()
                    .hwnd(hwnd)
                    .watch_title(true)
                    .watch_destroy(true)
                    .callback(move |event| {
                        dbg!(&event);

                        let state = app.state::<AppState>();
                        let mut state = state.lock().unwrap();

                        let title = state
                            .capture
                            .target
                            .as_ref()
                            .map(|target| target.display_name())
                            .unwrap_or_default();

                        let msg_event = match event {
                            watch::win32::Win32WindowWatchEvent::TitleChanged => {
                                AppMessageEvent::CaptureTargetStatusChanged {
                                    is_active: true,
                                    title,
                                }
                            }
                            watch::win32::Win32WindowWatchEvent::Destroyed => {
                                state.capture = Default::default();

                                AppMessageEvent::CaptureTargetStatusChanged {
                                    is_active: false,
                                    title,
                                }
                            }
                        };

                        if let Some(channel) = &state.channel {
                            channel.send(msg_event).unwrap();
                        }
                    })
                    .build()
                    .unwrap();
                Some(watcher)
            }
            Win32NativeHandle::Monitor(_hmonitor) => None,
        };

        {
            let state = app.state::<AppState>();
            let mut state = state.lock().unwrap();
            state.capture.watcher = watcher;
            state.capture.target = Some(target.clone());

            trigger_capture_target_update_event(&state);
        }
    })?;

    Ok(())
}

#[tauri::command]
fn get_config(app: tauri::AppHandle) -> error::Result<AppPreferences> {
    get_app_config(&app)
}

#[tauri::command]
fn save_config(app: tauri::AppHandle, config: AppPreferences) -> error::Result<()> {
    let store = app.store("app-store.json")?;
    let value = serde_json::to_value(config)?;
    store.set("app_preferences", value);
    store.save()?;
    Ok(())
}

#[tauri::command]
fn reset_config(app: tauri::AppHandle) -> error::Result<()> {
    let store = app.store("app-store.json")?;
    let default_config = AppPreferences::default();
    let value = serde_json::to_value(default_config)?;
    store.set("app_preferences", value);
    store.save()?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(debug_assertions)] // only enable instrumentation in development builds
    let devtools = tauri_plugin_devtools::init();

    let mut builder = tauri::Builder::default();

    #[cfg(debug_assertions)]
    {
        builder = builder.plugin(devtools);
    }

    builder
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            subscribe_to_chat,
            add_message,
            clear_chat,
            stop_chat,
            retry_chat,
            select_capture_target,
            get_config,
            save_config,
            reset_config,
        ])
        .setup(|app| {
            app.manage(AppState::default());

            // let store = app.store("app-store.json")?;
            // if !store.has("preferences") {
            //     let value = serde_json::to_value(AppPreferences::default())?;
            //     store.set("preferences", value);
            //     store.save()?;
            // }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
