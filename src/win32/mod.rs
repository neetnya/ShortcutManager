pub mod autostart;
pub mod hotkey;
pub mod icons;
pub mod shell;
pub mod single_instance;
pub mod tray;
pub mod window_effects;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// Custom application window messages.
pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_ICON_READY: u32 = WM_APP + 2;
pub const WM_APP_ACTIVATE: u32 = WM_APP + 3;
pub const WM_APP_OPEN_RESULT: u32 = WM_APP + 4;
pub const WM_APP_PROBE_DONE: u32 = WM_APP + 5;

/// RAII STA COM guard: only calls `CoUninitialize` if `CoInitializeEx` succeeded.
pub struct ComGuard {
    inited: bool,
}

impl ComGuard {
    pub fn init_sta() -> Self {
        let inited = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        Self { inited }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.inited {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide_null(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Copies UTF-8 text to the Windows clipboard as CF_UNICODETEXT.
pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let wide = to_wide_null(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);

        let ok = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok();
        if !ok {
            // Caller retains ownership of hmem if SetClipboardData fails
            let _ = GlobalFree(hmem);
        }
        let _ = CloseClipboard();
        ok
    }
}
