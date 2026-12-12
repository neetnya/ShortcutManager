use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, MAX_PATH, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW, ShellExecuteW, ShellLink,
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};

use crate::model::{normalize_path_key, ShortcutGroup, ShortcutItem};
use crate::storage::PathResolver;
use crate::win32::{from_wide_null, to_wide_null, WM_APP_OPEN_RESULT};

/// Native COM `.lnk` resolver using `IShellLinkW` + `IPersistFile` (no WScript.Shell needed).
pub fn resolve_lnk(lnk_path: &str) -> Option<(String, String)> {
    if !lnk_path.to_lowercase().ends_with(".lnk") || !Path::new(lnk_path).is_file() {
        return None;
    }

    unsafe {
        let com_inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> Option<(String, String)> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;

            let wide_path = to_wide_null(lnk_path);
            persist.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).ok()?;

            let mut target_buf = [0u16; MAX_PATH as usize * 2];
            link.GetPath(
                &mut target_buf,
                std::ptr::null_mut(),
                SLGP_RAWPATH.0 as u32,
            )
            .ok()?;
            let target = from_wide_null(&target_buf);
            if target.trim().is_empty() {
                return None;
            }

            let mut args_buf = [0u16; 1024];
            let _ = link.GetArguments(&mut args_buf);
            let args = from_wide_null(&args_buf);

            Some((target, args))
        })();

        if com_inited {
            CoUninitialize();
        }
        result
    }
}

/// Imports a list of raw file/folder paths into `ShortcutItem`s, deduplicating against `target`.
pub fn create_import_items(
    paths: &[String],
    target: &ShortcutGroup,
    resolver: &PathResolver,
) -> Vec<ShortcutItem> {
    let mut existing: HashSet<String> = target
        .items
        .iter()
        .map(|i| i.path_key(resolver))
        .collect();
    let mut created = Vec::new();

    for raw in paths {
        let mut p = raw.trim().trim_matches('"').trim_end_matches(['\\', '/']).to_string();
        if p.len() == 2 && p.as_bytes()[1] == b':' {
            p.push('\\');
        }
        if p.is_empty() {
            continue;
        }

        let mut is_dir = Path::new(&p).is_dir();
        let is_file = !is_dir && Path::new(&p).is_file();
        if !is_dir && !is_file {
            continue;
        }

        let mut arguments = String::new();
        if !is_dir {
            if let Some((resolved, args)) = resolve_lnk(&p) {
                let rp = Path::new(&resolved);
                let resolved_is_dir = rp.is_dir();
                if resolved_is_dir || rp.is_file() {
                    p = resolved;
                    arguments = args;
                    is_dir = resolved_is_dir;
                }
            }
        }

        let key = normalize_path_key(&p);
        if !existing.insert(key) {
            continue;
        }

        created.push(ShortcutItem {
            path: resolver.to_storage_path(&p),
            display_name: String::new(),
            arguments,
            is_directory: is_dir,
            exists: true,
        });
    }

    created
}

/// Launches a shortcut item on a dedicated background STA thread so the UI never stalls.
/// On completion, pushes `Option<String>` error into `results` and posts a valueless `WM_APP_OPEN_RESULT`.
pub fn open_item_async(
    notify_hwnd: HWND,
    full_path: String,
    arguments: String,
    results: Arc<Mutex<VecDeque<Option<String>>>>,
) {
    let hwnd_raw = notify_hwnd.0 as isize;
    std::thread::Builder::new()
        .name("sm-open".into())
        .spawn(move || {
            let err = unsafe {
                let com_inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
                let res = open_item_sync(&full_path, &arguments);
                if com_inited {
                    CoUninitialize();
                }
                res
            };
            if let Ok(mut q) = results.lock() {
                q.push_back(err);
            }
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_OPEN_RESULT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        })
        .ok();
}

