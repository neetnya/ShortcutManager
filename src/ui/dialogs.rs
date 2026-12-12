use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, InvalidateRect, SetBkColor,
    SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, HBRUSH, HDC,
    HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MoveWindow,
    PostQuitMessage, RegisterClassExW, SendMessageW, SetCursor, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL,
    GWLP_USERDATA, IDC_ARROW, IDC_HAND, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_CLOSE,
    WM_CTLCOLOREDIT, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_PAINT, WM_SETCURSOR, WM_SETFONT, WM_SYSKEYDOWN, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::model::{AppSettings, ThemeMode, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
use crate::ui::layout::RectF;
use crate::ui::theme::Theme;
use crate::win32::hotkey::format_hotkey;
use crate::win32::shell::pick_single_path_dialog;
use crate::win32::to_wide_null;
use crate::win32::window_effects::{
    apply_rounded_corners, apply_titlebar_dark_mode, center_window_on_monitor,
};

pub struct PathEditResult {
    pub display_name: String,
    pub path: String,
    pub arguments: String,
}

// ============================================================================
//  Shared Direct2D / DirectWrite helpers for dialogs
// ============================================================================

struct DialogD2D {
    d2d: ID2D1Factory,
    target: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fmt_section: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_muted: IDWriteTextFormat,
    fmt_muted_right: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_btn_bold: IDWriteTextFormat,
}

impl DialogD2D {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let mk = |size: f32,
                      weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
                      align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT|
             -> windows::core::Result<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("zh-CN"),
                )?;
                f.SetTextAlignment(align)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                Ok(f)
            };

            Ok(Self {
                d2d,
                target: None,
                brush: None,
                fmt_section: mk(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                fmt_body: mk(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                fmt_muted: mk(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                fmt_muted_right: mk(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
                fmt_btn: mk(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER)?,
                fmt_btn_bold: mk(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            })
        }
    }

    fn discard(&mut self) {
        self.brush = None;
        self.target = None;
    }

    fn ensure_target(
        &mut self,
        hwnd: HWND,
        dpi: f32,
    ) -> windows::core::Result<(ID2D1RenderTarget, ID2D1SolidColorBrush)> {
        if let (Some(rt), Some(b)) = (&self.target, &self.brush) {
            return Ok((rt.clone().into(), b.clone()));
        }
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: w, height: h },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self.d2d.CreateHwndRenderTarget(&rt_props, &hwnd_props)?;
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            let brush = rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                None,
            )?;
            self.brush = Some(brush.clone());
            self.target = Some(rt.clone());
            Ok((rt.into(), brush))
        }
    }
}

fn d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn rrect(r: RectF, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: d2d_rect(r),
        radiusX: radius,
        radiusY: radius,
    }
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

unsafe fn draw_text(
    rt: &ID2D1RenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    brush: &ID2D1SolidColorBrush,
) {
    if text.is_empty() {
        return;
    }
    let mut stack_buf = [0u16; 128];
    let mut len = 0usize;
    let mut overflow = false;
    for unit in text.encode_utf16() {
        if len < stack_buf.len() {
            stack_buf[len] = unit;
            len += 1;
        } else {
            overflow = true;
            break;
        }
    }
    if !overflow {
        rt.DrawText(
            &stack_buf[..len],
            fmt,
            &d2d_rect(rect),
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    } else {
        let wide: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(
            &wide,
            fmt,
            &d2d_rect(rect),
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn create_ui_font(dpi: f32, pt_size: f32) -> HFONT {
    let height = -((pt_size * dpi / 72.0).round() as i32);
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

unsafe fn get_window_string(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let n = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..n as usize])
}

unsafe fn set_window_string(hwnd: HWND, text: &str) {
    let w = to_wide_null(text);
    let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
}

unsafe fn calc_window_size_for_client(
    client_w_dip: f32,
    client_h_dip: f32,
    dpi: f32,
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
    ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
) -> (i32, i32) {
    let scale = dpi / 96.0;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (client_w_dip * scale).round() as i32,
        bottom: (client_h_dip * scale).round() as i32,
    };
    let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, dpi.round() as u32);
    (rc.right - rc.left, rc.bottom - rc.top)
}

unsafe fn draw_card(rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, theme: &Theme, rect: RectF) {
    let rr = rrect(rect, 10.0);
    brush.SetColor(&theme.surface);
    rt.FillRoundedRectangle(&rr, brush);
    brush.SetColor(&theme.border);
    rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
}

unsafe fn draw_radio_row(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    label: &str,
    selected: bool,
    hovered: bool,
) {
    if hovered {
        brush.SetColor(&theme.surface_subtle);
        rt.FillRoundedRectangle(&rrect(rect, 6.0), brush);
    }
    let cx = rect.left + 12.0;
    let cy = rect.center_y();
    let outer = D2D1_ELLIPSE {
        point: pt(cx, cy),
        radiusX: 7.5,
        radiusY: 7.5,
    };
    if selected {
        brush.SetColor(&theme.accent);
        rt.FillEllipse(&outer, brush);
        brush.SetColor(&theme.surface);
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: pt(cx, cy),
                radiusX: 3.2,
                radiusY: 3.2,
            },
            brush,
        );
    } else {
        brush.SetColor(&theme.border_strong);
        rt.DrawEllipse(&outer, brush, 1.5, None);
    }

    brush.SetColor(&theme.text_primary);
    draw_text(
        rt,
        label,
        fmt,
        RectF::new(rect.left + 28.0, rect.top, rect.right - 8.0, rect.bottom),
        brush,
    );
}

