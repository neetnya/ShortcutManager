use crate::model::AppState;

/// Pure DIP rectangle (independent of D2D so layout is unit-testable).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    pub fn width(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn center_x(&self) -> f32 {
        (self.left + self.right) * 0.5
    }

    pub fn center_y(&self) -> f32 {
        (self.top + self.bottom) * 0.5
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    None,
    Tab(usize),
    TabBarEmpty,
    TabScrollLeft,
    TabScrollRight,
    NewGroupBtn,
    PinBtn,
    ThemeBtn,
    SettingsBtn,
    SearchPill,
    SearchClearBtn,
    Tile(usize), // index into current_group().items
    GridEmpty,
    ScrollbarThumb,
    ScrollbarTrack,
    ImportFilesBtn,
    ImportFolderBtn,
    CleanupMissingBtn,
}

#[derive(Debug, Clone)]
pub struct TabLayout {
    pub group_idx: usize,
    pub rect: RectF,
    pub text_rect: RectF,
    pub badge_rect: RectF,
}

#[derive(Debug, Clone)]
pub struct TileLayout {
    pub item_idx: usize, // index into current_group().items
    pub rect: RectF,
    pub icon_rect: RectF,
    pub label_rect: RectF,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct UiLayout {
    pub width: f32,
    pub height: f32,

    // Top bar
    pub header_rect: RectF,
    pub tab_viewport: RectF,
    pub tabs: Vec<TabLayout>,
    pub tabs_total_width: f32,
    pub tabs_overflow: bool,
    pub tab_scroll_max: f32,
    pub tab_left_btn: Option<RectF>,
    pub tab_right_btn: Option<RectF>,
    pub new_group_btn: RectF,
    pub pin_btn: RectF,
    pub theme_btn: RectF,
    pub settings_btn: RectF,

    // Search bar
    pub search_bar_rect: RectF,
    pub search_pill_rect: RectF,
    pub search_edit_rect: RectF,
    pub search_clear_btn: Option<RectF>,
    pub count_pill_rect: RectF,

    // Content grid
    pub grid_viewport: RectF,
    pub grid_cols: usize,
    pub tiles: Vec<TileLayout>,
    pub grid_content_height: f32,
    pub grid_scroll_max: f32,
    pub scrollbar_track: Option<RectF>,
    pub scrollbar_thumb: Option<RectF>,

    // Footer action bar
    pub footer_rect: RectF,
    pub import_files_btn: RectF,
    pub import_folder_btn: RectF,
    pub cleanup_btn: RectF,
    pub status_rect: RectF,
}

pub const HEADER_HEIGHT: f32 = 44.0;
pub const SEARCH_BAR_HEIGHT: f32 = 40.0;
pub const FOOTER_HEIGHT: f32 = 40.0;
pub const MIN_TILE_W: f32 = 94.0;
pub const GRID_PAD_X: f32 = 12.0;
pub const GRID_PAD_Y: f32 = 10.0;
pub const TILE_GAP: f32 = 8.0;
pub const TILE_HEIGHT: f32 = 98.0;
pub const ICON_DIP: f32 = 52.0;

/// Computes the complete DIP layout of the main window.
pub fn compute_layout(
    width: f32,
    height: f32,
    state: &AppState,
    tab_scroll_x: f32,
    grid_scroll_y: f32,
) -> UiLayout {
    let w = width.max(320.0);
    let h = height.max(260.0);

    let header_rect = RectF::from_xywh(0.0, 0.0, w, HEADER_HEIGHT);
    let search_bar_rect = RectF::from_xywh(0.0, HEADER_HEIGHT, w, SEARCH_BAR_HEIGHT);
    let footer_rect = RectF::from_xywh(0.0, h - FOOTER_HEIGHT, w, FOOTER_HEIGHT);
    let grid_viewport = RectF::new(0.0, HEADER_HEIGHT + SEARCH_BAR_HEIGHT, w, footer_rect.top);

    // ---- Top bar right buttons ----
    let btn_sz = 28.0;
    let btn_y = (HEADER_HEIGHT - btn_sz) * 0.5;
    let mut rx = w - 10.0;

    let settings_btn = RectF::from_xywh(rx - btn_sz, btn_y, btn_sz, btn_sz);
    rx -= btn_sz + 4.0;
    let theme_btn = RectF::from_xywh(rx - btn_sz, btn_y, btn_sz, btn_sz);
    rx -= btn_sz + 4.0;
    let pin_btn = RectF::from_xywh(rx - btn_sz, btn_y, btn_sz, btn_sz);
    rx -= btn_sz + 6.0;
    let new_group_btn = RectF::from_xywh(rx - btn_sz, btn_y, btn_sz, btn_sz);
    rx -= btn_sz + 6.0;

    // Measure tab widths
    let tab_h = 30.0;
    let tab_y = (HEADER_HEIGHT - tab_h) * 0.5;
    let tab_gap = 6.0;
    let mut tab_widths: Vec<(f32, f32)> = Vec::with_capacity(state.groups.len());
    let mut total_tabs_w = 0.0f32;
    for (i, g) in state.groups.iter().enumerate() {
        let name_w = estimate_text_width(&g.name, 13.0).clamp(28.0, 140.0);
        let badge_str = g.items.len().to_string();
        let badge_w = (badge_str.len() as f32 * 7.0 + 12.0).max(20.0);
        let full_w = 12.0 + name_w + 6.0 + badge_w + 8.0;
        tab_widths.push((full_w, badge_w));
        total_tabs_w += full_w;
        if i + 1 < state.groups.len() {
            total_tabs_w += tab_gap;
        }
    }

    let tab_left_pad = GRID_PAD_X;
    let avail_without_arrows = (rx - tab_left_pad).max(60.0);
    let tabs_overflow = total_tabs_w > avail_without_arrows + 1.0;

    let (tab_left_btn, tab_right_btn, tab_vp_right) = if tabs_overflow {
        let arrow_w = 22.0;
        let r_btn = RectF::from_xywh(rx - arrow_w, btn_y, arrow_w, btn_sz);
        let l_btn = RectF::from_xywh(rx - arrow_w * 2.0 - 2.0, btn_y, arrow_w, btn_sz);
        (Some(l_btn), Some(r_btn), l_btn.left - 6.0)
    } else {
        (None, None, rx)
    };

    let tab_viewport = RectF::new(tab_left_pad, 0.0, tab_vp_right.max(tab_left_pad + 40.0), HEADER_HEIGHT);
    let tab_scroll_max = (total_tabs_w - tab_viewport.width()).max(0.0);
    let eff_tab_scroll = tab_scroll_x.clamp(0.0, tab_scroll_max);

    let mut tabs = Vec::with_capacity(state.groups.len());
    let mut tx = tab_viewport.left - eff_tab_scroll;
    for (i, (tw, bw)) in tab_widths.into_iter().enumerate() {
        let rect = RectF::from_xywh(tx, tab_y, tw, tab_h);
        let badge_h = 18.0;
        let badge_rect = RectF::from_xywh(
            rect.right - bw - 7.0,
            rect.center_y() - badge_h * 0.5,
            bw,
            badge_h,
        );
        let text_rect = RectF::new(rect.left + 10.0, rect.top, badge_rect.left - 4.0, rect.bottom);
        tabs.push(TabLayout {
            group_idx: i,
            rect,
            text_rect,
            badge_rect,
        });
        tx += tw + tab_gap;
    }

    // ---- Search bar ----
    let count_w = 78.0;
    let search_h = 30.0;
    let search_y = search_bar_rect.top + (SEARCH_BAR_HEIGHT - search_h) * 0.5;
    let count_pill_rect = RectF::from_xywh(w - GRID_PAD_X - count_w, search_y, count_w, search_h);
    let search_pill_rect = RectF::new(
        GRID_PAD_X,
        search_y,
        (count_pill_rect.left - 8.0).max(GRID_PAD_X + 120.0),
        search_y + search_h,
    );
    let search_clear_btn = if !state.filter_text.is_empty() {
        Some(RectF::from_xywh(
            search_pill_rect.right - 26.0,
            search_pill_rect.top + 3.0,
            22.0,
            search_h - 6.0,
        ))
    } else {
        None
    };
    let edit_right = search_clear_btn.map_or(search_pill_rect.right - 10.0, |b| b.left - 2.0);
    let search_edit_rect = RectF::new(
        search_pill_rect.left + 30.0,
        search_pill_rect.top + 5.0,
        edit_right.max(search_pill_rect.left + 60.0),
        search_pill_rect.bottom - 5.0,
    );

    // ---- Grid tiles (responsive column count based on available width) ----
    let visible_indices = state.filtered_indices();
    let calc_cols = |avail_w: f32| -> usize {
        (((avail_w + TILE_GAP) / (MIN_TILE_W + TILE_GAP)).floor() as usize).max(2)
    };
    let calc_content_h = |count: usize, cols: usize| -> f32 {
        if count == 0 {
            0.0
        } else {
            let rows = (count + cols - 1) / cols;
            GRID_PAD_Y * 2.0
                + rows as f32 * TILE_HEIGHT
                + rows.saturating_sub(1) as f32 * TILE_GAP
        }
    };

    let base_usable_w = (w - GRID_PAD_X * 2.0).max(160.0);
    let cols_no_sb = calc_cols(base_usable_w);
    let has_scrollbar =
        calc_content_h(visible_indices.len(), cols_no_sb) > grid_viewport.height() + 0.5;

    let sb_width = if has_scrollbar { 12.0 } else { 0.0 };
    let usable_w = (base_usable_w - sb_width).max(160.0);
    let grid_cols = calc_cols(usable_w);
    let grid_content_height = calc_content_h(visible_indices.len(), grid_cols);
    let grid_scroll_max = (grid_content_height - grid_viewport.height()).max(0.0);
    let eff_grid_scroll = grid_scroll_y.clamp(0.0, grid_scroll_max);

    let tile_w = ((usable_w - TILE_GAP * (grid_cols as f32 - 1.0)) / grid_cols as f32).floor();
    let used_row_w = tile_w * grid_cols as f32 + TILE_GAP * (grid_cols as f32 - 1.0);
    let start_x = GRID_PAD_X + ((usable_w - used_row_w) * 0.5).floor().max(0.0);

    let mut tiles = Vec::with_capacity(visible_indices.len());
    for (vis_pos, &item_idx) in visible_indices.iter().enumerate() {
        let row = vis_pos / grid_cols;
        let col = vis_pos % grid_cols;
        let x = start_x + col as f32 * (tile_w + TILE_GAP);
        let y = grid_viewport.top + GRID_PAD_Y + row as f32 * (TILE_HEIGHT + TILE_GAP)
            - eff_grid_scroll;
        let rect = RectF::from_xywh(x, y, tile_w, TILE_HEIGHT);
        let icon_rect = RectF::from_xywh(
            rect.center_x() - ICON_DIP * 0.5,
            rect.top + 10.0,
            ICON_DIP,
            ICON_DIP,
        );
        let label_rect = RectF::new(
            rect.left + 5.0,
            icon_rect.bottom + 2.0,
            rect.right - 5.0,
            rect.bottom - 2.0,
        );
        tiles.push(TileLayout {
            item_idx,
            rect,
            icon_rect,
            label_rect,
        });
    }

    let (scrollbar_track, scrollbar_thumb) = if has_scrollbar {
        let track = RectF::new(
            w - 11.0,
            grid_viewport.top + 6.0,
            w - 5.0,
            grid_viewport.bottom - 6.0,
        );
        let ratio = (grid_viewport.height() / grid_content_height).clamp(0.08, 1.0);
        let thumb_h = (track.height() * ratio).max(28.0);
        let max_travel = (track.height() - thumb_h).max(0.0);
        let thumb_y = track.top + (eff_grid_scroll / grid_scroll_max) * max_travel;
        let thumb = RectF::from_xywh(track.left, thumb_y, track.width(), thumb_h);
        (Some(track), Some(thumb))
    } else {
        (None, None)
    };

    // ---- Footer action bar ----
    let fbtn_h = 26.0;
    let fbtn_y = footer_rect.top + (FOOTER_HEIGHT - fbtn_h) * 0.5;
    let mut fx = GRID_PAD_X;
    let import_files_btn = RectF::from_xywh(fx, fbtn_y, 82.0, fbtn_h);
    fx += 82.0 + 6.0;
    let import_folder_btn = RectF::from_xywh(fx, fbtn_y, 92.0, fbtn_h);
    fx += 92.0 + 6.0;
    let cleanup_btn = RectF::from_xywh(fx, fbtn_y, 72.0, fbtn_h);
    fx += 72.0 + 10.0;
    let status_rect = RectF::new(fx, footer_rect.top, w - GRID_PAD_X, footer_rect.bottom);

    UiLayout {
        width: w,
        height: h,
        header_rect,
        tab_viewport,
        tabs,
        tabs_total_width: total_tabs_w,
        tabs_overflow,
        tab_scroll_max,
        tab_left_btn,
        tab_right_btn,
        new_group_btn,
        pin_btn,
        theme_btn,
        settings_btn,
        search_bar_rect,
        search_pill_rect,
        search_edit_rect,
        search_clear_btn,
        count_pill_rect,
        grid_viewport,
        grid_cols,
        tiles,
        grid_content_height,
        grid_scroll_max,
        scrollbar_track,
        scrollbar_thumb,
        footer_rect,
        import_files_btn,
        import_folder_btn,
        cleanup_btn,
        status_rect,
    }
}

/// Fast UTF-8 display width heuristic (CJK = ~1.0 em, ASCII = ~0.55 em).
fn estimate_text_width(s: &str, font_size: f32) -> f32 {
    let mut ems = 0.0f32;
    for ch in s.chars() {
        if ch.is_ascii() {
            ems += 0.56;
        } else {
            ems += 1.02;
        }
    }
    ems * font_size
}

impl UiLayout {
    pub fn hit_test(&self, x: f32, y: f32) -> HitTarget {
        if let Some(r) = self.tab_left_btn {
            if r.contains(x, y) {
                return HitTarget::TabScrollLeft;
            }
        }
        if let Some(r) = self.tab_right_btn {
            if r.contains(x, y) {
                return HitTarget::TabScrollRight;
            }
        }
        if self.new_group_btn.contains(x, y) {
            return HitTarget::NewGroupBtn;
        }
        if self.pin_btn.contains(x, y) {
            return HitTarget::PinBtn;
        }
        if self.theme_btn.contains(x, y) {
            return HitTarget::ThemeBtn;
        }
        if self.settings_btn.contains(x, y) {
            return HitTarget::SettingsBtn;
        }
        if self.tab_viewport.contains(x, y) {
            for tab in &self.tabs {
                if tab.rect.contains(x, y) {
                    return HitTarget::Tab(tab.group_idx);
                }
            }
            return HitTarget::TabBarEmpty;
        }
        if let Some(r) = self.search_clear_btn {
            if r.contains(x, y) {
                return HitTarget::SearchClearBtn;
            }
        }
        if self.search_pill_rect.contains(x, y) {
            return HitTarget::SearchPill;
        }
        if let Some(thumb) = self.scrollbar_thumb {
            let hit_thumb = RectF::new(thumb.left - 4.0, thumb.top, thumb.right + 4.0, thumb.bottom);
            if hit_thumb.contains(x, y) {
                return HitTarget::ScrollbarThumb;
            }
        }
        if let Some(track) = self.scrollbar_track {
            let hit_track = RectF::new(track.left - 4.0, track.top, track.right + 4.0, track.bottom);
            if hit_track.contains(x, y) {
                return HitTarget::ScrollbarTrack;
            }
        }
        if self.grid_viewport.contains(x, y) {
            for tile in &self.tiles {
                if tile.rect.contains(x, y) {
                    return HitTarget::Tile(tile.item_idx);
                }
            }
            return HitTarget::GridEmpty;
        }
        if self.import_files_btn.contains(x, y) {
            return HitTarget::ImportFilesBtn;
        }
        if self.import_folder_btn.contains(x, y) {
            return HitTarget::ImportFolderBtn;
        }
        if self.cleanup_btn.contains(x, y) {
            return HitTarget::CleanupMissingBtn;
        }
        HitTarget::None
    }

    pub fn tile_rect_for(&self, item_idx: usize) -> Option<&TileLayout> {
        self.tiles.iter().find(|t| t.item_idx == item_idx)
    }

    pub fn tab_rect_for(&self, group_idx: usize) -> Option<&TabLayout> {
        self.tabs.iter().find(|t| t.group_idx == group_idx)
    }
}
