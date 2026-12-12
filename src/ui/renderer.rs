use std::collections::HashMap;

use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_DASH, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
    D2D1_WINDOW_STATE_OCCLUDED,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::model::{AppSettings, AppState};
use crate::storage::PathResolver;
use crate::ui::layout::{HitTarget, RectF, UiLayout, ICON_DIP};
use crate::ui::theme::Theme;
use crate::win32::hotkey::format_hotkey;
use crate::win32::icons::{IconBitmapData, IconService};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragIndicator {
    Tile { item_idx: usize, insert_after: bool },
    Tab { group_idx: usize, insert_after: bool },
    TabEnd,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderViewState {
    pub hover: HitTarget,
    pub pressed: HitTarget,
    pub drag_indicator: Option<DragIndicator>,
    pub dragging_tile: Option<usize>,
    pub dragging_tab: Option<usize>,
    pub search_focused: bool,
    pub renaming_tile: Option<usize>,
    pub renaming_tab: Option<usize>,
    pub hotkey_registered: bool,
}

const MAX_D2D_ICON_BITMAPS: usize = 512;

pub struct Renderer {
    d2d_factory: ID2D1Factory,
    _dwrite_factory: IDWriteFactory,
    target: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    icon_bitmaps: HashMap<String, ID2D1Bitmap>,
    dashed_stroke: Option<ID2D1StrokeStyle>,

    fmt_tab: IDWriteTextFormat,
    fmt_tab_active: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_tile: IDWriteTextFormat,
    fmt_button: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_small_right: IDWriteTextFormat,
    fmt_empty_title: IDWriteTextFormat,
    fmt_empty_hint: IDWriteTextFormat,
}

impl Renderer {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                dashStyle: D2D1_DASH_STYLE_DASH,
                ..Default::default()
            };
            let dashed_stroke = d2d_factory.CreateStrokeStyle(&stroke_props, None).ok();

            let fmt_tab = create_text_format(
                &dwrite_factory,
                12.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                true,
            )?;
            let fmt_tab_active = create_text_format(
                &dwrite_factory,
                12.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                true,
            )?;
            let fmt_badge = create_text_format(
                &dwrite_factory,
                10.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                false,
            )?;
            let fmt_tile = create_text_format(
                &dwrite_factory,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_WRAP,
                true,
            )?;
            let fmt_button = create_text_format(
                &dwrite_factory,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                false,
            )?;
            let fmt_small = create_text_format(
                &dwrite_factory,
                11.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                true,
            )?;
            let fmt_small_right = create_text_format(
                &dwrite_factory,
                11.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                true,
            )?;
            let fmt_empty_title = create_text_format(
                &dwrite_factory,
                14.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                false,
            )?;
            let fmt_empty_hint = create_text_format(
                &dwrite_factory,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_WORD_WRAPPING_NO_WRAP,
                false,
            )?;

            Ok(Self {
                d2d_factory,
                _dwrite_factory: dwrite_factory,
                target: None,
                brush: None,
                icon_bitmaps: HashMap::new(),
                dashed_stroke,
                fmt_tab,
                fmt_tab_active,
                fmt_badge,
                fmt_tile,
                fmt_button,
                fmt_small,
                fmt_small_right,
                fmt_empty_title,
                fmt_empty_hint,
            })
        }
    }

    /// Drops the GPU/software render target, brush & D2D icon bitmaps (called when minimized to tray or on device lost).
    pub fn discard_device_resources(&mut self) {
        self.icon_bitmaps.clear();
        self.brush = None;
        self.target = None;
    }

    pub fn clear_icon_bitmaps(&mut self) {
        self.icon_bitmaps.clear();
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpi: f32) {
        if let Some(rt) = &self.target {
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U {
                    width: width_px.max(1),
                    height: height_px.max(1),
                });
                rt.SetDpi(dpi, dpi);
            }
        }
    }

    fn ensure_target(&mut self, hwnd: HWND, dpi: f32) -> windows::core::Result<()> {
        if self.target.is_some() {
            return Ok(());
        }
        unsafe {
            let mut rc = windows::Win32::Foundation::RECT::default();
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
            let rt = self
                .d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)?;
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
            self.brush = Some(brush);
            self.target = Some(rt);
            Ok(())
        }
    }

    pub fn render(
        &mut self,
        hwnd: HWND,
        dpi: f32,
        theme: &Theme,
        layout: &UiLayout,
        state: &AppState,
        settings: &AppSettings,
        view: &RenderViewState,
        resolver: &PathResolver,
        icons: &IconService,
    ) {
        if self.ensure_target(hwnd, dpi).is_err() {
            return;
        }
        let (Some(hwnd_rt), Some(brush)) = (self.target.clone(), self.brush.clone()) else {
            return;
        };

        unsafe {
            if (hwnd_rt.CheckWindowState().0 & D2D1_WINDOW_STATE_OCCLUDED.0) != 0 {
                return;
            }
            let rt: ID2D1RenderTarget = hwnd_rt.clone().into();
            rt.SetDpi(dpi, dpi);

            let icon_px = ((ICON_DIP * dpi / 96.0).round() as u32).clamp(48, 256);

            // Resolve path + cache key ONCE per visible tile and pre-materialize D2D bitmaps
            let group = state.current_group();
            let mut tile_bitmaps: Vec<Option<ID2D1Bitmap>> = vec![None; layout.tiles.len()];
            for (slot, tile) in layout.tiles.iter().enumerate() {
                if tile.rect.bottom < layout.grid_viewport.top - 10.0
                    || tile.rect.top > layout.grid_viewport.bottom + 10.0
                {
                    continue;
                }
                let item = &group.items[tile.item_idx];
                let full = item.full_path(resolver);
                let key = IconService::cache_key(&full, item.is_directory, icon_px);
                if let Some(existing) = self.icon_bitmaps.get(&key) {
                    tile_bitmaps[slot] = Some(existing.clone());
                } else if let Some(data) =
                    icons.get_or_enqueue(&full, item.is_directory, icon_px, hwnd)
                {
                    if let Some(bmp) = create_d2d_bitmap(&rt, &data) {
                        if self.icon_bitmaps.len() >= MAX_D2D_ICON_BITMAPS {
                            self.icon_bitmaps.clear();
                        }
                        tile_bitmaps[slot] = Some(bmp.clone());
                        self.icon_bitmaps.insert(key, bmp);
                    }
                }
            }

            rt.BeginDraw();
            self.draw_scene(
                &rt,
                &brush,
                theme,
                layout,
                state,
                settings,
                view,
                &tile_bitmaps,
            );
            let hr = rt.EndDraw(None, None);
            if hr.is_err() {
                // D2DERR_RECREATE_TARGET (0x8899000C) or device lost
                self.discard_device_resources();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_scene(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        theme: &Theme,
        layout: &UiLayout,
        state: &AppState,
        settings: &AppSettings,
        view: &RenderViewState,
        tile_bitmaps: &[Option<ID2D1Bitmap>],
    ) {
        // 1. Background
        rt.Clear(Some(&theme.bg));

        // 2. Top Header Bar
        brush.SetColor(&theme.header_bg);
        rt.FillRectangle(&d2d_rect(layout.header_rect), brush);
        brush.SetColor(&theme.border);
        rt.DrawLine(
            pt(0.0, layout.header_rect.bottom - 0.5),
            pt(layout.width, layout.header_rect.bottom - 0.5),
            brush,
            1.0,
            None,
        );

        // Tabs (clipped to tab_viewport)
        rt.PushAxisAlignedClip(&d2d_rect(layout.tab_viewport), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for tab in &layout.tabs {
            if tab.rect.right < layout.tab_viewport.left || tab.rect.left > layout.tab_viewport.right
            {
                continue;
            }
            let group = &state.groups[tab.group_idx];
            let active = tab.group_idx == state.selected_group;
            let hovered = view.hover == HitTarget::Tab(tab.group_idx);
            let dragging = view.dragging_tab == Some(tab.group_idx);

            let rr = rrect(tab.rect, 7.0);
            if active {
                brush.SetColor(&theme.tab_active_bg);
                rt.FillRoundedRectangle(&rr, brush);
                brush.SetColor(&theme.accent_border);
                rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
            } else if hovered {
                brush.SetColor(&theme.surface_subtle);
                rt.FillRoundedRectangle(&rr, brush);
            }

            // Tab name (skip text when inline-renaming this tab)
            if view.renaming_tab != Some(tab.group_idx) {
                brush.SetColor(if active {
                    &theme.accent
                } else if dragging {
                    &theme.text_muted
                } else {
                    &theme.text_primary
                });
                let fmt = if active { &self.fmt_tab_active } else { &self.fmt_tab };
                draw_text(rt, &group.name, fmt, tab.text_rect, brush);
            }

            // Item count badge pill
            brush.SetColor(if active {
                &theme.badge_active_bg
            } else {
                &theme.badge_bg
            });
            rt.FillRoundedRectangle(&rrect(tab.badge_rect, 9.0), brush);
            brush.SetColor(if active {
                &theme.accent
            } else {
                &theme.text_secondary
            });
            draw_text(
                rt,
                &group.items.len().to_string(),
                &self.fmt_badge,
                tab.badge_rect,
                brush,
            );
        }

        // Tab drag insertion indicator
        match view.drag_indicator {
            Some(DragIndicator::Tab {
                group_idx,
                insert_after,
            }) => {
                if let Some(tab) = layout.tab_rect_for(group_idx) {
                    let x = if insert_after {
                        tab.rect.right + 3.0
                    } else {
                        tab.rect.left - 3.0
                    };
                    draw_insertion_bar(rt, brush, theme.accent, x, tab.rect.top + 3.0, tab.rect.bottom - 3.0);
                }
            }
            Some(DragIndicator::TabEnd) => {
                if let Some(last) = layout.tabs.last() {
                    let x = last.rect.right + 4.0;
                    draw_insertion_bar(rt, brush, theme.accent, x, last.rect.top + 3.0, last.rect.bottom - 3.0);
                }
            }
            _ => {}
        }
        rt.PopAxisAlignedClip();

        // Top bar utility buttons
        if let Some(r) = layout.tab_left_btn {
            draw_icon_button(rt, brush, theme, r, view.hover == HitTarget::TabScrollLeft, false);
            draw_chevron(rt, brush, r, true, theme.text_secondary);
        }
        if let Some(r) = layout.tab_right_btn {
            draw_icon_button(rt, brush, theme, r, view.hover == HitTarget::TabScrollRight, false);
            draw_chevron(rt, brush, r, false, theme.text_secondary);
        }

        // New group '+' button
        let hover_new = view.hover == HitTarget::NewGroupBtn;
        draw_icon_button(rt, brush, theme, layout.new_group_btn, hover_new, false);
        draw_plus_icon(
            rt,
            brush,
            layout.new_group_btn,
            if hover_new { theme.accent } else { theme.text_secondary },
        );

        // Pin button
        let hover_pin = view.hover == HitTarget::PinBtn;
        let pinned = settings.always_on_top;
        draw_icon_button(rt, brush, theme, layout.pin_btn, hover_pin, pinned);
        draw_pin_icon(
            rt,
            brush,
            layout.pin_btn,
            if pinned || hover_pin { theme.accent } else { theme.text_secondary },
            pinned,
        );

        // Theme toggle button
        let hover_theme = view.hover == HitTarget::ThemeBtn;
        draw_icon_button(rt, brush, theme, layout.theme_btn, hover_theme, false);
        draw_theme_icon(
            rt,
            brush,
            layout.theme_btn,
            theme.dark,
            if hover_theme { theme.accent } else { theme.text_secondary },
            if hover_theme { theme.surface_subtle } else { theme.header_bg },
        );

        // Settings gear button
        let hover_set = view.hover == HitTarget::SettingsBtn;
        draw_icon_button(rt, brush, theme, layout.settings_btn, hover_set, false);
        draw_gear_icon(
            rt,
            brush,
            layout.settings_btn,
            if hover_set { theme.accent } else { theme.text_secondary },
        );

        // 3. Search Bar Row
        let pill_rr = rrect(layout.search_pill_rect, 8.0);
        brush.SetColor(&theme.surface);
        rt.FillRoundedRectangle(&pill_rr, brush);
        brush.SetColor(if view.search_focused {
            &theme.accent
        } else {
            &theme.border
        });
        rt.DrawRoundedRectangle(
            &pill_rr,
            brush,
            if view.search_focused { 1.5 } else { 1.0 },
            None,
        );

        // Search icon inside pill
        let mag_rect = RectF::from_xywh(
            layout.search_pill_rect.left + 8.0,
            layout.search_pill_rect.top + 6.0,
            18.0,
            18.0,
        );
        draw_search_icon(
            rt,
            brush,
            mag_rect,
            if view.search_focused { theme.accent } else { theme.text_muted },
        );

        // Placeholder text when filter is empty and search box is unfocused
        if state.filter_text.is_empty() && !view.search_focused {
            brush.SetColor(&theme.text_muted);
            draw_text(rt, "搜索快捷方式或路径... (Ctrl+F)", &self.fmt_small, layout.search_edit_rect, brush);
        }

        // Clear '×' button
        if let Some(clear_r) = layout.search_clear_btn {
            let hover_clr = view.hover == HitTarget::SearchClearBtn;
            if hover_clr {
                brush.SetColor(&theme.surface_subtle);
                rt.FillRoundedRectangle(&rrect(clear_r, 5.0), brush);
            }
            draw_close_x(
                rt,
                brush,
                clear_r,
                if hover_clr { theme.text_primary } else { theme.text_muted },
            );
        }

        // Count pill on the right of search bar
        let total_in_group = state.current_group().items.len();
        let shown_count = layout.tiles.len();
        let count_text = if state.has_active_filter() {
            format!("{} / {} 项", shown_count, total_in_group)
        } else {
            format!("共 {} 项", total_in_group)
        };
        brush.SetColor(&theme.surface_subtle);
        rt.FillRoundedRectangle(&rrect(layout.count_pill_rect, 8.0), brush);
        brush.SetColor(&theme.text_secondary);
        draw_text(rt, &count_text, &self.fmt_badge, layout.count_pill_rect, brush);

        // 4. Content Grid Area (clipped to grid_viewport)
        rt.PushAxisAlignedClip(&d2d_rect(layout.grid_viewport), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if layout.tiles.is_empty() {
            self.draw_empty_state(rt, brush, theme, layout, state);
        } else {
            let group = state.current_group();
            for (slot, tile) in layout.tiles.iter().enumerate() {
                if tile.rect.bottom < layout.grid_viewport.top - 10.0
                    || tile.rect.top > layout.grid_viewport.bottom + 10.0
                {
                    continue;
                }
                let item = &group.items[tile.item_idx];
                let selected = state.selected_items.contains(&tile.item_idx);
                let hovered = view.hover == HitTarget::Tile(tile.item_idx);
                let dragging = view.dragging_tile == Some(tile.item_idx);

                let card_rr = rrect(tile.rect, 10.0);

                // Card background
                if selected {
                    brush.SetColor(&theme.accent_soft);
                } else if hovered {
                    brush.SetColor(&theme.surface_hover);
                } else {
                    brush.SetColor(&theme.surface);
                }
                rt.FillRoundedRectangle(&card_rr, brush);

                // Card border
                if selected {
                    brush.SetColor(&theme.accent);
                    rt.DrawRoundedRectangle(&card_rr, brush, 1.5, None);
                } else if hovered {
                    brush.SetColor(&theme.accent_border);
                    rt.DrawRoundedRectangle(&card_rr, brush, 1.0, None);
                } else {
                    brush.SetColor(&theme.border);
                    rt.DrawRoundedRectangle(&card_rr, brush, 1.0, None);
                }

                // Icon bitmap (already resolved once in render()) or crisp vector fallback
                let opacity = if dragging {
                    0.45
                } else if !item.exists {
                    0.55
                } else {
                    1.0
                };

                if let Some(bmp) = tile_bitmaps.get(slot).and_then(|o| o.as_ref()) {
                    rt.DrawBitmap(
                        bmp,
                        Some(&d2d_rect(tile.icon_rect)),
                        opacity,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                } else {
                    draw_fallback_icon(rt, brush, theme, tile.icon_rect, item.is_directory);
                }

                // Missing path indicator badge (amber dot in top-right corner)
                if !item.exists {
                    brush.SetColor(&theme.warning);
                    let dot = D2D1_ELLIPSE {
                        point: pt(tile.rect.right - 8.0, tile.rect.top + 8.0),
                        radiusX: 3.5,
                        radiusY: 3.5,
                    };
                    rt.FillEllipse(&dot, brush);
                }

                // Tile label (hidden while inline-renaming this tile)
                if view.renaming_tile != Some(tile.item_idx) {
                    let mut col = if selected {
                        theme.accent
                    } else if !item.exists {
                        theme.text_muted
                    } else {
                        theme.text_primary
                    };
                    if dragging {
                        col.a = 0.5;
                    }
                    brush.SetColor(&col);
                    draw_text(rt, &item.effective_name(), &self.fmt_tile, tile.label_rect, brush);
                }
            }

            // Tile drag insertion indicator
            if let Some(DragIndicator::Tile {
                item_idx,
                insert_after,
            }) = view.drag_indicator
            {
                if let Some(tile) = layout.tile_rect_for(item_idx) {
                    let x = if insert_after {
                        tile.rect.right + 4.0
                    } else {
                        tile.rect.left - 4.0
                    };
                    draw_insertion_bar(
                        rt,
                        brush,
                        theme.accent,
                        x,
                        tile.rect.top + 6.0,
                        tile.rect.bottom - 6.0,
                    );
                }
            }
        }

        // Scrollbar thumb
        if let Some(thumb) = layout.scrollbar_thumb {
            let active = view.hover == HitTarget::ScrollbarThumb
                || view.pressed == HitTarget::ScrollbarThumb;
            brush.SetColor(if active {
                &theme.scrollbar_thumb_hover
            } else {
                &theme.scrollbar_thumb
            });
            rt.FillRoundedRectangle(&rrect(thumb, 3.0), brush);
        }

        rt.PopAxisAlignedClip();

        // 5. Footer Action Bar
        brush.SetColor(&theme.header_bg);
        rt.FillRectangle(&d2d_rect(layout.footer_rect), brush);
        brush.SetColor(&theme.border);
        rt.DrawLine(
            pt(0.0, layout.footer_rect.top + 0.5),
            pt(layout.width, layout.footer_rect.top + 0.5),
            brush,
            1.0,
            None,
        );

        draw_footer_button(
            rt,
            brush,
            theme,
            &self.fmt_button,
            layout.import_files_btn,
            "+ 导入文件",
            view.hover == HitTarget::ImportFilesBtn,
            false,
        );
        draw_footer_button(
            rt,
            brush,
            theme,
            &self.fmt_button,
            layout.import_folder_btn,
            "+ 导入文件夹",
            view.hover == HitTarget::ImportFolderBtn,
            false,
        );
        let missing_count = state.current_group().items.iter().filter(|i| !i.exists).count();
        let cleanup_label = if missing_count > 0 {
            format!("清理 ({})", missing_count)
        } else {
            "清理失效".to_string()
        };
        draw_footer_button(
            rt,
            brush,
            theme,
            &self.fmt_button,
            layout.cleanup_btn,
            &cleanup_label,
            view.hover == HitTarget::CleanupMissingBtn,
            missing_count > 0,
        );

        // Right-aligned status text, hover hint, or subtle hotkey badge
        let hover_hint = match view.hover {
            HitTarget::NewGroupBtn => Some("新建分组 (Ctrl+T)"),
            HitTarget::PinBtn => Some(if settings.always_on_top {
                "取消窗口置顶"
            } else {
                "窗口始终置顶"
            }),
            HitTarget::ThemeBtn => Some(if theme.dark {
                "切换为浅色主题"
            } else {
                "切换为深色主题"
            }),
            HitTarget::SettingsBtn => Some("打开设置"),
            HitTarget::TabScrollLeft => Some("向左滚动分组"),
            HitTarget::TabScrollRight => Some("向右滚动分组"),
            _ => None,
        };
        let right_text = if !state.status_text.is_empty() {
            state.status_text.clone()
        } else if let Some(hint) = hover_hint {
            hint.to_string()
        } else if !view.hotkey_registered {
            let hk = format_hotkey(settings.hotkey_modifiers, settings.hotkey_key);
            format!("热键 {} 被占用", hk)
        } else {
            let hk = format_hotkey(settings.hotkey_modifiers, settings.hotkey_key);
            format!("唤起 {}", hk)
        };
        brush.SetColor(if !state.status_text.is_empty() || hover_hint.is_some() {
            &theme.text_secondary
        } else if !view.hotkey_registered {
            &theme.warning
        } else {
            &theme.text_muted
        });
        draw_text(rt, &right_text, &self.fmt_small_right, layout.status_rect, brush);
    }

    unsafe fn draw_empty_state(
        &self,
        rt: &ID2D1RenderTarget,
        brush: &ID2D1SolidColorBrush,
        theme: &Theme,
        layout: &UiLayout,
        state: &AppState,
    ) {
        let box_w = (layout.grid_viewport.width() - 56.0).clamp(240.0, 380.0);
        let box_h = 156.0;
        let box_r = RectF::from_xywh(
            layout.grid_viewport.center_x() - box_w * 0.5,
            layout.grid_viewport.center_y() - box_h * 0.5,
            box_w,
            box_h,
        );

        brush.SetColor(&theme.surface);
        rt.FillRoundedRectangle(&rrect(box_r, 14.0), brush);
        brush.SetColor(&theme.border_strong);
        rt.DrawRoundedRectangle(&rrect(box_r, 14.0), brush, 1.3, self.dashed_stroke.as_ref());

        // Subtle center icon
        let icon_r = RectF::from_xywh(box_r.center_x() - 22.0, box_r.top + 24.0, 44.0, 44.0);
        draw_fallback_icon(rt, brush, theme, icon_r, !state.has_active_filter());

        let (title, hint) = if state.has_active_filter() {
            ("没有匹配的快捷方式", "试试别的关键字，或按 Esc 清空搜索")
        } else {
            ("把文件或文件夹拖到这里", "也可以点击左下角「+ 导入文件 / 导入文件夹」")
        };

        brush.SetColor(&theme.text_primary);
        draw_text(
            rt,
            title,
            &self.fmt_empty_title,
            RectF::from_xywh(box_r.left + 12.0, icon_r.bottom + 14.0, box_r.width() - 24.0, 24.0),
            brush,
        );
        brush.SetColor(&theme.text_secondary);
        draw_text(
            rt,
            hint,
            &self.fmt_empty_hint,
            RectF::from_xywh(box_r.left + 12.0, icon_r.bottom + 42.0, box_r.width() - 24.0, 22.0),
            brush,
        );
    }
}

// ============================================================================
//  Direct2D / DirectWrite Helper Primitives
// ============================================================================

unsafe fn create_text_format(
    factory: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    p_align: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
    wrapping: windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING,
    ellipsis: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let fmt = factory.CreateTextFormat(
        w!("Microsoft YaHei UI"),
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        w!("zh-CN"),
    )?;
    fmt.SetTextAlignment(align)?;
    fmt.SetParagraphAlignment(p_align)?;
    fmt.SetWordWrapping(wrapping)?;
    if ellipsis {
        let sign = factory.CreateEllipsisTrimmingSign(&fmt)?;
        let trim = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        fmt.SetTrimming(&trim, &sign)?;
    }
    Ok(fmt)
}

unsafe fn create_d2d_bitmap(rt: &ID2D1RenderTarget, data: &IconBitmapData) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    rt.CreateBitmap(
        D2D_SIZE_U {
            width: data.width,
            height: data.height,
        },
        Some(data.bgra.as_ptr() as *const _),
        data.width * 4,
        &props,
    )
    .ok()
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
    // Zero-allocation stack fast path for normal labels & status text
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
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    } else {
        let wide: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(
            &wide,
            fmt,
            &d2d_rect(rect),
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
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

unsafe fn draw_icon_button(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    rect: RectF,
    hovered: bool,
    active: bool,
) {
    let rr = rrect(rect, 7.0);
    if active {
        brush.SetColor(&theme.accent_soft);
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(&theme.accent_border);
        rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
    } else if hovered {
        brush.SetColor(&theme.surface_subtle);
        rt.FillRoundedRectangle(&rr, brush);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_footer_button(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    fmt: &IDWriteTextFormat,
    rect: RectF,
    label: &str,
    hovered: bool,
    warn_highlight: bool,
) {
    let rr = rrect(rect, 6.0);
    if hovered {
        brush.SetColor(&theme.accent_soft);
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(&theme.accent_border);
        rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
        brush.SetColor(&theme.accent);
    } else {
        brush.SetColor(&theme.surface);
        rt.FillRoundedRectangle(&rr, brush);
        brush.SetColor(if warn_highlight {
            &theme.warning
        } else {
            &theme.border
        });
        rt.DrawRoundedRectangle(&rr, brush, 1.0, None);
        brush.SetColor(if warn_highlight {
            &theme.warning
        } else {
            &theme.text_secondary
        });
    }
    draw_text(rt, label, fmt, rect, brush);
}

unsafe fn draw_insertion_bar(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    color: D2D1_COLOR_F,
    x: f32,
    y0: f32,
    y1: f32,
) {
    brush.SetColor(&color);
    rt.DrawLine(pt(x, y0), pt(x, y1), brush, 2.5, None);
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: pt(x, y0),
            radiusX: 3.5,
            radiusY: 3.5,
        },
        brush,
    );
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: pt(x, y1),
            radiusX: 3.5,
            radiusY: 3.5,
        },
        brush,
    );
}

unsafe fn draw_plus_icon(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    color: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = r.center_x();
    let cy = r.center_y();
    let s = 5.0;
    rt.DrawLine(pt(cx - s, cy), pt(cx + s, cy), brush, 1.6, None);
    rt.DrawLine(pt(cx, cy - s), pt(cx, cy + s), brush, 1.6, None);
}

unsafe fn draw_chevron(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    left: bool,
    color: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = r.center_x();
    let cy = r.center_y();
    let dx = if left { 2.5 } else { -2.5 };
    rt.DrawLine(pt(cx + dx, cy - 4.0), pt(cx - dx, cy), brush, 1.6, None);
    rt.DrawLine(pt(cx - dx, cy), pt(cx + dx, cy + 4.0), brush, 1.6, None);
}

unsafe fn draw_pin_icon(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    color: D2D1_COLOR_F,
    filled: bool,
) {
    brush.SetColor(&color);
    let cx = r.center_x();
    let cy = r.center_y();
    // Clean vertical pushpin geometry
    let head = RectF::from_xywh(cx - 4.5, cy - 6.0, 9.0, 3.0);
    let body = RectF::from_xywh(cx - 3.0, cy - 3.0, 6.0, 4.5);
    if filled {
        rt.FillRoundedRectangle(&rrect(head, 1.5), brush);
        rt.FillRectangle(&d2d_rect(body), brush);
    } else {
        rt.DrawRoundedRectangle(&rrect(head, 1.5), brush, 1.3, None);
        rt.DrawRectangle(&d2d_rect(body), brush, 1.3, None);
    }
    rt.DrawLine(pt(cx - 5.0, cy + 1.8), pt(cx + 5.0, cy + 1.8), brush, 1.5, None);
    rt.DrawLine(pt(cx, cy + 1.8), pt(cx, cy + 6.5), brush, 1.6, None);
}

unsafe fn draw_theme_icon(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    dark: bool,
    color: D2D1_COLOR_F,
    cutout_bg: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = r.center_x();
    let cy = r.center_y();
    if dark {
        // Sun icon (click to switch to Light)
        rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: pt(cx, cy),
                radiusX: 3.3,
                radiusY: 3.3,
            },
            brush,
            1.4,
            None,
        );
        for i in 0..8 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
            let (s, c) = ang.sin_cos();
            rt.DrawLine(
                pt(cx + c * 5.2, cy + s * 5.2),
                pt(cx + c * 6.8, cy + s * 6.8),
                brush,
                1.3,
                None,
            );
        }
    } else {
        // Clean crescent moon icon (click to switch to Dark)
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: pt(cx, cy),
                radiusX: 5.5,
                radiusY: 5.5,
            },
            brush,
        );
        brush.SetColor(&cutout_bg);
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: pt(cx + 2.6, cy - 1.8),
                radiusX: 4.5,
                radiusY: 4.5,
            },
            brush,
        );
    }
}

