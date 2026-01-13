use crate::error::*;
use anyhow_serde::Context;

use async_trait::async_trait;

use crate::platform::win32::Win32NativeHandle;

// pub enum Error {
//     InvalidArgument(String),
//     ExecutionFailed(String),
// }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentToolCategory {
    System,
    Input,
}

fn unescape_tool_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut it = input.chars();
    while let Some(ch) = it.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }

        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[async_trait]
pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters_schema(&self) -> serde_json::Value;
    fn category(&self) -> AgentToolCategory;
    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value>;
}

pub struct GetTimeTool;
#[async_trait]
impl AgentTool for GetTimeTool {
    fn name(&self) -> &str {
        "get_time"
    }

    fn description(&self) -> &str {
        r#"Returns the current system time in RFC 3339 format.

Example (get current time):
{}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({})
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::System
    }

    async fn execute(
        &self,
        _parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let current_time = chrono::Local::now().to_rfc3339();
        Ok(serde_json::json!({ "current_time": current_time }))
    }
}

pub struct DelayTool;
#[async_trait]
impl AgentTool for DelayTool {
    fn name(&self) -> &str {
        "delay"
    }

    fn description(&self) -> &str {
        r#"Waits for the specified duration in milliseconds.

Example (sleep for 500 ms):
{"ms": 500}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "ms": { "type": "number", "description": "Delay in milliseconds" }
            },
            "required": ["ms"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::System
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let ms_value = parameters
            .get("ms")
            .context("Missing required argument 'ms'")?;
        let ms = ms_value
            .as_u64()
            .or_else(|| ms_value.as_f64().map(|f| f.max(0.0) as u64))
            .context("Illegal argument 'ms'")?;

        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        Ok(serde_json::json!("success"))
    }
}

pub struct ClickTool(Win32NativeHandle);
impl ClickTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

pub struct LeftDoubleTool(Win32NativeHandle);
impl LeftDoubleTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

pub struct RightSingleTool(Win32NativeHandle);
impl RightSingleTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

pub struct DragTool(Win32NativeHandle);
impl DragTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

pub struct ScrollTool(Win32NativeHandle);
impl ScrollTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

pub struct HotkeyTool(Win32NativeHandle);
impl HotkeyTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

pub struct TypeTool(Win32NativeHandle);
impl TypeTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}

#[async_trait]
impl AgentTool for ClickTool {
    fn name(&self) -> &str {
        "click"
    }

    fn description(&self) -> &str {
        r#"Simulates a mouse click inside the target window.

x/y: relative coordinates in range [0, 1000] (0 = left/top, 1000 = right/bottom).
duration_ms: click press duration in milliseconds (optional).

Example (click center for 100 ms):
{"x": 500, "y": 500, "duration_ms": 100}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "x": { "type": "number", "description": "The x coordinate" },
                "y": { "type": "number", "description": "The y coordinate" },
                "duration_ms": { "type": "number", "description": "Duration of the click in milliseconds", "default": 100 }
            },
            "required": ["x", "y"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let x_value = parameters
            .get("x")
            .context("Missing required argument 'x'")?;
        let x = x_value.as_f64().context("Illegal argument 'x'")?;
        let y_value = parameters
            .get("y")
            .context("Missing required argument 'y'")?;
        let y = y_value.as_f64().context("Illegal argument 'y'")?;
        let duration_ms = parameters
            .get("duration_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(100);

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("ClickTool requires a window handle"),
        };

        let rect = win32_handle.get_window_rect()?;
        // Assuming (x, y) are within [0, 1000] range for percentage-based coordinates
        let x = rect.width as f64 * (x / 1000.0);
        let y = rect.height as f64 * (y / 1000.0);
        win32_handle.safe_click(x as i32, y as i32, duration_ms)?;

        Ok(serde_json::json!("success"))
    }
}

#[async_trait]
impl AgentTool for LeftDoubleTool {
    fn name(&self) -> &str {
        "left_double"
    }

