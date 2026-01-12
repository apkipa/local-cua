pub mod win32;

use std::ops::Deref;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow_serde::Context;
use bytes::Bytes;
use image::ColorType;
use image::codecs::jpeg::JpegEncoder;
use windows::Graphics::Capture::Direct3D11CaptureFrame;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows_core::Interface;

use crate::error::*;
use crate::platform::win32::{Win32MonitorHandle, Win32NativeHandle, Win32WindowHandle};

#[derive(Debug, Clone)]
pub struct Win32CapturedFrame {
    pub width: u32,
    pub height: u32,
    /// BGRA8（B8G8R8A8 UNORM）按行紧密排列，stride = width * 4。
    pub bgra: Bytes,
}

impl Win32CapturedFrame {
    /// 将 BGRA8 帧编码为 JPEG（jpg）。
    ///
    /// - `quality`: 1..=100（越大越清晰，体积越大）
    pub fn to_jpeg(&self, quality: u8) -> crate::error::Result<Vec<u8>> {
        let width = self.width as usize;
        let height = self.height as usize;
        let expected_len = width
            .checked_mul(height)
            .and_then(|v| v.checked_mul(4))
            .context("Invalid frame size (overflow)")?;

        if self.bgra.len() != expected_len {
            crate::error::bail!(
                "Invalid BGRA buffer length: got {}, expected {}",
                self.bgra.len(),
                expected_len
            );
        }

        // JPEG 不支持 alpha，这里直接丢弃 A，并做 BGRA -> RGB swizzle。
        let mut rgb = vec![0u8; width * height * 3];
        let src = self.bgra.as_ref();
        for (i, px) in src.chunks_exact(4).enumerate() {
            // BGRA -> RGB
            rgb[i * 3] = px[2];
            rgb[i * 3 + 1] = px[1];
            rgb[i * 3 + 2] = px[0];
        }

        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
        encoder
            .encode(&rgb, self.width, self.height, ColorType::Rgb8.into())
            .context("Failed to encode JPEG")?;

        Ok(out)
    }
}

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
struct D3d11StagingCache {
    width: u32,
    height: u32,
    format: i32,
    sample_count: u32,
    sample_quality: u32,
    staging_resource: ID3D11Resource,
}

fn start_capture_from_item(
    item: &GraphicsCaptureItem,
) -> crate::error::Result<Win32CaptureSession> {
    let d3d11_device = win32::create_default_d3d11_device()?;
    let d3d11_ctx = unsafe { d3d11_device.GetImmediateContext()? };
    let winrt_device = win32::create_winrt_device_from_d3d11(&d3d11_device)?;
    let size = item.Size()?;
    let pixel_format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let buffer_count = 2;

    let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &winrt_device,
        pixel_format,
        buffer_count,
        size,
    )?;
    let sess = frame_pool.CreateCaptureSession(item)?;
    sess.StartCapture()?;

    Ok(Win32CaptureSession {
        sess,
        frame_pool,
        staging_cache: Mutex::new(None),
        latest_frame: Mutex::new(None),
        _d3d11_device: d3d11_device,
        _d3d11_ctx: d3d11_ctx,
    })
}

#[derive(Debug, Clone)]
pub struct Win32WindowCaptureSource {
    item: windows::Graphics::Capture::GraphicsCaptureItem,
    hwnd: Win32WindowHandle,
}

impl Win32CaptureSource for Win32WindowCaptureSource {
    fn start_capture(&self) -> crate::error::Result<Win32CaptureSession> {
        start_capture_from_item(&self.item)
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
        start_capture_from_item(&self.item)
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

#[derive(Debug)]
pub struct Win32CaptureSession {
    sess: windows::Graphics::Capture::GraphicsCaptureSession,
    frame_pool: Direct3D11CaptureFramePool,
    staging_cache: Mutex<Option<D3d11StagingCache>>,
    latest_frame: Mutex<Option<Direct3D11CaptureFrame>>,
    // 持有设备避免被提前 drop
    _d3d11_device: ID3D11Device,
    _d3d11_ctx: ID3D11DeviceContext,
}

impl Win32CaptureSession {
    fn surface_to_bgra_cached(
        &self,
        surface: &IDirect3DSurface,
        size: SizeInt32,
    ) -> crate::error::Result<Win32CapturedFrame> {
        let access: IDirect3DDxgiInterfaceAccess = surface.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };

        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            texture.GetDesc(&mut desc);
        }

        let mut cache_guard = self
            .staging_cache
            .lock()
            .expect("staging_cache mutex poisoned");

        let needs_recreate = match &*cache_guard {
            Some(cache) => {
                cache.width != desc.Width
                    || cache.height != desc.Height
                    || cache.format != desc.Format.0
                    || cache.sample_count != desc.SampleDesc.Count
                    || cache.sample_quality != desc.SampleDesc.Quality
            }
            None => true,
        };

        if needs_recreate {
            let staging_desc = D3D11_TEXTURE2D_DESC {
                Width: desc.Width,
                Height: desc.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: desc.Format,
                SampleDesc: desc.SampleDesc,
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };

            let mut staging: Option<ID3D11Texture2D> = None;
            unsafe {
                self._d3d11_device
                    .CreateTexture2D(&staging_desc, None, Some(&mut staging))?;
            }
            let staging = staging.context("Failed to create D3D11 staging texture")?;
            let staging_resource: ID3D11Resource = staging.cast()?;

            *cache_guard = Some(D3d11StagingCache {
                width: desc.Width,
                height: desc.Height,
                format: desc.Format.0,
                sample_count: desc.SampleDesc.Count,
                sample_quality: desc.SampleDesc.Quality,
                staging_resource,
            });
        }

        let cache = cache_guard
            .as_ref()
            .context("Missing staging cache (unexpected)")?;

        let texture_resource: ID3D11Resource = texture.cast()?;
        unsafe {
            self._d3d11_ctx
                .CopyResource(&cache.staging_resource, &texture_resource)
        };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self._d3d11_ctx.Map(
                &cache.staging_resource,
                0,
                D3D11_MAP_READ,
                0,
                Some(&mut mapped),
            )?;
        }

