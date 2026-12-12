use std::cell::RefCell;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint,
    InvalidateRect, SetBkColor, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F2, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
    KillTimer, LoadCursorW, MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TrackPopupMenuEx, TranslateMessage, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC,
    HMENU, HTCAPTION, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDOK, MB_ICONQUESTION, MB_OKCANCEL, MF_DISABLED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, SC_MAXIMIZE, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TPM_TOPALIGN, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_NCLBUTTONDBLCLK, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFONT,
    WM_SIZE, WM_SYSCOMMAND, WM_TIMER, WNDCLASSEXW, WNDPROC, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use crate::model::{AppSettings, AppState, ThemeMode};
use crate::storage::{save_config, save_settings, PathResolver, PortableStore};
use crate::ui::dialogs::{show_path_edit_dialog, show_settings_dialog};
use crate::ui::layout::{compute_layout, HitTarget, RectF, UiLayout};
use crate::ui::renderer::{DragIndicator, RenderViewState, Renderer};
use crate::ui::theme::Theme;
use crate::win32::autostart;
use crate::win32::hotkey::{format_hotkey, GlobalHotkey, HOTKEY_ID};
use crate::win32::icons::IconService;
use crate::win32::shell::{
    create_import_items, open_item_async, open_parent_dir_async, pick_paths_dialog,
    reveal_in_explorer_async,
};
use crate::win32::single_instance::SingleInstanceGuard;
use crate::win32::tray::{load_app_icon, TrayIcon, TRAY_CMD_EXIT, TRAY_CMD_SETTINGS, TRAY_CMD_SHOW};
use crate::win32::window_effects::{
    apply_rounded_corners, apply_titlebar_dark_mode, center_window_on_monitor,
    disable_maximize_box, ensure_window_on_screen, force_foreground, set_topmost_no_activate,
    trim_working_set,
};
use crate::win32::{
    copy_text_to_clipboard, to_wide_null, WM_APP_ACTIVATE, WM_APP_ICON_READY, WM_APP_OPEN_RESULT,
    WM_APP_PROBE_DONE, WM_APP_TRAY,
};

const ID_SEARCH_EDIT: i32 = 3001;
const ID_RENAME_EDIT: i32 = 3002;

const TIMER_GEOMETRY_SAVE: usize = 1;
const TIMER_TEMP_TOPMOST: usize = 2;
const TIMER_TAB_SCROLL: usize = 3;
const TIMER_STATUS_CLEAR: usize = 4;

const CMD_OPEN: u32 = 1001;
const CMD_REVEAL: u32 = 1002;
const CMD_OPEN_PARENT: u32 = 1003;
const CMD_COPY_PATH: u32 = 1004;
const CMD_RENAME_ITEM: u32 = 1005;
const CMD_EDIT_PATH: u32 = 1006;
const CMD_REMOVE_ITEM: u32 = 1007;
const CMD_MOVE_GROUP_BASE: u32 = 2000;

const CMD_TAB_NEW: u32 = 1101;
const CMD_TAB_RENAME: u32 = 1102;
const CMD_TAB_DELETE: u32 = 1103;

const CMD_EMPTY_IMPORT_FILES: u32 = 1201;
const CMD_EMPTY_IMPORT_DIR: u32 = 1202;
const CMD_EMPTY_REFRESH_ICONS: u32 = 1203;
const CMD_EMPTY_CLEANUP: u32 = 1204;
const CMD_EMPTY_SETTINGS: u32 = 1205;

