use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint,
    InvalidateRect, SetBkColor, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F2, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindow, IsWindowVisible, KillTimer,
    LoadCursorW, MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TrackPopupMenuEx, TranslateMessage, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC,
    HMENU, HTCAPTION, IDC_ARROW, IDC_HAND, IDC_IBEAM, IDOK, MB_ICONQUESTION, MB_OKCANCEL,
    MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, SC_MAXIMIZE,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_NCDESTROY, WM_NCLBUTTONDBLCLK,
    WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFONT, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WNDCLASSEXW, WNDPROC, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use crate::model::{AppSettings, AppState, ThemeMode};
use crate::storage::{save_config, save_settings, PathResolver, PortableStore};
use crate::ui::dialogs::{show_path_edit_dialog, show_settings_dialog};
use crate::ui::layout::{compute_layout, HitTarget, RectF, UiLayout, TILE_GAP};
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
    results: Vec<(String, bool, bool)>,
}

/// Actions that invoke modal/re-entrant Win32 APIs and must run AFTER dropping `RefMut<MainWindow>`.
enum DeferredAction {
    None,
    OpenSettings,
    EditItemPath(usize),
    ImportDialog { folders: bool },
    CleanupMissingConfirm,
    ShowTileMenu { item_idx: usize, cx: i32, cy: i32 },
    ShowTabMenu { group_idx: Option<usize>, cx: i32, cy: i32 },
    ShowEmptyMenu { cx: i32, cy: i32 },
    ShowTrayMenu,
    HideToTray,
    RestoreFromTray,
    ExitApp,
    FocusSearch,
    ClearSearchText,
    BeginRename { target: RenameTarget, text: String },
    CommitRename { restore_focus: bool },
    CancelRename,
    ApplyDpiWindowPos(RECT),
}

/// RAII wrapper for Win32 `HFONT` so early-return error paths never leak GDI handles.
struct OwnedFont(HFONT);
impl Drop for OwnedFont {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

/// RAII wrapper for Win32 `HBRUSH` so early-return error paths never leak GDI handles.
struct OwnedBrush(HBRUSH);
impl Drop for OwnedBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

thread_local! {
    static ORIG_SEARCH_PROC: RefCell<Option<WNDPROC>> = const { RefCell::new(None) };
    static ORIG_RENAME_PROC: RefCell<Option<WNDPROC>> = const { RefCell::new(None) };
}

/// Shared non-aliasing context stored in `GWLP_USERDATA` via `Rc<WindowCtx>`.
struct WindowCtx {
    hwnd: HWND,
    search_edit: HWND,
    rename_edit: HWND,
    taskbar_created_msg: u32,
    active_modal: Cell<HWND>,
    modal_busy: Cell<bool>,
    // Lock-free cells for WM_CTLCOLOREDIT so synchronous child paint never re-borrows `inner`
    edit_text_ref: Cell<COLORREF>,
    edit_bg_ref: Cell<COLORREF>,
    edit_bg_brush: Cell<HBRUSH>,
    inner: RefCell<MainWindow>,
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
    edit_font: OwnedFont,
    _edit_bg_brush: OwnedBrush,
    syncing_search_text: bool,

    // Safe lock-protected queues replacing raw Box::into_raw over PostMessageW
    open_results: Arc<Mutex<VecDeque<Option<String>>>>,
    probe_results: Arc<Mutex<VecDeque<ProbeResult>>>,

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
    has_probed: bool,
}

impl MainWindow {
    pub fn run(
        resolver: PathResolver,
        config_store: PortableStore,
        settings_store: PortableStore,
        settings: AppSettings,
        state: AppState,
        mut single_instance: Option<SingleInstanceGuard>,
    ) -> windows::core::Result<()> {
        unsafe {
            let hinst = HINSTANCE(GetModuleHandleW(PCWSTR::null())?.0);
            let class_name = to_wide_null("ShortcutManagerRs_MainWindow");
            let app_icon = load_app_icon(32);
            let app_icon_sm = load_app_icon(16);
            let tb_msg_w = to_wide_null("TaskbarCreated");
            let taskbar_created_msg = RegisterWindowMessageW(PCWSTR(tb_msg_w.as_ptr()));

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(main_wnd_proc),
                hInstance: hinst,
                hIcon: app_icon,
                hIconSm: app_icon_sm,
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

            // RAII guard ensures `hwnd` is destroyed if any later initialization step fails
            struct HwndGuard(HWND);
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0.is_invalid() {
                        unsafe {
                            if IsWindow(self.0).as_bool() {
                                let _ = DestroyWindow(self.0);
                            }
                        }
                    }
                }
            }
            let _hwnd_guard = HwndGuard(hwnd);

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            // Always convert saved DIP width/height to physical pixels for the current monitor DPI
            let w_px = (settings.window_width.max(520) as f32 * scale).round() as i32;
            let h_px = (settings.window_height.max(400) as f32 * scale).round() as i32;
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                w_px,
                h_px,
                SWP_NOZORDER | SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE,
            );
            if settings.window_left.is_none() || settings.window_top.is_none() {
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
            // Avoid unnecessary HKCU\Run registry writes when autostart is disabled and already absent
            if settings.auto_start || autostart::is_enabled() {
                let _ = autostart::set_enabled(settings.auto_start);
            }

            let edit_font = OwnedFont(create_edit_font(dpi));
            let raw_bg_brush = CreateSolidBrush(theme.edit_bg_ref);
            let edit_bg_brush = OwnedBrush(raw_bg_brush);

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
            let _ = SendMessageW(
                search_edit,
                WM_SETFONT,
                WPARAM(edit_font.0 .0 as usize),
                LPARAM(1),
            );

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
            let _ = SendMessageW(
                rename_edit,
                WM_SETFONT,
                WPARAM(edit_font.0 .0 as usize),
                LPARAM(1),
            );

            let layout = compute_layout(client_w_dip, client_h_dip, &state, 0.0, 0.0);
            let always_on_top = settings.always_on_top;
            let start_minimized = settings.start_minimized;

            let win = MainWindow {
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
                _edit_bg_brush: edit_bg_brush,
                syncing_search_text: false,
                open_results: Arc::new(Mutex::new(VecDeque::new())),
                probe_results: Arc::new(Mutex::new(VecDeque::new())),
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
                has_probed: false,
            };

            win.position_search_edit();
            if always_on_top {
                set_topmost_no_activate(hwnd, true);
            }

            let ctx = Rc::new(WindowCtx {
                hwnd,
                search_edit,
                rename_edit,
                taskbar_created_msg,
                active_modal: Cell::new(HWND::default()),
                modal_busy: Cell::new(false),
                edit_text_ref: Cell::new(theme.edit_text_ref),
                edit_bg_ref: Cell::new(theme.edit_bg_ref),
                edit_bg_brush: Cell::new(raw_bg_brush),
                inner: RefCell::new(win),
            });

            let ctx_ptr = Rc::as_ptr(&ctx) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr);

            // Subclass child EDIT controls for clean keyboard handling
            let prev_search = SetWindowLongPtrW(
                search_edit,
                GWLP_WNDPROC,
                search_edit_proc as *const () as isize,
            );
            ORIG_SEARCH_PROC.with(|c| {
                *c.borrow_mut() = Some(std::mem::transmute::<isize, WNDPROC>(prev_search));
            });
            SetWindowLongPtrW(search_edit, GWLP_USERDATA, ctx_ptr);

            let prev_rename = SetWindowLongPtrW(
                rename_edit,
                GWLP_WNDPROC,
                rename_edit_proc as *const () as isize,
            );
            ORIG_RENAME_PROC.with(|c| {
                *c.borrow_mut() = Some(std::mem::transmute::<isize, WNDPROC>(prev_rename));
            });
            SetWindowLongPtrW(rename_edit, GWLP_USERDATA, ctx_ptr);

