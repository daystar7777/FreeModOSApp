//! OS-Native Semantic UI tree builder & direct `OP_SEMANTIC_ACT` dispatcher for DiffMerge Studio.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{DiffMergeApp, FocusArea, Preset, ViewMode};
use crate::layout;

/// Stable, globally unique non-zero semantic node IDs for DiffMerge Studio.
pub mod node_id {
    // 10..19: Main toolbar tabs, hunk navigation, merge actions, options & file I/O
    pub const TAB_SIDE_BY_SIDE: u32 = 10;
    pub const TAB_UNIFIED: u32 = 11;
    pub const BTN_PREV_HUNK: u32 = 12;
    pub const BTN_NEXT_HUNK: u32 = 13;
    pub const BTN_COPY_L2R: u32 = 14;
    pub const BTN_COPY_R2L: u32 = 15;
    pub const BTN_SWAP: u32 = 16;
    pub const CHK_IGNORE_WS: u32 = 17;
    pub const BTN_LOAD_HOME: u32 = 18;
    pub const BTN_SAVE_RIGHT: u32 = 19;

    // 20..29: Presets & undo
    pub const PRESET_RUST: u32 = 20;
    pub const PRESET_CONFIG: u32 = 21;
    pub const PRESET_HOME: u32 = 22;
    pub const BTN_UNDO: u32 = 23;

    // 30..39: Summary badges / active hunk telemetry
    pub const SUMMARY_BAR: u32 = 30;

    // 40..49: Diff document views (disjoint between SideBySide and UnifiedPatch)
    pub const DOC_LEFT: u32 = 40;
    pub const DOC_RIGHT: u32 = 41;
    pub const DOC_UNIFIED: u32 = 42;

    // 50..59: Hunk navigator strip items (visible slots 0..5) + empty banner
    pub const HUNK_ITEM_BASE: u32 = 50; // 50..54
    pub const HUNK_IDENTICAL_LABEL: u32 = 59;

    // 70: Status bar
    pub const STATUS_BAR: u32 = 70;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticActEffects {
    pub outcome: SemanticOutcome,
    pub load_home: bool,
    pub save_merged: bool,
}

impl SemanticActEffects {
    const fn ok() -> Self {
        Self {
            outcome: SemanticOutcome::Ok,
            load_home: false,
            save_merged: false,
        }
    }

    const fn unsupported() -> Self {
        Self {
            outcome: SemanticOutcome::Unsupported,
            load_home: false,
            save_merged: false,
        }
    }

    const fn not_found() -> Self {
        Self {
            outcome: SemanticOutcome::NotFound,
            load_home: false,
            save_merged: false,
        }
    }
}

/// Build the deterministic window-local `SemanticTree` matching the exact layout painted by `ui.rs`.
pub fn build_semantic_tree(app: &DiffMergeApp) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_hunks = !app.diff.hunks.is_empty();

    // ---- Row 1: Main Toolbar ----
    tree.tab(
        node_id::TAB_SIDE_BY_SIDE,
        layout::tab_side_by_side_rect(),
        "Side-by-Side",
        app.view_mode == ViewMode::SideBySide,
        app.focus == FocusArea::Toolbar && app.view_mode == ViewMode::SideBySide,
    );
    tree.tab(
        node_id::TAB_UNIFIED,
        layout::tab_unified_rect(),
        "Unified Patch",
        app.view_mode == ViewMode::UnifiedPatch,
        app.focus == FocusArea::Toolbar && app.view_mode == ViewMode::UnifiedPatch,
    );
    tree.button(
        node_id::BTN_PREV_HUNK,
        layout::btn_prev_hunk_rect(),
        "Prev Hunk",
        has_hunks,
        false,
    );
    tree.button(
        node_id::BTN_NEXT_HUNK,
        layout::btn_next_hunk_rect(),
        "Next Hunk",
        has_hunks,
        false,
    );
    tree.button(
        node_id::BTN_COPY_L2R,
        layout::btn_copy_l2r_rect(),
        "Copy L->R (Merge Left to Right)",
        app.active_hunk.is_some(),
        false,
    );
    tree.button(
        node_id::BTN_COPY_R2L,
        layout::btn_copy_r2l_rect(),
        "Copy R->L (Merge Right to Left)",
        app.active_hunk.is_some(),
        false,
    );
    tree.button(
        node_id::BTN_SWAP,
        layout::btn_swap_rect(),
        "Swap Sides",
        true,
        false,
    );
    tree.checkbox(
        node_id::CHK_IGNORE_WS,
        layout::chk_ignore_ws_rect(),
        "Ignore Whitespace",
        app.ignore_whitespace,
        true,
    );
    tree.button(
        node_id::BTN_LOAD_HOME,
        layout::btn_load_home_rect(),
        "Load /home",
        true,
        false,
    );
    tree.button(
        node_id::BTN_SAVE_RIGHT,
        layout::btn_save_right_rect(),
        "Save Right (Save Merged)",
        true,
        false,
    );

