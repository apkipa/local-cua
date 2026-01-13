use crate::error::*;
use std::num::NonZeroIsize;

use windows::Win32::Foundation::{GetLastError, HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IsChild, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, WindowFromPoint,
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
        bail!(
            "SendInput failed (sent={}, expected={}, GetLastError={})",
            sent,
            inputs.len(),
            err.0
        );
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

fn make_keybd_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn make_unicode_keybd_input(ch: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    // When using KEYEVENTF_UNICODE, wVk must be 0 and wScan contains the Unicode character.
    make_keybd_input(0, ch, flags | KEYEVENTF_UNICODE)
}

fn make_mouse_input_with_data(
    dx: i32,
    dy: i32,
    mouse_data: u32,
    flags: MOUSE_EVENT_FLAGS,
) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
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

pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub struct PointF32 {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum Win32NativeHandle {
    Window(Win32WindowHandle),
    Monitor(Win32MonitorHandle),
}

impl Win32NativeHandle {
    pub fn as_window_handle(&self) -> Option<Win32WindowHandle> {
        match self {
            Win32NativeHandle::Window(h) => Some(*h),
            _ => None,
        }
    }

    pub fn as_monitor_handle(&self) -> Option<Win32MonitorHandle> {
        match self {
            Win32NativeHandle::Monitor(h) => Some(*h),
            _ => None,
        }
    }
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

        let x =
            (x + window_rect.x).clamp(window_rect.x, window_rect.x.saturating_add_unsigned(max_dx));
        let y =
            (y + window_rect.y).clamp(window_rect.y, window_rect.y.saturating_add_unsigned(max_dy));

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

    pub fn safe_right_click(&self, x: i32, y: i32, duration_ms: u64) -> crate::error::Result<()> {
        if !self.is_valid() {
            bail!("Window handle is not valid");
        }
        if !self.is_foreground() {
            bail!("Window is not in the foreground");
        }

        let window_rect = self.get_window_rect()?;
        let max_dx = window_rect.width.saturating_sub(1);
        let max_dy = window_rect.height.saturating_sub(1);

        let x =
            (x + window_rect.x).clamp(window_rect.x, window_rect.x.saturating_add_unsigned(max_dx));
        let y =
            (y + window_rect.y).clamp(window_rect.y, window_rect.y.saturating_add_unsigned(max_dy));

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
            let down_input = make_mouse_input(0, 0, MOUSEEVENTF_RIGHTDOWN);
            let up_input = make_mouse_input(0, 0, MOUSEEVENTF_RIGHTUP);

            send_inputs(&[move_input])?;
            send_inputs(&[down_input])?;
            if duration_ms > 0 {
                std::thread::sleep(Duration::from_millis(duration_ms));
            }
            send_inputs(&[up_input])?;
        }

        Ok(())
    }

    pub fn safe_hotkey(&self, modifiers: &[u16], key: u16) -> crate::error::Result<()> {
        if !self.is_valid() {
            bail!("Window handle is not valid");
        }
        if !self.is_foreground() {
            bail!("Window is not in the foreground");
        }

        let mut inputs: Vec<INPUT> = Vec::new();

        // Modifiers down
        for &m in modifiers {
            inputs.push(make_keybd_input(m, 0, KEYBD_EVENT_FLAGS(0)));
        }

        // Main key down + up
        inputs.push(make_keybd_input(key, 0, KEYBD_EVENT_FLAGS(0)));
        inputs.push(make_keybd_input(key, 0, KEYEVENTF_KEYUP));

        // Modifiers up (reverse order)
        for &m in modifiers.iter().rev() {
            inputs.push(make_keybd_input(m, 0, KEYEVENTF_KEYUP));
        }

        send_inputs(&inputs)?;
        Ok(())
    }

    pub fn safe_type(&self, text: &str) -> crate::error::Result<()> {
        if !self.is_valid() {
            bail!("Window handle is not valid");
        }
        if !self.is_foreground() {
            bail!("Window is not in the foreground");
        }

        let mut inputs: Vec<INPUT> = Vec::new();
        for ch in text.chars() {
            match ch {
                '\r' => {}
                '\n' => {
                    // Enter
                    inputs.push(make_keybd_input(0x0D, 0, KEYBD_EVENT_FLAGS(0)));
                    inputs.push(make_keybd_input(0x0D, 0, KEYEVENTF_KEYUP));
                }
                '\t' => {
                    // Tab
                    inputs.push(make_keybd_input(0x09, 0, KEYBD_EVENT_FLAGS(0)));
                    inputs.push(make_keybd_input(0x09, 0, KEYEVENTF_KEYUP));
                }
                _ => {
                    let u = ch as u32;
                    if u > 0xFFFF {
                        bail!("Unsupported character outside BMP");
                    }
                    let u = u as u16;
                    inputs.push(make_unicode_keybd_input(u, KEYBD_EVENT_FLAGS(0)));
                    inputs.push(make_unicode_keybd_input(u, KEYEVENTF_KEYUP));
                }
            }
        }

        if !inputs.is_empty() {
            send_inputs(&inputs)?;
        }

        Ok(())
    }

    pub fn safe_drag(
        &self,
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
        duration_ms: u64,
        steps: u32,
    ) -> crate::error::Result<()> {
        if !self.is_valid() {
            bail!("Window handle is not valid");
        }
        if !self.is_foreground() {
            bail!("Window is not in the foreground");
        }

        let window_rect = self.get_window_rect()?;
        let max_dx = window_rect.width.saturating_sub(1);
        let max_dy = window_rect.height.saturating_sub(1);

        let from_x = (from_x + window_rect.x)
            .clamp(window_rect.x, window_rect.x.saturating_add_unsigned(max_dx));
        let from_y = (from_y + window_rect.y)
            .clamp(window_rect.y, window_rect.y.saturating_add_unsigned(max_dy));
        let to_x = (to_x + window_rect.x)
            .clamp(window_rect.x, window_rect.x.saturating_add_unsigned(max_dx));
        let to_y = (to_y + window_rect.y)
            .clamp(window_rect.y, window_rect.y.saturating_add_unsigned(max_dy));

        {
            let hwnd = HWND(self.hwnd.get() as _);
            ensure_point_not_occluded(hwnd, from_x, from_y)?;
            ensure_point_not_occluded(hwnd, to_x, to_y)?;
        }

        use std::time::Duration;
        let (vx, vy, vw, vh) = get_virtual_screen_metrics();
        let abs_from_x = normalize_to_absolute(from_x, vx, vw);
        let abs_from_y = normalize_to_absolute(from_y, vy, vh);
        let abs_to_x = normalize_to_absolute(to_x, vx, vw);
        let abs_to_y = normalize_to_absolute(to_y, vy, vh);

        let move_to_start = make_mouse_input(
            abs_from_x,
            abs_from_y,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        );
        let down_input = make_mouse_input(0, 0, MOUSEEVENTF_LEFTDOWN);
        send_inputs(&[move_to_start])?;
        send_inputs(&[down_input])?;

        let steps = steps.clamp(1, 240) as i32;
        if steps == 1 {
            let move_to_end = make_mouse_input(
                abs_to_x,
                abs_to_y,
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            );
            send_inputs(&[move_to_end])?;
        } else {
            let total_ms = duration_ms.max(1);
            let per_step_ms = (total_ms / steps as u64).max(1);

            for i in 1..=steps {
                let t = i as f64 / steps as f64;
                let x = (abs_from_x as f64 + (abs_to_x - abs_from_x) as f64 * t).round() as i32;
                let y = (abs_from_y as f64 + (abs_to_y - abs_from_y) as f64 * t).round() as i32;
                let move_step = make_mouse_input(
                    x,
                    y,
                    MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                );
                send_inputs(&[move_step])?;
                std::thread::sleep(Duration::from_millis(per_step_ms));
            }
        }

        let up_input = make_mouse_input(0, 0, MOUSEEVENTF_LEFTUP);
        send_inputs(&[up_input])?;
        Ok(())
    }

    pub fn safe_scroll(&self, x: i32, y: i32, delta_notches: i32) -> crate::error::Result<()> {
        if !self.is_valid() {
            bail!("Window handle is not valid");
        }
        if !self.is_foreground() {
            bail!("Window is not in the foreground");
        }

        let window_rect = self.get_window_rect()?;
        let max_dx = window_rect.width.saturating_sub(1);
        let max_dy = window_rect.height.saturating_sub(1);

        let x =
            (x + window_rect.x).clamp(window_rect.x, window_rect.x.saturating_add_unsigned(max_dx));
        let y =
            (y + window_rect.y).clamp(window_rect.y, window_rect.y.saturating_add_unsigned(max_dy));

        {
            let hwnd = HWND(self.hwnd.get() as _);
            ensure_point_not_occluded(hwnd, x, y)?;
        }

        let (vx, vy, vw, vh) = get_virtual_screen_metrics();
        let abs_x = normalize_to_absolute(x, vx, vw);
        let abs_y = normalize_to_absolute(y, vy, vh);

        let move_input = make_mouse_input(
            abs_x,
            abs_y,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        );
        send_inputs(&[move_input])?;

        const WHEEL_DELTA: i32 = 120;
        let wheel_delta = delta_notches.saturating_mul(WHEEL_DELTA);
        let wheel_input = make_mouse_input_with_data(0, 0, wheel_delta as u32, MOUSEEVENTF_WHEEL);
        send_inputs(&[wheel_input])?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Win32MonitorHandle {
    pub hmonitor: NonZeroIsize,
}
