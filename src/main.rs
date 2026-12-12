#![cfg_attr(not(test), windows_subsystem = "windows")]

mod model;
mod storage;
mod ui;
mod win32;

use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

use crate::model::AppState;
use crate::storage::{
    is_dir_writable, load_config, load_settings, save_config, PathResolver, PortableStore,
};
use crate::ui::main_window::MainWindow;
use crate::ui::renderer::Renderer;
use crate::win32::icons::extract_icon_sync;
use crate::win32::single_instance::SingleInstanceGuard;
use crate::win32::ComGuard;

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }
    let _com = ComGuard::init_sta();

    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a.eq_ignore_ascii_case("--selftest")) {
        let code = run_selftest();
        drop(_com);
        std::process::exit(code);
    }

    let single_instance = match SingleInstanceGuard::acquire() {
        Some(g) => Some(g),
        None => return,
    };

    let resolver = PathResolver::from_current_exe();
    let writable = is_dir_writable(resolver.base_dir());
    let mut config_store = PortableStore::with_writability(resolver.base_dir(), "config.json", writable);
    let settings_store = PortableStore::with_writability(resolver.base_dir(), "settings.json", writable);

    let settings = load_settings(&settings_store);
    let groups = load_config(&config_store);

    if !config_store.file_path().exists() {
        let _ = save_config(&mut config_store, &groups);
    }

    let state = AppState::new(groups);
    let _ = MainWindow::run(
        resolver,
        config_store,
        settings_store,
        settings,
        state,
        single_instance,
    );
}

