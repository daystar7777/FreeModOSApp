//! OS-Native Semantic UI Tree & `OP_SEMANTIC_ACT` Dispatcher for RetroMod (`no_std + alloc`).

use alloc::format;
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

use crate::crc::{format_crc32, SystemKind};
use crate::engine::{RetroModEngine, ScreenMode, SidebarFilter, ViewMode, WIN_H, WIN_W};

// Stable Semantic Node IDs
pub const NODE_SEARCH: u32 = 10;
pub const NODE_BTN_AUDIT: u32 = 11;
pub const NODE_BTN_KEYMAP: u32 = 12;
pub const NODE_BTN_DIP: u32 = 13;
pub const NODE_BTN_SHARE: u32 = 14;
pub const NODE_BTN_VIEW_TOGGLE: u32 = 15;
pub const NODE_BTN_COIN: u32 = 16;

pub const NODE_SIDE_ALL: u32 = 20;
pub const NODE_SIDE_FAV: u32 = 21;
pub const NODE_SIDE_BUILTIN: u32 = 22;
pub const NODE_SIDE_ISSUES: u32 = 23;
pub const NODE_SIDE_CHIP8: u32 = 24;
pub const NODE_SIDE_GB: u32 = 25;
pub const NODE_SIDE_NES: u32 = 26;
pub const NODE_SIDE_SMS: u32 = 27;
pub const NODE_SIDE_GBA: u32 = 28;
pub const NODE_SIDE_SNES: u32 = 29;
pub const NODE_SIDE_HISTORY: u32 = 30;
pub const NODE_SIDE_FAILURES: u32 = 31;
pub const NODE_SIDE_STATS: u32 = 32;

pub const NODE_BTN_PLAY: u32 = 40;
pub const NODE_BTN_RESUME: u32 = 41;
pub const NODE_BTN_FAV: u32 = 42;
pub const NODE_BTN_STOP: u32 = 43;
pub const NODE_BTN_SAVE_SLOT: u32 = 44;
pub const NODE_BTN_LOAD_SLOT: u32 = 45;
pub const NODE_BTN_UNDO: u32 = 46;

pub const NODE_LIST_BASE: u32 = 60; // up to 16 visible rows (60..75)
pub const NODE_STATUS: u32 = 90;

fn push_btn(tree: &mut SemanticTree, id: u32, r: Rect, label: &str, selected: bool) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, r, label, "");
}

