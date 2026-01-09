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

use crate::{
    config::AppPreferences,
    platform::win32::{Win32NativeHandle, Win32WindowHandle},
    types::{
        AppMessageEvent, ChatMessage, ChatMessageAssistant, ChatMessageAssistantPart,
        ChatMessagePart, ChatMessagePartText, ChatMessageTool, ChatMessageToolCall, ChatState,
        NewChatMode,
    },
    watch::win32::Win32WindowWatcherBuilder,
};
use anyhow_serde::Context;
use chrono;
use futures::{StreamExt, TryStreamExt};
use genai::{
    Client, ModelIden, ServiceTarget,
    adapter::AdapterKind,
    chat::{ChatOptions, ChatRequest},
    resolver::{AuthData, Endpoint, ServiceTargetResolver},
};
use minijinja::{Environment, Value};
use serde_json::json;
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

fn append_message(state: &mut AppStateInner, message: ChatMessage) {
    state.chat_state.messages.push(message.clone());
    if let Some(channel) = &state.channel {
        channel
            .send(AppMessageEvent::NewChat {
                mode: NewChatMode::New,
                message: message,
            })
            .unwrap();
    }
}

fn append_empty_assistant_message(state: &mut AppStateInner) {
    let message = ChatMessage::Assistant(ChatMessageAssistant {
        parts: vec![],
        tools: Vec::new(),
    });
    append_message(state, message);
}

fn append_tool_call_to_assistant(state: &mut AppStateInner, tool_call: genai::chat::ToolCall) {
    if let Some(last_message) = state.chat_state.messages.last_mut() {
        if let ChatMessage::Assistant(assistant) = last_message {
            assistant.tools.push(ChatMessageToolCall {
                call_id: tool_call.call_id.clone(),
                fn_name: tool_call.fn_name.clone(),
                fn_arguments: tool_call.fn_arguments.clone(),
            });
        }
    }

    // Send update to frontend
    if let Some(channel) = &state.channel {
        // For simplicity, send the entire assistant message again
        // In practice, you might want to send a delta update
        if let Some(last_message) = state.chat_state.messages.last() {
            channel
                .send(AppMessageEvent::NewChat {
                    mode: NewChatMode::New,
                    message: last_message.clone(),
                })
                .unwrap();
        }
    }
}

fn append_message_delta(state: &mut AppStateInner, delta: &str, is_reasoning: bool) {
    if let Some(last_message) = state.chat_state.messages.last_mut() {
        if let ChatMessage::Assistant(assistant) = last_message {
            if let Some(last_part) = assistant.parts.last_mut() {
                // Check if the reasoning state matches
                if last_part.is_reasoning == is_reasoning {
                    // Same reasoning state, append to existing part
                    if let Some(ChatMessagePart::Text(text_part)) = last_part.content.last_mut() {
                        text_part.text.push_str(delta);
                    } else {
                        last_part
                            .content
                            .push(ChatMessagePart::Text(ChatMessagePartText {
                                text: delta.to_string(),
                            }));
                    }
                } else {
                    // Different reasoning state, create new part
                    assistant.parts.push(ChatMessageAssistantPart {
                        content: vec![ChatMessagePart::Text(ChatMessagePartText {
                            text: delta.to_string(),
                        })],
                        is_reasoning,
                    });
                }
            } else {
                // No parts yet, add a new one
                assistant.parts.push(ChatMessageAssistantPart {
                    content: vec![ChatMessagePart::Text(ChatMessagePartText {
                        text: delta.to_string(),
                    })],
                    is_reasoning,
                });
            }
        }
    }

    if let Some(channel) = &state.channel {
        channel
            .send(AppMessageEvent::NewChat {
                mode: NewChatMode::Delta,
                message: ChatMessage::Assistant(ChatMessageAssistant {
                    parts: vec![ChatMessageAssistantPart {
                        content: vec![ChatMessagePart::Text(ChatMessagePartText {
                            text: delta.to_string(),
                        })],
                        is_reasoning,
                    }],
                    tools: Vec::new(),
                }),
            })
            .unwrap();
    }
}

