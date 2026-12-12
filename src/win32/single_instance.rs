use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::win32::{to_wide_null, WM_APP_ACTIVATE};

const MUTEX_NAME: &str = r"Local\ShortcutManagerRs.SingleInstance";
const EVENT_NAME: &str = r"Local\ShortcutManagerRs.Activate";

pub struct SingleInstanceGuard {
    mutex: HANDLE,
    event: HANDLE,
    stop: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
}

impl SingleInstanceGuard {
    /// Tries to acquire the single-instance mutex.
    /// Returns `Some(guard)` if this is the primary instance, or `None` after signaling the existing instance.
    pub fn acquire() -> Option<Self> {
        let mutex_w = to_wide_null(MUTEX_NAME);
        unsafe {
            let mutex = CreateMutexW(None, true, PCWSTR(mutex_w.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                signal_existing_instance();
                let _ = CloseHandle(mutex);
                return None;
            }

            let event_w = to_wide_null(EVENT_NAME);
            let event = CreateEventW(None, false, false, PCWSTR(event_w.as_ptr()))
                .unwrap_or_default();

            Some(Self {
                mutex,
                event,
                stop: Arc::new(AtomicBool::new(false)),
                listener: None,
            })
        }
    }

    /// Spawns a background listener that wakes the main window whenever a second instance launches.
    pub fn start_activation_listener(&mut self, target_hwnd: HWND) {
        if self.event.is_invalid() || target_hwnd.is_invalid() || self.listener.is_some() {
            return;
        }
        let event_raw = self.event.0 as isize;
        let hwnd_raw = target_hwnd.0 as isize;
        let stop = Arc::clone(&self.stop);

        self.listener = std::thread::Builder::new()
            .name("sm-activate".into())
            .spawn(move || unsafe {
                let h_event = HANDLE(event_raw as *mut _);
                let hwnd = HWND(hwnd_raw as *mut _);
                while !stop.load(Ordering::Acquire) {
                    let rc = WaitForSingleObject(h_event, INFINITE);
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    if rc.0 == 0 {
                        let _ = PostMessageW(hwnd, WM_APP_ACTIVATE, WPARAM(0), LPARAM(0));
                    } else {
                        break;
                    }
                }
            })
            .ok();
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        unsafe {
            if !self.event.is_invalid() {
                let _ = SetEvent(self.event);
            }
        }
        // Always join listener thread BEFORE closing the event handle!
        if let Some(handle) = self.listener.take() {
            let _ = handle.join();
        }
        unsafe {
            if !self.event.is_invalid() {
                let _ = CloseHandle(self.event);
                self.event = HANDLE::default();
            }
            if !self.mutex.is_invalid() {
                let _ = CloseHandle(self.mutex);
                self.mutex = HANDLE::default();
            }
        }
    }
}

fn signal_existing_instance() {
    let event_w = to_wide_null(EVENT_NAME);
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_w.as_ptr())) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}