    fn description(&self) -> &str {
        r#"Simulates a left mouse double click inside the target window.

x/y: relative coordinates in range [0, 1000] (0 = left/top, 1000 = right/bottom).
duration_ms: press duration of each click in milliseconds (optional).
interval_ms: delay between the two clicks in milliseconds (optional).

Example (double click center):
{"x": 500, "y": 500, "duration_ms": 100, "interval_ms": 50}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "x": { "type": "number", "description": "The x coordinate" },
                "y": { "type": "number", "description": "The y coordinate" },
                "duration_ms": { "type": "number", "description": "Duration of each click in milliseconds", "default": 100 },
                "interval_ms": { "type": "number", "description": "Delay between two clicks in milliseconds", "default": 50 }
            },
            "required": ["x", "y"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let x_value = parameters
            .get("x")
            .context("Missing required argument 'x'")?;
        let x = x_value.as_f64().context("Illegal argument 'x'")?;
        let y_value = parameters
            .get("y")
            .context("Missing required argument 'y'")?;
        let y = y_value.as_f64().context("Illegal argument 'y'")?;
        let duration_ms = parameters
            .get("duration_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(100);
        let interval_ms = parameters
            .get("interval_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(50);

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("LeftDoubleTool requires a window handle"),
        };

        let rect = win32_handle.get_window_rect()?;
        // Assuming (x, y) are within [0, 1000] range for percentage-based coordinates
        let x = rect.width as f64 * (x / 1000.0);
        let y = rect.height as f64 * (y / 1000.0);

        win32_handle.safe_click(x as i32, y as i32, duration_ms)?;
        tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;
        win32_handle.safe_click(x as i32, y as i32, duration_ms)?;

        Ok(serde_json::json!("success"))
    }
}

#[async_trait]
impl AgentTool for RightSingleTool {
    fn name(&self) -> &str {
        "right_single"
    }

    fn description(&self) -> &str {
        r#"Simulates a right mouse click inside the target window.

x/y: relative coordinates in range [0, 1000] (0 = left/top, 1000 = right/bottom).
duration_ms: click press duration in milliseconds (optional).

Example (right click center):
{"x": 500, "y": 500, "duration_ms": 100}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "x": { "type": "number", "description": "The x coordinate" },
                "y": { "type": "number", "description": "The y coordinate" },
                "duration_ms": { "type": "number", "description": "Duration of the click in milliseconds", "default": 100 }
            },
            "required": ["x", "y"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let x_value = parameters
            .get("x")
            .context("Missing required argument 'x'")?;
        let x = x_value.as_f64().context("Illegal argument 'x'")?;
        let y_value = parameters
            .get("y")
            .context("Missing required argument 'y'")?;
        let y = y_value.as_f64().context("Illegal argument 'y'")?;
        let duration_ms = parameters
            .get("duration_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(100);

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("RightSingleTool requires a window handle"),
        };

        let rect = win32_handle.get_window_rect()?;
        // Assuming (x, y) are within [0, 1000] range for percentage-based coordinates
        let x = rect.width as f64 * (x / 1000.0);
        let y = rect.height as f64 * (y / 1000.0);

        win32_handle.safe_right_click(x as i32, y as i32, duration_ms)?;

        Ok(serde_json::json!("success"))
    }
}

#[async_trait]
impl AgentTool for DragTool {
    fn name(&self) -> &str {
        "drag"
    }

