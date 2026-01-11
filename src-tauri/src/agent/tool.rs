use crate::error::*;
use anyhow_serde::Context;

use crate::platform::win32::Win32NativeHandle;

pub trait AgentTool {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters_schema(&self) -> serde_json::Value;
    fn execute(&self, parameters: &serde_json::Value) -> crate::error::Result<serde_json::Value>;
}

pub struct GetTimeTool;
impl AgentTool for GetTimeTool {
    fn name(&self) -> &str {
        "get_time"
    }

    fn description(&self) -> &str {
        "Returns the current system time."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({})
    }

    fn execute(&self, _parameters: &serde_json::Value) -> crate::error::Result<serde_json::Value> {
        let current_time = chrono::Local::now().to_rfc3339();
        Ok(serde_json::json!({ "current_time": current_time }))
    }
}

pub struct ClickTool(Win32NativeHandle);
impl ClickTool {
    pub fn new(handle: Win32NativeHandle) -> Self {
        Self(handle)
    }
}
impl AgentTool for ClickTool {
    fn name(&self) -> &str {
        "click"
    }

    fn description(&self) -> &str {
        "Simulates a mouse click at the specified (x, y) coordinates."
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

    fn execute(&self, parameters: &serde_json::Value) -> crate::error::Result<serde_json::Value> {
        let x = parameters
            .get("x")
            .and_then(|v| v.as_f64())
            .context("Missing or invalid 'x'")?;
        let y = parameters
            .get("y")
            .and_then(|v| v.as_f64())
            .context("Missing or invalid 'y'")?;
        let duration_ms = parameters
            .get("duration_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(100);

        let win32_handle = match &self.0 {
            Win32NativeHandle::Window(h) => h,
            _ => bail!("ClickTool requires a window handle"),
        };

        win32_handle.safe_click(x as i32, y as i32, duration_ms)?;

        Ok(serde_json::json!("success"))
    }
}