pub fn build_semantic_tree(eng: &RetroModEngine) -> SemanticTree {
    let mut t = SemanticTree::new();
    let w = WIN_W as i32;
    let h = WIN_H as i32;

    // Toolbar controls
    let mut search_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
    if eng.search_focused {
        search_st |= ST_FOCUSED;
    }
    t.push(NODE_SEARCH, Role::Textbox, search_st, Rect::from_xywh(14, 38, 250, 26), "Search ROMs or History", &eng.search);
    push_btn(&mut t, NODE_BTN_AUDIT, Rect::from_xywh(274, 38, 86, 26), "F5 Audit", false);
    push_btn(&mut t, NODE_BTN_KEYMAP, Rect::from_xywh(368, 38, 92, 26), "Keymap/Pad", eng.screen == ScreenMode::KeymapModal);
    push_btn(&mut t, NODE_BTN_DIP, Rect::from_xywh(468, 38, 72, 26), "DIP Sw", eng.screen == ScreenMode::DipModal);
    push_btn(&mut t, NODE_BTN_SHARE, Rect::from_xywh(548, 38, 96, 26), "Share .rmpack", false);
    push_btn(&mut t, NODE_BTN_VIEW_TOGGLE, Rect::from_xywh(652, 38, 84, 26), if eng.view_mode == ViewMode::List { "View: List" } else { "View: Grid" }, false);
    push_btn(&mut t, NODE_BTN_COIN, Rect::from_xywh(744, 38, 100, 26), &format!("Coin +1 ({})", eng.input.credits), false);

    // Sidebar tree
    let side_items: &[(u32, SidebarFilter, &str)] = &[
        (NODE_SIDE_ALL, SidebarFilter::AllAvailable, "Available ROMs"),
        (NODE_SIDE_FAV, SidebarFilter::Favorites, "Favorites"),
        (NODE_SIDE_BUILTIN, SidebarFilter::BuiltIn, "Built-in MIT"),
        (NODE_SIDE_ISSUES, SidebarFilter::AuditIssues, "Audit Issues"),
        (NODE_SIDE_CHIP8, SidebarFilter::System(SystemKind::Chip8), "System: CHIP-8"),
        (NODE_SIDE_GB, SidebarFilter::System(SystemKind::GameBoy), "System: GB/GBC"),
        (NODE_SIDE_NES, SidebarFilter::System(SystemKind::Nes), "System: NES"),
        (NODE_SIDE_SMS, SidebarFilter::System(SystemKind::SmsGg), "System: SMS/GG"),
        (NODE_SIDE_GBA, SidebarFilter::System(SystemKind::Gba), "System: GBA"),
        (NODE_SIDE_SNES, SidebarFilter::System(SystemKind::Snes), "System: SNES"),
        (NODE_SIDE_HISTORY, SidebarFilter::HistoryAll, "Execution History"),
        (NODE_SIDE_FAILURES, SidebarFilter::HistoryFailures, "Failure History"),
        (NODE_SIDE_STATS, SidebarFilter::Stats, "Play Statistics"),
    ];
    for (i, &(id, flt, lbl)) in side_items.iter().enumerate() {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if eng.filter == flt {
            st |= ST_SELECTED;
        }
        let val = match flt {
            SidebarFilter::HistoryFailures => format!("{} fails", eng.history.failure_count()),
            SidebarFilter::HistoryAll => format!("{} runs", eng.history.records.len()),
            _ => alloc::string::String::new(),
        };
        t.push(id, Role::Tab, st, Rect::from_xywh(10, 82 + (i as i32) * 28, 176, 24), lbl, &val);
    }

    if eng.screen == ScreenMode::Playing {
        push_btn(&mut t, NODE_BTN_STOP, Rect::from_xywh(210, 82, 110, 28), "Stop Game", false);
        push_btn(&mut t, NODE_BTN_SAVE_SLOT, Rect::from_xywh(328, 82, 100, 28), "Save Slot", false);
        push_btn(&mut t, NODE_BTN_LOAD_SLOT, Rect::from_xywh(436, 82, 100, 28), "Load Slot", false);
        push_btn(&mut t, NODE_BTN_UNDO, Rect::from_xywh(544, 82, 92, 28), "Undo State", false);
    } else if eng.is_history_view() {
        let rows = eng.visible_history_indices();
        for (i, &rec_idx) in rows.iter().take(12).enumerate() {
            let r = &eng.history.records[rec_idx];
            let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
            if i == eng.selected_history_row {
                st |= ST_SELECTED;
            }
            let val = format!(
                "{} | {} | {}s | {}c | {}",
                r.status.code(),
                r.system,
                r.duration_sec,
                r.coins_inserted,
                r.error_code
            );
            t.push(
                NODE_LIST_BASE + i as u32,
                Role::ListItem,
                st,
                Rect::from_xywh(202, 82 + (i as i32) * 30, 440, 26),
                &r.rom_title,
                &val,
            );
        }
    } else {
        let vis = eng.visible_rom_indices();
        for (i, &rom_idx) in vis.iter().take(12).enumerate() {
            let r = &eng.roms[rom_idx];
            let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
            if i == eng.selected_visible {
                st |= ST_SELECTED;
            }
            let val = format!(
                "[{}] {} CRC:{}",
                r.audit.symbol(),
                r.system.short_label(),
                format_crc32(r.crc32)
            );
            t.push(
                NODE_LIST_BASE + i as u32,
                Role::ListItem,
                st,
                Rect::from_xywh(202, 82 + (i as i32) * 30, 440, 26),
                &r.title,
                &val,
            );
        }
        push_btn(&mut t, NODE_BTN_PLAY, Rect::from_xywh(664, 240, 276, 32), "Play Selected ROM", false);
        push_btn(&mut t, NODE_BTN_RESUME, Rect::from_xywh(664, 278, 134, 28), "Auto-Resume", false);
        push_btn(&mut t, NODE_BTN_FAV, Rect::from_xywh(806, 278, 134, 28), "Toggle Favorite", false);
    }

    t.push(
        NODE_STATUS,
        Role::Label,
        ST_VISIBLE,
        Rect::from_xywh(10, h - 26, w - 20, 20),
        "Status",
        &eng.status_msg,
    );
    t
}