unsafe fn draw_toggle_row(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    label: &str,
    on: bool,
    hovered: bool,
) {
    if hovered {
        brush.SetColor(&theme.surface_subtle);
        rt.FillRoundedRectangle(&rrect(rect, 6.0), brush);
    }

    let sw_w = 36.0;
    let sw_h = 20.0;
    let sw_r = RectF::from_xywh(
        rect.right - sw_w - 6.0,
        rect.center_y() - sw_h * 0.5,
        sw_w,
        sw_h,
    );

    if on {
        brush.SetColor(&theme.accent);
        rt.FillRoundedRectangle(&rrect(sw_r, sw_h * 0.5), brush);
        let knob = D2D1_ELLIPSE {
            point: pt(sw_r.right - 10.0, sw_r.center_y()),
            radiusX: 6.5,
            radiusY: 6.5,
        };
        brush.SetColor(&D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        });
        rt.FillEllipse(&knob, brush);
    } else {
        brush.SetColor(&theme.surface_subtle);
        rt.FillRoundedRectangle(&rrect(sw_r, sw_h * 0.5), brush);
        brush.SetColor(&theme.border_strong);
        rt.DrawRoundedRectangle(&rrect(sw_r, sw_h * 0.5), brush, 1.2, None);
        let knob = D2D1_ELLIPSE {
            point: pt(sw_r.left + 10.0, sw_r.center_y()),
            radiusX: 6.0,
            radiusY: 6.0,
        };
        brush.SetColor(&theme.text_muted);
        rt.FillEllipse(&knob, brush);
    }

    brush.SetColor(&theme.text_primary);
    draw_text(
        rt,
        label,
        fmt,
        RectF::new(rect.left + 6.0, rect.top, sw_r.left - 10.0, rect.bottom),
        brush,
    );
}

unsafe fn draw_pill_chip(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    label: &str,
    active: bool,
    hovered: bool,
) {
    let rr = rrect(rect, 7.0);
    if active {
        brush.SetColor(&theme.accent_soft);
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(&theme.accent);
        rt.DrawRoundedRectangle(&rr, brush, 1.3, None);
        brush.SetColor(&theme.accent);
    } else if hovered {
        brush.SetColor(&theme.surface_subtle);
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(&theme.border_strong);
        rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
        brush.SetColor(&theme.text_primary);
    } else {
        brush.SetColor(&theme.bg);
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(&theme.border);
        rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
        brush.SetColor(&theme.text_secondary);
    }
    draw_text(rt, label, fmt, rect, brush);
}

unsafe fn draw_button(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    label: &str,
    primary: bool,
    hovered: bool,
) {
    let rr = rrect(rect, 7.0);
    if primary {
        brush.SetColor(if hovered {
            &theme.accent_hover
        } else {
            &theme.accent
        });
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(&D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        });
    } else {
        brush.SetColor(if hovered {
            &theme.surface_subtle
        } else {
            &theme.surface
        });
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(if hovered {
            &theme.border_strong
        } else {
            &theme.border
        });
        rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
        brush.SetColor(&theme.text_primary);
    }
    draw_text(rt, label, fmt, rect, brush);
}

// ============================================================================
//  Fluent Direct2D Settings Modal Dialog
// ============================================================================

const SETTINGS_W: f32 = 436.0;
const SETTINGS_H: f32 = 542.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsHit {
    None,
    CloseTray,
    CloseExit,
    ModAlt,
    ModCtrl,
    ModShift,
    ModWin,
    HotkeyBox,
    AutoStart,
    StartMinimized,
    KeepFront,
    AlwaysOnTop,
    ThemeLight,
    ThemeDark,
    SaveBtn,
    CancelBtn,
}

struct SettingsLayout {
    card_close: RectF,
    row_close_tray: RectF,
    row_close_exit: RectF,

    card_hotkey: RectF,
    mod_alt: RectF,
    mod_ctrl: RectF,
    mod_shift: RectF,
    mod_win: RectF,
    hotkey_box: RectF,

    card_behavior: RectF,
    row_autostart: RectF,
    row_start_min: RectF,
    row_keep_front: RectF,
    row_always_top: RectF,

    card_theme: RectF,
    btn_light: RectF,
    btn_dark: RectF,

    btn_save: RectF,
    btn_cancel: RectF,
}

