// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
pub mod agent;
pub mod capture;
pub mod config;
pub mod error;
pub mod platform;
pub mod types;
pub mod util;
pub mod watch;

use crate::{
    config::AppPreferences,
    platform::win32::{Win32NativeHandle, Win32WindowHandle},
    types::{AppMessageEvent, ChatState, NewChatMode},
    watch::win32::Win32WindowWatcherBuilder,
};
use async_openai::types::chat::ChatCompletionRequestMessage;
use std::sync::{Arc, Mutex};
use tauri::{Manager, State, ipc::Channel};
use tauri_plugin_store::StoreExt;

#[derive(Default)]
pub struct AppStateInner {
    pub chat_state: ChatState,
    pub channel: Option<Channel<AppMessageEvent>>,
    pub capture_target: Option<Arc<dyn capture::Win32CaptureSource>>,
    pub watcher: Option<watch::win32::Win32WindowWatcher>,
}

pub type AppState = Mutex<AppStateInner>;

pub fn get_app_config(app: &tauri::AppHandle) -> error::Result<AppPreferences> {
    let store = app.store("app-store.json")?;
    let value = store.get("app_preferences").unwrap_or_default();
    Ok(serde_json::from_value(value)?)
}

fn trigger_capture_target_update_event(state: &AppStateInner) {
    if let Some(channel) = &state.channel {
        let title = state
            .capture_target
            .as_ref()
            .map(|target| target.display_name())
            .unwrap_or_default();
        let msg_event = AppMessageEvent::CaptureTargetStatusChanged {
            is_active: state.capture_target.is_some(),
            title,
        };
        dbg!(&msg_event);
        channel.send(msg_event).unwrap();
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

    if state.capture_target.is_some() {
        trigger_capture_target_update_event(&state);
    }
}

#[tauri::command]
fn add_message(message: ChatCompletionRequestMessage, state: State<AppState>) {
    let mut state = state.lock().unwrap();

    // dbg!(&message);

    state.chat_state.messages.push(message.clone());

    if let Some(channel) = &state.channel {
        channel
            .send(AppMessageEvent::NewChat {
                mode: NewChatMode::New,
                message,
            })
            .unwrap();
    }
}

#[tauri::command]
fn clear_chat(state: State<AppState>) {
    let mut state = state.lock().unwrap();

    state.chat_state.messages.clear();

    if let Some(channel) = &state.channel {
        channel.send(AppMessageEvent::ClearChat).unwrap();
    }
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
        state.capture_target = None;
        state.watcher = None;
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
                            .capture_target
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
                                state.capture_target = None;
                                state.watcher = None;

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
            state.watcher = watcher;
            state.capture_target = Some(target.clone());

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
            select_capture_target,
            get_config,
            save_config,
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
