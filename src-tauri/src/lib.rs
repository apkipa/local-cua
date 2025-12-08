// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
pub mod agent;
pub mod capture;
pub mod config;

use std::sync::Mutex;

static COUNTER: Mutex<i32> = Mutex::new(0);

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
fn get_counter() -> i32 {
    *COUNTER.lock().unwrap()
}

#[tauri::command]
fn increment_counter() -> i32 {
    let mut counter = COUNTER.lock().unwrap();
    *counter += 1;
    *counter
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            get_counter,
            increment_counter
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
