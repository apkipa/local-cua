use std::num::NonZeroIsize;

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
}

#[derive(Debug, Clone, Copy)]
pub struct Win32MonitorHandle {
    pub hmonitor: NonZeroIsize,
}