    // ---- Row 2: Presets, Undo & Summary Bar ----
    tree.button(
        node_id::PRESET_RUST,
        layout::preset_rust_rect(),
        "Preset: Rust Refactor",
        true,
        app.active_preset == Preset::RustRefactor,
    );
    tree.button(
        node_id::PRESET_CONFIG,
        layout::preset_config_rect(),
        "Preset: Config Diff",
        true,
        app.active_preset == Preset::ConfigDiff,
    );
    tree.button(
        node_id::PRESET_HOME,
        layout::preset_home_rect(),
        "Preset: /home Samples",
        true,
        app.active_preset == Preset::HomeSamples,
    );
    tree.button(
        node_id::BTN_UNDO,
        layout::btn_undo_rect(),
        "Undo",
        app.can_undo(),
        false,
    );

    let summary_val = format!(
        "+{} -{} ~{} ={} | {}",
        app.diff.stats.added,
        app.diff.stats.removed,
        app.diff.stats.changed,
        app.diff.stats.equal,
        app.active_hunk_badge_text(),
    );
    tree.label_val(
        node_id::SUMMARY_BAR,
        layout::summary_group_rect(),
        "Diff Summary",
        &summary_val,
    );

    // ---- Main Diff Document Summaries ----
    match app.view_mode {
        ViewMode::SideBySide => {
            let left_val = format!(
                "{} lines | {}",
                app.left_lines.len(),
                preview_doc_line(&app.left_lines, app.active_hunk.and_then(|i| app.diff.hunks.get(i).map(|h| h.left_start)))
            );
            let right_val = format!(
                "{} lines | {}",
                app.right_lines.len(),
                preview_doc_line(&app.right_lines, app.active_hunk.and_then(|i| app.diff.hunks.get(i).map(|h| h.right_start)))
            );
            tree.document(
                node_id::DOC_LEFT,
                layout::left_doc_rect(),
                &format!("Left: {}", app.left_name),
                &left_val,
                app.focus == FocusArea::LeftPane,
            );
            tree.document(
                node_id::DOC_RIGHT,
                layout::right_doc_rect(),
                &format!("Right: {}", app.right_name),
                &right_val,
                app.focus == FocusArea::RightPane,
            );
        }
        ViewMode::UnifiedPatch => {
            let patch_preview = app
                .diff
                .unified_rows
                .iter()
                .skip(app.scroll_row)
                .take(2)
                .map(|r| r.text.as_str())
                .collect::<alloc::vec::Vec<_>>()
                .join(" | ");
            let uni_val = format!(
                "{} hunks, {} rows | {}",
                app.diff.hunks.len(),
                app.diff.unified_rows.len(),
                patch_preview
            );
            tree.document(
                node_id::DOC_UNIFIED,
                layout::unified_doc_rect(),
                &format!("Unified Patch: {} -> {}", app.left_name, app.right_name),
                &uni_val,
                app.focus == FocusArea::UnifiedPane,
            );
        }
    }