        let width = size.Width.max(0) as u32;
        let height = size.Height.max(0) as u32;
        let row_bytes = (width as usize) * 4;
        let mut out = vec![0u8; row_bytes * (height as usize)];

        unsafe {
            let src_ptr = mapped.pData as *const u8;
            let src_pitch = mapped.RowPitch as usize;
            for y in 0..(height as usize) {
                let src_row = src_ptr.add(y * src_pitch);
                let dst_row = out.as_mut_ptr().add(y * row_bytes);
                std::ptr::copy_nonoverlapping(src_row, dst_row, row_bytes);
            }

            self._d3d11_ctx.Unmap(&cache.staging_resource, 0);
        }

        Ok(Win32CapturedFrame {
            width,
            height,
            bgra: Bytes::from(out),
        })
    }

    fn get_current_frame_from_pool(&self) -> crate::error::Result<Option<Direct3D11CaptureFrame>> {
        struct AutoCloseDirect3D11CaptureFrame(Direct3D11CaptureFrame);
        // impl Drop for AutoCloseDirect3D11CaptureFrame {
        //     fn drop(&mut self) {
        //         let _ = self.0.Close();
        //     }
        // }
        impl Deref for AutoCloseDirect3D11CaptureFrame {
            type Target = Direct3D11CaptureFrame;
            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        // 按需取帧：只在调用时才把 GPU 纹理拷贝到 CPU。
        // 为了拿到“最新”帧，这里会 drain frame pool，只对最后一帧做一次 surface_to_bgra_cached。
        let mut last = match self.frame_pool.TryGetNextFrame() {
            Ok(frame) => AutoCloseDirect3D11CaptureFrame(frame),
            Err(e) if e == windows_core::Error::empty() => return Ok(None),
            Err(e) => return Err(e.into()),
        };

        loop {
            match self.frame_pool.TryGetNextFrame() {
                Ok(frame) => last = AutoCloseDirect3D11CaptureFrame(frame),
                Err(e) if e == windows_core::Error::empty() => break,
                Err(e) => return Err(e.into()),
            }
        }

        Ok(Some(last.0))
    }

    /// Retrieve the most recent frame, if available.
    pub fn get_current_frame(&self) -> crate::error::Result<Option<Win32CapturedFrame>> {
        let last = match self.get_current_frame_from_pool()? {
            Some(frame) => frame,
            None => return Ok(None),
        };
        let size = last.ContentSize()?;
        let surface = last.Surface()?;
        self.surface_to_bgra_cached(&surface, size).map(Some)
    }

    /// Retrieve the lastest captured frame, waiting up to 1000ms if necessary. May return
    /// "stale" frames if no new frame arrives.
    pub fn safe_get_latest_frame(&self) -> crate::error::Result<Win32CapturedFrame> {
        let mut latest_frame_guard = self
            .latest_frame
            .lock()
            .expect("latest_frame mutex poisoned");

        // Grab one frame, allowing DWM to produce a new one
        if let Some(new_frame) = self.get_current_frame_from_pool()? {
            *latest_frame_guard = Some(new_frame);
        }

        // Note that the frame we have now may still be stale, so we try to wait for a new one
        let maybe_stale_frame = latest_frame_guard.take();
        let start = Instant::now();
        while latest_frame_guard.is_none() && start.elapsed() <= Duration::from_millis(1000) {
            // Try to get a *really* new frame
            if let Some(new_frame) = self.get_current_frame_from_pool()? {
                *latest_frame_guard = Some(new_frame);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        // If we timed out, restore the maybe stale frame
        if latest_frame_guard.is_none() {
            *latest_frame_guard = maybe_stale_frame;
        }

        if let Some(frame) = latest_frame_guard.as_ref() {
            let size = frame.ContentSize()?;
            let surface = frame.Surface()?;
            return self.surface_to_bgra_cached(&surface, size);
        } else {
            bail!("Timeout waiting for frame after 1000ms");
        }
    }
}

impl Drop for Win32CaptureSession {
    fn drop(&mut self) {
        // best-effort close; ignore errors in Drop
        let _ = self.sess.Close();
        let _ = self.frame_pool.Close();
    }
}