impl SettingsLayout {
    fn compute() -> Self {
        let pad = 16.0;
        let cw = SETTINGS_W - pad * 2.0;

        // Card 1: Close behavior
        let card_close = RectF::from_xywh(pad, 14.0, cw, 94.0);
        let row_close_tray = RectF::from_xywh(pad + 10.0, card_close.top + 34.0, cw - 20.0, 26.0);
        let row_close_exit = RectF::from_xywh(pad + 10.0, card_close.top + 62.0, cw - 20.0, 26.0);

        // Card 2: Global hotkey
        let card_hotkey = RectF::from_xywh(pad, card_close.bottom + 10.0, cw, 118.0);
        let chip_y = card_hotkey.top + 48.0;
        let chip_h = 26.0;
        let chip_gap = 8.0;
        let chip_w = (cw - 28.0 - chip_gap * 3.0) / 4.0;
        let cx0 = pad + 14.0;
        let mod_alt = RectF::from_xywh(cx0, chip_y, chip_w, chip_h);
        let mod_ctrl = RectF::from_xywh(cx0 + (chip_w + chip_gap), chip_y, chip_w, chip_h);
        let mod_shift = RectF::from_xywh(cx0 + (chip_w + chip_gap) * 2.0, chip_y, chip_w, chip_h);
        let mod_win = RectF::from_xywh(cx0 + (chip_w + chip_gap) * 3.0, chip_y, chip_w, chip_h);
        let hotkey_box = RectF::from_xywh(pad + 14.0, chip_y + chip_h + 8.0, cw - 28.0, 28.0);

        // Card 3: Startup & Window behavior
        let card_behavior = RectF::from_xywh(pad, card_hotkey.bottom + 10.0, cw, 152.0);
        let row_autostart = RectF::from_xywh(pad + 10.0, card_behavior.top + 34.0, cw - 20.0, 27.0);
        let row_start_min = RectF::from_xywh(pad + 10.0, card_behavior.top + 62.0, cw - 20.0, 27.0);
        let row_keep_front = RectF::from_xywh(pad + 10.0, card_behavior.top + 90.0, cw - 20.0, 27.0);
        let row_always_top = RectF::from_xywh(pad + 10.0, card_behavior.top + 118.0, cw - 20.0, 27.0);

        // Card 4: Theme
        let card_theme = RectF::from_xywh(pad, card_behavior.bottom + 10.0, cw, 76.0);
        let th_w = (cw - 28.0 - 10.0) * 0.5;
        let btn_light = RectF::from_xywh(pad + 14.0, card_theme.top + 36.0, th_w, 28.0);
        let btn_dark = RectF::from_xywh(pad + 14.0 + th_w + 10.0, card_theme.top + 36.0, th_w, 28.0);

        // Footer buttons
        let fy = card_theme.bottom + 14.0;
        let btn_cancel = RectF::from_xywh(SETTINGS_W - pad - 82.0, fy, 82.0, 32.0);
        let btn_save = RectF::from_xywh(btn_cancel.left - 8.0 - 82.0, fy, 82.0, 32.0);

        Self {
            card_close,
            row_close_tray,
            row_close_exit,
            card_hotkey,
            mod_alt,
            mod_ctrl,
            mod_shift,
            mod_win,
            hotkey_box,
            card_behavior,
            row_autostart,
            row_start_min,
            row_keep_front,
            row_always_top,
            card_theme,
            btn_light,
            btn_dark,
            btn_save,
            btn_cancel,
        }
    }

    fn hit(&self, x: f32, y: f32) -> SettingsHit {
        if self.row_close_tray.contains(x, y) { return SettingsHit::CloseTray; }
        if self.row_close_exit.contains(x, y) { return SettingsHit::CloseExit; }
        if self.mod_alt.contains(x, y) { return SettingsHit::ModAlt; }
        if self.mod_ctrl.contains(x, y) { return SettingsHit::ModCtrl; }
        if self.mod_shift.contains(x, y) { return SettingsHit::ModShift; }
        if self.mod_win.contains(x, y) { return SettingsHit::ModWin; }
        if self.hotkey_box.contains(x, y) { return SettingsHit::HotkeyBox; }
        if self.row_autostart.contains(x, y) { return SettingsHit::AutoStart; }
        if self.row_start_min.contains(x, y) { return SettingsHit::StartMinimized; }
        if self.row_keep_front.contains(x, y) { return SettingsHit::KeepFront; }
        if self.row_always_top.contains(x, y) { return SettingsHit::AlwaysOnTop; }
        if self.btn_light.contains(x, y) { return SettingsHit::ThemeLight; }
        if self.btn_dark.contains(x, y) { return SettingsHit::ThemeDark; }
        if self.btn_save.contains(x, y) { return SettingsHit::SaveBtn; }
        if self.btn_cancel.contains(x, y) { return SettingsHit::CancelBtn; }
        SettingsHit::None
    }
}

struct SettingsWindowState {
    hwnd: HWND,
    dpi: f32,
    d2d: DialogD2D,
    layout: SettingsLayout,
    draft: AppSettings,
    hover: SettingsHit,
    capturing_hotkey: bool,
    tracking_mouse: bool,
    accepted: bool,
    closed: bool,
}