    // ---- Bottom Hunk Navigator Strip ----
    if app.diff.hunks.is_empty() {
        tree.label_val(
            node_id::HUNK_IDENTICAL_LABEL,
            layout::hunk_identical_banner_rect(),
            "Diff Hunks",
            "No differences — files are identical",
        );
    } else {
        let (h_start, h_end) = app.visible_hunk_window();
        for (slot, hunk_idx) in (h_start..h_end).enumerate() {
            if let Some(hunk) = app.diff.hunks.get(hunk_idx) {
                tree.list_item(
                    node_id::HUNK_ITEM_BASE + slot as u32,
                    layout::hunk_card_rect(slot),
                    &format!("Hunk {}", hunk.label),
                    &hunk.summary,
                    app.active_hunk == Some(hunk_idx),
                );
            }
        }
    }

    // ---- Status Bar ----
    tree.label_val(
        node_id::STATUS_BAR,
        layout::statusbar_rect(),
        "Status",
        &app.status_msg,
    );

    tree
}

fn preview_doc_line(lines: &[String], focus_line: Option<usize>) -> String {
    if lines.is_empty() {
        return String::from("(empty)");
    }
    let idx = focus_line.unwrap_or(0).min(lines.len() - 1);
    let trimmed = lines[idx].trim();
    if trimmed.is_empty() {
        format!("L{}: (blank)", idx + 1)
    } else {
        format!("L{}: {}", idx + 1, trimmed)
    }
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against `DiffMergeApp`.
pub fn handle_semantic_act(
    app: &mut DiffMergeApp,
    nid: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    match nid {
        node_id::TAB_SIDE_BY_SIDE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.set_view_mode(ViewMode::SideBySide);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::TAB_UNIFIED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.set_view_mode(ViewMode::UnifiedPatch);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_PREV_HUNK => match action {
            SemanticAction::Invoke => {
                app.prev_hunk();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_NEXT_HUNK => match action {
            SemanticAction::Invoke => {
                app.next_hunk();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_COPY_L2R => match action {
            SemanticAction::Invoke => {
                app.merge_active_left_to_right();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_COPY_R2L => match action {
            SemanticAction::Invoke => {
                app.merge_active_right_to_left();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_SWAP => match action {
            SemanticAction::Invoke => {
                app.swap_sides();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::CHK_IGNORE_WS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                app.toggle_ignore_whitespace();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_LOAD_HOME => match action {
            SemanticAction::Invoke => SemanticActEffects {
                outcome: SemanticOutcome::Ok,
                load_home: true,
                save_merged: false,
            },
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_SAVE_RIGHT => match action {
            SemanticAction::Invoke => SemanticActEffects {
                outcome: SemanticOutcome::Ok,
                load_home: false,
                save_merged: true,
            },
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::PRESET_RUST => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.load_builtin_preset(Preset::RustRefactor);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::PRESET_CONFIG => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.load_builtin_preset(Preset::ConfigDiff);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::PRESET_HOME => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.load_builtin_preset(Preset::HomeSamples);
                SemanticActEffects {
                    outcome: SemanticOutcome::Ok,
                    load_home: true,
                    save_merged: false,
                }
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_UNDO => match action {
            SemanticAction::Invoke => {
                app.undo();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::DOC_LEFT => {
            if app.view_mode != ViewMode::SideBySide {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    app.focus = FocusArea::LeftPane;
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        node_id::DOC_RIGHT => {
            if app.view_mode != ViewMode::SideBySide {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    app.focus = FocusArea::RightPane;
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        node_id::DOC_UNIFIED => {
            if app.view_mode != ViewMode::UnifiedPatch {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    app.focus = FocusArea::UnifiedPane;
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        nid if (node_id::HUNK_ITEM_BASE..node_id::HUNK_ITEM_BASE + layout::MAX_VISIBLE_HUNK_CARDS as u32)
            .contains(&nid) =>
        {
            let slot = (nid - node_id::HUNK_ITEM_BASE) as usize;
            let (h_start, h_end) = app.visible_hunk_window();
            let target_hunk = h_start + slot;
            if target_hunk >= h_end {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    app.focus = FocusArea::HunkStrip;
                    app.select_hunk(target_hunk);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        _ => SemanticActEffects::not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED};

    #[test]
    fn semantic_tree_is_valid_across_both_view_modes_and_identical_state() {
        let mut app = DiffMergeApp::new();
        let tree_sbs = build_semantic_tree(&app);
        tree_sbs.assert_valid(layout::WIDTH as i32, layout::HEIGHT as i32);
        assert_eq!(tree_sbs.len(), 23);
        assert!(tree_sbs.find(node_id::DOC_LEFT).is_some());
        assert!(tree_sbs.find(node_id::DOC_RIGHT).is_some());
        assert!(tree_sbs.find(node_id::DOC_UNIFIED).is_none());
        assert!(tree_sbs.find(node_id::HUNK_ITEM_BASE).is_some());
        assert!(tree_sbs.find(node_id::STATUS_BAR).is_some());

        // Zero secret leaks
        for node in tree_sbs.nodes() {
            assert_eq!(node.states & ST_SECRET, 0);
        }

        // Switch to Unified Patch
        app.set_view_mode(ViewMode::UnifiedPatch);
        let tree_uni = build_semantic_tree(&app);
        tree_uni.assert_valid(layout::WIDTH as i32, layout::HEIGHT as i32);
        assert!(tree_uni.find(node_id::DOC_UNIFIED).is_some());
        assert!(tree_uni.find(node_id::DOC_LEFT).is_none());
        assert_ne!(tree_sbs.fingerprint(), tree_uni.fingerprint());

        // Resolve all hunks -> identical banner node valid
        while !app.diff.hunks.is_empty() {
            app.merge_active_left_to_right();
        }
        let tree_eq = build_semantic_tree(&app);
        tree_eq.assert_valid(layout::WIDTH as i32, layout::HEIGHT as i32);
        assert!(tree_eq.find(node_id::HUNK_IDENTICAL_LABEL).is_some());
        assert!(tree_eq.find(node_id::HUNK_ITEM_BASE).is_none());
    }

    #[test]
    fn semantic_actions_drive_tabs_checkbox_navigation_merge_and_io() {
        let mut app = DiffMergeApp::new();

        // Select Unified Patch tab
        let r_uni = handle_semantic_act(&mut app, node_id::TAB_UNIFIED, SemanticAction::Select);
        assert_eq!(r_uni.outcome, SemanticOutcome::Ok);
        assert_eq!(app.view_mode, ViewMode::UnifiedPatch);

        // Inactive Side-by-Side doc returns NotFound while in Unified mode
        let r_stale = handle_semantic_act(&mut app, node_id::DOC_LEFT, SemanticAction::Focus);
        assert_eq!(r_stale.outcome, SemanticOutcome::NotFound);

        // Focus Unified doc succeeds
        let r_foc = handle_semantic_act(&mut app, node_id::DOC_UNIFIED, SemanticAction::Focus);
        assert_eq!(r_foc.outcome, SemanticOutcome::Ok);
        let t_uni = build_semantic_tree(&app);
        assert_ne!(t_uni.find(node_id::DOC_UNIFIED).unwrap().states & ST_FOCUSED, 0);

        // Toggle Ignore Whitespace checkbox
        let hunks_before = app.diff.hunks.len();
        let r_ws = handle_semantic_act(&mut app, node_id::CHK_IGNORE_WS, SemanticAction::Toggle);
        assert_eq!(r_ws.outcome, SemanticOutcome::Ok);
        assert!(app.ignore_whitespace);
        assert!(app.diff.hunks.len() < hunks_before);
        let t_ws = build_semantic_tree(&app);
        assert_ne!(t_ws.find(node_id::CHK_IGNORE_WS).unwrap().states & ST_CHECKED, 0);

        // Navigate hunk via Next Hunk button & select hunk list item
        let r_next = handle_semantic_act(&mut app, node_id::BTN_NEXT_HUNK, SemanticAction::Invoke);
        assert_eq!(r_next.outcome, SemanticOutcome::Ok);
        assert_eq!(app.active_hunk, Some(1));

        let r_item = handle_semantic_act(&mut app, node_id::HUNK_ITEM_BASE, SemanticAction::Select);
        assert_eq!(r_item.outcome, SemanticOutcome::Ok);
        assert_eq!(app.active_hunk, Some(0));
        let t_sel = build_semantic_tree(&app);
        assert_ne!(t_sel.find(node_id::HUNK_ITEM_BASE).unwrap().states & ST_SELECTED, 0);

        // Merge Left -> Right via semantic button
        let h_before_merge = app.diff.hunks.len();
        let r_merge = handle_semantic_act(&mut app, node_id::BTN_COPY_L2R, SemanticAction::Invoke);
        assert_eq!(r_merge.outcome, SemanticOutcome::Ok);
        assert_eq!(app.diff.hunks.len(), h_before_merge - 1);

        // Save Right & Load /home propagate I/O effects cleanly
        let r_save = handle_semantic_act(&mut app, node_id::BTN_SAVE_RIGHT, SemanticAction::Invoke);
        assert_eq!(r_save.outcome, SemanticOutcome::Ok);
        assert!(r_save.save_merged);

        let r_load = handle_semantic_act(&mut app, node_id::BTN_LOAD_HOME, SemanticAction::Invoke);
        assert_eq!(r_load.outcome, SemanticOutcome::Ok);
        assert!(r_load.load_home);
    }

    #[test]
    fn semantic_actions_handle_presets_swap_undo_and_errors() {
        let mut app = DiffMergeApp::new();

        // Preset switch
        let r_cfg = handle_semantic_act(&mut app, node_id::PRESET_CONFIG, SemanticAction::Invoke);
        assert_eq!(r_cfg.outcome, SemanticOutcome::Ok);
        assert_eq!(app.active_preset, Preset::ConfigDiff);
        assert_eq!(app.left_name, "freemodos.conf");

        // Swap sides
        let r_swap = handle_semantic_act(&mut app, node_id::BTN_SWAP, SemanticAction::Invoke);
        assert_eq!(r_swap.outcome, SemanticOutcome::Ok);
        assert_eq!(app.left_name, "freemodos.prod.conf");

        // Undo swap
        let r_undo = handle_semantic_act(&mut app, node_id::BTN_UNDO, SemanticAction::Invoke);
        assert_eq!(r_undo.outcome, SemanticOutcome::Ok);
        assert_eq!(app.left_name, "freemodos.conf");

        // Unsupported action on button & nonexistent node
        let r_unsup = handle_semantic_act(
            &mut app,
            node_id::BTN_SWAP,
            SemanticAction::SetValue("ignored"),
        );
        assert_eq!(r_unsup.outcome, SemanticOutcome::Unsupported);

        let r_missing = handle_semantic_act(&mut app, 9999, SemanticAction::Invoke);
        assert_eq!(r_missing.outcome, SemanticOutcome::NotFound);

        // Verify valid tree after all mutations
        let t_final = build_semantic_tree(&app);
        t_final.assert_valid(layout::WIDTH as i32, layout::HEIGHT as i32);
    }

    #[test]
    fn alt_f4_helper_detects_clean_exit_combo() {
        assert!(app_semantic::is_alt_f4(app_semantic::VK_F4, app_semantic::MOD_ALT_BIT));
        assert!(!app_semantic::is_alt_f4(app_semantic::VK_F4, 0));
        assert!(!app_semantic::is_alt_f4(0x1B, app_semantic::MOD_ALT_BIT));
    }
}