fn convert_to_genai_message(msg: &ChatMessage) -> genai::chat::ChatMessage {
    match msg {
        ChatMessage::User(user_msg) => {
            let content = user_msg
                .content
                .iter()
                .filter_map(|part| match part {
                    ChatMessagePart::Text(text_part) => Some(text_part.text.clone()),
                    ChatMessagePart::ImageUrl(image_part) => {
                        // For now, skip images or handle them appropriately
                        // TODO: Handle image content
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            genai::chat::ChatMessage::user(content)
        }
        ChatMessage::Assistant(assistant_msg) => {
            use genai::chat::{ContentPart, MessageContent};

            let content = assistant_msg
                .parts
                .iter()
                .filter(|part| !part.is_reasoning) // 只包含非reasoning的部分
                .flat_map(|part| {
                    part.content
                        .iter()
                        .filter_map(|content_part| match content_part {
                            ChatMessagePart::Text(text_part) => Some(text_part.text.clone()),
                            ChatMessagePart::ImageUrl(_) => None, // Assistants don't typically send images
                        })
                })
                .collect::<Vec<_>>()
                .join(" ");

            let mut parts = Vec::new();

            // Add text content
            if !content.is_empty() {
                parts.push(ContentPart::Text(content));
            }

            // Add tool calls
            for tool in &assistant_msg.tools {
                parts.push(ContentPart::ToolCall(genai::chat::ToolCall {
                    call_id: tool.call_id.clone(),
                    fn_name: tool.fn_name.clone(),
                    fn_arguments: tool.fn_arguments.clone(),
                }));
            }

            let message_content = MessageContent::from_parts(parts);
            genai::chat::ChatMessage {
                role: genai::chat::ChatRole::Assistant,
                content: message_content,
                options: None,
            }
        }
        ChatMessage::Tool(tool_msg) => {
            // Construct ToolResponse and convert to ChatMessage
            let content = tool_msg
                .content
                .iter()
                .filter_map(|part| match part {
                    ChatMessagePart::Text(text_part) => Some(text_part.text.clone()),
                    ChatMessagePart::ImageUrl(_) => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
            genai::chat::ToolResponse::new(tool_msg.tool_call_id.clone(), content).into()
        }
    }
}

fn make_service_target(endpoint: &str, api_key: &str, model: &str) -> ServiceTarget {
    // Guess adapter kind based on model prefix
    let adapter_kind = if endpoint.ends_with(":streamGenerateContent") {
        // Gemini API
        AdapterKind::Gemini
    } else {
        // Assume OpenAI
        AdapterKind::OpenAI
    };

    let endpoint = Endpoint::from_owned(endpoint);
    let auth = AuthData::from_single(api_key);
    let model = ModelIden::new(adapter_kind, model);
    ServiceTarget {
        endpoint,
        auth,
        model,
    }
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
    let (primary_model, secondary_model) = match current_agent.exec_mode {
        crate::config::AgentExecuteMode::Solo { main_model } => {
            let primary_model = resolve_model(main_model)?;
            (primary_model, None)
        }
        crate::config::AgentExecuteMode::Dual {
            main_model,
            ground_model,
        } => {
            let primary_model = resolve_model(main_model)?;
            let secondary_model = resolve_model(ground_model)?;
            (primary_model, Some(secondary_model))
        }
    };

    let mock = primary_model.model_id == "*mock*";
    if mock {
        append_empty_assistant_message(&mut state.lock().unwrap());
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        append_message_delta(&mut state.lock().unwrap(), "Hello", false);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        append_message_delta(&mut state.lock().unwrap(), ", world!", false);
        return Ok(());
    }

    // Clone for use in loop
    let primary_model = primary_model.clone();
    let secondary_model = secondary_model.clone();

    let primary_system_prompt_template = primary_model.system_prompt.clone();

    // 检查模板是否包含 instruction 变量
    let template_has_instruction = primary_system_prompt_template.contains("{{instruction}}");

    // 提取第一条用户消息（如果存在）
    let first_user_message = {
        let state = state.lock().unwrap();
        state.chat_state.messages.iter().find_map(|msg| {
            if let ChatMessage::User(user_msg) = msg {
                Some(
                    user_msg
                        .content
                        .iter()
                        .filter_map(|part| match part {
                            ChatMessagePart::Text(text_part) => Some(text_part.text.clone()),
                            ChatMessagePart::ImageUrl(_) => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            } else {
                None
            }
        })
    };

    // 使用 minijinja 渲染 system_prompt
    let env = Environment::new();
    let template = env.template_from_str(&primary_system_prompt_template)?;
    let mut context = HashMap::new();
    context.insert("language".to_string(), app_config.language.clone());

    let primary_system_prompt = if template_has_instruction {
        // 如果模板包含 instruction，将第一条用户消息渲染进系统提示
        context.insert(
            "instruction".to_string(),
            first_user_message.clone().unwrap_or_default(),
        );
        template.render(Value::from(context))?
    } else {
        // 如果模板不包含 instruction，设置为空
        context.insert("instruction".to_string(), "".to_string());
        template.render(Value::from(context))?
    };

    // Tool call loop
    loop {
        // Clone for each iteration
        let primary_model = primary_model.clone();
        let secondary_model = secondary_model.clone();
        // Build conversation history
        let mut genai_messages = vec![genai::chat::ChatMessage::system(
            primary_system_prompt.clone(),
        )];

        // Convert chat messages to genai format
        {
            let state = state.lock().unwrap();
            let messages_to_process = if template_has_instruction && first_user_message.is_some() {
                // 如果第一条用户消息已经渲染进系统提示，跳过第一条用户消息
                state
                    .chat_state
                    .messages
                    .iter()
                    .skip_while(|msg| matches!(msg, ChatMessage::User(_)))
                    .collect::<Vec<_>>()
            } else {
                // 否则，包含所有消息
                state.chat_state.messages.iter().collect::<Vec<_>>()
            };

            for msg in messages_to_process {
                genai_messages.push(convert_to_genai_message(msg));
            }
        }

        let target_resolver = ServiceTargetResolver::from_resolver_fn(
            move |st: ServiceTarget| -> Result<ServiceTarget, genai::resolver::Error> {
                match &st.model.model_name[..] {
                    "primary" => Ok(make_service_target(
                        &primary_model.endpoint,
                        &primary_model.api_key,
                        &primary_model.model_id,
                    )),
                    "secondary" => {
                        let secondary_model = secondary_model
                            .as_ref()
                            .context("Secondary model requested but no secondary model configured")
                            .map_err(|e| genai::resolver::Error::Custom(e.to_string()))?;
                        Ok(make_service_target(
                            &secondary_model.endpoint,
                            &secondary_model.api_key,
                            &secondary_model.model_id,
                        ))
                    }
                    other => Err(genai::resolver::Error::Custom(format!(
                        "Unknown model identifier: {}",
                        other
                    ))),
                }
            },
        );

        let client = if let Some(proxy_url) = &app_config.proxy {
            let web_config = genai::WebConfig::default().with_all_proxy_url(proxy_url)?;
            Client::builder()
                .with_service_target_resolver(target_resolver)
                .with_chat_options(ChatOptions::default().with_normalize_reasoning_content(true))
                .with_web_config(web_config)
                .build()
        } else {
            Client::builder()
                .with_service_target_resolver(target_resolver)
                .with_chat_options(ChatOptions::default().with_normalize_reasoning_content(true))
                .build()
        };
        let chat_req = ChatRequest::from_messages(genai_messages).with_tools(vec![
            genai::chat::Tool::new("get_current_time")
                .with_description("Get the current system time in ISO 8601 format")
                .with_schema(json!({
                    "type": "object",
                    "properties": {},
                    "required": []
                })),
        ]);

        let mut chat_res = client.exec_chat_stream("primary", chat_req, None).await?;
        let mut is_reasoning = false;
        let mut tool_calls = Vec::new();
        while let Some(event) = chat_res.stream.try_next().await? {
            use genai::chat::ChatStreamEvent;
            match event {
                ChatStreamEvent::Start => {
                    append_empty_assistant_message(&mut state.lock().unwrap());
                }
                ChatStreamEvent::Chunk(chunk) => {
                    // 如果之前在 reasoning，现在切换到普通响应，更新状态
                    if is_reasoning {
                        is_reasoning = false;
                        let mut state = state.lock().unwrap();
                        update_agent_status(&mut state, types::ChatAgentStatus::Responding, None);
                    }
                    append_message_delta(&mut state.lock().unwrap(), &chunk.content, false);
                }
                ChatStreamEvent::ReasoningChunk(reasoning_chunk) => {
                    // 如果这是第一次 reasoning，设置状态为 thinking
                    if !is_reasoning {
                        is_reasoning = true;
                        let mut state = state.lock().unwrap();
                        update_agent_status(&mut state, types::ChatAgentStatus::Thinking, None);
                    }
                    append_message_delta(
                        &mut state.lock().unwrap(),
                        &reasoning_chunk.content,
                        true,
                    );
                }
                ChatStreamEvent::ToolCallChunk(tool_chunk) => {
                    let tool_call = tool_chunk.tool_call.clone();
                    tool_calls.push(tool_call.clone());
                    append_tool_call_to_assistant(&mut state.lock().unwrap(), tool_call);
                }
                ChatStreamEvent::End(_end) => {}
                _ => {}
            }
        }

        // Execute tool calls if any
        if tool_calls.is_empty() {
            return Ok(()); // No more tool calls, exit loop
        }

        for tool_call in tool_calls {
            let result = match tool_call.fn_name.as_str() {
                "get_current_time" => {
                    let now = chrono::Utc::now();
                    now.to_rfc3339()
                }
                _ => "Unknown tool".to_string(),
            };
            let tool_result_message = ChatMessage::Tool(ChatMessageTool {
                tool_call_id: tool_call.call_id,
                name: tool_call.fn_name,
                content: vec![ChatMessagePart::Text(ChatMessagePartText { text: result })],
            });
            append_message(&mut state.lock().unwrap(), tool_result_message);
        }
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
    message: ChatMessage,
    state: State<AppState>,
) -> error::Result<()> {
    let mut state = state.lock().unwrap();

    if state.agent_task.is_some() {
        error::bail!("Agent is already running");
    }

    // dbg!(&message);

    state.chat_state.messages.push(message.clone());

    // update_agent_status(&mut state, types::ChatAgentStatus::Thinking, None);
    state.agent_task = Some(tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let state = scopeguard::guard(state, |state| {
            let mut state = state.lock().unwrap();
            state.agent_task = None;
            // update_agent_status(&mut state, types::ChatAgentStatus::Idle, None);
            state.chat_state.agent_status = types::ChatAgentStatus::Idle;
            send_agent_status_update(&state);
        });
        let res = agent_worker(app.clone(), &state).await;
        let mut state = state.lock().unwrap();
        // 使用自定义 report 函数输出完整的错误链
        // state.chat_state.error_message = res.err().map(|e| report(e.as_ref()));
        state.chat_state.error_message = res.err().map(|e| match e.downcast::<genai::Error>() {
            Ok(genai::Error::ReqwestEventSource(e)) => {
                format!("Reqwest EventSource error:\n{:#}", anyhow::Error::new(e))
            }
            Ok(e) => format!("{:#}", e),
            Err(e) => format!("{:#}", e),
        });
    }));

    if let Some(channel) = &state.channel {
        // Add user prompt
        channel
            .send(AppMessageEvent::NewChat {
                mode: NewChatMode::New,
                message: message,
            })
            .unwrap();

        // Add agent status update
        update_agent_status(&mut state, types::ChatAgentStatus::Thinking, None);
    }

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
            Win32NativeHandle::Monitor(hmonitor) => None,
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
