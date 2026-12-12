use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use crate::model::ThemeMode;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub bg: D2D1_COLOR_F,
    pub surface: D2D1_COLOR_F,
    pub surface_hover: D2D1_COLOR_F,
    pub surface_subtle: D2D1_COLOR_F,
    pub header_bg: D2D1_COLOR_F,
    pub border: D2D1_COLOR_F,
    pub border_strong: D2D1_COLOR_F,
    pub text_primary: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub text_muted: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub accent_soft: D2D1_COLOR_F,
    pub accent_border: D2D1_COLOR_F,
    pub tab_active_bg: D2D1_COLOR_F,
    pub badge_bg: D2D1_COLOR_F,
    pub badge_active_bg: D2D1_COLOR_F,
    pub warning: D2D1_COLOR_F,
    pub scrollbar_thumb: D2D1_COLOR_F,
    pub scrollbar_thumb_hover: D2D1_COLOR_F,
    pub drop_overlay_bg: D2D1_COLOR_F,
    pub folder_fallback: D2D1_COLOR_F,
    pub folder_fallback_tab: D2D1_COLOR_F,
    pub file_fallback: D2D1_COLOR_F,
    // Win32 COLORREF values for native EDIT controls to match seamlessly
    pub edit_bg_ref: COLORREF,
    pub edit_text_ref: COLORREF,
}

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    rgba(r, g, b, 1.0)
}

const fn colorref(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

impl Theme {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    pub const fn light() -> Self {
        Self {
            dark: false,
            bg: rgb(0xF4, 0xF6, 0xFB),
            surface: rgb(0xFF, 0xFF, 0xFF),
            surface_hover: rgb(0xF0, 0xF5, 0xFF),
            surface_subtle: rgb(0xEA, 0xEE, 0xF6),
            header_bg: rgb(0xFF, 0xFF, 0xFF),
            border: rgb(0xE2, 0xE7, 0xF0),
            border_strong: rgb(0xC9, 0xD3, 0xE5),
            text_primary: rgb(0x18, 0x1D, 0x27),
            text_secondary: rgb(0x52, 0x5E, 0x75),
            text_muted: rgb(0x88, 0x94, 0xAA),
            accent: rgb(0x2F, 0x6F, 0xED),
            accent_hover: rgb(0x46, 0x82, 0xF5),
            accent_soft: rgb(0xE8, 0xF0, 0xFE),
            accent_border: rgb(0x9C, 0xBE, 0xFA),
            tab_active_bg: rgb(0xE8, 0xF0, 0xFE),
            badge_bg: rgb(0xE6, 0xEB, 0xF4),
            badge_active_bg: rgb(0xCF, 0xDF, 0xFC),
            warning: rgb(0xD9, 0x77, 0x06),
            scrollbar_thumb: rgba(0x64, 0x74, 0x8B, 0.32),
            scrollbar_thumb_hover: rgba(0x64, 0x74, 0x8B, 0.56),
            drop_overlay_bg: rgba(0x2F, 0x6F, 0xED, 0.10),
            folder_fallback: rgb(0xF2, 0xB0, 0x2E),
            folder_fallback_tab: rgb(0xD9, 0x9A, 0x1E),
            file_fallback: rgb(0x8A, 0x96, 0xA8),
            edit_bg_ref: colorref(0xFF, 0xFF, 0xFF),
            edit_text_ref: colorref(0x18, 0x1D, 0x27),
        }
    }

    pub const fn dark() -> Self {
        Self {
            dark: true,
            bg: rgb(0x14, 0x18, 0x21),
            surface: rgb(0x1C, 0x22, 0x2E),
            surface_hover: rgb(0x23, 0x2B, 0x3B),
            surface_subtle: rgb(0x24, 0x2B, 0x3A),
            header_bg: rgb(0x19, 0x1E, 0x29),
            border: rgb(0x2B, 0x33, 0x45),
            border_strong: rgb(0x3D, 0x47, 0x5E),
            text_primary: rgb(0xEE, 0xF2, 0xF8),
            text_secondary: rgb(0xA0, 0xAC, 0xC2),
            text_muted: rgb(0x70, 0x7C, 0x94),
            accent: rgb(0x5B, 0x8F, 0xF9),
            accent_hover: rgb(0x75, 0xA2, 0xFA),
            accent_soft: rgb(0x20, 0x2F, 0x4E),
            accent_border: rgb(0x4A, 0x76, 0xD1),
            tab_active_bg: rgb(0x20, 0x2F, 0x4E),
            badge_bg: rgb(0x2A, 0x32, 0x44),
            badge_active_bg: rgb(0x2D, 0x43, 0x70),
            warning: rgb(0xFB, 0xBF, 0x24),
            scrollbar_thumb: rgba(0x94, 0xA3, 0xB8, 0.28),
            scrollbar_thumb_hover: rgba(0x94, 0xA3, 0xB8, 0.52),
            drop_overlay_bg: rgba(0x5B, 0x8F, 0xF9, 0.14),
            folder_fallback: rgb(0xF5, 0xBC, 0x42),
            folder_fallback_tab: rgb(0xD9, 0x9E, 0x26),
            file_fallback: rgb(0x7B, 0x89, 0xA1),
            edit_bg_ref: colorref(0x1C, 0x22, 0x2E),
            edit_text_ref: colorref(0xEE, 0xF2, 0xF8),
        }
    }
}
