use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, LoadImageW,
    PostMessageW, SetForegroundWindow, TrackPopupMenuEx, HICON, IDI_APPLICATION, IMAGE_ICON,
    LR_DEFAULTSIZE, LR_SHARED, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use crate::win32::{to_wide_null, WM_APP_TRAY};

pub const TRAY_CMD_SHOW: u32 = 9001;
pub const TRAY_CMD_SETTINGS: u32 = 9002;
pub const TRAY_CMD_EXIT: u32 = 9003;

const TRAY_UID: u32 = 1;

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
    visible: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let hicon = load_app_icon(16);
        Self {
            hwnd,
            hicon,
            visible: false,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Shows the tray icon idempotently; returns true if the icon is registered in the notification area.
    /// Handles already-existing icons (`NIM_MODIFY` fallback) and transient Explorer IPC failures via retries.
    pub fn show(&mut self) -> bool {
        let mut nid = self.base_nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.hicon;
        copy_wide_into(&mut nid.szTip, "快捷方式管理器");

        unsafe {
            if self.visible && Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() {
                return true;
            }
            for attempt in 0..3 {
                if Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
                    || Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
                {
                    self.visible = true;
                    return true;
                }
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
            }
        }
        self.visible = false;
        false
    }

    /// Recreates the tray icon after Explorer restarts (`TaskbarCreated`).
    /// Deletes any stale registration first so `NIM_ADD` does not fail on duplicate `(hWnd, uID)`.
    pub fn recreate(&mut self) -> bool {
        let nid = self.base_nid();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.visible = false;
        self.show()
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        let nid = self.base_nid();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.visible = false;
    }

    pub fn show_balloon(&self, title: &str, text: &str) {
        if !self.visible {
            return;
        }
        let mut nid = self.base_nid();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        copy_wide_into(&mut nid.szInfoTitle, title);
        copy_wide_into(&mut nid.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    /// Shows the native Win32 tray context menu for `hwnd` without requiring a borrow of `TrayIcon`.
    pub fn show_context_menu_for(hwnd: HWND) -> Option<u32> {
        unsafe {
            let hmenu = CreatePopupMenu().ok()?;
            let show_txt = to_wide_null("显示主窗口");
            let settings_txt = to_wide_null("设置");
            let exit_txt = to_wide_null("退出");

            let _ = AppendMenuW(hmenu, MF_STRING, TRAY_CMD_SHOW as usize, PCWSTR(show_txt.as_ptr()));
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                TRAY_CMD_SETTINGS as usize,
                PCWSTR(settings_txt.as_ptr()),
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(hmenu, MF_STRING, TRAY_CMD_EXIT as usize, PCWSTR(exit_txt.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);

            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                pt.x,
                pt.y,
                hwnd,
                None,
            );
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(hmenu);

            if cmd.0 > 0 {
                Some(cmd.0 as u32)
            } else {
                None
            }
        }
    }

    fn base_nid(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_UID;
        nid
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.hide();
    }
}

/// Loads the embedded shared application icon (resource ID 1) or falls back to system default.
/// Uses `LR_SHARED` so the OS manages the handle lifetime with zero handle leaks.
pub fn load_app_icon(size: i32) -> HICON {
    unsafe {
        if let Ok(hmod) = GetModuleHandleW(PCWSTR::null()) {
            let hinst = HINSTANCE(hmod.0);
            if let Ok(h) = LoadImageW(
                hinst,
                PCWSTR(1usize as *const u16),
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTSIZE | LR_SHARED,
            ) {
                if !h.is_invalid() {
                    return HICON(h.0);
                }
            }
        }
        LoadIconW(HINSTANCE::default(), IDI_APPLICATION).unwrap_or_default()
    }
}

fn copy_wide_into(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let max = dst.len().saturating_sub(1);
    for (i, ch) in s.encode_utf16().take(max).enumerate() {
        dst[i] = ch;
    }
}