fn run_selftest() -> i32 {
    let mut ok = true;
    let mut log = Vec::new();

    // 1. Direct2D + DirectWrite init
    match Renderer::new() {
        Ok(_) => log.push("Renderer::new() = OK".to_string()),
        Err(e) => {
            log.push(format!("Renderer::new() = FAIL ({:?})", e));
            ok = false;
        }
    }

    // 2. Shell icons (exe, folder, missing file fallback association)
    for (label, path, is_dir) in [
        ("explorer.exe", r"C:\Windows\explorer.exe", false),
        ("Windows dir", r"C:\Windows", true),
        ("Missing txt", r"C:\__nonexistent_sm_test__\demo.txt", false),
    ] {
        match extract_icon_sync(path, is_dir, 48) {
            Some(bmp) if bmp.width > 0 && bmp.height > 0 => {
                log.push(format!("Icon [{}] = OK ({}x{})", label, bmp.width, bmp.height));
            }
            _ => {
                log.push(format!("Icon [{}] = FAIL", label));
                ok = false;
            }
        }
    }

    // Write selftest log next to exe
    let resolver = PathResolver::from_current_exe();
    let _ = std::fs::write(resolver.base_dir().join("selftest.log"), log.join("\r\n"));
    if ok { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ShortcutGroup, ShortcutItem, MOD_ALT, MOD_CONTROL};
    use crate::ui::layout::{compute_layout, HitTarget};
    use crate::win32::hotkey::format_hotkey;
    use std::path::PathBuf;

    #[test]
    fn path_resolver_handles_relative_and_sibling_prefix() {
        let r = PathResolver::new(PathBuf::from(r"D:\Tools\App"));
        assert_eq!(r.to_storage_path(r"D:\Tools\App\docs\a.txt"), r"docs\a.txt");
        assert_eq!(r.to_storage_path(r"D:\Tools\App"), ".");
        // Must not falsely match sibling directory with same prefix
        assert_eq!(r.to_storage_path(r"D:\Tools\App2\a.txt"), r"D:\Tools\App2\a.txt");
        assert_eq!(r.resolve(r"docs\a.txt"), r"D:\Tools\App\docs\a.txt");
        assert_eq!(r.resolve(r"C:\Windows"), r"C:\Windows");

        // Drive-root base_dir must preserve root backslash
        let root_r = PathResolver::new(PathBuf::from(r"E:\"));
        assert_eq!(root_r.resolve(r"docs\a.txt"), r"E:\docs\a.txt");
        assert_eq!(root_r.to_storage_path(r"E:\docs\a.txt"), r"docs\a.txt");
        assert_eq!(root_r.to_storage_path(r"E:\"), ".");

        // Case-length-changing Unicode (U+0130 'İ' -> 3 bytes lowercase) must not panic
        let uni_r = PathResolver::new(PathBuf::from(r"D:\İApp"));
        assert_eq!(uni_r.to_storage_path(r"D:\İApp\sub\test.txt"), r"sub\test.txt");
    }

    #[test]
    fn app_state_groups_reorder_undo_and_filter() {
        let mut g1 = ShortcutGroup::new("默认");
        for name in ["Alpha", "Beta", "Gamma", "Delta"] {
            g1.items.push(ShortcutItem {
                path: format!(r"C:\{}", name),
                display_name: name.into(),
                arguments: String::new(),
                is_directory: false,
                exists: true,
            });
        }
        let mut st = AppState::new(vec![g1]);

        // Reorder item 0 after item 2 -> Beta, Gamma, Alpha, Delta
        assert!(st.reorder_item(0, 2, true));
        let names: Vec<_> = st.current_group().items.iter().map(|i| i.effective_name()).collect();
        assert_eq!(names, vec!["Beta", "Gamma", "Alpha", "Delta"]);

        // Remove items 1 and 3, then undo
        assert_eq!(st.remove_items(&[1, 3]), 2);
        assert_eq!(st.current_group().items.len(), 2);
        assert!(st.undo_last_remove());
        let names2: Vec<_> = st.current_group().items.iter().map(|i| i.effective_name()).collect();
        assert_eq!(names2, vec!["Beta", "Gamma", "Alpha", "Delta"]);

        // Filter
        st.filter_text = "alp".into();
        assert_eq!(st.filtered_indices(), vec![2]);
        st.filter_text.clear();

        // Add & move groups, remove before selected keeps selection on same group
        let g2_idx = st.add_group(Some("开发".into()));
        assert_eq!(g2_idx, 1);
        let g3_idx = st.add_group(Some("设计".into()));
        assert_eq!(g3_idx, 2);
        assert_eq!(st.current_group().name, "设计");
        assert!(st.remove_group(0)); // remove "默认" before "设计"
        assert_eq!(st.current_group().name, "设计");

        assert!(st.move_group(1, 0, false));
        assert_eq!(st.groups[0].name, "设计");
        assert!(st.remove_group(0));
        assert!(!st.remove_group(0)); // cannot remove last group
    }

    #[test]
    fn portable_store_atomic_roundtrip_and_corrupt_backup() {
        let tmp = std::env::temp_dir().join(format!("sm_rs_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut store = PortableStore::new(&tmp, "config.json");
        let groups = vec![ShortcutGroup::new("测试分组")];
        save_config(&mut store, &groups).unwrap();
        let loaded = load_config(&store);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "测试分组");

        // Corrupt the JSON and verify .bak recovery
        std::fs::write(store.file_path(), "{corrupt json").unwrap();
        let recovered = load_config(&store);
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].name, "常用");
        assert!(tmp.join("config.json.bak").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn layout_hit_testing_and_hotkey_formatting() {
        assert_eq!(format_hotkey(MOD_ALT | MOD_CONTROL, 0x51), "Ctrl+Alt+Q");
        let mut g = ShortcutGroup::new("常用");
        g.items.push(ShortcutItem {
            path: r"C:\Windows\notepad.exe".into(),
            display_name: "记事本".into(),
            ..Default::default()
        });
        let st = AppState::new(vec![g]);
        let lay_520 = compute_layout(520.0, 560.0, &st, 0.0, 0.0);
        let lay_640 = compute_layout(640.0, 560.0, &st, 0.0, 0.0);
        let lay_860 = compute_layout(860.0, 560.0, &st, 0.0, 0.0);
        assert_eq!(lay_520.grid_cols, 4);
        assert_eq!(lay_640.grid_cols, 6);
        assert!(lay_860.grid_cols >= 8);
        assert_eq!(lay_640.tiles.len(), 1);
        let t = &lay_640.tiles[0];
        assert_eq!(lay_640.hit_test(t.rect.center_x(), t.rect.center_y()), HitTarget::Tile(0));
        assert_eq!(lay_640.hit_test(lay_640.pin_btn.center_x(), lay_640.pin_btn.center_y()), HitTarget::PinBtn);
        assert_eq!(lay_640.hit_test(lay_640.theme_btn.center_x(), lay_640.theme_btn.center_y()), HitTarget::ThemeBtn);
    }

    #[test]
    fn drag_indicator_handles_tiles_gaps_and_tabs() {
        use crate::ui::main_window::{compute_tab_drag_indicator, compute_tile_drag_indicator};
        use crate::ui::renderer::DragIndicator;

        let mut g1 = ShortcutGroup::new("常用");
        for name in ["A", "B", "C", "D", "E"] {
            g1.items.push(ShortcutItem {
                path: format!(r"C:\{}", name),
                display_name: name.into(),
                ..Default::default()
            });
        }
        let g2 = ShortcutGroup::new("开发");
        let g3 = ShortcutGroup::new("工具");
        let st = AppState::new(vec![g1, g2, g3]);
        // 520px width => 4 columns, so row 0 has [0,1,2,3], row 1 has [4]
        let lay = compute_layout(520.0, 560.0, &st, 0.0, 0.0);
        assert_eq!(lay.grid_cols, 4);

        let t1 = &lay.tiles[1].rect;
        let t2 = &lay.tiles[2].rect;
        let t4 = &lay.tiles[4].rect;

        // Dragging tile 0 to left half of tile 1 is a no-op -> None
        assert_eq!(
            compute_tile_drag_indicator(&lay, 0, t1.left + 4.0, t1.center_y()),
            None
        );
        // Dragging tile 0 to right half of tile 1 -> insert after 1
        assert_eq!(
            compute_tile_drag_indicator(&lay, 0, t1.right - 4.0, t1.center_y()),
            Some(DragIndicator::Tile {
                item_idx: 1,
                insert_after: true,
            })
        );
        // Dragging tile 0 into the 8px gap between tile 1 and tile 2 must still resolve smoothly
        let gap_mid_x = (t1.right + t2.left) * 0.5;
        let gap_ind = compute_tile_drag_indicator(&lay, 0, gap_mid_x, t1.center_y());
        assert!(matches!(
            gap_ind,
            Some(DragIndicator::Tile {
                item_idx: 1,
                insert_after: true
            }) | Some(DragIndicator::Tile {
                item_idx: 2,
                insert_after: false
            })
        ));
        // Dragging tile 0 to empty area below last row -> insert after last tile (4)
        assert_eq!(
            compute_tile_drag_indicator(&lay, 0, t4.center_x(), t4.bottom + 30.0),
            Some(DragIndicator::Tile {
                item_idx: 4,
                insert_after: true,
            })
        );
        // Dragging last tile (4) below last row is a no-op -> None
        assert_eq!(
            compute_tile_drag_indicator(&lay, 4, t4.center_x(), t4.bottom + 30.0),
            None
        );
        // Outside grid viewport -> None
        assert_eq!(
            compute_tile_drag_indicator(&lay, 0, t1.center_x(), lay.header_rect.center_y()),
            None
        );

        // Tabs: [0, 1, 2]
        let tab1 = &lay.tabs[1].rect;
        let tab2 = &lay.tabs[2].rect;
        assert_eq!(
            compute_tab_drag_indicator(&lay, 0, tab1.left + 4.0, tab1.center_y()),
            None
        );
        assert_eq!(
            compute_tab_drag_indicator(&lay, 0, tab1.right - 4.0, tab1.center_y()),
            Some(DragIndicator::Tab {
                group_idx: 1,
                insert_after: true,
            })
        );
        assert_eq!(
            compute_tab_drag_indicator(&lay, 0, tab2.right + 12.0, tab2.center_y()),
            Some(DragIndicator::TabEnd)
        );
        // Dragging last tab past the end is a no-op -> None
        assert_eq!(
            compute_tab_drag_indicator(&lay, 2, tab2.right + 12.0, tab2.center_y()),
            None
        );
        // Outside tab viewport -> None
        assert_eq!(
            compute_tab_drag_indicator(&lay, 0, tab1.center_x(), lay.grid_viewport.center_y()),
            None
        );
    }
}