#[derive(Debug, Clone, Copy)]
enum DragMode {
    None,
    PendingTile {
        item_idx: usize,
        start_x: f32,
        start_y: f32,
    },
    DraggingTile {
        item_idx: usize,
    },
    PendingTab {
        group_idx: usize,
        start_x: f32,
        start_y: f32,
    },
    DraggingTab {
        group_idx: usize,
    },
    Scrollbar {
        start_y: f32,
        start_scroll: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RenameTarget {
    None,
    Tile(usize),
    Tab(usize),
}

struct ProbeResult {
    results: Vec<(String, bool, bool)>, // (full_path_key, exists, is_dir)
}

thread_local! {
    static ORIG_SEARCH_PROC: RefCell<Option<WNDPROC>> = const { RefCell::new(None) };
    static ORIG_RENAME_PROC: RefCell<Option<WNDPROC>> = const { RefCell::new(None) };
}

pub struct MainWindow {
    hwnd: HWND,
    dpi: f32,
    client_w_dip: f32,
    client_h_dip: f32,

    resolver: PathResolver,
    config_store: PortableStore,
    settings_store: PortableStore,
    settings: AppSettings,
    state: AppState,
    theme: Theme,
    layout: UiLayout,

    renderer: Renderer,
    icons: IconService,
    tray: TrayIcon,
    hotkey: GlobalHotkey,

    search_edit: HWND,
    rename_edit: HWND,
    edit_font: HFONT,
    edit_bg_brush: HBRUSH,
    syncing_search_text: bool,

    tab_scroll_x: f32,
    grid_scroll_y: f32,
    tab_scroll_dir: f32,
    hover: HitTarget,
    pressed: HitTarget,
    drag_mode: DragMode,
    drag_indicator: Option<DragIndicator>,
    tracking_mouse: bool,
    search_focused: bool,
    rename_target: RenameTarget,
    committing_rename: bool,

    in_tray: bool,
    force_exit: bool,
    temp_topmost_active: bool,
}

impl MainWindow {
    pub fn run(
        resolver: PathResolver,
        config_store: PortableStore,
        settings_store: PortableStore,
        settings: AppSettings,
        state: AppState,
        single_instance: Option<SingleInstanceGuard>,
    ) -> windows::core::Result<()> {
        unsafe {
            let hinst = HINSTANCE(GetModuleHandleW(PCWSTR::null())?.0);
            let class_name = to_wide_null("ShortcutManagerRs_MainWindow");
            let (app_icon, _owns) = load_app_icon(32);

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(main_wnd_proc),
                hInstance: hinst,
                hIcon: app_icon,
                hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let title = to_wide_null("快捷方式管理器");
            let style = WS_OVERLAPPED
                | WS_CAPTION
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_THICKFRAME
                | WS_CLIPCHILDREN;

            let hwnd = CreateWindowExW(
                Default::default(),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                style,
                settings.window_left.unwrap_or(100),
                settings.window_top.unwrap_or(100),
                settings.window_width.max(520),
                settings.window_height.max(400),
                HWND::default(),
                None,
                hinst,
                None,
            )?;

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            if settings.window_left.is_none() || settings.window_top.is_none() {
                let w_px = (settings.window_width as f32 * scale).round() as i32;
                let h_px = (settings.window_height as f32 * scale).round() as i32;
                let _ = SetWindowPos(hwnd, HWND::default(), 0, 0, w_px, h_px, SWP_NOZORDER | SWP_NOACTIVATE);
                center_window_on_monitor(hwnd, HWND::default());
            } else {
                ensure_window_on_screen(hwnd);
            }

            apply_rounded_corners(hwnd);
            apply_titlebar_dark_mode(hwnd, settings.theme == ThemeMode::Dark);
            disable_maximize_box(hwnd);
            DragAcceptFiles(hwnd, true);

            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let client_w_dip = (rc.right - rc.left) as f32 / scale;
            let client_h_dip = (rc.bottom - rc.top) as f32 / scale;

            let theme = Theme::for_mode(settings.theme);
            let renderer = Renderer::new()?;
            let icons = IconService::new();
            let tray = TrayIcon::new(hwnd);
            let mut hotkey = GlobalHotkey::new(hwnd);
            hotkey.register(settings.hotkey_modifiers, settings.hotkey_key);
            let _ = autostart::set_enabled(settings.auto_start);

            let edit_font = create_edit_font(dpi);
            let edit_bg_brush = CreateSolidBrush(theme.edit_bg_ref);

            let cls_edit = to_wide_null("EDIT");
            let search_edit = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_edit.as_ptr()),
                PCWSTR::null(),
                WS_CHILD
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                100,
                20,
                hwnd,
                HMENU(ID_SEARCH_EDIT as isize as *mut _),
                hinst,
                None,
            )?;
            let _ = SendMessageW(search_edit, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));

            let rename_edit = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_edit.as_ptr()),
                PCWSTR::null(),
                WS_CHILD
                    | WS_BORDER
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                100,
                20,
                hwnd,
                HMENU(ID_RENAME_EDIT as isize as *mut _),
                hinst,
                None,
            )?;
            let _ = SendMessageW(rename_edit, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));

            let layout = compute_layout(client_w_dip, client_h_dip, &state, 0.0, 0.0);

            let win = Box::new(MainWindow {
                hwnd,
                dpi,
                client_w_dip,
                client_h_dip,
                resolver,
                config_store,
                settings_store,
                settings,
                state,
                theme,
                layout,
                renderer,
                icons,
                tray,
                hotkey,
                search_edit,
                rename_edit,
                edit_font,
                edit_bg_brush,
                syncing_search_text: false,
                tab_scroll_x: 0.0,
                grid_scroll_y: 0.0,
                tab_scroll_dir: 0.0,
                hover: HitTarget::None,
                pressed: HitTarget::None,
                drag_mode: DragMode::None,
                drag_indicator: None,
                tracking_mouse: false,
                search_focused: false,
                rename_target: RenameTarget::None,
                committing_rename: false,
                in_tray: false,
                force_exit: false,
                temp_topmost_active: false,
            });

            win.position_search_edit();
            if win.settings.always_on_top {
                set_topmost_no_activate(hwnd, true);
            }

            let raw_ptr = Box::into_raw(win);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);

            // Subclass child EDIT controls for clean keyboard handling
            let prev_search = SetWindowLongPtrW(search_edit, GWLP_WNDPROC, search_edit_proc as *const () as isize);
            ORIG_SEARCH_PROC.with(|c| {
                *c.borrow_mut() = Some(std::mem::transmute::<isize, WNDPROC>(prev_search));
            });
            SetWindowLongPtrW(search_edit, GWLP_USERDATA, raw_ptr as isize);

            let prev_rename = SetWindowLongPtrW(rename_edit, GWLP_WNDPROC, rename_edit_proc as *const () as isize);
            ORIG_RENAME_PROC.with(|c| {
                *c.borrow_mut() = Some(std::mem::transmute::<isize, WNDPROC>(prev_rename));
            });
            SetWindowLongPtrW(rename_edit, GWLP_USERDATA, raw_ptr as isize);

            if let Some(guard) = &single_instance {
                guard.start_activation_listener(hwnd);
            }

            let w_ref = &mut *raw_ptr;
            if w_ref.settings.start_minimized {
                w_ref.in_tray = true;
                w_ref.tray.show();
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
                force_foreground(hwnd);
                w_ref.start_background_probe();
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Reclaim MainWindow cleanly on exit
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(raw_ptr);
            let _ = DeleteObject(boxed.edit_font);
            let _ = DeleteObject(boxed.edit_bg_brush);
            drop(boxed);
            drop(single_instance);
            Ok(())
        }
    }

    fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    fn dip_to_px(&self, dip: f32) -> i32 {
        (dip * self.scale()).round() as i32
    }

    fn px_to_dip(&self, px: i32) -> f32 {
        px as f32 / self.scale()
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.state.status_text = msg.into();
        unsafe {
            if self.state.status_text.is_empty() {
                let _ = KillTimer(self.hwnd, TIMER_STATUS_CLEAR);
            } else {
                let _ = SetTimer(self.hwnd, TIMER_STATUS_CLEAR, 4000, None);
            }
        }
    }

    fn sync_search_edit_visibility(&self) {
        let should_show = self.search_focused || !self.state.filter_text.is_empty();
        unsafe {
            let _ = ShowWindow(self.search_edit, if should_show { SW_SHOW } else { SW_HIDE });
        }
    }

    fn focus_search_edit(&mut self) {
        self.search_focused = true;
        self.sync_search_edit_visibility();
        unsafe {
            let _ = SetFocus(self.search_edit);
            let _ = SendMessageW(self.search_edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
        }
        self.invalidate();
    }

    fn relayout(&mut self) {
        self.layout = compute_layout(
            self.client_w_dip,
            self.client_h_dip,
            &self.state,
            self.tab_scroll_x,
            self.grid_scroll_y,
        );
        self.tab_scroll_x = self.tab_scroll_x.clamp(0.0, self.layout.tab_scroll_max);
        self.grid_scroll_y = self.grid_scroll_y.clamp(0.0, self.layout.grid_scroll_max);
        self.position_search_edit();
        self.reposition_rename_edit();
    }

    fn position_search_edit(&self) {
        let r = self.layout.search_edit_rect;
        unsafe {
            let _ = MoveWindow(
                self.search_edit,
                self.dip_to_px(r.left),
                self.dip_to_px(r.top + 1.0),
                self.dip_to_px(r.width()).max(20),
                self.dip_to_px(r.height() - 1.0).max(16),
                true,
            );
        }
    }

    fn reposition_rename_edit(&self) {
        let rect = match self.rename_target {
            RenameTarget::None => return,
            RenameTarget::Tile(idx) => self.layout.tile_rect_for(idx).map(|t| {
                RectF::new(
                    t.rect.left + 4.0,
                    t.label_rect.top - 1.0,
                    t.rect.right - 4.0,
                    t.label_rect.top + 24.0,
                )
            }),
            RenameTarget::Tab(idx) => self.layout.tab_rect_for(idx).map(|t| {
                RectF::new(
                    t.rect.left + 4.0,
                    t.rect.top + 3.0,
                    t.rect.right - 4.0,
                    t.rect.bottom - 3.0,
                )
            }),
        };
        if let Some(r) = rect {
            unsafe {
                let _ = MoveWindow(
                    self.rename_edit,
                    self.dip_to_px(r.left),
                    self.dip_to_px(r.top),
                    self.dip_to_px(r.width()).max(40),
                    self.dip_to_px(r.height()).max(20),
                    true,
                );
            }
        }
    }

    fn save_config_now(&mut self) {
        let _ = save_config(&mut self.config_store, &self.state.groups);
    }

    fn save_settings_now(&mut self) {
        let _ = save_settings(&mut self.settings_store, &self.settings);
    }

    fn save_geometry_now(&mut self) {
        unsafe {
            if self.in_tray || !IsWindowVisible(self.hwnd).as_bool() {
                return;
            }
            let mut rc = RECT::default();
            if GetWindowRect(self.hwnd, &mut rc).is_ok() {
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                if w >= 400 && h >= 300 {
                    self.settings.window_left = Some(rc.left);
                    self.settings.window_top = Some(rc.top);
                    self.settings.window_width = w;
                    self.settings.window_height = h;
                    self.save_settings_now();
                }
            }
        }
    }

    fn schedule_geometry_save(&self) {
        if self.in_tray {
            return;
        }
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_GEOMETRY_SAVE, 400, None);
        }
    }

    fn start_background_probe(&self) {
        let mut paths: Vec<String> = Vec::new();
        for g in &self.state.groups {
            for item in &g.items {
                paths.push(item.full_path(&self.resolver));
            }
        }
        if paths.is_empty() {
            return;
        }
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::Builder::new()
            .name("sm-probe".into())
            .spawn(move || {
                let mut results = Vec::with_capacity(paths.len());
                for full in paths {
                    let p = Path::new(&full);
                    let is_dir = p.is_dir();
                    let exists = is_dir || p.is_file();
                    results.push((crate::model::normalize_path_key(&full), exists, is_dir));
                }
                let boxed = Box::new(ProbeResult { results });
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_PROBE_DONE,
                        WPARAM(0),
                        LPARAM(Box::into_raw(boxed) as isize),
                    );
                }
            })
            .ok();
    }

    fn apply_theme(&mut self, mode: ThemeMode) {
        self.settings.theme = mode;
        self.theme = Theme::for_mode(mode);
        apply_titlebar_dark_mode(self.hwnd, self.theme.dark);
        unsafe {
            let old = self.edit_bg_brush;
            self.edit_bg_brush = CreateSolidBrush(self.theme.edit_bg_ref);
            let _ = DeleteObject(old);
            let _ = InvalidateRect(self.search_edit, None, true);
            let _ = InvalidateRect(self.rename_edit, None, true);
        }
        self.save_settings_now();
        self.invalidate();
    }

    fn toggle_theme(&mut self) {
        let next = match self.settings.theme {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        };
        self.apply_theme(next);
        self.set_status(if next == ThemeMode::Dark {
            "已切换为深色主题"
        } else {
            "已切换为浅色主题"
        });
        self.invalidate();
    }

    fn toggle_pin(&mut self) {
        self.settings.always_on_top = !self.settings.always_on_top;
        self.temp_topmost_active = false;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TEMP_TOPMOST);
        }
        set_topmost_no_activate(self.hwnd, self.settings.always_on_top);
        self.set_status(if self.settings.always_on_top {
            "已开启窗口置顶"
        } else {
            "已取消窗口置顶"
        });
        self.save_settings_now();
        self.invalidate();
    }

    fn hide_to_tray(&mut self) {
        if self.in_tray {
            return;
        }
        self.cancel_rename();
        self.save_geometry_now();
        self.in_tray = true;
        self.tray.show();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        if !self.settings.has_shown_tray_hint {
            let hk = format_hotkey(self.settings.hotkey_modifiers, self.settings.hotkey_key);
            self.tray.show_balloon(
                "快捷方式管理器",
                &format!("已收进托盘后台运行。单击图标或按 {} 可随时唤起。", hk),
            );
            self.settings.has_shown_tray_hint = true;
            self.save_settings_now();
        }
        // Release GPU render target & trim RAM while residing in tray
        self.renderer.discard_device_resources();
        trim_working_set();
    }

    fn restore_from_tray(&mut self) {
        self.in_tray = false;
        ensure_window_on_screen(self.hwnd);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
        }
        force_foreground(self.hwnd);
        if self.settings.always_on_top {
            set_topmost_no_activate(self.hwnd, true);
        }
        self.invalidate();
    }

    fn exit_app(&mut self) {
        self.force_exit = true;
        self.cancel_rename();
        self.save_geometry_now();
        self.save_config_now();
        self.tray.hide();
        self.hotkey.unregister();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn launch_item(&mut self, item_idx: usize) {
        let Some(item) = self.state.current_group().items.get(item_idx) else {
            return;
        };
        let full = item.full_path(&self.resolver);
        let args = item.arguments.clone();
        let name = item.effective_name();
        self.state.status_text = format!("正在打开 {}...", name);
        self.invalidate();

        open_item_async(self.hwnd, full, args);

        if self.settings.keep_front_after_open && !self.settings.always_on_top {
            self.temp_topmost_active = true;
            set_topmost_no_activate(self.hwnd, true);
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_TEMP_TOPMOST, 4000, None);
            }
        }
    }

    fn import_paths(&mut self, raw_paths: &[String]) {
        if raw_paths.is_empty() {
            return;
        }
        let created = create_import_items(raw_paths, self.state.current_group(), &self.resolver);
        let count = created.len();
        if count == 0 {
            self.state.status_text = "没有可导入的新条目（可能已存在）".into();
            self.invalidate();
            return;
        }
        self.state.current_group_mut().items.extend(created);
        self.save_config_now();
        self.state.status_text = format!("已导入 {} 项", count);
        self.relayout();
        self.invalidate();
    }

    fn clear_search(&mut self) {
        self.state.filter_text.clear();
        self.syncing_search_text = true;
        unsafe {
            let _ = SetWindowTextW(self.search_edit, PCWSTR::null());
        }
        self.syncing_search_text = false;
        self.grid_scroll_y = 0.0;
        self.sync_search_edit_visibility();
        self.relayout();
        self.invalidate();
    }

    fn begin_rename(&mut self, target: RenameTarget) {
        self.cancel_rename();
        let initial = match target {
            RenameTarget::Tile(idx) => self
                .state
                .current_group()
                .items
                .get(idx)
                .map(|i| i.effective_name()),
            RenameTarget::Tab(idx) => self.state.groups.get(idx).map(|g| g.name.clone()),
            RenameTarget::None => None,
        };
        let Some(text) = initial else {
            return;
        };
        self.rename_target = target;
        self.reposition_rename_edit();
        unsafe {
            let w = to_wide_null(&text);
            let _ = SetWindowTextW(self.rename_edit, PCWSTR(w.as_ptr()));
            let _ = ShowWindow(self.rename_edit, SW_SHOW);
            let _ = SetFocus(self.rename_edit);
            let _ = SendMessageW(self.rename_edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
        }
        self.invalidate();
    }

    fn commit_rename(&mut self) {
        if self.rename_target == RenameTarget::None || self.committing_rename {
            return;
        }
        self.committing_rename = true;
        let target = self.rename_target;
        self.rename_target = RenameTarget::None;

        let new_text = unsafe {
            let len = GetWindowTextLengthW(self.rename_edit);
            let mut buf = vec![0u16; (len.max(0) + 1) as usize];
            let n = GetWindowTextW(self.rename_edit, &mut buf);
            let _ = ShowWindow(self.rename_edit, SW_HIDE);
            String::from_utf16_lossy(&buf[..n as usize])
        };

        let trimmed = new_text.trim();
        match target {
            RenameTarget::Tile(idx) => {
                if let Some(item) = self.state.current_group_mut().items.get_mut(idx) {
                    if !trimmed.is_empty() {
                        item.display_name = trimmed.to_string();
                        self.save_config_now();
                        self.state.status_text = format!("已重命名为「{}」", trimmed);
                    }
                }
            }
            RenameTarget::Tab(idx) => {
                if self.state.rename_group(idx, trimmed) {
                    self.save_config_now();
                    self.state.status_text = format!("分组已重命名为「{}」", trimmed);
                }
            }
            RenameTarget::None => {}
        }

        self.committing_rename = false;
        self.relayout();
        self.invalidate();
    }

    fn cancel_rename(&mut self) {
        if self.rename_target == RenameTarget::None {
            return;
        }
        self.rename_target = RenameTarget::None;
        unsafe {
            let _ = ShowWindow(self.rename_edit, SW_HIDE);
            let _ = SetFocus(self.hwnd);
        }
        self.invalidate();
    }

    fn create_new_group(&mut self) {
        let idx = self.state.add_group(None);
        self.grid_scroll_y = 0.0;
        self.save_config_now();
        self.relayout();
        self.tab_scroll_x = self.layout.tab_scroll_max;
        self.relayout();
        self.state.status_text = "已新建分组".into();
        self.begin_rename(RenameTarget::Tab(idx));
    }

    fn delete_group_with_confirm(&mut self, idx: usize) {
        if self.state.groups.len() <= 1 || idx >= self.state.groups.len() {
            self.state.status_text = "至少保留一个分组".into();
            self.invalidate();
            return;
        }
        let g = &self.state.groups[idx];
        if !g.items.is_empty() {
            let msg = to_wide_null(&format!(
                "分组「{}」中有 {} 个快捷方式，删除分组不会删除磁盘文件。\n\n确定删除吗？",
                g.name,
                g.items.len()
            ));
            let title = to_wide_null("删除分组");
            let ans = unsafe {
                MessageBoxW(
                    self.hwnd,
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_OKCANCEL | MB_ICONQUESTION,
                )
            };
            if ans != IDOK {
                return;
            }
        }
        if self.state.remove_group(idx) {
            self.grid_scroll_y = 0.0;
            self.save_config_now();
            self.relayout();
            self.set_status("已删除分组");
            self.invalidate();
        }
    }

    fn cleanup_missing_with_confirm(&mut self) {
        let missing = self
            .state
            .current_group()
            .items
            .iter()
            .filter(|i| !i.exists)
            .count();
        if missing == 0 {
            self.state.status_text = "当前分组没有失效项".into();
            self.invalidate();
            return;
        }
        let msg = to_wide_null(&format!(
            "当前分组中有 {} 个路径已失效，要从列表中移除吗？\n\n不会删除磁盘文件。",
            missing
        ));
        let title = to_wide_null("清理失效项");
        let ans = unsafe {
            MessageBoxW(
                self.hwnd,
                PCWSTR(msg.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OKCANCEL | MB_ICONQUESTION,
            )
        };
        if ans == IDOK {
            self.state.remove_missing_items();
            self.save_config_now();
            self.relayout();
            self.invalidate();
        }
    }

    fn open_settings_dialog(&mut self) {
        if let Some(updated) = show_settings_dialog(self.hwnd, self.dpi, &self.settings) {
            let theme_changed = updated.theme != self.settings.theme;
            let hotkey_changed = updated.hotkey_modifiers != self.settings.hotkey_modifiers
                || updated.hotkey_key != self.settings.hotkey_key;
            let autostart_changed = updated.auto_start != self.settings.auto_start;

            self.settings = updated;
            self.save_settings_now();

            if theme_changed {
                self.apply_theme(self.settings.theme);
            }
            if hotkey_changed {
                self.hotkey
                    .register(self.settings.hotkey_modifiers, self.settings.hotkey_key);
            }
            if autostart_changed {
                let _ = autostart::set_enabled(self.settings.auto_start);
            }
            set_topmost_no_activate(self.hwnd, self.settings.always_on_top);
            self.set_status("设置已保存");
            self.invalidate();
        }
    }

    fn edit_item_path(&mut self, item_idx: usize) {
        let Some(item) = self.state.current_group().items.get(item_idx) else {
            return;
        };
        let init_name = item.display_name.clone();
        let init_path = item.full_path(&self.resolver);
        let init_args = item.arguments.clone();

        if let Some(res) = show_path_edit_dialog(
            self.hwnd,
            self.dpi,
            self.theme.dark,
            &init_name,
            &init_path,
            &init_args,
        ) {
            if let Some(norm) = self.resolver.normalize_user_input(&res.path) {
                let storage_p = self.resolver.to_storage_path(&norm);
                if let Some(item) = self.state.current_group_mut().items.get_mut(item_idx) {
                    item.display_name = res.display_name.trim().to_string();
                    item.path = storage_p;
                    item.arguments = res.arguments.trim().to_string();
                    item.probe_disk(&self.resolver);
                }
                self.save_config_now();
                self.renderer.clear_icon_bitmaps();
                self.icons.clear();
                self.state.status_text = "已更新快捷方式".into();
                self.invalidate();
            }
        }
    }

    fn show_tile_context_menu(&mut self, item_idx: usize, client_x: i32, client_y: i32) {
        if !self.state.selected_items.contains(&item_idx) {
            self.state.selected_items.clear();
            self.state.selected_items.insert(item_idx);
            self.state.anchor_item = Some(item_idx);
            self.invalidate();
        }
        let multi = self.state.selected_items.len() > 1;
        let sel_count = self.state.selected_items.len();

        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let add = |m: HMENU, id: u32, label: &str, enabled: bool| {
                let w = to_wide_null(label);
                let flags = if enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED | MF_DISABLED
                };
                let _ = AppendMenuW(m, flags, id as usize, PCWSTR(w.as_ptr()));
            };

            add(hmenu, CMD_OPEN, "打开", !multi);
            add(hmenu, CMD_REVEAL, "在资源管理器中显示", !multi);
            add(hmenu, CMD_OPEN_PARENT, "打开所在目录", !multi);
            add(hmenu, CMD_COPY_PATH, if multi { "复制所有路径" } else { "复制路径" }, true);
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            add(hmenu, CMD_RENAME_ITEM, "重命名\tF2", !multi);
            add(hmenu, CMD_EDIT_PATH, "编辑路径...", !multi);

            // Submenu: Move to another group
            if self.state.groups.len() > 1 {
                if let Ok(sub) = CreatePopupMenu() {
                    for (gi, g) in self.state.groups.iter().enumerate() {
                        if gi == self.state.selected_group {
                            continue;
                        }
                        let w = to_wide_null(&g.name);
                        let _ = AppendMenuW(
                            sub,
                            MF_STRING,
                            (CMD_MOVE_GROUP_BASE + gi as u32) as usize,
                            PCWSTR(w.as_ptr()),
                        );
                    }
                    let sub_label = to_wide_null("移动到其他分组");
                    let _ = AppendMenuW(hmenu, MF_POPUP, sub.0 as usize, PCWSTR(sub_label.as_ptr()));
                }
            }

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            let rm_label = if multi {
                format!("移除 {} 项\tDel", sel_count)
            } else {
                "移除\tDel".into()
            };
            add(hmenu, CMD_REMOVE_ITEM, &rm_label, true);

            let mut pt = POINT {
                x: client_x,
                y: client_y,
            };
            let _ = ClientToScreen(self.hwnd, &mut pt);
            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);

            let id = cmd.0 as u32;
            if id == 0 {
                return;
            }
            match id {
                CMD_OPEN => self.launch_item(item_idx),
                CMD_REVEAL => {
                    if let Some(it) = self.state.current_group().items.get(item_idx) {
                        reveal_in_explorer_async(it.full_path(&self.resolver));
                    }
                }
                CMD_OPEN_PARENT => {
                    if let Some(it) = self.state.current_group().items.get(item_idx) {
                        open_parent_dir_async(it.full_path(&self.resolver));
                    }
                }
                CMD_COPY_PATH => {
                    let mut indices: Vec<usize> = self.state.selected_items.iter().copied().collect();
                    indices.sort_unstable();
                    let lines: Vec<String> = indices
                        .into_iter()
                        .filter_map(|i| self.state.current_group().items.get(i))
                        .map(|it| it.full_path(&self.resolver))
                        .collect();
                    if copy_text_to_clipboard(self.hwnd, &lines.join("\r\n")) {
                        self.state.status_text = if lines.len() > 1 {
                            format!("已复制 {} 个路径", lines.len())
                        } else {
                            "已复制路径".into()
                        };
                        self.invalidate();
                    }
                }
                CMD_RENAME_ITEM => self.begin_rename(RenameTarget::Tile(item_idx)),
                CMD_EDIT_PATH => self.edit_item_path(item_idx),
                CMD_REMOVE_ITEM => {
                    let indices: Vec<usize> = self.state.selected_items.iter().copied().collect();
                    self.state.remove_items(&indices);
                    self.save_config_now();
                    self.relayout();
                    self.invalidate();
                }
                x if x >= CMD_MOVE_GROUP_BASE => {
                    let target_g = (x - CMD_MOVE_GROUP_BASE) as usize;
                    let indices: Vec<usize> = self.state.selected_items.iter().copied().collect();
                    self.state
                        .move_items_to_group(&indices, target_g, &self.resolver);
                    self.save_config_now();
                    self.relayout();
                    self.invalidate();
                }
                _ => {}
            }
        }
    }

    fn show_tab_context_menu(&mut self, group_idx: Option<usize>, client_x: i32, client_y: i32) {
        if let Some(gi) = group_idx {
            self.state.select_group(gi);
            self.grid_scroll_y = 0.0;
            self.relayout();
            self.invalidate();
        }
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let add = |id: u32, label: &str, enabled: bool| {
                let w = to_wide_null(label);
                let flags = if enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED | MF_DISABLED
                };
                let _ = AppendMenuW(hmenu, flags, id as usize, PCWSTR(w.as_ptr()));
            };

            add(CMD_TAB_NEW, "新建分组\tCtrl+T", true);
            if let Some(gi) = group_idx {
                add(CMD_TAB_RENAME, "重命名分组", true);
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                add(CMD_TAB_DELETE, "删除分组", self.state.groups.len() > 1);
                let _ = gi;
            }

            let mut pt = POINT {
                x: client_x,
                y: client_y,
            };
            let _ = ClientToScreen(self.hwnd, &mut pt);
            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);

            match cmd.0 as u32 {
                CMD_TAB_NEW => self.create_new_group(),
                CMD_TAB_RENAME => {
                    if let Some(gi) = group_idx {
                        self.begin_rename(RenameTarget::Tab(gi));
                    }
                }
                CMD_TAB_DELETE => {
                    if let Some(gi) = group_idx {
                        self.delete_group_with_confirm(gi);
                    }
                }
                _ => {}
            }
        }
    }

    fn show_empty_context_menu(&mut self, client_x: i32, client_y: i32) {
        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let add = |id: u32, label: &str| {
                let w = to_wide_null(label);
                let _ = AppendMenuW(hmenu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
            };

            add(CMD_EMPTY_IMPORT_FILES, "导入文件...");
            add(CMD_EMPTY_IMPORT_DIR, "导入文件夹...");
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            add(CMD_EMPTY_REFRESH_ICONS, "刷新图标与路径状态");
            add(CMD_EMPTY_CLEANUP, "清理失效项");
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            add(CMD_EMPTY_SETTINGS, "设置...");

            let mut pt = POINT {
                x: client_x,
                y: client_y,
            };
            let _ = ClientToScreen(self.hwnd, &mut pt);
            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);

            match cmd.0 as u32 {
                CMD_EMPTY_IMPORT_FILES => {
                    let paths = pick_paths_dialog(self.hwnd, false);
                    self.import_paths(&paths);
                }
                CMD_EMPTY_IMPORT_DIR => {
                    let paths = pick_paths_dialog(self.hwnd, true);
                    self.import_paths(&paths);
                }
                CMD_EMPTY_REFRESH_ICONS => {
                    self.icons.clear();
                    self.renderer.clear_icon_bitmaps();
                    self.start_background_probe();
                    self.state.status_text = "正在刷新图标与路径状态...".into();
                    self.invalidate();
                }
                CMD_EMPTY_CLEANUP => self.cleanup_missing_with_confirm(),
                CMD_EMPTY_SETTINGS => self.open_settings_dialog(),
                _ => {}
            }
        }
    }

    fn render_now(&mut self) {
        let view = RenderViewState {
            hover: self.hover,
            pressed: self.pressed,
            drag_indicator: self.drag_indicator,
            dragging_tile: match self.drag_mode {
                DragMode::DraggingTile { item_idx } => Some(item_idx),
                _ => None,
            },
            dragging_tab: match self.drag_mode {
                DragMode::DraggingTab { group_idx } => Some(group_idx),
                _ => None,
            },
            external_drop_active: false,
            search_focused: self.search_focused,
            renaming_tile: match self.rename_target {
                RenameTarget::Tile(i) => Some(i),
                _ => None,
            },
            renaming_tab: match self.rename_target {
                RenameTarget::Tab(i) => Some(i),
                _ => None,
            },
            hotkey_registered: self.hotkey.is_registered(),
        };
        self.renderer.render(
            self.hwnd,
            self.dpi,
            &self.theme,
            &self.layout,
            &self.state,
            &self.settings,
            &view,
            &self.resolver,
            &self.icons,
        );
    }

    fn handle_key_down(&mut self, vk: u32) -> bool {
        let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };

        if ctrl {
            match vk {
                0x46 => {
                    // Ctrl+F -> focus search
                    self.focus_search_edit();
                    return true;
                }
                0x54 => {
                    // Ctrl+T -> new group
                    self.create_new_group();
                    return true;
                }
                0x5A => {
                    // Ctrl+Z -> undo remove
                    if self.state.undo_last_remove() {
                        self.save_config_now();
                        self.relayout();
                        self.invalidate();
                    }
                    return true;
                }
                0x57 => {
                    // Ctrl+W -> minimize
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                    }
                    return true;
                }
                0x51 => {
                    // Ctrl+Q -> quit
                    self.exit_app();
                    return true;
                }
                _ => {}
            }
        }

        match vk {
            x if x == VK_ESCAPE.0 as u32 => {
                if self.rename_target != RenameTarget::None {
                    self.cancel_rename();
                } else if !self.state.filter_text.is_empty() {
                    self.clear_search();
                } else {
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                    }
                }
                true
            }
            x if x == VK_DELETE.0 as u32 => {
                if !self.state.selected_items.is_empty() {
                    let indices: Vec<usize> = self.state.selected_items.iter().copied().collect();
                    self.state.remove_items(&indices);
                    self.save_config_now();
                    self.relayout();
                    self.invalidate();
                    return true;
                }
                false
            }
            x if x == VK_F2.0 as u32 => {
                if let Some(idx) = self.state.primary_selected_item() {
                    self.begin_rename(RenameTarget::Tile(idx));
                    return true;
                }
                false
            }
            x if x == VK_RETURN.0 as u32 => {
                if let Some(idx) = self.state.primary_selected_item() {
                    self.launch_item(idx);
                    return true;
                }
                false
            }
            x if x == VK_LEFT.0 as u32
                || x == VK_RIGHT.0 as u32
                || x == VK_UP.0 as u32
                || x == VK_DOWN.0 as u32 =>
            {
                self.navigate_grid(x);
                true
            }
            _ => false,
        }
    }

    fn navigate_grid(&mut self, vk: u32) {
        let vis = self.state.filtered_indices();
        if vis.is_empty() {
            return;
        }
        let cols = self.layout.grid_cols.max(1);
        let cur_pos = self
            .state
            .primary_selected_item()
            .and_then(|id| vis.iter().position(|&x| x == id));

        let next_pos = match cur_pos {
            None => 0,
            Some(p) => {
                if vk == VK_LEFT.0 as u32 {
                    p.saturating_sub(1)
                } else if vk == VK_RIGHT.0 as u32 {
                    (p + 1).min(vis.len() - 1)
                } else if vk == VK_UP.0 as u32 {
                    p.saturating_sub(cols)
                } else {
                    (p + cols).min(vis.len() - 1)
                }
            }
        };

        let target_id = vis[next_pos];
        self.state.selected_items.clear();
        self.state.selected_items.insert(target_id);
        self.state.anchor_item = Some(target_id);

        if let Some(tile) = self.layout.tile_rect_for(target_id) {
            let vp = self.layout.grid_viewport;
            if tile.rect.top < vp.top + 6.0 {
                self.grid_scroll_y =
                    (self.grid_scroll_y - (vp.top + 10.0 - tile.rect.top)).max(0.0);
                self.relayout();
            } else if tile.rect.bottom > vp.bottom - 6.0 {
                self.grid_scroll_y = (self.grid_scroll_y + (tile.rect.bottom - vp.bottom + 10.0))
                    .min(self.layout.grid_scroll_max);
                self.relayout();
            }
        }
        self.invalidate();
    }

    fn on_message(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_ERASEBKGND => Some(LRESULT(1)),

            WM_PAINT => {
                unsafe {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(self.hwnd, &mut ps);
                    self.render_now();
                    let _ = EndPaint(self.hwnd, &ps);
                }
                Some(LRESULT(0))
            }

            WM_SIZE => {
                let w_px = (lparam.0 & 0xFFFF) as u32;
                let h_px = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w_px > 0 && h_px > 0 {
                    self.client_w_dip = w_px as f32 / self.scale();
                    self.client_h_dip = h_px as f32 / self.scale();
                    self.renderer.resize(w_px, h_px, self.dpi);
                    self.relayout();
                    self.schedule_geometry_save();
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_MOVE => {
                self.schedule_geometry_save();
                Some(LRESULT(0))
            }

            WM_DPICHANGED => {
                let new_dpi = (wparam.0 & 0xFFFF) as f32;
                if new_dpi >= 96.0 {
                    self.dpi = new_dpi;
                    unsafe {
                        let old_font = self.edit_font;
                        self.edit_font = create_edit_font(self.dpi);
                        let _ = SendMessageW(
                            self.search_edit,
                            WM_SETFONT,
                            WPARAM(self.edit_font.0 as usize),
                            LPARAM(1),
                        );
                        let _ = SendMessageW(
                            self.rename_edit,
                            WM_SETFONT,
                            WPARAM(self.edit_font.0 as usize),
                            LPARAM(1),
                        );
                        let _ = DeleteObject(old_font);

                        let suggested = *(lparam.0 as *const RECT);
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND::default(),
                            suggested.left,
                            suggested.top,
                            suggested.right - suggested.left,
                            suggested.bottom - suggested.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    self.renderer.clear_icon_bitmaps();
                    self.relayout();
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_GETMINMAXINFO => {
                unsafe {
                    let info = &mut *(lparam.0 as *mut MINMAXINFO);
                    info.ptMinTrackSize.x = self.dip_to_px(520.0);
                    info.ptMinTrackSize.y = self.dip_to_px(400.0);
                }
                Some(LRESULT(0))
            }

            WM_SYSCOMMAND => {
                if (wparam.0 & 0xFFF0) == SC_MAXIMIZE as usize {
                    return Some(LRESULT(0));
                }
                None
            }

            WM_NCLBUTTONDBLCLK => {
                if wparam.0 == HTCAPTION as usize {
                    return Some(LRESULT(0));
                }
                None
            }

            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as isize as *mut _);
                unsafe {
                    SetTextColor(hdc, self.theme.edit_text_ref);
                    SetBkColor(hdc, self.theme.edit_bg_ref);
                }
                Some(LRESULT(self.edit_bg_brush.0 as isize))
            }

            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as i32;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if id == ID_SEARCH_EDIT {
                    match code {
                        EN_CHANGE if !self.syncing_search_text => {
                            let text = unsafe {
                                let len = GetWindowTextLengthW(self.search_edit);
                                let mut buf = vec![0u16; (len.max(0) + 1) as usize];
                                let n = GetWindowTextW(self.search_edit, &mut buf);
                                String::from_utf16_lossy(&buf[..n as usize])
                            };
                            self.state.filter_text = text;
                            self.grid_scroll_y = 0.0;
                            self.relayout();
                            self.invalidate();
                        }
                        EN_SETFOCUS => {
                            self.search_focused = true;
                            self.sync_search_edit_visibility();
                            self.invalidate();
                        }
                        EN_KILLFOCUS => {
                            self.search_focused = false;
                            self.sync_search_edit_visibility();
                            self.invalidate();
                        }
                        _ => {}
                    }
                    return Some(LRESULT(0));
                }
                if id == ID_RENAME_EDIT && code == EN_KILLFOCUS {
                    self.commit_rename();
                    return Some(LRESULT(0));
                }
                None
            }

            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == 1 {
                    // HTCLIENT
                    let idc = if self.hover == HitTarget::SearchPill {
                        IDC_IBEAM
                    } else if matches!(
                        self.hover,
                        HitTarget::Tab(_)
                            | HitTarget::TabScrollLeft
                            | HitTarget::TabScrollRight
                            | HitTarget::NewGroupBtn
                            | HitTarget::PinBtn
                            | HitTarget::ThemeBtn
                            | HitTarget::SettingsBtn
                            | HitTarget::SearchClearBtn
                            | HitTarget::Tile(_)
                            | HitTarget::ImportFilesBtn
                            | HitTarget::ImportFolderBtn
                            | HitTarget::CleanupMissingBtn
                    ) {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    };
                    unsafe {
                        if let Ok(cur) = LoadCursorW(HINSTANCE::default(), idc) {
                            SetCursor(cur);
                        }
                    }
                    return Some(LRESULT(1));
                }
                None
            }

            WM_MOUSEMOVE => {
                let x = self.px_to_dip((lparam.0 & 0xFFFF) as i16 as i32);
                let y = self.px_to_dip(((lparam.0 >> 16) & 0xFFFF) as i16 as i32);

                if !self.tracking_mouse {
                    self.tracking_mouse = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }

                match self.drag_mode {
                    DragMode::Scrollbar {
                        start_y,
                        start_scroll,
                    } => {
                        if let (Some(track), Some(thumb)) =
                            (self.layout.scrollbar_track, self.layout.scrollbar_thumb)
                        {
                            let max_travel = (track.height() - thumb.height()).max(1.0);
                            let dy = y - start_y;
                            let delta_scroll = (dy / max_travel) * self.layout.grid_scroll_max;
                            self.grid_scroll_y =
                                (start_scroll + delta_scroll).clamp(0.0, self.layout.grid_scroll_max);
                            self.relayout();
                            self.invalidate();
                        }
                        return Some(LRESULT(0));
                    }
                    DragMode::PendingTile {
                        item_idx,
                        start_x,
                        start_y,
                    } => {
                        if !self.state.has_active_filter()
                            && ((x - start_x).abs() > 6.0 || (y - start_y).abs() > 6.0)
                        {
                            self.drag_mode = DragMode::DraggingTile { item_idx };
                            unsafe {
                                SetCapture(self.hwnd);
                            }
                        }
                    }
                    DragMode::DraggingTile { item_idx } => {
                        let mut indicator = None;
                        if self.layout.grid_viewport.contains(x, y) {
                            for tile in &self.layout.tiles {
                                if tile.rect.contains(x, y) && tile.item_idx != item_idx {
                                    let after = x >= tile.rect.center_x();
                                    indicator = Some(DragIndicator::Tile {
                                        item_idx: tile.item_idx,
                                        insert_after: after,
                                    });
                                    break;
                                }
                            }
                        }
                        self.drag_indicator = indicator;
                        self.invalidate();
                        return Some(LRESULT(0));
                    }
                    DragMode::PendingTab {
                        group_idx,
                        start_x,
                        start_y,
                    } => {
                        if (x - start_x).abs() > 6.0 || (y - start_y).abs() > 6.0 {
                            self.drag_mode = DragMode::DraggingTab { group_idx };
                            unsafe {
                                SetCapture(self.hwnd);
                            }
                        }
                    }
                    DragMode::DraggingTab { group_idx } => {
                        let mut indicator = None;
                        if self.layout.tab_viewport.contains(x, y) {
                            let mut hit_any = false;
                            for tab in &self.layout.tabs {
                                if tab.rect.contains(x, y) {
                                    hit_any = true;
                                    if tab.group_idx != group_idx {
                                        indicator = Some(DragIndicator::Tab {
                                            group_idx: tab.group_idx,
                                            insert_after: x >= tab.rect.center_x(),
                                        });
                                    }
                                    break;
                                }
                            }
                            if !hit_any {
                                indicator = Some(DragIndicator::TabEnd);
                            }
                        }
                        self.drag_indicator = indicator;
                        self.invalidate();
                        return Some(LRESULT(0));
                    }
                    DragMode::None => {}
                }

                let hit = self.layout.hit_test(x, y);
                if hit != self.hover {
                    self.hover = hit;
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_MOUSELEAVE => {
                self.tracking_mouse = false;
                if self.hover != HitTarget::None {
                    self.hover = HitTarget::None;
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_LBUTTONDOWN => {
                if self.rename_target != RenameTarget::None {
                    self.commit_rename();
                }
                unsafe {
                    let _ = SetFocus(self.hwnd);
                }

                let x = self.px_to_dip((lparam.0 & 0xFFFF) as i16 as i32);
                let y = self.px_to_dip(((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
                let hit = self.layout.hit_test(x, y);
                self.pressed = hit;

                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };

                match hit {
                    HitTarget::Tab(idx) => {
                        self.state.select_group(idx);
                        self.grid_scroll_y = 0.0;
                        self.relayout();
                        self.drag_mode = DragMode::PendingTab {
                            group_idx: idx,
                            start_x: x,
                            start_y: y,
                        };
                        self.invalidate();
                    }
                    HitTarget::Tile(idx) => {
                        let vis = self.state.filtered_indices();
                        self.state.handle_item_click(idx, ctrl, shift, &vis);
                        self.drag_mode = DragMode::PendingTile {
                            item_idx: idx,
                            start_x: x,
                            start_y: y,
                        };
                        self.invalidate();
                    }
                    HitTarget::GridEmpty => {
                        if !self.state.selected_items.is_empty() {
                            self.state.selected_items.clear();
                            self.state.anchor_item = None;
                            self.invalidate();
                        }
                    }
                    HitTarget::ScrollbarThumb => {
                        self.drag_mode = DragMode::Scrollbar {
                            start_y: y,
                            start_scroll: self.grid_scroll_y,
                        };
                        unsafe {
                            SetCapture(self.hwnd);
                        }
                    }
                    HitTarget::ScrollbarTrack => {
                        if let (Some(track), Some(thumb)) =
                            (self.layout.scrollbar_track, self.layout.scrollbar_thumb)
                        {
                            let ratio = ((y - track.top - thumb.height() * 0.5)
                                / (track.height() - thumb.height()).max(1.0))
                            .clamp(0.0, 1.0);
                            self.grid_scroll_y = ratio * self.layout.grid_scroll_max;
                            self.relayout();
                            self.invalidate();
                        }
                    }
                    HitTarget::TabScrollLeft => {
                        self.tab_scroll_dir = -1.0;
                        self.scroll_tabs(-90.0);
                        unsafe {
                            let _ = SetTimer(self.hwnd, TIMER_TAB_SCROLL, 80, None);
                        }
                    }
                    HitTarget::TabScrollRight => {
                        self.tab_scroll_dir = 1.0;
                        self.scroll_tabs(90.0);
                        unsafe {
                            let _ = SetTimer(self.hwnd, TIMER_TAB_SCROLL, 80, None);
                        }
                    }
                    HitTarget::NewGroupBtn => self.create_new_group(),
                    HitTarget::PinBtn => self.toggle_pin(),
                    HitTarget::ThemeBtn => self.toggle_theme(),
                    HitTarget::SettingsBtn => self.open_settings_dialog(),
                    HitTarget::SearchPill => self.focus_search_edit(),
                    HitTarget::SearchClearBtn => self.clear_search(),
                    HitTarget::ImportFilesBtn => {
                        let paths = pick_paths_dialog(self.hwnd, false);
                        self.import_paths(&paths);
                    }
                    HitTarget::ImportFolderBtn => {
                        let paths = pick_paths_dialog(self.hwnd, true);
                        self.import_paths(&paths);
                    }
                    HitTarget::CleanupMissingBtn => self.cleanup_missing_with_confirm(),
                    _ => {}
                }
                Some(LRESULT(0))
            }

            WM_LBUTTONUP => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_TAB_SCROLL);
                }
                self.tab_scroll_dir = 0.0;

                match self.drag_mode {
                    DragMode::DraggingTile { item_idx } => {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        if let Some(DragIndicator::Tile {
                            item_idx: target,
                            insert_after,
                        }) = self.drag_indicator
                        {
                            if self.state.reorder_item(item_idx, target, insert_after) {
                                self.save_config_now();
                                self.state.status_text = "已调整排序".into();
                            }
                        }
                        self.drag_mode = DragMode::None;
                        self.drag_indicator = None;
                        self.relayout();
                        self.invalidate();
                    }
                    DragMode::DraggingTab { group_idx } => {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        let moved = match self.drag_indicator {
                            Some(DragIndicator::Tab {
                                group_idx: target,
                                insert_after,
                            }) => self.state.move_group(group_idx, target, insert_after),
                            Some(DragIndicator::TabEnd) => self.state.move_group_to_end(group_idx),
                            _ => false,
                        };
                        if moved {
                            self.save_config_now();
                            self.state.status_text = "已调整分组顺序".into();
                        }
                        self.drag_mode = DragMode::None;
                        self.drag_indicator = None;
                        self.relayout();
                        self.invalidate();
                    }
                    DragMode::Scrollbar { .. } => {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        self.drag_mode = DragMode::None;
                    }
                    _ => {
                        self.drag_mode = DragMode::None;
                        self.drag_indicator = None;
                    }
                }
                self.pressed = HitTarget::None;
                Some(LRESULT(0))
            }

            WM_LBUTTONDBLCLK => {
                let x = self.px_to_dip((lparam.0 & 0xFFFF) as i16 as i32);
                let y = self.px_to_dip(((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
                match self.layout.hit_test(x, y) {
                    HitTarget::Tile(idx) => self.launch_item(idx),
                    HitTarget::Tab(idx) => self.begin_rename(RenameTarget::Tab(idx)),
                    _ => {}
                }
                Some(LRESULT(0))
            }

            WM_RBUTTONUP => {
                let cx = (lparam.0 & 0xFFFF) as i16 as i32;
                let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let x = self.px_to_dip(cx);
                let y = self.px_to_dip(cy);
                match self.layout.hit_test(x, y) {
                    HitTarget::Tile(idx) => self.show_tile_context_menu(idx, cx, cy),
                    HitTarget::Tab(idx) => self.show_tab_context_menu(Some(idx), cx, cy),
                    HitTarget::TabBarEmpty => self.show_tab_context_menu(None, cx, cy),
                    HitTarget::GridEmpty => self.show_empty_context_menu(cx, cy),
                    _ => {}
                }
                Some(LRESULT(0))
            }

            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                let mut pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt);
                }
                let y = self.px_to_dip(pt.y);
                if y <= self.layout.header_rect.bottom && self.layout.tabs_overflow {
                    self.scroll_tabs(-delta * 64.0);
                } else if self.layout.grid_scroll_max > 0.0 {
                    self.grid_scroll_y = (self.grid_scroll_y - delta * 68.0)
                        .clamp(0.0, self.layout.grid_scroll_max);
                    self.relayout();
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as isize as *mut _);
                let mut dropped = Vec::new();
                unsafe {
                    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, None);
                        if len > 0 {
                            let mut buf = vec![0u16; (len + 1) as usize];
                            let n = DragQueryFileW(hdrop, i, Some(&mut buf));
                            dropped.push(String::from_utf16_lossy(&buf[..n as usize]));
                        }
                    }
                    DragFinish(hdrop);
                }
                self.import_paths(&dropped);
                Some(LRESULT(0))
            }

            WM_KEYDOWN => {
                if self.handle_key_down(wparam.0 as u32) {
                    return Some(LRESULT(0));
                }
                None
            }

            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_ID {
                    if self.in_tray || unsafe { !IsWindowVisible(self.hwnd).as_bool() } {
                        self.restore_from_tray();
                    } else {
                        force_foreground(self.hwnd);
                    }
                }
                Some(LRESULT(0))
            }

            WM_APP_ACTIVATE => {
                self.restore_from_tray();
                Some(LRESULT(0))
            }

            WM_APP_ICON_READY => {
                if !self.in_tray {
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_APP_OPEN_RESULT => {
                let ptr = lparam.0 as *mut Option<String>;
                if !ptr.is_null() {
                    let err = unsafe { *Box::from_raw(ptr) };
                    if let Some(msg) = err {
                        self.state.status_text = msg;
                    } else {
                        self.state.status_text.clear();
                    }
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_APP_PROBE_DONE => {
                let ptr = lparam.0 as *mut ProbeResult;
                if !ptr.is_null() {
                    let probe = unsafe { *Box::from_raw(ptr) };
                    let mut map = std::collections::HashMap::with_capacity(probe.results.len());
                    for (k, exists, is_dir) in probe.results {
                        map.insert(k, (exists, is_dir));
                    }
                    for g in &mut self.state.groups {
                        for item in &mut g.items {
                            let key = item.path_key(&self.resolver);
                            if let Some(&(exists, is_dir)) = map.get(&key) {
                                item.exists = exists;
                                item.is_directory = is_dir;
                            }
                        }
                    }
                    self.invalidate();
                }
                Some(LRESULT(0))
            }

            WM_APP_TRAY => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                match ev {
                    WM_LBUTTONUP | WM_MBUTTONUP => self.restore_from_tray(),
                    WM_RBUTTONUP => {
                        if let Some(cmd) = self.tray.show_context_menu() {
                            match cmd {
                                TRAY_CMD_SHOW => self.restore_from_tray(),
                                TRAY_CMD_SETTINGS => {
                                    if self.in_tray {
                                        self.restore_from_tray();
                                    }
                                    self.open_settings_dialog();
                                }
                                TRAY_CMD_EXIT => self.exit_app(),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }

            WM_TIMER => {
                match wparam.0 {
                    TIMER_GEOMETRY_SAVE => {
                        unsafe {
                            let _ = KillTimer(self.hwnd, TIMER_GEOMETRY_SAVE);
                        }
                        self.save_geometry_now();
                    }
                    TIMER_TEMP_TOPMOST => {
                        unsafe {
                            let _ = KillTimer(self.hwnd, TIMER_TEMP_TOPMOST);
                        }
                        if self.temp_topmost_active {
                            self.temp_topmost_active = false;
                            if !self.settings.always_on_top {
                                set_topmost_no_activate(self.hwnd, false);
                            }
                        }
                    }
                    TIMER_TAB_SCROLL => {
                        if self.tab_scroll_dir != 0.0 {
                            self.scroll_tabs(self.tab_scroll_dir * 45.0);
                        }
                    }
                    TIMER_STATUS_CLEAR => {
                        unsafe {
                            let _ = KillTimer(self.hwnd, TIMER_STATUS_CLEAR);
                        }
                        if !self.state.status_text.is_empty() {
                            self.state.status_text.clear();
                            self.invalidate();
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }

            WM_CLOSE => {
                if self.settings.close_to_tray && !self.force_exit {
                    self.hide_to_tray();
                } else {
                    self.exit_app();
                }
                Some(LRESULT(0))
            }

            WM_DESTROY => {
                self.tray.hide();
                self.hotkey.unregister();
                unsafe {
                    PostQuitMessage(0);
                }
                Some(LRESULT(0))
            }

            _ => None,
        }
    }

    fn scroll_tabs(&mut self, delta: f32) {
        self.tab_scroll_x = (self.tab_scroll_x + delta).clamp(0.0, self.layout.tab_scroll_max);
        self.relayout();
        self.invalidate();
    }
}

unsafe fn create_edit_font(dpi: f32) -> HFONT {
    let height = -((9.5 * dpi / 72.0).round() as i32);
    let face = to_wide_null("Microsoft YaHei UI");
    CreateFontW(
        height,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        0,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(face.as_ptr()),
    )
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MainWindow;
    if !ptr.is_null() {
        let win = &mut *ptr;
        if let Some(res) = win.on_message(msg, wparam, lparam) {
            return res;
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn search_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MainWindow;
    if !ptr.is_null() {
        let win = &mut *ptr;
        if msg == WM_KEYDOWN {
            let vk = wparam.0 as u32;
            if vk == VK_ESCAPE.0 as u32 {
                if !win.state.filter_text.is_empty() {
                    win.clear_search();
                } else {
                    let _ = SetFocus(win.hwnd);
                }
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 as u32 {
                let vis = win.state.filtered_indices();
                if let Some(&first) = vis.first() {
                    win.launch_item(first);
                }
                return LRESULT(0);
            }
        }
        if msg == WM_CHAR && (wparam.0 == 27 || wparam.0 == 13) {
            // Suppress system beep on Esc/Enter inside single-line EDIT
            return LRESULT(0);
        }
    }
    let orig = ORIG_SEARCH_PROC.with(|c| *c.borrow());
    if let Some(p) = orig {
        CallWindowProcW(p, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn rename_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MainWindow;
    if !ptr.is_null() {
        let win = &mut *ptr;
        if msg == WM_KEYDOWN {
            let vk = wparam.0 as u32;
            if vk == VK_RETURN.0 as u32 {
                win.commit_rename();
                return LRESULT(0);
            }
            if vk == VK_ESCAPE.0 as u32 {
                win.cancel_rename();
                return LRESULT(0);
            }
        }
        if msg == WM_CHAR && (wparam.0 == 27 || wparam.0 == 13) {
            return LRESULT(0);
        }
    }
    let orig = ORIG_RENAME_PROC.with(|c| *c.borrow());
    if let Some(p) = orig {
        CallWindowProcW(p, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
