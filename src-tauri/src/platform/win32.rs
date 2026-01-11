use crate::error::*;
use std::num::NonZeroIsize;

use windows::Win32::Foundation::{GetLastError, HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, MOUSE_EVENT_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IsChild, WindowFromPoint, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

fn normalize_to_absolute(coord: i32, origin: i32, size: i32) -> i32 {
    if size <= 1 {
        return 0;
    }

    let clamped = coord.clamp(origin, origin + size - 1);
    (((clamped - origin) as i64) * 65535 / ((size - 1) as i64)) as i32
}

fn get_virtual_screen_metrics() -> (i32, i32, i32, i32) {
    let x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    (x, y, w, h)
}

fn send_inputs(inputs: &[INPUT]) -> crate::error::Result<()> {
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        let err = unsafe { GetLastError() };
        bail!("SendInput failed (sent={}, expected={}, GetLastError={})", sent, inputs.len(), err.0);
    }
    Ok(())
}

fn make_mouse_input(dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn ensure_point_not_occluded(target_hwnd: HWND, x: i32, y: i32) -> crate::error::Result<()> {
    let hwnd_at_point = unsafe { WindowFromPoint(POINT { x, y }) };
    if hwnd_at_point.0.is_null() {
        bail!("No window at point");
    }

    if hwnd_at_point != target_hwnd && unsafe { !IsChild(target_hwnd, hwnd_at_point) }.as_bool() {
        bail!("Window is occluded by another window");
    }

    Ok(())
}

pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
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
    pub fn try_new(hwnd: isize) -> Option<Self> {
        NonZeroIsize::new(hwnd).map(|h| Self { hwnd: h })
    }

    pub fn new(hwnd: NonZeroIsize) -> Self {
        Self { hwnd }
    }

    pub fn is_valid(&self) -> bool {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        unsafe { IsWindow(Some(HWND(self.hwnd.get() as _))) }.as_bool()
    }

    pub fn is_foreground(&self) -> bool {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        unsafe { GetForegroundWindow() == HWND(self.hwnd.get() as _) }
    }

    pub fn get_window_rect(&self) -> crate::error::Result<Rect> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        unsafe {
            let hwnd = HWND(self.hwnd.get() as _);
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)?;
            Ok(Rect {
                x: rect.left,
                y: rect.top,
                width: rect.right.saturating_sub(rect.left) as u32,
                height: rect.bottom.saturating_sub(rect.top) as u32,
            })
        }
    }

    pub fn safe_click(&self, x: i32, y: i32, duration_ms: u64) -> crate::error::Result<()> {
        if !self.is_valid() {
            bail!("Window handle is not valid");
        }
        if !self.is_foreground() {
            bail!("Window is not in the foreground");
        }

        let window_rect = self.get_window_rect()?;
        let max_dx = window_rect.width.saturating_sub(1);
        let max_dy = window_rect.height.saturating_sub(1);

        let x = (x + window_rect.x).clamp(
            window_rect.x,
            window_rect.x.saturating_add_unsigned(max_dx),
        );
        let y = (y + window_rect.y).clamp(
            window_rect.y,
            window_rect.y.saturating_add_unsigned(max_dy),
        );

        // Check whether window is occluded by other windows
        {
            let hwnd = HWND(self.hwnd.get() as _);
            ensure_point_not_occluded(hwnd, x, y)?;
        }

        // Actually perform the click
        {
            use std::time::Duration;
            let (vx, vy, vw, vh) = get_virtual_screen_metrics();
            let abs_x = normalize_to_absolute(x, vx, vw);
            let abs_y = normalize_to_absolute(y, vy, vh);

            let move_input = make_mouse_input(
                abs_x,
                abs_y,
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            );
            let down_input = make_mouse_input(0, 0, MOUSEEVENTF_LEFTDOWN);
            let up_input = make_mouse_input(0, 0, MOUSEEVENTF_LEFTUP);

            send_inputs(&[move_input])?;
            send_inputs(&[down_input])?;
            if duration_ms > 0 {
                std::thread::sleep(Duration::from_millis(duration_ms));
            }
            send_inputs(&[up_input])?;
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Win32MonitorHandle {
    pub hmonitor: NonZeroIsize,
}