unsafe fn draw_settings_scene(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    d2d: &DialogD2D,
    lay: &SettingsLayout,
    draft: &AppSettings,
    hover: SettingsHit,
    capturing_hotkey: bool,
) {
    let theme = Theme::for_mode(draft.theme);
    rt.Clear(Some(&theme.bg));

    // Card 1: Close behavior
    draw_card(rt, brush, &theme, lay.card_close);
    brush.SetColor(&theme.text_primary);
    draw_text(
        rt,
        "关闭按钮行为",
        &d2d.fmt_section,
        RectF::from_xywh(lay.card_close.left + 14.0, lay.card_close.top + 8.0, 200.0, 22.0),
        brush,
    );
    draw_radio_row(
        rt,
        brush,
        &theme,
        &d2d.fmt_body,
        lay.row_close_tray,
        "关闭时最小化到托盘（后台继续运行）",
        draft.close_to_tray,
        hover == SettingsHit::CloseTray,
    );
    draw_radio_row(
        rt,
        brush,
        &theme,
        &d2d.fmt_body,
        lay.row_close_exit,
        "关闭时直接退出软件",
        !draft.close_to_tray,
        hover == SettingsHit::CloseExit,
    );

    // Card 2: Global hotkey
    draw_card(rt, brush, &theme, lay.card_hotkey);
    brush.SetColor(&theme.text_primary);
    draw_text(
        rt,
        "全局唤起快捷键",
        &d2d.fmt_section,
        RectF::from_xywh(lay.card_hotkey.left + 14.0, lay.card_hotkey.top + 8.0, 160.0, 20.0),
        brush,
    );
    brush.SetColor(&theme.text_muted);
    draw_text(
        rt,
        "在任意程序中按下该组合键即可唤起窗口",
        &d2d.fmt_muted,
        RectF::from_xywh(lay.card_hotkey.left + 14.0, lay.card_hotkey.top + 27.0, 360.0, 18.0),
        brush,
    );
    draw_pill_chip(rt, brush, &theme, &d2d.fmt_btn_bold, lay.mod_alt, "Alt", draft.hotkey_modifiers & MOD_ALT != 0, hover == SettingsHit::ModAlt);
    draw_pill_chip(rt, brush, &theme, &d2d.fmt_btn_bold, lay.mod_ctrl, "Ctrl", draft.hotkey_modifiers & MOD_CONTROL != 0, hover == SettingsHit::ModCtrl);
    draw_pill_chip(rt, brush, &theme, &d2d.fmt_btn_bold, lay.mod_shift, "Shift", draft.hotkey_modifiers & MOD_SHIFT != 0, hover == SettingsHit::ModShift);
    draw_pill_chip(rt, brush, &theme, &d2d.fmt_btn_bold, lay.mod_win, "Win", draft.hotkey_modifiers & MOD_WIN != 0, hover == SettingsHit::ModWin);

    let hk_rr = rrect(lay.hotkey_box, 7.0);
    if capturing_hotkey {
        brush.SetColor(&theme.accent_soft);
        rt.FillRoundedRectangle(&hk_rr, brush);
        brush.SetColor(&theme.accent);
        rt.DrawRoundedRectangle(&hk_rr, brush, 1.5, None);
        brush.SetColor(&theme.accent);
        draw_text(
            rt,
            "请按下任意主键（Esc 取消）...",
            &d2d.fmt_body,
            RectF::new(lay.hotkey_box.left + 10.0, lay.hotkey_box.top, lay.hotkey_box.right - 10.0, lay.hotkey_box.bottom),
            brush,
        );
    } else {
        brush.SetColor(&theme.bg);
        rt.FillRoundedRectangle(&hk_rr, brush);
        brush.SetColor(if hover == SettingsHit::HotkeyBox {
            &theme.accent_border
        } else {
            &theme.border
        });
        rt.DrawRoundedRectangle(&hk_rr, brush, 1.0, None);
        let hk_str = format_hotkey(draft.hotkey_modifiers, draft.hotkey_key);
        brush.SetColor(&theme.text_primary);
        draw_text(
            rt,
            &hk_str,
            &d2d.fmt_section,
            RectF::new(lay.hotkey_box.left + 10.0, lay.hotkey_box.top, lay.hotkey_box.right - 90.0, lay.hotkey_box.bottom),
            brush,
        );
        brush.SetColor(&theme.text_muted);
        draw_text(
            rt,
            "点击修改主键",
            &d2d.fmt_muted_right,
            RectF::new(lay.hotkey_box.right - 96.0, lay.hotkey_box.top, lay.hotkey_box.right - 10.0, lay.hotkey_box.bottom),
            brush,
        );
    }

    // Card 3: Startup & Window behavior
    draw_card(rt, brush, &theme, lay.card_behavior);
    brush.SetColor(&theme.text_primary);
    draw_text(
        rt,
        "启动与窗口行为",
        &d2d.fmt_section,
        RectF::from_xywh(lay.card_behavior.left + 14.0, lay.card_behavior.top + 8.0, 200.0, 22.0),
        brush,
    );
    draw_toggle_row(rt, brush, &theme, &d2d.fmt_body, lay.row_autostart, "开机自动启动", draft.auto_start, hover == SettingsHit::AutoStart);
    draw_toggle_row(rt, brush, &theme, &d2d.fmt_body, lay.row_start_min, "启动后最小化到托盘（后台运行）", draft.start_minimized, hover == SettingsHit::StartMinimized);
    draw_toggle_row(rt, brush, &theme, &d2d.fmt_body, lay.row_keep_front, "打开条目后短暂置顶 4 秒（方便连开）", draft.keep_front_after_open, hover == SettingsHit::KeepFront);
    draw_toggle_row(rt, brush, &theme, &d2d.fmt_body, lay.row_always_top, "窗口始终置顶", draft.always_on_top, hover == SettingsHit::AlwaysOnTop);

    // Card 4: Theme
    draw_card(rt, brush, &theme, lay.card_theme);
    brush.SetColor(&theme.text_primary);
    draw_text(
        rt,
        "外观主题",
        &d2d.fmt_section,
        RectF::from_xywh(lay.card_theme.left + 14.0, lay.card_theme.top + 8.0, 200.0, 22.0),
        brush,
    );
    draw_pill_chip(rt, brush, &theme, &d2d.fmt_btn_bold, lay.btn_light, "浅色主题 (Light)", draft.theme == ThemeMode::Light, hover == SettingsHit::ThemeLight);
    draw_pill_chip(rt, brush, &theme, &d2d.fmt_btn_bold, lay.btn_dark, "深色主题 (Dark)", draft.theme == ThemeMode::Dark, hover == SettingsHit::ThemeDark);

    // Footer buttons
    draw_button(rt, brush, &theme, &d2d.fmt_btn_bold, lay.btn_save, "保存", true, hover == SettingsHit::SaveBtn);
    draw_button(rt, brush, &theme, &d2d.fmt_btn, lay.btn_cancel, "取消", false, hover == SettingsHit::CancelBtn);
}

