use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHDefExtractIconW, SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PostMessageW, HICON, ICONINFO};

use crate::win32::{to_wide_null, WM_APP_ICON_READY};

/// Premultiplied BGRA32 bitmap ready for Direct2D `CreateBitmap`.
#[derive(Clone)]
pub struct IconBitmapData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

struct IconRequest {
    key: String,
    path: String,
    is_directory: bool,
    pixel_size: u32,
    notify_hwnd: isize,
}

const MAX_ICON_CACHE_ENTRIES: usize = 512;

/// Asynchronous single-STA-thread Windows Shell icon extractor with bounded BGRA cache
/// and coalesced UI wakeup notifications.
pub struct IconService {
    cache: Arc<Mutex<HashMap<String, Option<IconBitmapData>>>>,
    pending: Arc<Mutex<HashSet<String>>>,
    notify_pending: Arc<AtomicBool>,
    tx: Sender<IconRequest>,
}

impl IconService {
    pub fn new() -> Self {
        let cache: Arc<Mutex<HashMap<String, Option<IconBitmapData>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let notify_pending = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<IconRequest>();

        let cache_bg = Arc::clone(&cache);
        let pending_bg = Arc::clone(&pending);
        let notify_bg = Arc::clone(&notify_pending);

        std::thread::Builder::new()
            .name("sm-icon-worker".into())
            .spawn(move || unsafe {
                let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
                while let Ok(req) = rx.recv() {
                    let already = cache_bg
                        .lock()
                        .ok()
                        .map_or(false, |m| m.contains_key(&req.key));
                    if !already {
                        let bmp = extract_icon_sync(&req.path, req.is_directory, req.pixel_size);
                        if let Ok(mut map) = cache_bg.lock() {
                            if map.len() >= MAX_ICON_CACHE_ENTRIES {
                                map.clear();
                            }
                            map.insert(req.key.clone(), bmp);
                        }
                    }
                    if let Ok(mut p) = pending_bg.lock() {
                        p.remove(&req.key);
                    }
                    // Coalesce WM_APP_ICON_READY so burst loads don't trigger N redundant full repaints
                    if req.notify_hwnd != 0 && !notify_bg.swap(true, Ordering::AcqRel) {
                        let _ = PostMessageW(
                            HWND(req.notify_hwnd as *mut _),
                            WM_APP_ICON_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                if com_ok {
                    CoUninitialize();
                }
            })
            .expect("failed to start icon worker thread");

        Self {
            cache,
            pending,
            notify_pending,
            tx,
        }
    }

    /// Clears the coalescing flag when the UI thread handles `WM_APP_ICON_READY`.
    pub fn ack_notify(&self) {
        self.notify_pending.store(false, Ordering::Release);
    }

    pub fn cache_key(path: &str, is_directory: bool, pixel_size: u32) -> String {
        format!(
            "{}:{}:{}",
            if is_directory { 'D' } else { 'F' },
            pixel_size,
            path.to_lowercase()
        )
    }

    /// Returns cached icon data if ready; otherwise enqueues background extraction and returns None.
    pub fn get_or_enqueue(
        &self,
        path: &str,
        is_directory: bool,
        pixel_size: u32,
        notify_hwnd: HWND,
    ) -> Option<IconBitmapData> {
        let key = Self::cache_key(path, is_directory, pixel_size);
        if let Ok(map) = self.cache.lock() {
            if let Some(entry) = map.get(&key) {
                return entry.clone();
            }
        }
        if let Ok(mut pend) = self.pending.lock() {
            if !pend.insert(key.clone()) {
                return None;
            }
        }
        let _ = self.tx.send(IconRequest {
            key,
            path: path.to_string(),
            is_directory,
            pixel_size,
            notify_hwnd: notify_hwnd.0 as isize,
        });
        None
    }

    pub fn clear(&self) {
        if let Ok(mut map) = self.cache.lock() {
            map.clear();
        }
        if let Ok(mut pend) = self.pending.lock() {
            pend.clear();
        }
    }
}

fn has_embedded_icon_ext(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map_or(false, |ext| {
            ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("dll")
                || ext.eq_ignore_ascii_case("ico")
                || ext.eq_ignore_ascii_case("cpl")
                || ext.eq_ignore_ascii_case("scr")
        })
}

/// Synchronously extracts a Windows Shell icon as premultiplied BGRA32 (used by worker & selftest).
pub fn extract_icon_sync(path: &str, is_directory: bool, pixel_size: u32) -> Option<IconBitmapData> {
    let size = pixel_size.clamp(32, 256);

    // 1. Only probe PE/ICO resources on files that can actually embed icons (skip folders & docs)
    if !is_directory && has_embedded_icon_ext(path) {
        if let Some(bmp) = extract_at_dpi(path, size) {
            return Some(bmp);
        }
    }

    // 2. Try 48x48 Extra-Large Shell image list (crisp folders & file associations)
    let wide = to_wide_null(path);
    let exists = if is_directory {
        Path::new(path).is_dir()
    } else {
        Path::new(path).is_file()
    };
    let attrs = if is_directory {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };

    unsafe {
        let mut sfi_idx = SHFILEINFOW::default();
        let mut idx_flags = SHGFI_SYSICONINDEX;
        if !exists {
            idx_flags |= SHGFI_USEFILEATTRIBUTES;
        }
        let res_idx = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut sfi_idx),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            idx_flags,
        );
        if res_idx != 0 {
            if let Ok(list) = SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32) {
                if let Ok(hicon) = list.GetIcon(sfi_idx.iIcon, ILD_TRANSPARENT.0) {
                    if !hicon.is_invalid() {
                        let data = hicon_to_bgra(hicon);
                        let _ = DestroyIcon(hicon);
                        if data.is_some() {
                            return data;
                        }
                    }
                }
            }
        }
    }

