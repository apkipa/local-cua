// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
pub mod agent;
pub mod capture;
pub mod config;
pub mod error;
pub mod types;

use crate::{
    config::AppPreferences,
    types::{AppMessageEvent, ChatState},
};
use async_openai::types::chat::ChatCompletionRequestMessage;
use std::sync::Mutex;
use tauri::{Manager, State, ipc::Channel};
use tauri_plugin_store::StoreExt;

#[derive(Default)]
pub struct AppStateInner {
    pub chat_state: ChatState,
    pub channel: Option<Channel<AppMessageEvent>>,
}

pub type AppState = Mutex<AppStateInner>;

pub fn get_app_config(app: &tauri::AppHandle) -> error::Result<AppPreferences> {
    let store = app.store("app-store.json")?;
    let value = store.get("app_preferences").unwrap_or_default();
    Ok(serde_json::from_value(value)?)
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
}

#[tauri::command]
fn add_message(message: ChatCompletionRequestMessage, state: State<AppState>) {
    let mut state = state.lock().unwrap();

    // dbg!(&message);

    state.chat_state.messages.push(message.clone());

    if let Some(channel) = &state.channel {
        channel.send(AppMessageEvent::NewChat { message }).unwrap();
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
fn capture_target(app: tauri::AppHandle, state: State<AppState>) {
    // Placeholder for capture target functionality
    println!("Capture target invoked");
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
            capture_target,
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