    fn description(&self) -> &str {
        r#"Drags the mouse from (from_x, from_y) to (to_x, to_y) inside the target window.

from_x/from_y/to_x/to_y: relative coordinates in range [0, 1000] (0 = left/top, 1000 = right/bottom).
duration_ms: total drag duration in milliseconds (optional).
steps: number of intermediate move steps (optional).

Example (drag left to right):
{"from_x": 200, "from_y": 500, "to_x": 800, "to_y": 500, "duration_ms": 300, "steps": 30}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "from_x": { "type": "number", "description": "Start x coordinate" },
                "from_y": { "type": "number", "description": "Start y coordinate" },
                "to_x": { "type": "number", "description": "End x coordinate" },
                "to_y": { "type": "number", "description": "End y coordinate" },
                "duration_ms": { "type": "number", "description": "Total drag duration in milliseconds", "default": 300 },
                "steps": { "type": "number", "description": "Number of intermediate move steps", "default": 30 }
            },
            "required": ["from_x", "from_y", "to_x", "to_y"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let from_x_value = parameters
            .get("from_x")
            .context("Missing required argument 'from_x'")?;
        let from_x = from_x_value.as_f64().context("Illegal argument 'from_x'")?;
        let from_y_value = parameters
            .get("from_y")
            .context("Missing required argument 'from_y'")?;
        let from_y = from_y_value.as_f64().context("Illegal argument 'from_y'")?;
        let to_x_value = parameters
            .get("to_x")
            .context("Missing required argument 'to_x'")?;
        let to_x = to_x_value.as_f64().context("Illegal argument 'to_x'")?;
        let to_y_value = parameters
            .get("to_y")
            .context("Missing required argument 'to_y'")?;
        let to_y = to_y_value.as_f64().context("Illegal argument 'to_y'")?;
        let duration_ms = parameters
            .get("duration_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(300);
        let steps = parameters
            .get("steps")
            .and_then(|v| v.as_u64())
            .unwrap_or(30)
            .clamp(1, 240) as u32;

        let win32_handle = match self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("DragTool requires a window handle"),
        };

        let rect = win32_handle.get_window_rect()?;
        // Assuming coordinates are within [0, 1000] range for percentage-based coordinates
        let from_x = rect.width as f64 * (from_x / 1000.0);
        let from_y = rect.height as f64 * (from_y / 1000.0);
        let to_x = rect.width as f64 * (to_x / 1000.0);
        let to_y = rect.height as f64 * (to_y / 1000.0);

        tokio::task::spawn_blocking(move || {
            win32_handle.safe_drag(
                from_x as i32,
                from_y as i32,
                to_x as i32,
                to_y as i32,
                duration_ms,
                steps,
            )
        })
        .await
        .context("Drag task panicked")??;

        Ok(serde_json::json!("success"))
    }
}

#[async_trait]
impl AgentTool for ScrollTool {
    fn name(&self) -> &str {
        "scroll"
    }

    fn description(&self) -> &str {
        r#"Scrolls the mouse wheel at the specified position inside the target window.

x/y: relative coordinates in range [0, 1000] (0 = left/top, 1000 = right/bottom).
delta: scroll amount in wheel notches (positive=up, negative=down), one notch is 120 units.
interval_ms: delay between notches in milliseconds (optional).
Not applicable to applications that only respond to touch gestures.

Example (scroll down 3 notches):
{"x": 500, "y": 500, "delta": -3, "interval_ms": 0}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "x": { "type": "number", "description": "The x coordinate" },
                "y": { "type": "number", "description": "The y coordinate" },
                "delta": { "type": "number", "description": "Scroll amount in wheel notches (positive=up, negative=down), one notch is 120 units" },
                "interval_ms": { "type": "number", "description": "Delay between notches in milliseconds", "default": 0 }
            },
            "required": ["x", "y", "delta"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let x_value = parameters
            .get("x")
            .context("Missing required argument 'x'")?;
        let x = x_value.as_f64().context("Illegal argument 'x'")?;
        let y_value = parameters
            .get("y")
            .context("Missing required argument 'y'")?;
        let y = y_value.as_f64().context("Illegal argument 'y'")?;
        let delta_value = parameters
            .get("delta")
            .context("Missing required argument 'delta'")?;
        let delta = delta_value
            .as_i64()
            .or_else(|| delta_value.as_f64().map(|f| f.round() as i64))
            .context("Illegal argument 'delta'")?
            .clamp(-1000, 1000) as i32;
        let interval_ms = parameters
            .get("interval_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("ScrollTool requires a window handle"),
        };

        let rect = win32_handle.get_window_rect()?;
        // Assuming (x, y) are within [0, 1000] range for percentage-based coordinates
        let x = rect.width as f64 * (x / 1000.0);
        let y = rect.height as f64 * (y / 1000.0);

        if interval_ms == 0 || delta.abs() <= 1 {
            win32_handle.safe_scroll(x as i32, y as i32, delta)?;
        } else {
            let step = if delta > 0 { 1 } else { -1 };
            for _ in 0..delta.abs() {
                win32_handle.safe_scroll(x as i32, y as i32, step)?;
                tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;
            }
        }

        Ok(serde_json::json!("success"))
    }
}

#[async_trait]
impl AgentTool for HotkeyTool {
    fn name(&self) -> &str {
        "hotkey"
    }