    // 3. Fallback to SHGetFileInfoW(SHGFI_LARGEICON)
    let mut sfi = SHFILEINFOW::default();
    let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
    if !exists {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }

    unsafe {
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        );
        if res == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let data = hicon_to_bgra(sfi.hIcon);
        let _ = DestroyIcon(sfi.hIcon);
        data
    }
}

fn extract_at_dpi(path: &str, size: u32) -> Option<IconBitmapData> {
    let wide = to_wide_null(path);
    let mut large = HICON::default();
    let packed = size | (size << 16);

    unsafe {
        let hr = SHDefExtractIconW(
            PCWSTR(wide.as_ptr()),
            0,
            0,
            Some(&mut large),
            None,
            packed,
        );
        if hr.is_err() || large.is_invalid() {
            return None;
        }
        let data = hicon_to_bgra(large);
        let _ = DestroyIcon(large);
        data
    }
}

/// Converts a Win32 HICON into a premultiplied BGRA32 buffer (handling both 32-bit alpha icons
/// and legacy 1-bit mask icons).
unsafe fn hicon_to_bgra(hicon: HICON) -> Option<IconBitmapData> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let result = (|| -> Option<IconBitmapData> {
        let hbm_color = info.hbmColor;
        let hbm_mask = info.hbmMask;

        // Handle monochrome icons (hbmColor is null; hbmMask contains double-height AND + XOR masks)
        if hbm_color.is_invalid() {
            if hbm_mask.is_invalid() {
                return None;
            }
            let mut bm = BITMAP::default();
            if GetObjectW(
                hbm_mask,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut _ as *mut _),
            ) == 0
            {
                return None;
            }
            let w = bm.bmWidth as u32;
            let total_h = bm.bmHeight as u32;
            let h = total_h / 2;
            if w == 0 || h == 0 || w > 512 || h > 512 {
                return None;
            }
            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(total_h as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            let mut raw = vec![0u8; (w * total_h * 4) as usize];
            let lines = GetDIBits(
                mem_dc,
                hbm_mask,
                0,
                total_h,
                Some(raw.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            if lines <= 0 {
                return None;
            }
            let half = (w * h * 4) as usize;
            let and_mask = &raw[..half];
            let xor_mask = &raw[half..half * 2];
            let mut out = vec![0u8; half];
            for i in (0..half).step_by(4) {
                let and_bit = and_mask[i] != 0;
                let xor_bit = xor_mask[i] != 0;
                if !and_bit {
                    let c = if xor_bit { 255u8 } else { 0u8 };
                    out[i] = c;
                    out[i + 1] = c;
                    out[i + 2] = c;
                    out[i + 3] = 255;
                }
            }
            return Some(IconBitmapData {
                width: w,
                height: h,
                bgra: out,
            });
        }

        let mut bm = BITMAP::default();
        if GetObjectW(
            hbm_color,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth as u32;
        let h = bm.bmHeight as u32;
        if w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }

        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w as i32;
        bmi.bmiHeader.biHeight = -(h as i32); // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            mem_dc,
            hbm_color,
            0,
            h,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);

        if lines > 0 && !has_alpha && !hbm_mask.is_invalid() {
            // Legacy icon with 0 alpha channel: apply AND mask to derive transparency
            let mut mask_pixels = vec![0u8; (w * h * 4) as usize];
            let mask_lines = GetDIBits(
                mem_dc,
                hbm_mask,
                0,
                h,
                Some(mask_pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if mask_lines > 0 {
                for (px, mp) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                    // White in AND mask = transparent, black = opaque
                    px[3] = if mp[0] == 0 { 255 } else { 0 };
                    if px[3] == 0 {
                        px[0] = 0;
                        px[1] = 0;
                        px[2] = 0;
                    }
                }
            }
        }

        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);

        if lines <= 0 {
            return None;
        }

        // Premultiply RGB by Alpha for D2D1_ALPHA_MODE_PREMULTIPLIED
        for px in pixels.chunks_exact_mut(4) {
            let a = px[3] as u16;
            if a == 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
            } else if a < 255 {
                px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
            }
        }

        Some(IconBitmapData {
            width: w,
            height: h,
            bgra: pixels,
        })
    })();

    if !info.hbmColor.is_invalid() {
        let _ = DeleteObject(HBITMAP(info.hbmColor.0));
    }
    if !info.hbmMask.is_invalid() {
        let _ = DeleteObject(HBITMAP(info.hbmMask.0));
    }

    result
}