fn open_item_sync(full_path: &str, arguments: &str) -> Option<String> {
    let p = Path::new(full_path);
    if p.is_dir() {
        let exe = to_wide_null("explorer.exe");
        let arg = to_wide_null(&format!("\"{}\"", full_path));
        let op = to_wide_null("open");
        let rc = unsafe {
            ShellExecuteW(
                HWND::default(),
                PCWSTR(op.as_ptr()),
                PCWSTR(exe.as_ptr()),
                PCWSTR(arg.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (rc.0 as isize) > 32 {
            None
        } else {
            Some(format!("打开文件夹失败：{}", full_path))
        }
    } else if p.is_file() {
        let op = to_wide_null("open");
        let file = to_wide_null(full_path);
        let args_w = if arguments.trim().is_empty() {
            None
        } else {
            Some(to_wide_null(arguments))
        };
        let work_dir = p.parent().map(|d| to_wide_null(&d.to_string_lossy()));
        let rc = unsafe {
            ShellExecuteW(
                HWND::default(),
                PCWSTR(op.as_ptr()),
                PCWSTR(file.as_ptr()),
                args_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
                work_dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
                SW_SHOWNORMAL,
            )
        };
        if (rc.0 as isize) > 32 {
            None
        } else {
            Some(format!("打开失败（错误码 {}）：{}", rc.0 as isize, full_path))
        }
    } else {
        Some(format!("找不到路径：{}", full_path))
    }
}

pub fn reveal_in_explorer_async(full_path: String) {
    std::thread::spawn(move || {
        let p = Path::new(&full_path);
        let exe = to_wide_null("explorer.exe");
        let op = to_wide_null("open");
        let arg_str = if p.is_dir() {
            format!("\"{}\"", full_path)
        } else if p.is_file() {
            format!("/select,\"{}\"", full_path)
        } else {
            return;
        };
        let arg = to_wide_null(&arg_str);
        unsafe {
            let _ = ShellExecuteW(
                HWND::default(),
                PCWSTR(op.as_ptr()),
                PCWSTR(exe.as_ptr()),
                PCWSTR(arg.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    });
}

pub fn open_parent_dir_async(full_path: String) {
    std::thread::spawn(move || {
        let p = Path::new(&full_path);
        let Some(parent) = p.parent() else {
            return;
        };
        if !parent.is_dir() {
            return;
        }
        let exe = to_wide_null("explorer.exe");
        let op = to_wide_null("open");
        let arg = to_wide_null(&format!("\"{}\"", parent.to_string_lossy()));
        unsafe {
            let _ = ShellExecuteW(
                HWND::default(),
                PCWSTR(op.as_ptr()),
                PCWSTR(exe.as_ptr()),
                PCWSTR(arg.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    });
}

/// Opens a native Windows modern multi-select File or Folder picker via `IFileOpenDialog`.
pub fn pick_paths_dialog(owner: HWND, pick_folders: bool) -> Vec<String> {
    let mut results = Vec::new();
    unsafe {
        let Ok(dialog): windows::core::Result<IFileOpenDialog> =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        else {
            return results;
        };

        let title = if pick_folders {
            to_wide_null("选择要导入的文件夹")
        } else {
            to_wide_null("选择要导入的文件")
        };
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));

        if let Ok(mut opts) = dialog.GetOptions() {
            opts |= FOS_ALLOWMULTISELECT | FOS_PATHMUSTEXIST;
            if pick_folders {
                opts |= FOS_PICKFOLDERS;
            } else {
                opts |= FOS_FILEMUSTEXIST;
            }
            let _ = dialog.SetOptions(opts);
        }

        if dialog.Show(owner).is_err() {
            return results;
        }

        if let Ok(items) = dialog.GetResults() {
            if let Ok(count) = items.GetCount() {
                for i in 0..count {
                    if let Ok(item) = items.GetItemAt(i) {
                        if let Some(p) = shell_item_path(&item) {
                            results.push(p);
                        }
                    }
                }
            }
        }
    }
    results
}

/// Single file/folder picker for Path Edit dialog.
pub fn pick_single_path_dialog(owner: HWND, pick_folder: bool) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let title = if pick_folder {
            to_wide_null("选择文件夹")
        } else {
            to_wide_null("选择文件")
        };
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));
        if let Ok(mut opts) = dialog.GetOptions() {
            opts |= FOS_PATHMUSTEXIST;
            if pick_folder {
                opts |= FOS_PICKFOLDERS;
            } else {
                opts |= FOS_FILEMUSTEXIST;
            }
            let _ = dialog.SetOptions(opts);
        }
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        shell_item_path(&item)
    }
}

unsafe fn shell_item_path(item: &IShellItem) -> Option<String> {
    let pwstr: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    if pwstr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while *pwstr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(pwstr.0, len);
    let s = String::from_utf16_lossy(slice);
    CoTaskMemFree(Some(pwstr.0 as *const _));
    Some(s)
}