    fn description(&self) -> &str {
        r#"Sends a keyboard shortcut (hotkey) to the target window.

key: split keys with spaces, use lowercase, and do not use more than 3 keys.

Example (copy):
{"key": "ctrl c"}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "key": { "type": "string", "description": "Hotkey string, e.g. 'ctrl c'" }
            },
            "required": ["key"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let key_value = parameters
            .get("key")
            .context("Missing required argument 'key'")?;
        let key = key_value.as_str().context("Illegal argument 'key'")?;

        let parts: Vec<&str> = key.split_whitespace().collect();
        if parts.is_empty() {
            bail!("Hotkey 'key' must not be empty");
        }
        if parts.len() > 3 {
            bail!("Hotkey must not use more than 3 keys");
        }

        let mut modifiers: Vec<u16> = Vec::new();

        let parse_vk = |s: &str| -> crate::error::Result<u16> {
            let s = s.trim().to_ascii_lowercase();
            let vk = match s.as_str() {
                "ctrl" | "control" => 0x11,
                "alt" => 0x12,
                "shift" => 0x10,
                "win" | "meta" => 0x5B,
                "enter" | "return" => 0x0D,
                "tab" => 0x09,
                "esc" | "escape" => 0x1B,
                "backspace" => 0x08,
                "delete" | "del" => 0x2E,
                "left" => 0x25,
                "up" => 0x26,
                "right" => 0x27,
                "down" => 0x28,
                _ => {
                    if s.len() == 1 {
                        let ch = s.as_bytes()[0];
                        match ch {
                            b'a'..=b'z' => (ch.to_ascii_uppercase()) as u16,
                            b'0'..=b'9' => ch as u16,
                            _ => bail!("Unsupported hotkey key: {}", s),
                        }
                    } else {
                        bail!("Unsupported hotkey key: {}", s)
                    }
                }
            };
            Ok(vk)
        };

        let mut vks: Vec<u16> = Vec::new();
        for p in parts {
            vks.push(parse_vk(p)?);
        }

        if vks.is_empty() {
            bail!("Hotkey must include at least one key");
        }

        let main_vk = *vks.last().unwrap();
        modifiers.extend_from_slice(&vks[..vks.len().saturating_sub(1)]);
        if main_vk == 0x10 || main_vk == 0x11 || main_vk == 0x12 || main_vk == 0x5B {
            bail!("Hotkey main key must not be a modifier");
        }

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("HotkeyTool requires a window handle"),
        };

        win32_handle.safe_hotkey(&modifiers, main_vk)?;
        Ok(serde_json::json!("success"))
    }
}

#[async_trait]
impl AgentTool for TypeTool {
    fn name(&self) -> &str {
        "type"
    }

    fn description(&self) -> &str {
        r#"Types the given content into the target window.

Use \\n to send Enter.

Example (type and submit):
{"content": "hello\\n"}"#
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "content": { "type": "string", "description": "Text to type" }
            },
            "required": ["content"]
        })
    }

    fn category(&self) -> AgentToolCategory {
        AgentToolCategory::Input
    }

    async fn execute(
        &self,
        parameters: &serde_json::Value,
    ) -> crate::error::Result<serde_json::Value> {
        let content_value = parameters
            .get("content")
            .context("Missing required argument 'content'")?;
        let content = content_value
            .as_str()
            .context("Illegal argument 'content'")?;

        // LLM tool arguments often contain escaped sequences like "\\n".
        // Decode them so "...\\n" becomes an actual newline which we map to Enter.
        let content = unescape_tool_string(content);

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("TypeTool requires a window handle"),
        };

        win32_handle.safe_type(&content)?;
        Ok(serde_json::json!("success"))
    }
}
