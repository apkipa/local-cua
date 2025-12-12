pub mod win32;

use std::{num::NonZeroIsize, sync::Arc};

use anyhow_serde::Context;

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

    pub async fn pick_source(&self) -> crate::error::Result<Arc<dyn Win32CaptureSource>> {
        let item = self.picker.PickSingleItemAsync()?.await?;
        let native_handle = unsafe { win32::try_extract_native_handle_from_item(&item) };
        let native_handle =
            native_handle.context("Failed to extract native handle from capture item")?;
        Ok(match native_handle {
            Win32NativeHandle::Window(hwnd) => Arc::new(Win32WindowCaptureSource { item, hwnd }),
            Win32NativeHandle::Monitor(hmonitor) => {
                Arc::new(Win32MonitorCaptureSource { item, hmonitor })
            }
        })
    }
}

pub trait Win32CaptureSource {
    fn start_capture(&self) -> crate::error::Result<Win32CaptureSession>;
    fn bounds(&self) -> Rect;
    fn native_handle(&self) -> Win32NativeHandle;
}

#[derive(Debug)]
pub enum Win32NativeHandle {
    Window(Win32WindowHandle),
    Monitor(Win32MonitorHandle),
}

#[derive(Debug, Clone, Copy)]
pub struct Win32WindowHandle {
    pub hwnd: NonZeroIsize,
}

impl Win32WindowHandle {
    pub fn is_valid(&self) -> bool {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        unsafe { IsWindow(Some(HWND(self.hwnd.get() as _))) }.as_bool()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Win32MonitorHandle {
    pub hmonitor: NonZeroIsize,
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

    fn bounds(&self) -> Rect {
        // Implementation details would go here
        unimplemented!()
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

    fn bounds(&self) -> Rect {
        // Implementation details would go here
        unimplemented!()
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
