pub mod win32;

use std::sync::Arc;

use anyhow_serde::Context;

use crate::platform::win32::{Win32MonitorHandle, Win32NativeHandle, Win32WindowHandle};

#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,  // 对应 cx
    pub height: u32, // 对应 cy
}

#[derive(Debug, Clone)]
pub struct Win32CapturePicker {
    picker: windows::Graphics::Capture::GraphicsCapturePicker,
}

impl Win32CapturePicker {
    pub fn from_window(handle: Win32WindowHandle) -> crate::error::Result<Self> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::IInitializeWithWindow;
        use windows_core::Interface;
        let hwnd = HWND(handle.hwnd.get() as _);
        let picker = windows::Graphics::Capture::GraphicsCapturePicker::new()?;
        unsafe {
            picker.cast::<IInitializeWithWindow>()?.Initialize(hwnd)?;
        }
        Ok(Self { picker })
    }

    pub async fn pick_source(&self) -> crate::error::Result<Option<Arc<dyn Win32CaptureSource>>> {
        let item = self.picker.PickSingleItemAsync()?.await;
        // dbg!(&item);
        let item = match item {
            Ok(it) => it,
            Err(e) if e == windows_core::Error::empty() => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let native_handle = unsafe { win32::try_extract_native_handle_from_item(&item) };
        let native_handle =
            native_handle.context("Failed to extract native handle from capture item")?;
        let source: Arc<dyn Win32CaptureSource> = match native_handle {
            Win32NativeHandle::Window(hwnd) => Arc::new(Win32WindowCaptureSource { item, hwnd }),
            Win32NativeHandle::Monitor(hmonitor) => {
                Arc::new(Win32MonitorCaptureSource { item, hmonitor })
            }
        };
        Ok(Some(source))
    }
}

pub trait Win32CaptureSource: Send + Sync {
    fn start_capture(&self) -> crate::error::Result<Win32CaptureSession>;
    fn display_name(&self) -> String;
    fn bounds(&self) -> Rect;
    fn native_handle(&self) -> Win32NativeHandle;
}

#[derive(Debug, Clone)]
pub struct Win32WindowCaptureSource {
    item: windows::Graphics::Capture::GraphicsCaptureItem,
    hwnd: Win32WindowHandle,
}

impl Win32CaptureSource for Win32WindowCaptureSource {
    fn start_capture(&self) -> crate::error::Result<Win32CaptureSession> {
        // Implementation details would go here
        unimplemented!()
    }

    fn display_name(&self) -> String {
        win32::try_get_window_display_name(self.hwnd.hwnd.get()).unwrap_or_default()
    }

    fn bounds(&self) -> Rect {
        win32::try_get_window_rect(self.hwnd.hwnd.get()).unwrap_or_default()
    }

    fn native_handle(&self) -> Win32NativeHandle {
        Win32NativeHandle::Window(self.hwnd)
    }
}

#[derive(Debug, Clone)]
pub struct Win32MonitorCaptureSource {
    item: windows::Graphics::Capture::GraphicsCaptureItem,
    hmonitor: Win32MonitorHandle,
}

impl Win32CaptureSource for Win32MonitorCaptureSource {
    fn start_capture(&self) -> crate::error::Result<Win32CaptureSession> {
        // Implementation details would go here
        unimplemented!()
    }

    fn display_name(&self) -> String {
        win32::try_get_monitor_display_name(self.hmonitor.hmonitor.get()).unwrap_or_default()
    }

    fn bounds(&self) -> Rect {
        win32::try_get_monitor_rect(self.hmonitor.hmonitor.get()).unwrap_or_default()
    }

    fn native_handle(&self) -> Win32NativeHandle {
        Win32NativeHandle::Monitor(self.hmonitor)
    }
}

#[derive(Debug, Clone)]
pub struct Win32CaptureSession {
    // Implementation details would go here
    sess: windows::Graphics::Capture::GraphicsCaptureSession,
}
