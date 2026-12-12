use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

use crate::storage::PathResolver;

/// Hotkey modifier flags aligned with Win32 RegisterHotKey `fsModifiers`.
pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        ThemeMode::Light
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub close_to_tray: bool,
    pub hotkey_modifiers: u32,
    pub hotkey_key: u32,
    pub auto_start: bool,
    pub start_minimized: bool,
    pub always_on_top: bool,
    pub keep_front_after_open: bool,
    pub theme: ThemeMode,
    pub window_left: Option<i32>,
    pub window_top: Option<i32>,
    pub window_width: i32,
    pub window_height: i32,
    pub has_shown_tray_hint: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            hotkey_modifiers: MOD_ALT,
            hotkey_key: 0x51, // 'Q'
            auto_start: false,
            start_minimized: false,
            always_on_top: false,
            keep_front_after_open: true,
            theme: ThemeMode::Light,
            window_left: None,
            window_top: None,
            window_width: 640,
            window_height: 600,
            has_shown_tray_hint: false,
        }
    }
}

impl AppSettings {
    pub fn normalize(&mut self) {
        let valid = MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN;
        self.hotkey_modifiers &= valid;
        if self.hotkey_modifiers == 0 {
            self.hotkey_modifiers = MOD_ALT;
        }
        if self.hotkey_key == 0 || self.hotkey_key > 0xFF {
            self.hotkey_key = 0x51;
        }
        if self.window_width < 520 {
            self.window_width = 640;
        }
        if self.window_height < 400 {
            self.window_height = 600;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutItem {
    pub path: String,
    pub display_name: String,
    pub arguments: String,

    /// Persisted as initial startup hint so folders display proper icons before background probe finishes.
    #[serde(default)]
    pub is_directory: bool,
    #[serde(skip)]
    pub exists: bool,
}

impl Default for ShortcutItem {
    fn default() -> Self {
        Self {
            path: String::new(),
            display_name: String::new(),
            arguments: String::new(),
            is_directory: false,
            exists: true,
        }
    }
}

impl ShortcutItem {
    pub fn full_path(&self, resolver: &PathResolver) -> String {
        resolver.resolve(&self.path)
    }

    pub fn path_key(&self, resolver: &PathResolver) -> String {
        normalize_path_key(&self.full_path(resolver))
    }

    pub fn default_display_name(&self) -> String {
        let trimmed = self.path.trim_end_matches(['\\', '/']);
        if trimmed == "." {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(name) = exe
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                {
                    return name.to_string();
                }
            }
        }
        let p = Path::new(trimmed);
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed);

        if !self.is_directory {
            if let Some(stem) = Path::new(name).file_stem().and_then(|s| s.to_str()) {
                if !stem.is_empty() {
                    return stem.to_string();
                }
            }
        }
        name.to_string()
    }

    pub fn effective_name(&self) -> String {
        if self.display_name.trim().is_empty() {
            self.default_display_name()
        } else {
            self.display_name.clone()
        }
    }

    pub fn probe_disk(&mut self, resolver: &PathResolver) {
        let full = self.full_path(resolver);
        let p = Path::new(&full);
        if p.is_dir() {
            self.is_directory = true;
            self.exists = true;
        } else if p.is_file() {
            self.is_directory = false;
            self.exists = true;
        } else {
            self.exists = false;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub items: Vec<ShortcutItem>,
}

impl ShortcutGroup {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: generate_id(),
            name: name.into(),
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigData {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub groups: Vec<ShortcutGroup>,
}

fn default_version() -> u32 {
    2
}

impl Default for ConfigData {
    fn default() -> Self {
        Self {
            version: 2,
            groups: vec![ShortcutGroup::new("常用")],
        }
    }
}

pub fn generate_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{:016x}{:04x}", nanos, seq & 0xFFFF)
}

pub fn normalize_path_key(path: &str) -> String {
    let mut p = path.trim().trim_end_matches(['\\', '/']).to_string();
    if p.len() == 2 && p.as_bytes()[1] == b':' {
        p.push('\\');
    }
    p.to_lowercase()
}

/// Snapshot for single-step Ctrl+Z undo after removing items.
#[derive(Debug, Clone)]
pub struct UndoRemoval {
    pub group_id: String,
    pub removed: Vec<(usize, ShortcutItem)>,
}

/// Core application state decoupled from Win32/D2D rendering so it is cleanly testable.
pub struct AppState {
    pub groups: Vec<ShortcutGroup>,
    pub selected_group: usize,
    pub selected_items: HashSet<usize>,
    pub anchor_item: Option<usize>,
    pub filter_text: String,
    pub status_text: String,
    pub undo_removal: Option<UndoRemoval>,
}

impl AppState {
    pub fn new(mut groups: Vec<ShortcutGroup>) -> Self {
        if groups.is_empty() {
            groups.push(ShortcutGroup::new("常用"));
        }
        Self {
            groups,
            selected_group: 0,
            selected_items: HashSet::new(),
            anchor_item: None,
            filter_text: String::new(),
            status_text: String::new(),
            undo_removal: None,
        }
    }

    pub fn current_group(&self) -> &ShortcutGroup {
        &self.groups[self.selected_group.min(self.groups.len() - 1)]
    }

    pub fn current_group_mut(&mut self) -> &mut ShortcutGroup {
        let idx = self.selected_group.min(self.groups.len() - 1);
        &mut self.groups[idx]
    }

    pub fn select_group(&mut self, idx: usize) {
        if idx < self.groups.len() && idx != self.selected_group {
            self.selected_group = idx;
            self.selected_items.clear();
            self.anchor_item = None;
        }
    }

    /// Returns indices into `current_group().items` matching the current filter text.
    pub fn filtered_indices(&self) -> Vec<usize> {
        let items = &self.current_group().items;
        let q = self.filter_text.trim().to_lowercase();
        if q.is_empty() {
            return (0..items.len()).collect();
        }
        items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.effective_name().to_lowercase().contains(&q)
                    || item.path.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn has_active_filter(&self) -> bool {
        !self.filter_text.trim().is_empty()
    }

    pub fn next_group_name(&self) -> String {
        let mut i = self.groups.len() + 1;
        loop {
            let candidate = format!("分组 {}", i);
            if !self.groups.iter().any(|g| g.name == candidate) {
                return candidate;
            }
            i += 1;
        }
    }

    pub fn add_group(&mut self, name: Option<String>) -> usize {
        let name = name.unwrap_or_else(|| self.next_group_name());
        self.groups.push(ShortcutGroup::new(name));
        let idx = self.groups.len() - 1;
        self.selected_group = idx;
        self.selected_items.clear();
        self.anchor_item = None;
        idx
    }

    pub fn remove_group(&mut self, idx: usize) -> bool {
        if self.groups.len() <= 1 || idx >= self.groups.len() {
            self.status_text = "至少保留一个分组".to_string();
            return false;
        }
        self.groups.remove(idx);
        if idx < self.selected_group {
            self.selected_group -= 1;
        } else if self.selected_group >= self.groups.len() {
            self.selected_group = self.groups.len() - 1;
        }
        self.selected_items.clear();
        self.anchor_item = None;
        true
    }

    pub fn rename_group(&mut self, idx: usize, new_name: &str) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() || idx >= self.groups.len() {
            return false;
        }
        if self.groups[idx].name == trimmed {
            return false;
        }
        self.groups[idx].name = trimmed.to_string();
        true
    }

    pub fn move_group(&mut self, from: usize, target: usize, insert_after: bool) -> bool {
        if from >= self.groups.len() || target >= self.groups.len() || from == target {
            return false;
        }
        let selected_id = self.groups[self.selected_group].id.clone();
        let moving = self.groups.remove(from);
        let mut to = if target > from { target - 1 } else { target };
        if insert_after {
            to += 1;
        }
        to = to.min(self.groups.len());
        self.groups.insert(to, moving);
        if let Some(pos) = self.groups.iter().position(|g| g.id == selected_id) {
            self.selected_group = pos;
        }
        to != from
    }

    pub fn move_group_to_end(&mut self, from: usize) -> bool {
        if from >= self.groups.len() || from + 1 == self.groups.len() {
            return false;
        }
        let selected_id = self.groups[self.selected_group].id.clone();
        let moving = self.groups.remove(from);
        self.groups.push(moving);
        if let Some(pos) = self.groups.iter().position(|g| g.id == selected_id) {
            self.selected_group = pos;
        }
        true
    }

    pub fn reorder_item(&mut self, from: usize, target: usize, insert_after: bool) -> bool {
        let items = &mut self.current_group_mut().items;
        if from >= items.len() || target >= items.len() || from == target {
            return false;
        }
        let moving = items.remove(from);
        let mut to = if target > from { target - 1 } else { target };
        if insert_after {
            to += 1;
        }
        to = to.min(items.len());
        items.insert(to, moving);

        self.selected_items.clear();
        self.selected_items.insert(to);
        self.anchor_item = Some(to);
        to != from
    }

    pub fn remove_items(&mut self, indices: &[usize]) -> usize {
        let group_id = self.current_group().id.clone();
        let mut sorted: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| i < self.current_group().items.len())
            .collect();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() {
            return 0;
        }

        let mut snapshot = Vec::with_capacity(sorted.len());
        for &idx in &sorted {
            snapshot.push((idx, self.current_group().items[idx].clone()));
        }

        let items = &mut self.current_group_mut().items;
        for &idx in sorted.iter().rev() {
            items.remove(idx);
        }

        self.selected_items.clear();
        self.anchor_item = None;
        let count = snapshot.len();
        self.undo_removal = Some(UndoRemoval {
            group_id,
            removed: snapshot,
        });
        self.status_text = format!("已移除 {} 项（Ctrl+Z 可撤销）", count);
        count
    }

    pub fn undo_last_remove(&mut self) -> bool {
        let Some(undo) = self.undo_removal.take() else {
            return false;
        };
        let Some(group_idx) = self.groups.iter().position(|g| g.id == undo.group_id) else {
            return false;
        };
        self.selected_group = group_idx;
        let items = &mut self.groups[group_idx].items;
        self.selected_items.clear();
        for (idx, item) in undo.removed {
            let pos = idx.min(items.len());
            items.insert(pos, item);
            self.selected_items.insert(pos);
        }
        self.status_text = "已撤销移除".to_string();
        true
    }

    pub fn move_items_to_group(
        &mut self,
        indices: &[usize],
        target_group_idx: usize,
        resolver: &PathResolver,
    ) -> usize {
        if target_group_idx >= self.groups.len() || target_group_idx == self.selected_group {
            return 0;
        }
        let mut sorted: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| i < self.current_group().items.len())
            .collect();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() {
            return 0;
        }

        let existing_keys: HashSet<String> = self.groups[target_group_idx]
            .items
            .iter()
            .map(|i| i.path_key(resolver))
            .collect();

        let mut moved_items = Vec::new();
        for &idx in &sorted {
            moved_items.push(self.groups[self.selected_group].items[idx].clone());
        }
        for &idx in sorted.iter().rev() {
            self.groups[self.selected_group].items.remove(idx);
        }

        let mut added = 0;
        let mut seen = existing_keys;
        for item in moved_items {
            if seen.insert(item.path_key(resolver)) {
                self.groups[target_group_idx].items.push(item);
                added += 1;
            }
        }
        self.selected_items.clear();
        self.anchor_item = None;
        let target_name = self.groups[target_group_idx].name.clone();
        self.status_text = if added > 0 {
            format!("已移动到「{}」（{} 项）", target_name, added)
        } else {
            format!("所选条目在「{}」中已存在", target_name)
        };
        added
    }

    pub fn remove_missing_items(&mut self) -> usize {
        let missing: Vec<usize> = self
            .current_group()
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.exists)
            .map(|(idx, _)| idx)
            .collect();
        if missing.is_empty() {
            self.status_text = "当前分组没有失效项".to_string();
            return 0;
        }
        self.remove_items(&missing)
    }

    /// Select a single item, toggle with Ctrl, or range-select with Shift in visible order.
    pub fn handle_item_click(
        &mut self,
        item_idx: usize,
        ctrl: bool,
        shift: bool,
        visible: &[usize],
    ) {
        if shift {
            if let Some(anchor) = self.anchor_item {
                if let (Some(a), Some(b)) = (
                    visible.iter().position(|&x| x == anchor),
                    visible.iter().position(|&x| x == item_idx),
                ) {
                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                    if !ctrl {
                        self.selected_items.clear();
                    }
                    for &v in &visible[lo..=hi] {
                        self.selected_items.insert(v);
                    }
                    return;
                }
            }
        }

        if ctrl {
            if !self.selected_items.remove(&item_idx) {
                self.selected_items.insert(item_idx);
            }
            self.anchor_item = Some(item_idx);
        } else {
            self.selected_items.clear();
            self.selected_items.insert(item_idx);
            self.anchor_item = Some(item_idx);
        }
    }

    pub fn primary_selected_item(&self) -> Option<usize> {
        if let Some(anchor) = self.anchor_item {
            if self.selected_items.contains(&anchor) {
                return Some(anchor);
            }
        }
        self.selected_items.iter().copied().min()
    }
}
