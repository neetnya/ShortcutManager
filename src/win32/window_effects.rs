use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_STYLE, HWND_NOTOPMOST, HWND_TOPMOST, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_RESTORE, WS_MAXIMIZEBOX,
};

/// Enables Windows 11 native rounded window corners (silently ignored on Windows 10).
pub fn apply_rounded_corners(hwnd: HWND) {
    let pref = DWMWCP_ROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Switches the native Windows 10/11 title bar between light and dark mode.
pub fn apply_titlebar_dark_mode(hwnd: HWND, dark: bool) {
    let val: BOOL = if dark { BOOL(1) } else { BOOL(0) };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const _ as *const _,
            std::mem::size_of_val(&val) as u32,
        );
    }
}

/// Removes the maximize button style bit.
pub fn disable_maximize_box(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_MAXIMIZEBOX.0 as isize));
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Sets or clears HWND_TOPMOST without stealing keyboard focus.
pub fn set_topmost_no_activate(hwnd: HWND, topmost: bool) {
    let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Reliably brings `hwnd` to the foreground (even from tray or behind other apps).
pub fn force_foreground(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        if fg == hwnd {
            return;
        }
        let target_tid = GetWindowThreadProcessId(fg, None);
        let our_tid = GetCurrentThreadId();
        if target_tid != 0 && target_tid != our_tid {
            let _ = AttachThreadInput(target_tid, our_tid, true);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = AttachThreadInput(target_tid, our_tid, false);
        } else {
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Ensures the window rect is visible within the current virtual desktop (handles unplugged monitors).
pub fn ensure_window_on_screen(hwnd: HWND) {
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let vs_l = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vs_t = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vs_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vs_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        let vs_r = vs_l + vs_w;
        let vs_b = vs_t + vs_h;

        let offscreen = rc.right < vs_l + 80
            || rc.left > vs_r - 80
            || rc.top + 32 < vs_t
            || rc.top > vs_b - 40;

        if offscreen {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (area_l, area_t, area_w, area_h) = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let wa = mi.rcWork;
                (wa.left, wa.top, wa.right - wa.left, wa.bottom - wa.top)
            } else {
                (vs_l, vs_t, vs_w, vs_h)
            };
            let nx = area_l + (area_w - w).max(0) / 2;
            let ny = area_t + (area_h - h).max(0) / 2;
            let _ = SetWindowPos(hwnd, HWND::default(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Centers a window inside the work area of the monitor containing `owner` (or primary monitor).
pub fn center_window_on_monitor(hwnd: HWND, reference: HWND) {
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let target = if reference.is_invalid() { hwnd } else { reference };
        let hmon = MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let wa = mi.rcWork;
            let nx = wa.left + ((wa.right - wa.left) - w).max(0) / 2;
            let ny = wa.top + ((wa.bottom - wa.top) - h).max(0) / 2;
            let _ = SetWindowPos(hwnd, HWND::default(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Gently trims the process working set when minimized to tray to keep idle RAM tiny.
pub fn trim_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}