pub fn show_settings_dialog(
    owner: HWND,
    dpi: f32,
    current: &AppSettings,
    active_modal: &Cell<HWND>,
) -> Option<AppSettings> {
    unsafe {
        let d2d = DialogD2D::new().ok()?;
        let hinst = HINSTANCE(GetModuleHandleW(PCWSTR::null()).ok()?.0);
        let class_name = to_wide_null("SM_FluentSettingsDialog");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let ex_style = WS_EX_DLGMODALFRAME;
        let (w, h) = calc_window_size_for_client(SETTINGS_W, SETTINGS_H, dpi, style, ex_style);

        let title = to_wide_null("设置");
        let dlg = CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            0,
            0,
            w,
            h,
            owner,
            None,
            hinst,
            None,
        )
        .ok()?;

        apply_rounded_corners(dlg);
        apply_titlebar_dark_mode(dlg, current.theme == ThemeMode::Dark);
        center_window_on_monitor(dlg, owner);

        let state = Rc::new(RefCell::new(SettingsWindowState {
            hwnd: dlg,
            dpi,
            d2d,
            layout: SettingsLayout::compute(),
            draft: current.clone(),
            hover: SettingsHit::None,
            capturing_hotkey: false,
            tracking_mouse: false,
            accepted: false,
            closed: false,
        }));
        SetWindowLongPtrW(dlg, GWLP_USERDATA, Rc::as_ptr(&state) as isize);
        active_modal.set(dlg);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetFocus(dlg);

        let mut msg = MSG::default();
        while !state.borrow().closed {
            let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    // Re-post application WM_QUIT so the outer main loop exits cleanly
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        active_modal.set(HWND::default());
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = EnableWindow(owner, true);
        let _ = DestroyWindow(dlg);
        let _ = SetFocus(owner);

        let st = state.borrow();
        if st.accepted {
            Some(st.draft.clone())
        } else {
            None
        }
    }
}