            if let Some(guard) = single_instance.as_mut() {
                guard.start_activation_listener(hwnd);
            }

            if start_minimized {
                let tray_ok = {
                    let mut w = ctx.inner.borrow_mut();
                    let ok = w.tray.show();
                    if ok {
                        w.in_tray = true;
                    }
                    ok
                };
                if tray_ok {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    trim_working_set();
                } else {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                }
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
                force_foreground(hwnd);
                ctx.inner.borrow_mut().start_background_probe();
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Ensure window is destroyed while `ctx` is still alive; WM_NCDESTROY detaches pointers
            if IsWindow(hwnd).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
            drop(single_instance);
            drop(ctx);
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
            let _ = ShowWindow(
                self.search_edit,
                if should_show { SW_SHOW } else { SW_HIDE },
            );
        }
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
            if self.in_tray
                || !IsWindowVisible(self.hwnd).as_bool()
                || IsIconic(self.hwnd).as_bool()
            {
                return;
            }
            let mut rc = RECT::default();
            if GetWindowRect(self.hwnd, &mut rc).is_ok() {
                let scale = self.scale();
                let w_dip = ((rc.right - rc.left) as f32 / scale).round() as i32;
                let h_dip = ((rc.bottom - rc.top) as f32 / scale).round() as i32;
                if w_dip >= 520 && h_dip >= 400 {
                    self.settings.window_left = Some(rc.left);
                    self.settings.window_top = Some(rc.top);
                    self.settings.window_width = w_dip;
                    self.settings.window_height = h_dip;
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

    fn start_background_probe(&mut self) {
        self.has_probed = true;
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
        let queue = Arc::clone(&self.probe_results);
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
                if let Ok(mut q) = queue.lock() {
                    q.push_back(ProbeResult { results });
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_PROBE_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
            .ok();
    }

    fn apply_theme(&mut self, mode: ThemeMode, ctx: &WindowCtx) {
        self.settings.theme = mode;
        self.theme = Theme::for_mode(mode);
        apply_titlebar_dark_mode(self.hwnd, self.theme.dark);
        unsafe {
            let new_raw = CreateSolidBrush(self.theme.edit_bg_ref);
            ctx.edit_text_ref.set(self.theme.edit_text_ref);
            ctx.edit_bg_ref.set(self.theme.edit_bg_ref);
            ctx.edit_bg_brush.set(new_raw);
            self._edit_bg_brush = OwnedBrush(new_raw);
            let _ = InvalidateRect(self.search_edit, None, true);
            let _ = InvalidateRect(self.rename_edit, None, true);
        }
        self.save_settings_now();
        self.invalidate();
    }

    fn toggle_theme(&mut self, ctx: &WindowCtx) {
        let next = match self.settings.theme {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        };
        self.apply_theme(next, ctx);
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

    /// Prepares state and registers the tray icon before hiding the window.
    /// Returns `Some(true)` to hide into tray, `Some(false)` to fall back to `SW_MINIMIZE`,
    /// or `None` if the window is already hidden in tray.
    fn prepare_hide_to_tray(&mut self) -> Option<bool> {
        if self.in_tray && unsafe { !IsWindowVisible(self.hwnd).as_bool() } {
            return None;
        }
        self.rename_target = RenameTarget::None;
        self.save_geometry_now();
        if !self.tray.show() {
            // Failed to register tray icon even after retries; minimize instead of hiding invisibly
            self.in_tray = false;
            return Some(false);
        }
        self.in_tray = true;
        if !self.settings.has_shown_tray_hint {
            let hk = format_hotkey(self.settings.hotkey_modifiers, self.settings.hotkey_key);
            self.tray.show_balloon(
                "快捷方式管理器",
                &format!("已收进托盘后台运行。单击图标或按 {} 可随时唤起。", hk),
            );
            self.settings.has_shown_tray_hint = true;
            self.save_settings_now();
        }
        self.renderer.discard_device_resources();
        Some(true)
    }

    /// Marks the window as restored from tray and returns `(always_on_top, needs_probe)`.
    fn prepare_restore_from_tray(&mut self) -> (bool, bool) {
        self.in_tray = false;
        (self.settings.always_on_top, !self.has_probed)
    }

    fn cancel_active_drag(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TAB_SCROLL);
        }
        self.tab_scroll_dir = 0.0;
        self.drag_mode = DragMode::None;
        self.drag_indicator = None;
        self.pressed = HitTarget::None;
        self.invalidate();
    }

    fn prepare_exit(&mut self) {
        self.force_exit = true;
        self.rename_target = RenameTarget::None;
        self.save_geometry_now();
        self.save_config_now();
        self.tray.hide();
        self.hotkey.unregister();
    }

    fn launch_item(&mut self, item_idx: usize) {
        let Some(item) = self.state.current_group().items.get(item_idx) else {
            return;
        };
        let full = item.full_path(&self.resolver);
        let args = item.arguments.clone();
        let name = item.effective_name();
        self.set_status(format!("正在打开 {}...", name));
        self.invalidate();

        open_item_async(self.hwnd, full, args, Arc::clone(&self.open_results));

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
            self.set_status("没有可导入的新条目（可能已存在）");
            self.invalidate();
            return;
        }
        self.state.current_group_mut().items.extend(created);
        self.save_config_now();
        self.set_status(format!("已导入 {} 项", count));
        self.relayout();
        self.invalidate();
    }

    fn sync_status_timer(&mut self) {
        let msg = self.state.status_text.clone();
        self.set_status(msg);
    }

    fn ensure_rename_target_visible(&mut self, target: RenameTarget) {
        match target {
            RenameTarget::Tile(idx) => {
                if let Some(tile) = self.layout.tile_rect_for(idx) {
                    let vp = self.layout.grid_viewport;
                    if tile.rect.top < vp.top + 6.0 {
                        self.grid_scroll_y =
                            (self.grid_scroll_y - (vp.top + 10.0 - tile.rect.top)).max(0.0);
                        self.relayout();
                    } else if tile.rect.bottom > vp.bottom - 6.0 {
                        self.grid_scroll_y = (self.grid_scroll_y
                            + (tile.rect.bottom - vp.bottom + 10.0))
                            .min(self.layout.grid_scroll_max);
                        self.relayout();
                    }
                }
            }
            RenameTarget::Tab(idx) => {
                if let Some(tab) = self.layout.tab_rect_for(idx) {
                    let vp = self.layout.tab_viewport;
                    if tab.rect.left < vp.left {
                        self.tab_scroll_x =
                            (self.tab_scroll_x - (vp.left - tab.rect.left)).max(0.0);
                        self.relayout();
                    } else if tab.rect.right > vp.right {
                        self.tab_scroll_x = (self.tab_scroll_x + (tab.rect.right - vp.right))
                            .min(self.layout.tab_scroll_max);
                        self.relayout();
                    }
                }
            }
            RenameTarget::None => {}
        }
    }

    fn prepare_rename(&self, target: RenameTarget) -> Option<String> {
        match target {
            RenameTarget::Tile(idx) => self
                .state
                .current_group()
                .items
                .get(idx)
                .map(|i| i.effective_name()),
            RenameTarget::Tab(idx) => self.state.groups.get(idx).map(|g| g.name.clone()),
            RenameTarget::None => None,
        }
    }

    fn create_new_group(&mut self) -> DeferredAction {
        let idx = self.state.add_group(None);
        self.grid_scroll_y = 0.0;
        self.save_config_now();
        self.relayout();
        self.tab_scroll_x = self.layout.tab_scroll_max;
        self.relayout();
        self.set_status("已新建分组");
        let text = self
            .prepare_rename(RenameTarget::Tab(idx))
            .unwrap_or_default();
        DeferredAction::BeginRename {
            target: RenameTarget::Tab(idx),
            text,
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

    fn handle_key_down(&mut self, vk: u32) -> (bool, DeferredAction) {
        let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };

        if ctrl {
            match vk {
                0x46 => return (true, DeferredAction::FocusSearch),
                0x54 => return (true, self.create_new_group()),
                0x5A => {
                    if self.state.undo_last_remove() {
                        self.sync_status_timer();
                        self.save_config_now();
                        self.relayout();
                        self.invalidate();
                    }
                    return (true, DeferredAction::None);
                }
                0x57 => {
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                    }
                    return (true, DeferredAction::None);
                }
                0x51 => return (true, DeferredAction::ExitApp),
                _ => {}
            }
        }

        match vk {
            x if x == VK_ESCAPE.0 as u32 => {
                if self.rename_target != RenameTarget::None {
                    return (true, DeferredAction::CancelRename);
                } else if !self.state.filter_text.is_empty() {
                    return (true, DeferredAction::ClearSearchText);
                } else {
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                    }
                }
                (true, DeferredAction::None)
            }
            x if x == VK_DELETE.0 as u32 => {
                if !self.state.selected_items.is_empty() {
                    let indices: Vec<usize> = self.state.selected_items.iter().copied().collect();
                    self.state.remove_items(&indices);
                    self.sync_status_timer();
                    self.save_config_now();
                    self.relayout();
                    self.invalidate();
                    return (true, DeferredAction::None);
                }
                (false, DeferredAction::None)
            }
            x if x == VK_F2.0 as u32 => {
                if let Some(idx) = self.state.primary_selected_item() {
                    if let Some(text) = self.prepare_rename(RenameTarget::Tile(idx)) {
                        return (
                            true,
                            DeferredAction::BeginRename {
                                target: RenameTarget::Tile(idx),
                                text,
                            },
                        );
                    }
                }
                (false, DeferredAction::None)
            }
            x if x == VK_RETURN.0 as u32 => {
                if let Some(idx) = self.state.primary_selected_item() {
                    self.launch_item(idx);
                    return (true, DeferredAction::None);
                }
                (false, DeferredAction::None)
            }
            x if x == VK_LEFT.0 as u32
                || x == VK_RIGHT.0 as u32
                || x == VK_UP.0 as u32
                || x == VK_DOWN.0 as u32 =>
            {
                self.navigate_grid(x);
                (true, DeferredAction::None)
            }
            _ => (false, DeferredAction::None),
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

    fn on_message(
        &mut self,
        ctx: &WindowCtx,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> (Option<LRESULT>, DeferredAction) {
        match msg {
            WM_ERASEBKGND => (Some(LRESULT(1)), DeferredAction::None),

            WM_PAINT => {
                unsafe {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(self.hwnd, &mut ps);
                    self.render_now();
                    let _ = EndPaint(self.hwnd, &ps);
                }
                (Some(LRESULT(0)), DeferredAction::None)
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
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_MOVE => {
                self.schedule_geometry_save();
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_DPICHANGED => {
                let new_dpi = (wparam.0 & 0xFFFF) as f32;
                if new_dpi >= 96.0 {
                    self.dpi = new_dpi;
                    let suggested = unsafe { *(lparam.0 as *const RECT) };
                    unsafe {
                        let new_font = OwnedFont(create_edit_font(self.dpi));
                        let _ = SendMessageW(
                            self.search_edit,
                            WM_SETFONT,
                            WPARAM(new_font.0 .0 as usize),
                            LPARAM(1),
                        );
                        let _ = SendMessageW(
                            self.rename_edit,
                            WM_SETFONT,
                            WPARAM(new_font.0 .0 as usize),
                            LPARAM(1),
                        );
                        self.edit_font = new_font;
                    }
                    self.renderer.clear_icon_bitmaps();
                    self.relayout();
                    self.invalidate();
                    return (Some(LRESULT(0)), DeferredAction::ApplyDpiWindowPos(suggested));
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_GETMINMAXINFO => {
                unsafe {
                    let info = &mut *(lparam.0 as *mut MINMAXINFO);
                    info.ptMinTrackSize.x = self.dip_to_px(520.0);
                    info.ptMinTrackSize.y = self.dip_to_px(400.0);
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_SYSCOMMAND => {
                if (wparam.0 & 0xFFF0) == SC_MAXIMIZE as usize {
                    return (Some(LRESULT(0)), DeferredAction::None);
                }
                (None, DeferredAction::None)
            }

            WM_NCLBUTTONDBLCLK => {
                if wparam.0 == HTCAPTION as usize {
                    return (Some(LRESULT(0)), DeferredAction::None);
                }
                (None, DeferredAction::None)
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
                            // Prune hidden items from selection so Delete/F2 never act on invisible tiles
                            let vis = self.state.filtered_indices();
                            self.state.selected_items.retain(|i| vis.contains(i));
                            if let Some(a) = self.state.anchor_item {
                                if !vis.contains(&a) {
                                    self.state.anchor_item = self.state.selected_items.iter().copied().min();
                                }
                            }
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
                    return (Some(LRESULT(0)), DeferredAction::None);
                }
                if id == ID_RENAME_EDIT && code == EN_KILLFOCUS {
                    return (
                        Some(LRESULT(0)),
                        DeferredAction::CommitRename {
                            restore_focus: false,
                        },
                    );
                }
                (None, DeferredAction::None)
            }

            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == 1 {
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
                    return (Some(LRESULT(1)), DeferredAction::None);
                }
                (None, DeferredAction::None)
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

                // Guard against ghost drags when LMB was released outside client area
                let lmb_down = (wparam.0 & MK_LBUTTON.0 as usize) != 0;
                if !matches!(self.drag_mode, DragMode::None) && !lmb_down {
                    let had_capture = matches!(
                        self.drag_mode,
                        DragMode::DraggingTile { .. }
                            | DragMode::DraggingTab { .. }
                            | DragMode::Scrollbar { .. }
                    );
                    self.cancel_active_drag();
                    if had_capture {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                    }
                    return (Some(LRESULT(0)), DeferredAction::None);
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
                            self.grid_scroll_y = (start_scroll + delta_scroll)
                                .clamp(0.0, self.layout.grid_scroll_max);
                            self.relayout();
                            self.invalidate();
                        }
                        return (Some(LRESULT(0)), DeferredAction::None);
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
                            self.drag_indicator =
                                compute_tile_drag_indicator(&self.layout, item_idx, x, y);
                            self.invalidate();
                            return (Some(LRESULT(0)), DeferredAction::None);
                        }
                    }
                    DragMode::DraggingTile { item_idx } => {
                        let indicator = compute_tile_drag_indicator(&self.layout, item_idx, x, y);
                        if self.drag_indicator != indicator {
                            self.drag_indicator = indicator;
                            self.invalidate();
                        }
                        return (Some(LRESULT(0)), DeferredAction::None);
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
                            self.drag_indicator =
                                compute_tab_drag_indicator(&self.layout, group_idx, x, y);
                            self.invalidate();
                            return (Some(LRESULT(0)), DeferredAction::None);
                        }
                    }
                    DragMode::DraggingTab { group_idx } => {
                        let indicator = compute_tab_drag_indicator(&self.layout, group_idx, x, y);
                        if self.drag_indicator != indicator {
                            self.drag_indicator = indicator;
                            self.invalidate();
                        }
                        return (Some(LRESULT(0)), DeferredAction::None);
                    }
                    DragMode::None => {}
                }

                let hit = self.layout.hit_test(x, y);
                if hit != self.hover {
                    self.hover = hit;
                    self.invalidate();
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_MOUSELEAVE => {
                self.tracking_mouse = false;
                if self.hover != HitTarget::None {
                    self.hover = HitTarget::None;
                    self.invalidate();
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_LBUTTONDOWN => {
                let x = self.px_to_dip((lparam.0 & 0xFFFF) as i16 as i32);
                let y = self.px_to_dip(((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
                let hit = self.layout.hit_test(x, y);
                self.pressed = hit;

                let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
                let shift = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };

                let action = match hit {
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
                        DeferredAction::None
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
                        DeferredAction::None
                    }
                    HitTarget::GridEmpty => {
                        if !self.state.selected_items.is_empty() {
                            self.state.selected_items.clear();
                            self.state.anchor_item = None;
                            self.invalidate();
                        }
                        DeferredAction::None
                    }
                    HitTarget::ScrollbarThumb => {
                        self.drag_mode = DragMode::Scrollbar {
                            start_y: y,
                            start_scroll: self.grid_scroll_y,
                        };
                        unsafe {
                            SetCapture(self.hwnd);
                        }
                        DeferredAction::None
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
                        DeferredAction::None
                    }
                    HitTarget::TabScrollLeft => {
                        self.tab_scroll_dir = -1.0;
                        self.scroll_tabs(-90.0);
                        unsafe {
                            SetCapture(self.hwnd);
                            let _ = SetTimer(self.hwnd, TIMER_TAB_SCROLL, 80, None);
                        }
                        DeferredAction::None
                    }
                    HitTarget::TabScrollRight => {
                        self.tab_scroll_dir = 1.0;
                        self.scroll_tabs(90.0);
                        unsafe {
                            SetCapture(self.hwnd);
                            let _ = SetTimer(self.hwnd, TIMER_TAB_SCROLL, 80, None);
                        }
                        DeferredAction::None
                    }
                    HitTarget::NewGroupBtn => self.create_new_group(),
                    HitTarget::PinBtn => {
                        self.toggle_pin();
                        DeferredAction::None
                    }
                    HitTarget::ThemeBtn => {
                        self.toggle_theme(ctx);
                        DeferredAction::None
                    }
                    HitTarget::SettingsBtn => DeferredAction::OpenSettings,
                    HitTarget::SearchPill => DeferredAction::FocusSearch,
                    HitTarget::SearchClearBtn => DeferredAction::ClearSearchText,
                    HitTarget::ImportFilesBtn => DeferredAction::ImportDialog { folders: false },
                    HitTarget::ImportFolderBtn => DeferredAction::ImportDialog { folders: true },
                    HitTarget::CleanupMissingBtn => DeferredAction::CleanupMissingConfirm,
                    _ => DeferredAction::None,
                };
                (Some(LRESULT(0)), action)
            }

            WM_LBUTTONUP => {
                let x = self.px_to_dip((lparam.0 & 0xFFFF) as i16 as i32);
                let y = self.px_to_dip(((lparam.0 >> 16) & 0xFFFF) as i16 as i32);

                if self.tab_scroll_dir != 0.0 {
                    self.tab_scroll_dir = 0.0;
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_TAB_SCROLL);
                        let _ = ReleaseCapture();
                    }
                }

                match self.drag_mode {
                    DragMode::DraggingTile { item_idx } => {
                        let indicator = compute_tile_drag_indicator(&self.layout, item_idx, x, y);
                        self.drag_mode = DragMode::None;
                        self.drag_indicator = None;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        if let Some(DragIndicator::Tile {
                            item_idx: target,
                            insert_after,
                        }) = indicator
                        {
                            if self.state.reorder_item(item_idx, target, insert_after) {
                                self.save_config_now();
                                self.set_status("已调整排序");
                            }
                        }
                        self.relayout();
                        self.invalidate();
                    }
                    DragMode::DraggingTab { group_idx } => {
                        let indicator = compute_tab_drag_indicator(&self.layout, group_idx, x, y);
                        self.drag_mode = DragMode::None;
                        self.drag_indicator = None;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        let moved = match indicator {
                            Some(DragIndicator::Tab {
                                group_idx: target,
                                insert_after,
                            }) => self.state.move_group(group_idx, target, insert_after),
                            Some(DragIndicator::TabEnd) => self.state.move_group_to_end(group_idx),
                            _ => false,
                        };
                        if moved {
                            self.save_config_now();
                            self.set_status("已调整分组顺序");
                        }
                        self.relayout();
                        self.invalidate();
                    }
                    DragMode::Scrollbar { .. } => {
                        self.drag_mode = DragMode::None;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                    }
                    _ => {
                        self.drag_mode = DragMode::None;
                        self.drag_indicator = None;
                    }
                }
                self.pressed = HitTarget::None;
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.cancel_active_drag();
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_LBUTTONDBLCLK => {
                let x = self.px_to_dip((lparam.0 & 0xFFFF) as i16 as i32);
                let y = self.px_to_dip(((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
                let action = match self.layout.hit_test(x, y) {
                    HitTarget::Tile(idx) => {
                        self.launch_item(idx);
                        DeferredAction::None
                    }
                    HitTarget::Tab(idx) => {
                        if let Some(text) = self.prepare_rename(RenameTarget::Tab(idx)) {
                            DeferredAction::BeginRename {
                                target: RenameTarget::Tab(idx),
                                text,
                            }
                        } else {
                            DeferredAction::None
                        }
                    }
                    // Forward rapid double-clicks on toolbar/footer buttons so clicks aren't swallowed
                    HitTarget::TabScrollLeft => {
                        self.scroll_tabs(-90.0);
                        DeferredAction::None
                    }
                    HitTarget::TabScrollRight => {
                        self.scroll_tabs(90.0);
                        DeferredAction::None
                    }
                    HitTarget::NewGroupBtn => self.create_new_group(),
                    HitTarget::PinBtn => {
                        self.toggle_pin();
                        DeferredAction::None
                    }
                    HitTarget::ThemeBtn => {
                        self.toggle_theme(ctx);
                        DeferredAction::None
                    }
                    _ => DeferredAction::None,
                };
                (Some(LRESULT(0)), action)
            }

            WM_RBUTTONUP => {
                let cx = (lparam.0 & 0xFFFF) as i16 as i32;
                let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let x = self.px_to_dip(cx);
                let y = self.px_to_dip(cy);
                let action = match self.layout.hit_test(x, y) {
                    HitTarget::Tile(idx) => {
                        if !self.state.selected_items.contains(&idx) {
                            self.state.selected_items.clear();
                            self.state.selected_items.insert(idx);
                            self.state.anchor_item = Some(idx);
                            self.invalidate();
                        }
                        DeferredAction::ShowTileMenu {
                            item_idx: idx,
                            cx,
                            cy,
                        }
                    }
                    HitTarget::Tab(idx) => {
                        self.state.select_group(idx);
                        self.grid_scroll_y = 0.0;
                        self.relayout();
                        self.invalidate();
                        DeferredAction::ShowTabMenu {
                            group_idx: Some(idx),
                            cx,
                            cy,
                        }
                    }
                    HitTarget::TabBarEmpty => DeferredAction::ShowTabMenu {
                        group_idx: None,
                        cx,
                        cy,
                    },
                    HitTarget::GridEmpty => DeferredAction::ShowEmptyMenu { cx, cy },
                    _ => DeferredAction::None,
                };
                (Some(LRESULT(0)), action)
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
                (Some(LRESULT(0)), DeferredAction::None)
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
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_KEYDOWN => {
                let (handled, action) = self.handle_key_down(wparam.0 as u32);
                if handled {
                    (Some(LRESULT(0)), action)
                } else {
                    (None, DeferredAction::None)
                }
            }

            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_ID {
                    if ctx.modal_busy.get() {
                        let m = ctx.active_modal.get();
                        force_foreground(if !m.is_invalid() { m } else { self.hwnd });
                    } else if self.in_tray || unsafe { !IsWindowVisible(self.hwnd).as_bool() } {
                        return (Some(LRESULT(0)), DeferredAction::RestoreFromTray);
                    } else {
                        force_foreground(self.hwnd);
                    }
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_APP_ACTIVATE => {
                if ctx.modal_busy.get() {
                    let m = ctx.active_modal.get();
                    force_foreground(if !m.is_invalid() { m } else { self.hwnd });
                    (Some(LRESULT(0)), DeferredAction::None)
                } else {
                    (Some(LRESULT(0)), DeferredAction::RestoreFromTray)
                }
            }

            WM_APP_ICON_READY => {
                self.icons.ack_notify();
                if !self.in_tray {
                    self.invalidate();
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_APP_OPEN_RESULT => {
                let mut last_err: Option<Option<String>> = None;
                if let Ok(mut q) = self.open_results.lock() {
                    while let Some(res) = q.pop_front() {
                        last_err = Some(res);
                    }
                }
                if let Some(err) = last_err {
                    if let Some(msg) = err {
                        self.set_status(msg);
                    } else {
                        self.set_status("");
                    }
                    self.invalidate();
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_APP_PROBE_DONE => {
                let mut latest = None;
                if let Ok(mut q) = self.probe_results.lock() {
                    while let Some(res) = q.pop_front() {
                        latest = Some(res);
                    }
                }
                if let Some(probe) = latest {
                    let mut map = std::collections::HashMap::with_capacity(probe.results.len());
                    for (k, exists, is_dir) in probe.results {
                        map.insert(k, (exists, is_dir));
                    }
                    let mut dir_changed = false;
                    for g in &mut self.state.groups {
                        for item in &mut g.items {
                            let key = item.path_key(&self.resolver);
                            if let Some(&(exists, is_dir)) = map.get(&key) {
                                item.exists = exists;
                                if item.is_directory != is_dir {
                                    item.is_directory = is_dir;
                                    dir_changed = true;
                                }
                            }
                        }
                    }
                    if dir_changed {
                        self.save_config_now();
                    }
                    if self.state.status_text == "正在刷新图标与路径状态..." {
                        self.set_status("图标与路径状态已刷新");
                    }
                    self.invalidate();
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_APP_TRAY => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ctx.modal_busy.get() {
                    if matches!(ev, WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP) {
                        let m = ctx.active_modal.get();
                        force_foreground(if !m.is_invalid() { m } else { self.hwnd });
                    }
                    return (Some(LRESULT(0)), DeferredAction::None);
                }
                let action = match ev {
                    WM_LBUTTONUP | WM_MBUTTONUP => DeferredAction::RestoreFromTray,
                    WM_RBUTTONUP => DeferredAction::ShowTrayMenu,
                    _ => DeferredAction::None,
                };
                (Some(LRESULT(0)), action)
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
                (Some(LRESULT(0)), DeferredAction::None)
            }

            WM_CLOSE => {
                if self.settings.close_to_tray && !self.force_exit {
                    (Some(LRESULT(0)), DeferredAction::HideToTray)
                } else {
                    (Some(LRESULT(0)), DeferredAction::ExitApp)
                }
            }

            WM_DESTROY => {
                self.tray.hide();
                self.hotkey.unregister();
                unsafe {
                    PostQuitMessage(0);
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            _ if ctx.taskbar_created_msg != 0 && msg == ctx.taskbar_created_msg => {
                if self.in_tray || self.tray.is_visible() {
                    let _ = self.tray.recreate();
                }
                (Some(LRESULT(0)), DeferredAction::None)
            }

            _ => (None, DeferredAction::None),
        }
    }

    fn scroll_tabs(&mut self, delta: f32) {
        self.tab_scroll_x = (self.tab_scroll_x + delta).clamp(0.0, self.layout.tab_scroll_max);
        self.relayout();
        self.invalidate();
    }
}

fn would_move_position(from: usize, target: usize, insert_after: bool) -> bool {
    if from == target {
        return false;
    }
    let mut to = if target > from { target - 1 } else { target };
    if insert_after {
        to += 1;
    }
    to != from
}

pub(crate) fn compute_tile_drag_indicator(
    layout: &UiLayout,
    dragging_idx: usize,
    x: f32,
    y: f32,
) -> Option<DragIndicator> {
    if !layout.grid_viewport.contains(x, y) || layout.tiles.is_empty() {
        return None;
    }

    let row_pad = TILE_GAP * 0.5;
    let mut best: Option<(usize, f32, bool)> = None;
    for tile in &layout.tiles {
        if tile.rect.bottom <= layout.grid_viewport.top
            || tile.rect.top >= layout.grid_viewport.bottom
        {
            continue;
        }
        if y >= tile.rect.top - row_pad && y <= tile.rect.bottom + row_pad {
            let dist = (x - tile.rect.center_x()).abs();
            let after = x >= tile.rect.center_x();
            if best.map_or(true, |(_, bd, _)| dist < bd) {
                best = Some((tile.item_idx, dist, after));
            }
        }
    }

    if let Some((target_idx, _, after)) = best {
        if would_move_position(dragging_idx, target_idx, after) {
            return Some(DragIndicator::Tile {
                item_idx: target_idx,
                insert_after: after,
            });
        }
        return None;
    }

    // Below the last row inside grid_viewport: allow dropping at the end of the list
    if let Some(last) = layout.tiles.last() {
        if y > last.rect.bottom + row_pad
            && last.rect.bottom > layout.grid_viewport.top
            && last.rect.top < layout.grid_viewport.bottom
            && would_move_position(dragging_idx, last.item_idx, true)
        {
            return Some(DragIndicator::Tile {
                item_idx: last.item_idx,
                insert_after: true,
            });
        }
    }

    None
}

pub(crate) fn compute_tab_drag_indicator(
    layout: &UiLayout,
    dragging_group_idx: usize,
    x: f32,
    y: f32,
) -> Option<DragIndicator> {
    if !layout.tab_viewport.contains(x, y) || layout.tabs.is_empty() {
        return None;
    }

    if let Some(last) = layout.tabs.last() {
        if x > last.rect.right + 4.0 {
            if dragging_group_idx + 1 < layout.tabs.len() {
                return Some(DragIndicator::TabEnd);
            }
            return None;
        }
    }

    let mut best: Option<(usize, f32, bool)> = None;
    for tab in &layout.tabs {
        if tab.rect.right <= layout.tab_viewport.left || tab.rect.left >= layout.tab_viewport.right
        {
            continue;
        }
        let dist = (x - tab.rect.center_x()).abs();
        let after = x >= tab.rect.center_x();
        if best.map_or(true, |(_, bd, _)| dist < bd) {
            best = Some((tab.group_idx, dist, after));
        }
    }

    if let Some((target_idx, _, after)) = best {
        if would_move_position(dragging_group_idx, target_idx, after) {
            return Some(DragIndicator::Tab {
                group_idx: target_idx,
                insert_after: after,
            });
        }
    }
    None
}

// ============================================================================
//  Deferred Modal & Re-Entrant Actions (executed with NO RefMut<MainWindow> held!)
// ============================================================================

fn run_deferred(ctx: &Rc<WindowCtx>, action: DeferredAction) {
    match action {
        DeferredAction::None => {}

        DeferredAction::ApplyDpiWindowPos(suggested) => unsafe {
            let _ = SetWindowPos(
                ctx.hwnd,
                HWND::default(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        },

        DeferredAction::HideToTray => {
            let outcome = ctx
                .inner
                .try_borrow_mut()
                .ok()
                .and_then(|mut w| w.prepare_hide_to_tray());
            match outcome {
                Some(true) => {
                    unsafe {
                        let _ = ShowWindow(ctx.rename_edit, SW_HIDE);
                        let _ = ShowWindow(ctx.hwnd, SW_HIDE);
                    }
                    trim_working_set();
                }
                Some(false) => unsafe {
                    let _ = ShowWindow(ctx.hwnd, SW_MINIMIZE);
                },
                None => {}
            }
        }

        DeferredAction::RestoreFromTray => {
            let Some((always_on_top, needs_probe)) = ctx
                .inner
                .try_borrow_mut()
                .ok()
                .map(|mut w| w.prepare_restore_from_tray())
            else {
                return;
            };
            ensure_window_on_screen(ctx.hwnd);
            unsafe {
                let _ = ShowWindow(ctx.hwnd, SW_SHOW);
                let _ = ShowWindow(ctx.hwnd, SW_RESTORE);
            }
            force_foreground(ctx.hwnd);
            if always_on_top {
                set_topmost_no_activate(ctx.hwnd, true);
            }
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                if needs_probe {
                    w.start_background_probe();
                }
                w.invalidate();
            }
        }

        DeferredAction::ExitApp => {
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                w.prepare_exit();
            }
            unsafe {
                let _ = DestroyWindow(ctx.hwnd);
            }
        }

        DeferredAction::FocusSearch => {
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                w.search_focused = true;
                w.sync_search_edit_visibility();
                w.invalidate();
            }
            unsafe {
                let _ = SetFocus(ctx.search_edit);
                let _ = SendMessageW(ctx.search_edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
            }
        }

        DeferredAction::ClearSearchText => {
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                w.state.filter_text.clear();
                w.syncing_search_text = true;
            }
            unsafe {
                let _ = SetWindowTextW(ctx.search_edit, PCWSTR::null());
            }
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                w.syncing_search_text = false;
                w.grid_scroll_y = 0.0;
                w.sync_search_edit_visibility();
                w.relayout();
                w.invalidate();
            }
        }

        DeferredAction::BeginRename { target, text } => {
            // Cancel any previous rename first
            run_deferred(ctx, DeferredAction::CancelRename);
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                w.ensure_rename_target_visible(target);
                w.rename_target = target;
                w.reposition_rename_edit();
                w.invalidate();
            }
            unsafe {
                let wide = to_wide_null(&text);
                let _ = SetWindowTextW(ctx.rename_edit, PCWSTR(wide.as_ptr()));
                let _ = ShowWindow(ctx.rename_edit, SW_SHOW);
                let _ = SetFocus(ctx.rename_edit);
                let _ = SendMessageW(ctx.rename_edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
            }
        }

        DeferredAction::CommitRename { restore_focus } => {
            let target = {
                let Ok(mut w) = ctx.inner.try_borrow_mut() else {
                    return;
                };
                if w.rename_target == RenameTarget::None || w.committing_rename {
                    return;
                }
                w.committing_rename = true;
                let t = w.rename_target;
                w.rename_target = RenameTarget::None;
                t
            };

            let new_text = unsafe {
                let len = GetWindowTextLengthW(ctx.rename_edit);
                let mut buf = vec![0u16; (len.max(0) + 1) as usize];
                let n = GetWindowTextW(ctx.rename_edit, &mut buf);
                let _ = ShowWindow(ctx.rename_edit, SW_HIDE);
                if restore_focus {
                    let _ = SetFocus(ctx.hwnd);
                }
                String::from_utf16_lossy(&buf[..n as usize])
            };

            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                let trimmed = new_text.trim();
                match target {
                    RenameTarget::Tile(idx) => {
                        if let Some(item) = w.state.current_group_mut().items.get_mut(idx) {
                            if !trimmed.is_empty() {
                                item.display_name = trimmed.to_string();
                                w.save_config_now();
                                w.set_status(format!("已重命名为「{}」", trimmed));
                            }
                        }
                    }
                    RenameTarget::Tab(idx) => {
                        if w.state.rename_group(idx, trimmed) {
                            w.save_config_now();
                            w.set_status(format!("分组已重命名为「{}」", trimmed));
                        }
                    }
                    RenameTarget::None => {}
                }
                w.committing_rename = false;
                w.relayout();
                w.invalidate();
            }
        }

        DeferredAction::CancelRename => {
            let was_renaming = {
                let Ok(mut w) = ctx.inner.try_borrow_mut() else {
                    return;
                };
                if w.rename_target == RenameTarget::None {
                    false
                } else {
                    w.rename_target = RenameTarget::None;
                    true
                }
            };
            if was_renaming {
                unsafe {
                    let _ = ShowWindow(ctx.rename_edit, SW_HIDE);
                    let _ = SetFocus(ctx.hwnd);
                }
                if let Ok(w) = ctx.inner.try_borrow() {
                    w.invalidate();
                }
            }
        }

        DeferredAction::OpenSettings => {
            if ctx.modal_busy.get() {
                let m = ctx.active_modal.get();
                if !m.is_invalid() {
                    force_foreground(m);
                }
                return;
            }
            let (dpi, current) = {
                let Ok(w) = ctx.inner.try_borrow() else {
                    return;
                };
                (w.dpi, w.settings.clone())
            };
            ctx.modal_busy.set(true);
            let updated_opt = show_settings_dialog(ctx.hwnd, dpi, &current, &ctx.active_modal);
            ctx.modal_busy.set(false);
            if let Some(updated) = updated_opt {
                if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                    let prev_mods = w.settings.hotkey_modifiers;
                    let prev_key = w.settings.hotkey_key;
                    let prev_hk_ok = w.hotkey.is_registered();
                    let theme_changed = updated.theme != w.settings.theme;
                    let hotkey_changed = updated.hotkey_modifiers != prev_mods
                        || updated.hotkey_key != prev_key;
                    let autostart_changed = updated.auto_start != w.settings.auto_start;

                    w.settings = updated;
                    let mut status_msg = "设置已保存".to_string();

                    if hotkey_changed {
                        let mods = w.settings.hotkey_modifiers;
                        let key = w.settings.hotkey_key;
                        if !w.hotkey.register(mods, key) {
                            let name = format_hotkey(mods, key);
                            if prev_hk_ok && w.hotkey.register(prev_mods, prev_key) {
                                w.settings.hotkey_modifiers = prev_mods;
                                w.settings.hotkey_key = prev_key;
                                status_msg = format!("热键 {} 被占用，已保留原热键", name);
                            } else {
                                status_msg = format!("全局热键 {} 被占用，请更换", name);
                            }
                        }
                    }

                    w.save_settings_now();

                    if theme_changed {
                        let mode = w.settings.theme;
                        w.apply_theme(mode, ctx);
                    }
                    if autostart_changed {
                        let _ = autostart::set_enabled(w.settings.auto_start);
                    }
                    set_topmost_no_activate(w.hwnd, w.settings.always_on_top);
                    w.set_status(status_msg);
                    w.invalidate();
                }
            }
        }

        DeferredAction::EditItemPath(item_idx) => {
            if ctx.modal_busy.get() {
                return;
            }
            let snapshot = {
                let Ok(w) = ctx.inner.try_borrow() else {
                    return;
                };
                w.state.current_group().items.get(item_idx).map(|item| {
                    (
                        w.dpi,
                        w.theme.dark,
                        item.display_name.clone(),
                        item.full_path(&w.resolver),
                        item.arguments.clone(),
                    )
                })
            };
            let Some((dpi, dark, init_name, init_path, init_args)) = snapshot else {
                return;
            };
            ctx.modal_busy.set(true);
            let res_opt = show_path_edit_dialog(
                ctx.hwnd,
                dpi,
                dark,
                &init_name,
                &init_path,
                &init_args,
                &ctx.active_modal,
            );
            ctx.modal_busy.set(false);
            if let Some(res) = res_opt {
                if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                    if let Some(norm) = w.resolver.normalize_user_input(&res.path) {
                        let storage_p = w.resolver.to_storage_path(&norm);
                        let resolver = w.resolver.clone();
                        if let Some(item) = w.state.current_group_mut().items.get_mut(item_idx) {
                            item.display_name = res.display_name.trim().to_string();
                            item.path = storage_p;
                            item.arguments = res.arguments.trim().to_string();
                            item.probe_disk(&resolver);
                        }
                        w.save_config_now();
                        w.renderer.clear_icon_bitmaps();
                        w.icons.clear();
                        w.relayout();
                        w.set_status("已更新快捷方式");
                        w.invalidate();
                    }
                }
            }
        }

        DeferredAction::ImportDialog { folders } => {
            if ctx.modal_busy.get() {
                return;
            }
            ctx.modal_busy.set(true);
            let paths = pick_paths_dialog(ctx.hwnd, folders);
            ctx.modal_busy.set(false);
            if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                w.import_paths(&paths);
            }
        }

        DeferredAction::CleanupMissingConfirm => {
            if ctx.modal_busy.get() {
                return;
            }
            let missing = {
                let Ok(w) = ctx.inner.try_borrow() else {
                    return;
                };
                w.state
                    .current_group()
                    .items
                    .iter()
                    .filter(|i| !i.exists)
                    .count()
            };
            if missing == 0 {
                if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                    w.set_status("当前分组没有失效项");
                    w.invalidate();
                }
                return;
            }
            let msg = to_wide_null(&format!(
                "当前分组中有 {} 个路径已失效，要从列表中移除吗？\n\n不会删除磁盘文件。",
                missing
            ));
            let title = to_wide_null("清理失效项");
            ctx.modal_busy.set(true);
            let ans = unsafe {
                MessageBoxW(
                    ctx.hwnd,
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_OKCANCEL | MB_ICONQUESTION,
                )
            };
            ctx.modal_busy.set(false);
            if ans == IDOK {
                if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                    w.state.remove_missing_items();
                    w.sync_status_timer();
                    w.save_config_now();
                    w.relayout();
                    w.invalidate();
                }
            }
        }

        DeferredAction::ShowTileMenu { item_idx, cx, cy } => {
            let (sel_count, groups_snapshot, selected_group) = {
                let Ok(w) = ctx.inner.try_borrow() else {
                    return;
                };
                let names: Vec<String> = w.state.groups.iter().map(|g| g.name.clone()).collect();
                (w.state.selected_items.len(), names, w.state.selected_group)
            };
            let multi = sel_count > 1;
            let cmd_id = unsafe {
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
                add(
                    hmenu,
                    CMD_COPY_PATH,
                    if multi { "复制所有路径" } else { "复制路径" },
                    true,
                );
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                add(hmenu, CMD_RENAME_ITEM, "重命名\tF2", !multi);
                add(hmenu, CMD_EDIT_PATH, "编辑路径...", !multi);

                if groups_snapshot.len() > 1 {
                    if let Ok(sub) = CreatePopupMenu() {
                        for (gi, name) in groups_snapshot.iter().enumerate() {
                            if gi == selected_group {
                                continue;
                            }
                            let w = to_wide_null(name);
                            let _ = AppendMenuW(
                                sub,
                                MF_STRING,
                                (CMD_MOVE_GROUP_BASE + gi as u32) as usize,
                                PCWSTR(w.as_ptr()),
                            );
                        }
                        let sub_label = to_wide_null("移动到其他分组");
                        let _ =
                            AppendMenuW(hmenu, MF_POPUP, sub.0 as usize, PCWSTR(sub_label.as_ptr()));
                    }
                }

                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                let rm_label = if multi {
                    format!("移除 {} 项\tDel", sel_count)
                } else {
                    "移除\tDel".into()
                };
                add(hmenu, CMD_REMOVE_ITEM, &rm_label, true);

                let mut pt = POINT { x: cx, y: cy };
                let _ = ClientToScreen(ctx.hwnd, &mut pt);
                let cmd = TrackPopupMenuEx(
                    hmenu,
                    (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                    pt.x,
                    pt.y,
                    ctx.hwnd,
                    None,
                );
                let _ = DestroyMenu(hmenu);
                cmd.0 as u32
            };

            let follow_up = match cmd_id {
                0 => DeferredAction::None,
                CMD_OPEN => {
                    if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                        w.launch_item(item_idx);
                    }
                    DeferredAction::None
                }
                CMD_REVEAL => {
                    if let Ok(w) = ctx.inner.try_borrow() {
                        if let Some(it) = w.state.current_group().items.get(item_idx) {
                            reveal_in_explorer_async(it.full_path(&w.resolver));
                        }
                    }
                    DeferredAction::None
                }
                CMD_OPEN_PARENT => {
                    if let Ok(w) = ctx.inner.try_borrow() {
                        if let Some(it) = w.state.current_group().items.get(item_idx) {
                            open_parent_dir_async(it.full_path(&w.resolver));
                        }
                    }
                    DeferredAction::None
                }
                CMD_COPY_PATH => {
                    if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                        let mut indices: Vec<usize> =
                            w.state.selected_items.iter().copied().collect();
                        indices.sort_unstable();
                        let lines: Vec<String> = indices
                            .into_iter()
                            .filter_map(|i| w.state.current_group().items.get(i))
                            .map(|it| it.full_path(&w.resolver))
                            .collect();
                        if copy_text_to_clipboard(w.hwnd, &lines.join("\r\n")) {
                            w.set_status(if lines.len() > 1 {
                                format!("已复制 {} 个路径", lines.len())
                            } else {
                                "已复制路径".into()
                            });
                            w.invalidate();
                        }
                    }
                    DeferredAction::None
                }
                CMD_RENAME_ITEM => {
                    let text = ctx
                        .inner
                        .try_borrow()
                        .ok()
                        .and_then(|w| w.prepare_rename(RenameTarget::Tile(item_idx)));
                    match text {
                        Some(t) => DeferredAction::BeginRename {
                            target: RenameTarget::Tile(item_idx),
                            text: t,
                        },
                        None => DeferredAction::None,
                    }
                }
                CMD_EDIT_PATH => DeferredAction::EditItemPath(item_idx),
                CMD_REMOVE_ITEM => {
                    if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                        let indices: Vec<usize> = w.state.selected_items.iter().copied().collect();
                        w.state.remove_items(&indices);
                        w.sync_status_timer();
                        w.save_config_now();
                        w.relayout();
                        w.invalidate();
                    }
                    DeferredAction::None
                }
                x if x >= CMD_MOVE_GROUP_BASE => {
                    let target_g = (x - CMD_MOVE_GROUP_BASE) as usize;
                    if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                        let indices: Vec<usize> = w.state.selected_items.iter().copied().collect();
                        let resolver = w.resolver.clone();
                        w.state.move_items_to_group(&indices, target_g, &resolver);
                        w.sync_status_timer();
                        w.save_config_now();
                        w.relayout();
                        w.invalidate();
                    }
                    DeferredAction::None
                }
                _ => DeferredAction::None,
            };
            run_deferred(ctx, follow_up);
        }

        DeferredAction::ShowTabMenu { group_idx, cx, cy } => {
            let group_count = ctx.inner.try_borrow().map_or(0, |w| w.state.groups.len());
            let cmd_id = unsafe {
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
                if group_idx.is_some() {
                    add(CMD_TAB_RENAME, "重命名分组", true);
                    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                    add(CMD_TAB_DELETE, "删除分组", group_count > 1);
                }

                let mut pt = POINT { x: cx, y: cy };
                let _ = ClientToScreen(ctx.hwnd, &mut pt);
                let cmd = TrackPopupMenuEx(
                    hmenu,
                    (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                    pt.x,
                    pt.y,
                    ctx.hwnd,
                    None,
                );
                let _ = DestroyMenu(hmenu);
                cmd.0 as u32
            };

            match cmd_id {
                CMD_TAB_NEW => {
                    let act = ctx
                        .inner
                        .try_borrow_mut()
                        .map_or(DeferredAction::None, |mut w| w.create_new_group());
                    run_deferred(ctx, act);
                }
                CMD_TAB_RENAME => {
                    if let Some(gi) = group_idx {
                        let text = ctx
                            .inner
                            .try_borrow()
                            .ok()
                            .and_then(|w| w.prepare_rename(RenameTarget::Tab(gi)));
                        if let Some(t) = text {
                            run_deferred(
                                ctx,
                                DeferredAction::BeginRename {
                                    target: RenameTarget::Tab(gi),
                                    text: t,
                                },
                            );
                        }
                    }
                }
                CMD_TAB_DELETE => {
                    if let Some(gi) = group_idx {
                        delete_group_with_confirm(ctx, gi);
                    }
                }
                _ => {}
            }
        }

        DeferredAction::ShowEmptyMenu { cx, cy } => {
            let cmd_id = unsafe {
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

                let mut pt = POINT { x: cx, y: cy };
                let _ = ClientToScreen(ctx.hwnd, &mut pt);
                let cmd = TrackPopupMenuEx(
                    hmenu,
                    (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                    pt.x,
                    pt.y,
                    ctx.hwnd,
                    None,
                );
                let _ = DestroyMenu(hmenu);
                cmd.0 as u32
            };

            match cmd_id {
                CMD_EMPTY_IMPORT_FILES => {
                    run_deferred(ctx, DeferredAction::ImportDialog { folders: false })
                }
                CMD_EMPTY_IMPORT_DIR => {
                    run_deferred(ctx, DeferredAction::ImportDialog { folders: true })
                }
                CMD_EMPTY_REFRESH_ICONS => {
                    if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                        w.icons.clear();
                        w.renderer.clear_icon_bitmaps();
                        w.start_background_probe();
                        w.set_status("正在刷新图标与路径状态...");
                        w.invalidate();
                    }
                }
                CMD_EMPTY_CLEANUP => run_deferred(ctx, DeferredAction::CleanupMissingConfirm),
                CMD_EMPTY_SETTINGS => run_deferred(ctx, DeferredAction::OpenSettings),
                _ => {}
            }
        }

        DeferredAction::ShowTrayMenu => {
            let cmd = TrayIcon::show_context_menu_for(ctx.hwnd);
            match cmd {
                Some(TRAY_CMD_SHOW) => run_deferred(ctx, DeferredAction::RestoreFromTray),
                Some(TRAY_CMD_SETTINGS) => {
                    let need_restore = ctx
                        .inner
                        .try_borrow()
                        .map_or(false, |w| w.in_tray || unsafe { !IsWindowVisible(ctx.hwnd).as_bool() });
                    if need_restore {
                        run_deferred(ctx, DeferredAction::RestoreFromTray);
                    }
                    run_deferred(ctx, DeferredAction::OpenSettings);
                }
                Some(TRAY_CMD_EXIT) => run_deferred(ctx, DeferredAction::ExitApp),
                _ => {}
            }
        }
    }
}

fn delete_group_with_confirm(ctx: &Rc<WindowCtx>, idx: usize) {
    let info = {
        let Ok(mut w) = ctx.inner.try_borrow_mut() else {
            return;
        };
        if w.state.groups.len() <= 1 || idx >= w.state.groups.len() {
            w.set_status("至少保留一个分组");
            w.invalidate();
            return;
        }
        let g = &w.state.groups[idx];
        (g.name.clone(), g.items.len())
    };

    if info.1 > 0 {
        let msg = to_wide_null(&format!(
            "分组「{}」中有 {} 个快捷方式，删除分组不会删除磁盘文件。\n\n确定删除吗？",
            info.0, info.1
        ));
        let title = to_wide_null("删除分组");
        ctx.modal_busy.set(true);
        let ans = unsafe {
            MessageBoxW(
                ctx.hwnd,
                PCWSTR(msg.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OKCANCEL | MB_ICONQUESTION,
            )
        };
        ctx.modal_busy.set(false);
        if ans != IDOK {
            return;
        }
    }

    if let Ok(mut w) = ctx.inner.try_borrow_mut() {
        if w.state.remove_group(idx) {
            w.grid_scroll_y = 0.0;
            w.save_config_now();
            w.relayout();
            w.set_status("已删除分组");
            w.invalidate();
        }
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

unsafe fn clone_ctx(hwnd: HWND) -> Option<Rc<WindowCtx>> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowCtx;
    if ptr.is_null() {
        return None;
    }
    Rc::increment_strong_count(ptr);
    Some(Rc::from_raw(ptr))
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(ctx) = clone_ctx(hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    // Handle WM_CTLCOLOREDIT lock-free using Cells so it never conflicts with RefCell borrows
    if msg == WM_CTLCOLOREDIT {
        let hdc = HDC(wparam.0 as isize as *mut _);
        SetTextColor(hdc, ctx.edit_text_ref.get());
        SetBkColor(hdc, ctx.edit_bg_ref.get());
        return LRESULT(ctx.edit_bg_brush.get().0 as isize);
    }

    // Detach all GWLP_USERDATA & child subclasses cleanly on WM_NCDESTROY
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if IsWindow(ctx.search_edit).as_bool() {
            SetWindowLongPtrW(ctx.search_edit, GWLP_USERDATA, 0);
            if let Some(orig) = ORIG_SEARCH_PROC.with(|c| *c.borrow()) {
                SetWindowLongPtrW(
                    ctx.search_edit,
                    GWLP_WNDPROC,
                    std::mem::transmute::<WNDPROC, isize>(orig),
                );
            }
        }
        if IsWindow(ctx.rename_edit).as_bool() {
            SetWindowLongPtrW(ctx.rename_edit, GWLP_USERDATA, 0);
            if let Some(orig) = ORIG_RENAME_PROC.with(|c| *c.borrow()) {
                SetWindowLongPtrW(
                    ctx.rename_edit,
                    GWLP_WNDPROC,
                    std::mem::transmute::<WNDPROC, isize>(orig),
                );
            }
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    // Commit any active rename BEFORE processing WM_LBUTTONDOWN or WM_MOUSEWHEEL
    if msg == WM_LBUTTONDOWN || msg == WM_MOUSEWHEEL {
        let has_rename = ctx
            .inner
            .try_borrow()
            .map_or(false, |w| w.rename_target != RenameTarget::None);
        if has_rename {
            run_deferred(
                &ctx,
                DeferredAction::CommitRename {
                    restore_focus: msg == WM_MOUSEWHEEL,
                },
            );
        }
        if msg == WM_LBUTTONDOWN {
            let _ = SetFocus(ctx.hwnd);
        }
    }

    let (res, action) = {
        let Ok(mut win) = ctx.inner.try_borrow_mut() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        win.on_message(&ctx, msg, wparam, lparam)
    };
    // RefMut is dropped BEFORE running any deferred modal/re-entrant Win32 API!
    run_deferred(&ctx, action);

    if let Some(r) = res {
        r
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn search_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(ctx) = clone_ctx(hwnd) {
        if msg == WM_KEYDOWN {
            let vk = wparam.0 as u32;
            if vk == VK_ESCAPE.0 as u32 {
                let non_empty = ctx
                    .inner
                    .try_borrow()
                    .map_or(false, |w| !w.state.filter_text.is_empty());
                if non_empty {
                    run_deferred(&ctx, DeferredAction::ClearSearchText);
                } else {
                    let _ = SetFocus(ctx.hwnd);
                }
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 as u32 {
                if let Ok(mut w) = ctx.inner.try_borrow_mut() {
                    let vis = w.state.filtered_indices();
                    if let Some(&first) = vis.first() {
                        w.launch_item(first);
                    }
                }
                return LRESULT(0);
            }
        }
        if msg == WM_CHAR && (wparam.0 == 27 || wparam.0 == 13) {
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
    if let Some(ctx) = clone_ctx(hwnd) {
        if msg == WM_KEYDOWN {
            let vk = wparam.0 as u32;
            if vk == VK_RETURN.0 as u32 {
                run_deferred(&ctx, DeferredAction::CommitRename { restore_focus: true });
                return LRESULT(0);
            }
            if vk == VK_ESCAPE.0 as u32 {
                run_deferred(&ctx, DeferredAction::CancelRename);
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
