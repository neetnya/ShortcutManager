use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};

use crate::model::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

pub const HOTKEY_ID: i32 = 0x5A4D;

pub struct GlobalHotkey {
    hwnd: HWND,
    registered: bool,
}

impl GlobalHotkey {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            registered: false,
        }
    }

    pub fn is_registered(&self) -> bool {
        self.registered
    }

    pub fn register(&mut self, modifiers: u32, vk: u32) -> bool {
        self.unregister();
        let valid_mods = modifiers & (MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN);
        if self.hwnd.is_invalid() || vk == 0 || valid_mods == 0 {
            return false;
        }
        let ok = unsafe {
            RegisterHotKey(self.hwnd, HOTKEY_ID, HOT_KEY_MODIFIERS(valid_mods), vk).is_ok()
        };
        self.registered = ok;
        ok
    }

    pub fn unregister(&mut self) {
        if self.registered && !self.hwnd.is_invalid() {
            unsafe {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_ID);
            }
            self.registered = false;
        }
    }
}

impl Drop for GlobalHotkey {
    fn drop(&mut self) {
        self.unregister();
    }
}

pub fn format_hotkey(modifiers: u32, vk: u32) -> String {
    let mut parts: Vec<String> = Vec::new();
    if modifiers & MOD_CONTROL != 0 {
        parts.push("Ctrl".into());
    }
    if modifiers & MOD_ALT != 0 {
        parts.push("Alt".into());
    }
    if modifiers & MOD_SHIFT != 0 {
        parts.push("Shift".into());
    }
    if modifiers & MOD_WIN != 0 {
        parts.push("Win".into());
    }
    parts.push(vk_name(vk));
    parts.join("+")
}

pub fn vk_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x2E => "Delete".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0xC0 => "`".into(),
        _ => format!("0x{:02X}", vk),
    }
}