unsafe fn borrow_rc<T>(hwnd: HWND) -> Option<Rc<RefCell<T>>> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<T>;
    if ptr.is_null() {
        return None;
    }
    Rc::increment_strong_count(ptr);
    Some(Rc::from_raw(ptr))
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(state_rc) = borrow_rc::<SettingsWindowState>(hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let Ok(mut st) = state_rc.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let scale = st.dpi / 96.0;

    match msg {
        WM_ERASEBKGND => LRESULT(1),

        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let dpi = st.dpi;
            if let Ok((rt, brush)) = st.d2d.ensure_target(hwnd, dpi) {
                rt.BeginDraw();
                draw_settings_scene(&rt, &brush, &st.d2d, &st.layout, &st.draft, st.hover, st.capturing_hotkey);
                if rt.EndDraw(None, None).is_err() {
                    st.d2d.discard();
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == 1 {
                let idc = if st.hover != SettingsHit::None {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                if let Ok(c) = LoadCursorW(HINSTANCE::default(), idc) {
                    SetCursor(c);
                }
                return LRESULT(1);
            }
            drop(st);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_MOUSEMOVE => {
            if !st.tracking_mouse {
                st.tracking_mouse = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            let x = ((lparam.0 & 0xFFFF) as i16 as f32) / scale;
            let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / scale;
            let hit = st.layout.hit(x, y);
            if hit != st.hover {
                st.hover = hit;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            st.tracking_mouse = false;
            if st.hover != SettingsHit::None {
                st.hover = SettingsHit::None;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_LBUTTONDOWN => {
            let x = ((lparam.0 & 0xFFFF) as i16 as f32) / scale;
            let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / scale;
            let hit = st.layout.hit(x, y);

            if hit != SettingsHit::HotkeyBox {
                st.capturing_hotkey = false;
            }

            let toggle_mod = |mods: &mut u32, flag: u32| {
                let next = *mods ^ flag;
                if next != 0 {
                    *mods = next;
                }
            };

            match hit {
                SettingsHit::CloseTray => st.draft.close_to_tray = true,
                SettingsHit::CloseExit => st.draft.close_to_tray = false,
                SettingsHit::ModAlt => toggle_mod(&mut st.draft.hotkey_modifiers, MOD_ALT),
                SettingsHit::ModCtrl => toggle_mod(&mut st.draft.hotkey_modifiers, MOD_CONTROL),
                SettingsHit::ModShift => toggle_mod(&mut st.draft.hotkey_modifiers, MOD_SHIFT),
                SettingsHit::ModWin => toggle_mod(&mut st.draft.hotkey_modifiers, MOD_WIN),
                SettingsHit::HotkeyBox => st.capturing_hotkey = !st.capturing_hotkey,
                SettingsHit::AutoStart => st.draft.auto_start = !st.draft.auto_start,
                SettingsHit::StartMinimized => st.draft.start_minimized = !st.draft.start_minimized,
                SettingsHit::KeepFront => st.draft.keep_front_after_open = !st.draft.keep_front_after_open,
                SettingsHit::AlwaysOnTop => st.draft.always_on_top = !st.draft.always_on_top,
                SettingsHit::ThemeLight => {
                    st.draft.theme = ThemeMode::Light;
                    apply_titlebar_dark_mode(st.hwnd, false);
                }
                SettingsHit::ThemeDark => {
                    st.draft.theme = ThemeMode::Dark;
                    apply_titlebar_dark_mode(st.hwnd, true);
                }
                SettingsHit::SaveBtn => {
                    st.draft.normalize();
                    st.accepted = true;
                    st.closed = true;
                    return LRESULT(0);
                }
                SettingsHit::CancelBtn => {
                    st.accepted = false;
                    st.closed = true;
                    return LRESULT(0);
                }
                SettingsHit::None => {}
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }

        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            if new_dpi >= 96.0 {
                st.dpi = new_dpi;
                st.d2d.discard();
                let suggested = *(lparam.0 as *const RECT);
                drop(st);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u32;
            if st.capturing_hotkey {
                if vk == VK_ESCAPE.0 as u32 {
                    st.capturing_hotkey = false;
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if is_valid_hotkey_vk(vk) {
                    st.draft.hotkey_key = vk;
                    st.capturing_hotkey = false;
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            if vk == VK_ESCAPE.0 as u32 {
                st.accepted = false;
                st.closed = true;
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 as u32 {
                st.draft.normalize();
                st.accepted = true;
                st.closed = true;
                return LRESULT(0);
            }
            drop(st);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_CLOSE => {
            st.accepted = false;
            st.closed = true;
            LRESULT(0)
        }

        _ => {
            drop(st);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

// ============================================================================
//  Fluent Direct2D Path Edit Modal Dialog (with themed borderless EDITs)
// ============================================================================

const PATH_W: f32 = 476.0;
const PATH_H: f32 = 278.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathHit {
    None,
    BrowseFile,
    BrowseDir,
    OkBtn,
    CancelBtn,
}

struct PathLayout {
    card: RectF,
    name_pill: RectF,
    path_pill: RectF,
    btn_file: RectF,
    btn_dir: RectF,
    args_pill: RectF,
    btn_ok: RectF,
    btn_cancel: RectF,
}

impl PathLayout {
    fn compute() -> Self {
        let pad = 16.0;
        let cw = PATH_W - pad * 2.0;
        let card = RectF::from_xywh(pad, 14.0, cw, 194.0);
        let ix = pad + 14.0;
        let iw = cw - 28.0;

        let name_pill = RectF::from_xywh(ix, card.top + 34.0, iw, 28.0);
        let btn_dir = RectF::from_xywh(ix + iw - 68.0, card.top + 96.0, 68.0, 28.0);
        let btn_file = RectF::from_xywh(btn_dir.left - 6.0 - 60.0, card.top + 96.0, 60.0, 28.0);
        let path_pill = RectF::from_xywh(ix, card.top + 96.0, btn_file.left - 8.0 - ix, 28.0);
        let args_pill = RectF::from_xywh(ix, card.top + 156.0, iw, 28.0);

        let fy = card.bottom + 14.0;
        let btn_cancel = RectF::from_xywh(PATH_W - pad - 82.0, fy, 82.0, 32.0);
        let btn_ok = RectF::from_xywh(btn_cancel.left - 8.0 - 82.0, fy, 82.0, 32.0);

        Self {
            card,
            name_pill,
            path_pill,
            btn_file,
            btn_dir,
            args_pill,
            btn_ok,
            btn_cancel,
        }
    }

    fn hit(&self, x: f32, y: f32) -> PathHit {
        if self.btn_file.contains(x, y) { return PathHit::BrowseFile; }
        if self.btn_dir.contains(x, y) { return PathHit::BrowseDir; }
        if self.btn_ok.contains(x, y) { return PathHit::OkBtn; }
        if self.btn_cancel.contains(x, y) { return PathHit::CancelBtn; }
        PathHit::None
    }
}

struct PathDialogState {
    dpi: f32,
    theme: Theme,
    d2d: DialogD2D,
    layout: PathLayout,
    edit_name: HWND,
    edit_path: HWND,
    edit_args: HWND,
    edit_font: HFONT,
    edit_bg_brush: HBRUSH,
    hover: PathHit,
    tracking_mouse: bool,
    error_text: Option<&'static str>,
    accepted: bool,
    closed: bool,
    result: Option<PathEditResult>,
}

fn is_valid_hotkey_vk(vk: u32) -> bool {
    matches!(
        vk,
        0x30..=0x39        // 0-9
        | 0x41..=0x5A      // A-Z
        | 0x70..=0x7B      // F1-F12
        | 0x20             // Space
        | 0x21..=0x28      // PageUp/Down, End, Home, Arrows
        | 0x2D..=0x2E      // Insert, Delete
        | 0xBA..=0xC0      // OEM punctuation / `
        | 0xDB..=0xDF      // OEM brackets
    )
}

unsafe fn position_path_edits(st: &PathDialogState) {
    let scale = st.dpi / 96.0;
    for (h, pill) in [
        (st.edit_name, st.layout.name_pill),
        (st.edit_path, st.layout.path_pill),
        (st.edit_args, st.layout.args_pill),
    ] {
        let _ = MoveWindow(
            h,
            ((pill.left + 8.0) * scale).round() as i32,
            ((pill.top + 5.0) * scale).round() as i32,
            ((pill.width() - 16.0) * scale).round().max(20.0) as i32,
            ((pill.height() - 10.0) * scale).round().max(16.0) as i32,
            true,
        );
    }
}

unsafe fn try_accept_path_dialog(st: &mut PathDialogState, hwnd: HWND) {
    let path_str = get_window_string(st.edit_path);
    if path_str.trim().is_empty() {
        st.error_text = Some("目标路径不能为空");
        let _ = SetFocus(st.edit_path);
        let _ = InvalidateRect(hwnd, None, false);
        return;
    }
    st.error_text = None;
    st.result = Some(PathEditResult {
        display_name: get_window_string(st.edit_name),
        path: path_str,
        arguments: get_window_string(st.edit_args),
    });
    st.accepted = true;
    st.closed = true;
}

pub fn show_path_edit_dialog(
    owner: HWND,
    dpi: f32,
    dark: bool,
    initial_name: &str,
    initial_path: &str,
    initial_args: &str,
    active_modal: &Cell<HWND>,
) -> Option<PathEditResult> {
    unsafe {
        let d2d = DialogD2D::new().ok()?;
        let hinst = HINSTANCE(GetModuleHandleW(PCWSTR::null()).ok()?.0);
        let class_name = to_wide_null("SM_FluentPathEditDialog");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(path_dlg_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let ex_style = WS_EX_DLGMODALFRAME;
        let (w, h) = calc_window_size_for_client(PATH_W, PATH_H, dpi, style, ex_style);

        let title = to_wide_null("编辑快捷方式");
        let dlg = CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            0,
            0,
            w,
            h,
            owner,
            None,
            hinst,
            None,
        )
        .ok()?;

        apply_rounded_corners(dlg);
        apply_titlebar_dark_mode(dlg, dark);
        center_window_on_monitor(dlg, owner);

        let theme = if dark { Theme::dark() } else { Theme::light() };
        let font = create_ui_font(dpi, 9.5);
        let edit_bg_brush = CreateSolidBrush(theme.edit_bg_ref);
        let layout = PathLayout::compute();
        let scale = dpi / 96.0;
        let cls_edit = to_wide_null("EDIT");

        struct PathInitGuard {
            dlg: HWND,
            font: HFONT,
            brush: HBRUSH,
        }
        impl Drop for PathInitGuard {
            fn drop(&mut self) {
                unsafe {
                    if !self.dlg.is_invalid() {
                        let _ = DestroyWindow(self.dlg);
                    }
                    if !self.font.is_invalid() {
                        let _ = DeleteObject(self.font);
                    }
                    if !self.brush.is_invalid() {
                        let _ = DeleteObject(self.brush);
                    }
                }
            }
        }
        let mut guard = PathInitGuard {
            dlg,
            font,
            brush: edit_bg_brush,
        };

        let mk_edit = |text: &str, pill: RectF| -> windows::core::Result<HWND> {
            let t = to_wide_null(text);
            let h = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_edit.as_ptr()),
                PCWSTR(t.as_ptr()),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                10,
                10,
                dlg,
                None,
                hinst,
                None,
            )?;
            let _ = SendMessageW(h, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            let _ = MoveWindow(
                h,
                ((pill.left + 8.0) * scale).round() as i32,
                ((pill.top + 5.0) * scale).round() as i32,
                ((pill.width() - 16.0) * scale).round().max(20.0) as i32,
                ((pill.height() - 10.0) * scale).round().max(16.0) as i32,
                false,
            );
            Ok(h)
        };

        let edit_name = mk_edit(initial_name, layout.name_pill).ok()?;
        let edit_path = mk_edit(initial_path, layout.path_pill).ok()?;
        let edit_args = mk_edit(initial_args, layout.args_pill).ok()?;

        let state = Rc::new(RefCell::new(PathDialogState {
            dpi,
            theme,
            d2d,
            layout,
            edit_name,
            edit_path,
            edit_args,
            edit_font: font,
            edit_bg_brush,
            hover: PathHit::None,
            tracking_mouse: false,
            error_text: None,
            accepted: false,
            closed: false,
            result: None,
        }));
        // State now owns font & brush so WM_DPICHANGED can replace font cleanly
        guard.font = HFONT::default();
        guard.brush = HBRUSH::default();
        SetWindowLongPtrW(dlg, GWLP_USERDATA, Rc::as_ptr(&state) as isize);
        active_modal.set(dlg);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetFocus(edit_path);
        let _ = SendMessageW(edit_path, EM_SETSEL, WPARAM(0), LPARAM(-1));

        let mut msg = MSG::default();
        while !state.borrow().closed {
            let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            if msg.message == WM_KEYDOWN {
                let vk = msg.wParam.0 as u32;
                if vk == VK_TAB.0 as u32 {
                    let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let edits = [edit_name, edit_path, edit_args];
                    let focused = GetFocus();
                    let cur = edits.iter().position(|&h| h == focused).unwrap_or(0);
                    let next = if shift {
                        (cur + edits.len() - 1) % edits.len()
                    } else {
                        (cur + 1) % edits.len()
                    };
                    let _ = SetFocus(edits[next]);
                    let _ = SendMessageW(edits[next], EM_SETSEL, WPARAM(0), LPARAM(-1));
                    continue;
                }
                if vk == VK_ESCAPE.0 as u32 {
                    state.borrow_mut().closed = true;
                    continue;
                }
                if vk == VK_RETURN.0 as u32 {
                    let mut st = state.borrow_mut();
                    try_accept_path_dialog(&mut st, dlg);
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        active_modal.set(HWND::default());
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = EnableWindow(owner, true);
        let _ = DestroyWindow(dlg);
        guard.dlg = HWND::default();
        let (final_font, final_brush) = {
            let st = state.borrow();
            (st.edit_font, st.edit_bg_brush)
        };
        if !final_font.is_invalid() {
            let _ = DeleteObject(final_font);
        }
        if !final_brush.is_invalid() {
            let _ = DeleteObject(final_brush);
        }
        let _ = SetFocus(owner);

        let mut st = state.borrow_mut();
        if st.accepted {
            st.result.take()
        } else {
            None
        }
    }
}

unsafe extern "system" fn path_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(state_rc) = borrow_rc::<PathDialogState>(hwnd) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    if msg == WM_LBUTTONDOWN {
        let (hit, edit_path) = {
            let Ok(st) = state_rc.try_borrow() else {
                return LRESULT(0);
            };
            let scale = st.dpi / 96.0;
            let x = ((lparam.0 & 0xFFFF) as i16 as f32) / scale;
            let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / scale;
            (st.layout.hit(x, y), st.edit_path)
        };
        // No RefMut held while running nested IFileOpenDialog modal loop!
        match hit {
            PathHit::BrowseFile => {
                if let Some(p) = pick_single_path_dialog(hwnd, false) {
                    set_window_string(edit_path, &p);
                }
            }
            PathHit::BrowseDir => {
                if let Some(p) = pick_single_path_dialog(hwnd, true) {
                    set_window_string(edit_path, &p);
                }
            }
            PathHit::OkBtn => {
                if let Ok(mut st) = state_rc.try_borrow_mut() {
                    try_accept_path_dialog(&mut st, hwnd);
                }
            }
            PathHit::CancelBtn => {
                if let Ok(mut st) = state_rc.try_borrow_mut() {
                    st.accepted = false;
                    st.closed = true;
                }
            }
            PathHit::None => {}
        }
        return LRESULT(0);
    }

    let Ok(mut st) = state_rc.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let scale = st.dpi / 96.0;

    match msg {
        WM_ERASEBKGND => LRESULT(1),

        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as isize as *mut _);
            SetTextColor(hdc, st.theme.edit_text_ref);
            SetBkColor(hdc, st.theme.edit_bg_ref);
            LRESULT(st.edit_bg_brush.0 as isize)
        }

        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let dpi = st.dpi;
            if let Ok((rt, brush)) = st.d2d.ensure_target(hwnd, dpi) {
                rt.BeginDraw();
                let theme = &st.theme;
                rt.Clear(Some(&theme.bg));
                draw_card(&rt, &brush, theme, st.layout.card);

                let draw_field_label = |text: &str, y: f32| {
                    brush.SetColor(&theme.text_secondary);
                    draw_text(
                        &rt,
                        text,
                        &st.d2d.fmt_muted,
                        RectF::from_xywh(st.layout.card.left + 14.0, y, 360.0, 20.0),
                        &brush,
                    );
                };

                let draw_input_frame = |r: RectF| {
                    let rr = rrect(r, 6.0);
                    brush.SetColor(&theme.surface);
                    rt.FillRoundedRectangle(&rr, &brush);
                    brush.SetColor(&theme.border_strong);
                    rt.DrawRoundedRectangle(&rr, &brush, 1.0, None);
                };

                draw_field_label("显示名称（留空则使用默认文件名）", st.layout.card.top + 12.0);
                draw_input_frame(st.layout.name_pill);

                draw_field_label("目标路径（文件或文件夹）", st.layout.card.top + 74.0);
                draw_input_frame(st.layout.path_pill);
                draw_button(&rt, &brush, theme, &st.d2d.fmt_btn, st.layout.btn_file, "文件...", false, st.hover == PathHit::BrowseFile);
                draw_button(&rt, &brush, theme, &st.d2d.fmt_btn, st.layout.btn_dir, "文件夹...", false, st.hover == PathHit::BrowseDir);

                draw_field_label("启动参数（可选）", st.layout.card.top + 134.0);
                draw_input_frame(st.layout.args_pill);

                if let Some(err) = st.error_text {
                    brush.SetColor(&theme.warning);
                    draw_text(
                        &rt,
                        err,
                        &st.d2d.fmt_muted,
                        RectF::from_xywh(16.0, st.layout.btn_ok.top, 240.0, 32.0),
                        &brush,
                    );
                }

                draw_button(&rt, &brush, theme, &st.d2d.fmt_btn_bold, st.layout.btn_ok, "确定", true, st.hover == PathHit::OkBtn);
                draw_button(&rt, &brush, theme, &st.d2d.fmt_btn, st.layout.btn_cancel, "取消", false, st.hover == PathHit::CancelBtn);

                if rt.EndDraw(None, None).is_err() {
                    st.d2d.discard();
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            if new_dpi >= 96.0 {
                st.dpi = new_dpi;
                st.d2d.discard();
                let new_font = create_ui_font(new_dpi, 9.5);
                let old_font = st.edit_font;
                st.edit_font = new_font;
                for h in [st.edit_name, st.edit_path, st.edit_args] {
                    let _ = SendMessageW(h, WM_SETFONT, WPARAM(new_font.0 as usize), LPARAM(1));
                }
                if !old_font.is_invalid() {
                    let _ = DeleteObject(old_font);
                }
                position_path_edits(&st);
                let suggested = *(lparam.0 as *const RECT);
                drop(st);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == 1 {
                let idc = if st.hover != PathHit::None { IDC_HAND } else { IDC_ARROW };
                if let Ok(c) = LoadCursorW(HINSTANCE::default(), idc) {
                    SetCursor(c);
                }
                return LRESULT(1);
            }
            drop(st);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_MOUSEMOVE => {
            if !st.tracking_mouse {
                st.tracking_mouse = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            let x = ((lparam.0 & 0xFFFF) as i16 as f32) / scale;
            let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / scale;
            let hit = st.layout.hit(x, y);
            if hit != st.hover {
                st.hover = hit;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            st.tracking_mouse = false;
            if st.hover != PathHit::None {
                st.hover = PathHit::None;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_CLOSE => {
            st.accepted = false;
            st.closed = true;
            LRESULT(0)
        }

        _ => {
            drop(st);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}