unsafe fn draw_gear_icon(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    color: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = r.center_x();
    let cy = r.center_y();
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: 2.3,
            radiusY: 2.3,
        },
        brush,
        1.3,
        None,
    );
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: 4.8,
            radiusY: 4.8,
        },
        brush,
        1.3,
        None,
    );
    for i in 0..6 {
        let ang = (i as f32) * std::f32::consts::PI / 3.0;
        let (s, c) = ang.sin_cos();
        rt.DrawLine(
            pt(cx + c * 5.2, cy + s * 5.2),
            pt(cx + c * 6.8, cy + s * 6.8),
            brush,
            1.6,
            None,
        );
    }
}

unsafe fn draw_search_icon(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    color: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = r.center_x() - 1.5;
    let cy = r.center_y() - 1.5;
    rt.DrawEllipse(
        &D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: 4.5,
            radiusY: 4.5,
        },
        brush,
        1.5,
        None,
    );
    rt.DrawLine(pt(cx + 3.3, cy + 3.3), pt(cx + 6.8, cy + 6.8), brush, 1.6, None);
}

unsafe fn draw_close_x(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    r: RectF,
    color: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = r.center_x();
    let cy = r.center_y();
    let s = 3.5;
    rt.DrawLine(pt(cx - s, cy - s), pt(cx + s, cy + s), brush, 1.5, None);
    rt.DrawLine(pt(cx + s, cy - s), pt(cx - s, cy + s), brush, 1.5, None);
}

