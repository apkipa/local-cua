use super::*;

use std::num::NonZeroIsize;
use windows::Graphics::Capture::GraphicsCaptureItem;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO, MONITORINFOEXW};
use windows_core::Interface;

use crate::capture::Win32NativeHandle;
use microseh;

fn is_valid_window_handle(handle: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    unsafe { IsWindow(Some(HWND(handle as _))) }.as_bool()
}

fn is_valid_monitor_handle(handle: isize) -> bool {
    unsafe {
        let hmonitor = HMONITOR(handle as _);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(hmonitor, &mut info).as_bool()
    }
}

pub fn try_get_window_display_name(handle: isize) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};
    unsafe {
        let hwnd = HWND(handle as _);
        let length = GetWindowTextLengthW(hwnd);
        if length == 0 {
            return None;
        }
        let mut buffer = vec![0u16; (length + 1) as usize];
        let read_length = GetWindowTextW(hwnd, &mut buffer);
        if read_length == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..read_length as usize]))
    }
}

pub fn try_get_monitor_display_name(handle: isize) -> Option<String> {
    unsafe {
        let hmonitor = HMONITOR(handle as _);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmonitor, &raw mut info.monitorInfo).as_bool() {
            return None;
        }
        let name_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        Some(String::from_utf16_lossy(&info.szDevice[..name_len]))
    }
}

pub fn try_get_window_rect(handle: isize) -> Option<Rect> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let hwnd = HWND(handle as _);
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        Some(Rect {
            x: rect.left,
            y: rect.top,
            width: rect.right.saturating_sub(rect.left) as u32,
            height: rect.bottom.saturating_sub(rect.top) as u32,
        })
    }
}

pub fn try_get_monitor_rect(handle: isize) -> Option<Rect> {
    use windows::Win32::Graphics::Gdi::GetMonitorInfoW;
    unsafe {
        let hmonitor = HMONITOR(handle as _);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !GetMonitorInfoW(hmonitor, &mut info).as_bool() {
            return None;
        }
        let rect = info.rcMonitor;
        Some(Rect {
            x: rect.left,
            y: rect.top,
            width: rect.right.saturating_sub(rect.left) as u32,
            height: rect.bottom.saturating_sub(rect.top) as u32,
        })
    }
}

unsafe fn evil_read_isize(ptr: *const (), offset: isize) -> Option<isize> {
    unsafe {
        match microseh::try_seh(|| ptr.cast::<isize>().offset(offset).read()) {
            Ok(value) => Some(value),
            Err(_) => None,
        }
    }
}

/// Tries to extract the underlying native Win32 handle from a GraphicsCaptureItem.
///
/// # Safety
///
/// Uses evil unsafe code to read private fields, and thus NEVER safe. Guarantees to crash in
/// previous or future Windows versions (currently targeting Windows 11 24H2), and even when it
/// did not crash, it may return completely wrong handles.
/// YOU HAVE BEEN WARNED.
pub(super) unsafe fn try_extract_native_handle_from_item(
    source: &GraphicsCaptureItem,
) -> Option<Win32NativeHandle> {
    /*
    Offset (Hex),Content,Description
    +0x00,VTable (Auxiliary),可能是 IInitializeWithWindow 或 GraphicsCapturePicker 相关的辅助虚表
    +0x08,VTable (Main),这是 IGraphicsCaptureItem 指针指向的位置
    +0x10,ServerGraphicsCaptureItem,父类对象成员变量开始区域
    ...,...,...
    +0x88,AgileReference,指向 ICapturableItem 的敏捷引用 (见构造函数 this+120)
    +0x90,Zeroed Member,构造函数中被置零的成员
    +0x98,Handle,这里存储了 HWND 或 HMONITOR (a1[19])
     */
    let raw_handle = unsafe { evil_read_isize(source.as_raw() as _, 18)? };

    // let is_window = is_valid_window_handle(raw_handle);
    // let is_monitor = is_valid_monitor_handle(raw_handle);

    let display_name = source.DisplayName().ok()?;

    let is_window =
        || try_get_window_display_name(raw_handle).map_or(false, |name| name == display_name);
    let is_monitor = || {
        try_get_monitor_display_name(raw_handle).map_or(false, |name| {
            // dbg!((&name, &display_name));
            name == display_name
        })
    };

    Some(if is_window() {
        Win32NativeHandle::Window(Win32WindowHandle {
            hwnd: NonZeroIsize::new(raw_handle)?,
        })
    } else if is_monitor() {
        Win32NativeHandle::Monitor(Win32MonitorHandle {
            hmonitor: NonZeroIsize::new(raw_handle)?,
        })
    } else {
        return None;
    })
}

pub fn create_default_d3d11_device()
-> windows_core::Result<windows::Win32::Graphics::Direct3D11::ID3D11Device> {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
    };
    use windows::Win32::System::Com::CLSCTX_ALL;
    let mut device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    Ok(device.unwrap())
}

/// 将 Win32 ID3D11Device 转换为 WinRT IDirect3DDevice
pub fn create_winrt_device_from_d3d11(
    d3d11_device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
) -> windows_core::Result<windows::Graphics::DirectX::Direct3D11::IDirect3DDevice> {
    use windows::{
        Graphics::DirectX::Direct3D11::IDirect3DDevice, Win32::Graphics::Dxgi::IDXGIDevice,
        Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
    };

    // 1. 获取 IDXGIDevice 接口
    // Win32 D3D11 设备实现了 IDXGIDevice，我们需要先转型
    let dxgi_device: IDXGIDevice = d3d11_device.cast()?;
    // 2. 调用互操作函数
    // 该函数接受 IDXGIDevice 并返回 IInspectable
    let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)? };
    // 3. 将 IInspectable 转换为目标 WinRT 接口
    let winrt_device: IDirect3DDevice = inspectable.cast()?;
    Ok(winrt_device)
}