pub fn handle_semantic_act(
    eng: &mut RetroModEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ms: u64,
    audio_ok: bool,
) -> SemanticOutcome {
    match (node_id, action) {
        (NODE_SEARCH, SemanticAction::SetValue(v)) => {
            eng.search = alloc::string::String::from(v);
            eng.selected_visible = 0;
            SemanticOutcome::Ok
        }
        (NODE_SEARCH, SemanticAction::Focus) => {
            eng.search_focused = true;
            SemanticOutcome::Ok
        }
        (NODE_BTN_AUDIT, SemanticAction::Invoke) => {
            eng.run_audit();
            SemanticOutcome::Ok
        }
        (NODE_BTN_KEYMAP, SemanticAction::Invoke | SemanticAction::Toggle) => {
            eng.screen = if eng.screen == ScreenMode::KeymapModal {
                ScreenMode::Library
            } else {
                ScreenMode::KeymapModal
            };
            SemanticOutcome::Ok
        }
        (NODE_BTN_DIP, SemanticAction::Invoke | SemanticAction::Toggle) => {
            eng.screen = if eng.screen == ScreenMode::DipModal {
                ScreenMode::Library
            } else {
                ScreenMode::DipModal
            };
            SemanticOutcome::Ok
        }
        (NODE_BTN_SHARE, SemanticAction::Invoke) => {
            let _ = eng.build_legal_share_pack();
            SemanticOutcome::Ok
        }
        (NODE_BTN_VIEW_TOGGLE, SemanticAction::Invoke | SemanticAction::Toggle) => {
            eng.view_mode = if eng.view_mode == ViewMode::List {
                ViewMode::Grid
            } else {
                ViewMode::List
            };
            SemanticOutcome::Ok
        }
        (NODE_BTN_COIN, SemanticAction::Invoke) => {
            eng.insert_coin_action(0);
            SemanticOutcome::Ok
        }
        (NODE_SIDE_ALL..=NODE_SIDE_STATS, SemanticAction::Invoke | SemanticAction::Select) => {
            eng.filter = match node_id {
                NODE_SIDE_ALL => SidebarFilter::AllAvailable,
                NODE_SIDE_FAV => SidebarFilter::Favorites,
                NODE_SIDE_BUILTIN => SidebarFilter::BuiltIn,
                NODE_SIDE_ISSUES => SidebarFilter::AuditIssues,
                NODE_SIDE_CHIP8 => SidebarFilter::System(SystemKind::Chip8),
                NODE_SIDE_GB => SidebarFilter::System(SystemKind::GameBoy),
                NODE_SIDE_NES => SidebarFilter::System(SystemKind::Nes),
                NODE_SIDE_SMS => SidebarFilter::System(SystemKind::SmsGg),
                NODE_SIDE_GBA => SidebarFilter::System(SystemKind::Gba),
                NODE_SIDE_SNES => SidebarFilter::System(SystemKind::Snes),
                NODE_SIDE_HISTORY => SidebarFilter::HistoryAll,
                NODE_SIDE_FAILURES => SidebarFilter::HistoryFailures,
                _ => SidebarFilter::Stats,
            };
            eng.screen = ScreenMode::Library;
            eng.selected_visible = 0;
            eng.selected_history_row = 0;
            SemanticOutcome::Ok
        }
        (NODE_BTN_PLAY, SemanticAction::Invoke) => {
            if let Some(idx) = eng.selected_rom_index() {
                let _ = eng.launch_rom(idx, now_ms, false, audio_ok);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        (NODE_BTN_RESUME, SemanticAction::Invoke) => {
            if let Some(idx) = eng.selected_rom_index() {
                let _ = eng.launch_rom(idx, now_ms, true, audio_ok);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        (NODE_BTN_FAV, SemanticAction::Invoke | SemanticAction::Toggle) => {
            let _ = eng.toggle_favorite_selected();
            SemanticOutcome::Ok
        }
        (NODE_BTN_STOP, SemanticAction::Invoke) => {
            eng.stop_active_session(now_ms, crate::history::RunStatus::Ok);
            SemanticOutcome::Ok
        }
        (NODE_BTN_SAVE_SLOT, SemanticAction::Invoke) => {
            let slot = eng.active_slot;
            let _ = eng.save_state_slot(slot);
            SemanticOutcome::Ok
        }
        (NODE_BTN_LOAD_SLOT, SemanticAction::Invoke) => {
            let slot = eng.active_slot;
            let _ = eng.load_state_slot(slot);
            SemanticOutcome::Ok
        }
        (NODE_BTN_UNDO, SemanticAction::Invoke) => {
            let _ = eng.undo_last_state();
            SemanticOutcome::Ok
        }
        (id, SemanticAction::Select | SemanticAction::Invoke)
            if (NODE_LIST_BASE..NODE_LIST_BASE + 16).contains(&id) =>
        {
            let row = (id - NODE_LIST_BASE) as usize;
            if eng.is_history_view() {
                eng.selected_history_row = row;
                SemanticOutcome::Ok
            } else {
                eng.selected_visible = row;
                if matches!(action, SemanticAction::Invoke) {
                    if let Some(idx) = eng.selected_rom_index() {
                        let _ = eng.launch_rom(idx, now_ms, false, audio_ok);
                    }
                }
                SemanticOutcome::Ok
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_tree_and_actions_cover_launch_coin_history() {
        let mut eng = RetroModEngine::new();
        let tree = build_semantic_tree(&eng);
        assert!(tree.len() >= 15);
        assert_eq!(handle_semantic_act(&mut eng, NODE_BTN_COIN, SemanticAction::Invoke, 100, true), SemanticOutcome::Ok);
        assert_eq!(eng.input.credits, 1);
        assert_eq!(handle_semantic_act(&mut eng, NODE_BTN_PLAY, SemanticAction::Invoke, 200, true), SemanticOutcome::Ok);
        assert_eq!(eng.screen, ScreenMode::Playing);
        assert_eq!(handle_semantic_act(&mut eng, NODE_BTN_STOP, SemanticAction::Invoke, 5200, true), SemanticOutcome::Ok);
        assert_eq!(eng.history.records.len(), 1);
        assert_eq!(handle_semantic_act(&mut eng, NODE_SIDE_HISTORY, SemanticAction::Select, 5300, true), SemanticOutcome::Ok);
        let htree = build_semantic_tree(&eng);
        assert!(htree.nodes().iter().any(|n| n.id == NODE_LIST_BASE));
    }
}