unsafe fn draw_fallback_icon(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    theme: &Theme,
    r: RectF,
    is_dir: bool,
) {
    if is_dir {
        let tab = RectF::from_xywh(r.left + 4.0, r.top + 6.0, r.width() * 0.42, 9.0);
        let body = RectF::from_xywh(r.left + 4.0, r.top + 11.0, r.width() - 8.0, r.height() - 16.0);
        brush.SetColor(&theme.folder_fallback_tab);
        rt.FillRoundedRectangle(&rrect(tab, 3.0), brush);
        brush.SetColor(&theme.folder_fallback);
        rt.FillRoundedRectangle(&rrect(body, 4.0), brush);
    } else {
        let doc = RectF::from_xywh(r.left + 8.0, r.top + 4.0, r.width() - 16.0, r.height() - 8.0);
        brush.SetColor(&theme.file_fallback);
        rt.FillRoundedRectangle(&rrect(doc, 4.0), brush);
        // Subtle document lines
        brush.SetColor(&theme.surface);
        let lx0 = doc.left + 5.0;
        let lx1 = doc.right - 5.0;
        rt.DrawLine(pt(lx0, doc.top + 11.0), pt(lx1, doc.top + 11.0), brush, 1.6, None);
        rt.DrawLine(pt(lx0, doc.top + 16.5), pt(lx1, doc.top + 16.5), brush, 1.6, None);
        rt.DrawLine(pt(lx0, doc.top + 22.0), pt(lx1 - 5.0, doc.top + 22.0), brush, 1.6, None);
    }
}
