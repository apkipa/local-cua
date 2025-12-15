use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use educe::Educe;
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_OBJECT_DESTROY, EVENT_OBJECT_NAMECHANGE, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
            WINEVENT_SKIPOWNPROCESS,
        },
    },
};

use crate::platform::win32::Win32WindowHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win32WindowWatchEvent {
    TitleChanged,
    Destroyed,
}

#[derive(Educe)]
#[educe(Debug, Clone)]
struct WinEventHookDataEntry {
    hwnd: isize,
    #[educe(Debug(ignore))]
    callback: Arc<dyn Fn(Win32WindowWatchEvent) + Send + Sync>,
    watch_title: bool,
    watch_destroy: bool,
}

struct WinEventHookGlobalData {
    // HWINEVENTHOOK -> Callback
    hooks: BTreeMap<isize, WinEventHookDataEntry>,
}

static WIN_EVENT_HOOK_GLOBAL_DATA: Mutex<WinEventHookGlobalData> =
    Mutex::new(WinEventHookGlobalData {
        hooks: BTreeMap::new(),
    });

extern "system" fn win_event_proc(
    hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _dw_event_thread: u32,
    _dwms_event_time: u32,
) {
    // dbg!((hook, event, hwnd, id_object));

    if id_object != OBJID_WINDOW.0 {
        return;
    }

    let event_type = match event {
        EVENT_OBJECT_NAMECHANGE => Win32WindowWatchEvent::TitleChanged,
        EVENT_OBJECT_DESTROY => Win32WindowWatchEvent::Destroyed,
        _ => return,
    };

    let callback = {
        let data = WIN_EVENT_HOOK_GLOBAL_DATA.lock().unwrap();
        data.hooks
            .get(&(hook.0 as isize))
            .filter(|x| x.hwnd == hwnd.0 as isize)
            .filter(|x| match event_type {
                Win32WindowWatchEvent::TitleChanged => x.watch_title,
                Win32WindowWatchEvent::Destroyed => x.watch_destroy,
            })
            .map(|x| x.callback.clone())
    };

    if let Some(callback) = callback {
        callback(event_type);
    }
}

fn process_and_thread_id_from_hwnd(hwnd: isize) -> (u32, u32) {
    let hwnd = HWND(hwnd as _);
    let mut process_id = 0;
    unsafe {
        let thread_id = windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
            hwnd,
            Some(&mut process_id),
        );
        (process_id, thread_id)
    }
}

fn add_window_callback(
    hwnd: isize,
    callback: Arc<dyn Fn(Win32WindowWatchEvent) + Send + Sync>,
    watch_title: bool,
    watch_destroy: bool,
) -> windows_core::Result<isize> {
    let (process_id, thread_id) = process_and_thread_id_from_hwnd(hwnd);
    // dbg!((process_id, thread_id));

    // Initialize the hook
    let hook = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_NAMECHANGE,
            None,
            Some(win_event_proc),
            process_id,
            thread_id,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    // dbg!(hook);
    if hook.is_invalid() {
        return Err(windows_core::Error::from_thread());
    }

    // Store the callback
    let mut data = WIN_EVENT_HOOK_GLOBAL_DATA.lock().unwrap();
    let entry = WinEventHookDataEntry {
        hwnd,
        callback,
        watch_title,
        watch_destroy,
    };
    if let Some(entry) = data.hooks.insert(hook.0 as isize, entry) {
        panic!("Hook ID collision: {:?}", entry);
    }

    Ok(hook.0 as isize)
}

fn remove_window_callback(hook_id: isize) -> windows_core::Result<()> {
    // Remove the callback
    {
        let mut data = WIN_EVENT_HOOK_GLOBAL_DATA.lock().unwrap();
        data.hooks.remove(&hook_id).expect("Hook ID not found");
    }

    // Unhook the event hook
    // dbg!(hook_id);
    unsafe {
        UnhookWinEvent(HWINEVENTHOOK(hook_id as _)).ok()?;
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub struct Win32WindowWatcher {
    hook: isize,
}

impl Drop for Win32WindowWatcher {
    fn drop(&mut self) {
        _ = remove_window_callback(self.hook);
    }
}

pub struct Win32WindowWatcherBuilder {
    hwnd: isize,
    callback: Option<Arc<dyn Fn(Win32WindowWatchEvent) + Send + Sync>>,
    watch_title: bool,
    watch_destroy: bool,
}

impl Win32WindowWatcherBuilder {
    pub fn new() -> Self {
        Self {
            hwnd: 0,
            callback: None,
            watch_title: false,
            watch_destroy: false,
        }
    }

    pub fn hwnd(mut self, hwnd: Win32WindowHandle) -> Self {
        self.hwnd = hwnd.hwnd.get();
        self
    }

    pub fn callback<F>(mut self, callback: F) -> Self
    where
        F: Fn(Win32WindowWatchEvent) + Send + Sync + 'static,
    {
        self.callback = Some(Arc::new(callback));
        self
    }

    pub fn watch_title(mut self, watch: bool) -> Self {
        self.watch_title = watch;
        self
    }

    pub fn watch_destroy(mut self, watch: bool) -> Self {
        self.watch_destroy = watch;
        self
    }

    pub fn build(self) -> crate::error::Result<Win32WindowWatcher> {
        let Some(callback) = self.callback else {
            crate::error::bail!("Callback not set");
        };

        let hook = add_window_callback(self.hwnd, callback, self.watch_title, self.watch_destroy)?;
        let data = Win32WindowWatcher { hook };

        Ok(data)
    }
}
