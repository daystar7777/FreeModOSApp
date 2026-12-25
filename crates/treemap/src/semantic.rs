//! OS-Native Semantic UI builder and `OP_SEMANTIC_ACT` dispatcher for TreeMap Disk Analyzer.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use crate::engine::{
    layout, AppAction, AppState, ViewTab, VISIBLE_EXT_ROWS_FULL, VISIBLE_EXT_ROWS_SPLIT,
    VISIBLE_LARGEST_ROWS, VISIBLE_TREE_ROWS,
};
use crate::scanner::{format_bytes, format_pct, format_permille};
use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

pub mod sem_id {
    // Toolbar buttons
    pub const BTN_RESCAN: u32 = 10;
    pub const BTN_UP: u32 = 11;
    pub const BTN_RESET: u32 = 12;
    pub const BTN_DRILL: u32 = 13;

    // View tabs
    pub const TAB_TREEMAP: u32 = 20;
    pub const TAB_LARGEST: u32 = 21;
    pub const TAB_EXTENSIONS: u32 = 22;

    // Checkboxes
    pub const CHK_LABELS: u32 = 30;
    pub const CHK_CUSHION: u32 = 31;

    // Containers & panels
    pub const LIST_TREE: u32 = 40;
    pub const LIST_EXT: u32 = 41;
    pub const LIST_LARGEST: u32 = 42;
    pub const PANEL_TREEMAP: u32 = 50;

    // Breadcrumb & status bar
    pub const LABEL_ROOT: u32 = 60;
    pub const LABEL_STATUS: u32 = 61;

    // Dynamic visible row ID ranges
    pub const TREE_ROW_BASE: u32 = 100; // 100..107
    pub const EXT_ROW_BASE: u32 = 200; // 200..214
    pub const LARGEST_ROW_BASE: u32 = 300; // 300..315
}

/// Build the complete bounded `SemanticTree` representing the current window state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut t = SemanticTree::new();

    // Top toolbar buttons
    t.button(
        sem_id::BTN_RESCAN,
        layout::BTN_RESCAN,
        "Rescan /home",
        true,
        false,
    );
    t.button(
        sem_id::BTN_UP,
        layout::BTN_UP,
        "Up Folder",
        state.can_go_up(),
        false,
    );
    t.button(
        sem_id::BTN_RESET,
        layout::BTN_RESET,
        "Reset Root",
        state.can_go_up(),
        false,
    );
    t.button(
        sem_id::BTN_DRILL,
        layout::BTN_DRILL,
        "Drill Down",
        state.can_drill_down(),
        false,
    );

    // View tabs
    t.tab(
        sem_id::TAB_TREEMAP,
        layout::TAB_TREEMAP,
        ViewTab::TreemapTree.label(),
        state.view == ViewTab::TreemapTree,
        state.focused_node == Some(sem_id::TAB_TREEMAP),
    );
    t.tab(
        sem_id::TAB_LARGEST,
        layout::TAB_LARGEST,
        ViewTab::LargestFiles.label(),
        state.view == ViewTab::LargestFiles,
        state.focused_node == Some(sem_id::TAB_LARGEST),
    );
    t.tab(
        sem_id::TAB_EXTENSIONS,
        layout::TAB_EXTENSIONS,
        ViewTab::Extensions.label(),
        state.view == ViewTab::Extensions,
        state.focused_node == Some(sem_id::TAB_EXTENSIONS),
    );

    // Checkboxes
    t.checkbox(
        sem_id::CHK_LABELS,
        layout::CHK_LABELS,
        "Show Labels",
        state.show_labels,
        true,
    );
    t.checkbox(
        sem_id::CHK_CUSHION,
        layout::CHK_CUSHION,
        "Cushion Shading",
        state.show_cushion,
        true,
    );

    // Breadcrumb root summary
    t.label_val(
        sem_id::LABEL_ROOT,
        layout::BREADCRUMB_TEXT,
        "Active Root",
        &state.root_summary(),
    );

    let root_total = state
        .tree
        .get(state.root_id)
        .map(|r| r.total_size)
        .unwrap_or(0);

    match state.view {
        ViewTab::TreemapTree => {
            // Directory / File Tree list + visible items
            t.list(
                sem_id::LIST_TREE,
                layout::TREE_PANEL,
                "Directory Tree",
                &format!("{} visible items", state.tree_rows.len()),
            );
            for vis in 0..VISIBLE_TREE_ROWS {
                let idx = state.tree_scroll + vis;
                let Some(row) = state.tree_rows.get(idx) else {
                    break;
                };
                let Some(node) = state.tree.get(row.node_id) else {
                    continue;
                };
                let label = if node.is_dir {
                    format!("{}/", node.name)
                } else {
                    node.name.clone()
                };
                let val = format!(
                    "{} ({})",
                    format_bytes(node.total_size),
                    format_pct(node.total_size, root_total)
                );
                t.list_item(
                    sem_id::TREE_ROW_BASE + vis as u32,
                    layout::tree_row_rect(vis),
                    &label,
                    &val,
                    state.selected_id == row.node_id,
                );
            }

            // Extensions legend list + visible items
            t.list(
                sem_id::LIST_EXT,
                layout::EXT_PANEL,
                "File Extensions",
                &format!("{} types", state.ext_stats.len()),
            );
            for vis in 0..VISIBLE_EXT_ROWS_SPLIT {
                let idx = state.ext_scroll + vis;
                let Some(stat) = state.ext_stats.get(idx) else {
                    break;
                };
                let val = format!(
                    "{} files, {} ({})",
                    stat.file_count,
                    format_bytes(stat.total_size),
                    format_permille(stat.permille, stat.total_size > 0)
                );
                let selected = state.ext_filter.as_deref() == Some(stat.ext.as_str());
                t.list_item(
                    sem_id::EXT_ROW_BASE + vis as u32,
                    layout::ext_split_row_rect(vis),
                    &stat.ext,
                    &val,
                    selected,
                );
            }

            // Cushion treemap summary panel
            let root_path = state
                .tree
                .get(state.root_id)
                .map(|r| r.path.as_str())
                .unwrap_or("/home");
            let tm_summary = format!(
                "{} | {} tiles | {} | Cushion:{} Labels:{}",
                root_path,
                state.treemap.tiles.len(),
                format_bytes(root_total),
                if state.show_cushion { "On" } else { "Off" },
                if state.show_labels { "On" } else { "Off" }
            );
            t.panel(
                sem_id::PANEL_TREEMAP,
                layout::TREEMAP_PANEL,
                "Cushion Treemap",
                &tm_summary,
            );
        }
        ViewTab::LargestFiles => {
            t.list(
                sem_id::LIST_LARGEST,
                layout::LARGEST_PANEL,
                "Largest Files",
                &format!("Top {} files", state.largest_files.len()),
            );
            for vis in 0..VISIBLE_LARGEST_ROWS {
                let idx = state.largest_scroll + vis;
                let Some(&nid) = state.largest_files.get(idx) else {
                    break;
                };
                let Some(node) = state.tree.get(nid) else {
                    continue;
                };
                let label = format!("#{} {}", idx + 1, node.name);
                let val = format!(
                    "{} ({}) {}",
                    format_bytes(node.own_size),
                    format_pct(node.own_size, root_total),
                    node.path
                );
                t.list_item(
                    sem_id::LARGEST_ROW_BASE + vis as u32,
                    layout::largest_row_rect(vis),
                    &label,
                    &val,
                    state.selected_id == nid,
                );
            }
        }
        ViewTab::Extensions => {
            t.list(
                sem_id::LIST_EXT,
                layout::EXT_FULL_PANEL,
                "Extensions Breakdown",
                &format!("{} file types", state.ext_stats.len()),
            );
            for vis in 0..VISIBLE_EXT_ROWS_FULL {
                let idx = state.ext_scroll + vis;
                let Some(stat) = state.ext_stats.get(idx) else {
                    break;
                };
                let val = format!(
                    "{} | {} files | {} ({})",
                    stat.description,
                    stat.file_count,
                    format_bytes(stat.total_size),
                    format_permille(stat.permille, stat.total_size > 0)
                );
                let selected = state.ext_filter.as_deref() == Some(stat.ext.as_str());
                t.list_item(
                    sem_id::EXT_ROW_BASE + vis as u32,
                    layout::ext_full_row_rect(vis),
                    &stat.ext,
                    &val,
                    selected,
                );
            }
        }
    }

    // Status bar
    t.label_val(
        sem_id::LABEL_STATUS,
        layout::STATUS_BAR,
        "Status Bar",
        &state.status_primary(),
    );

    t
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `Focus`) directly
/// against `AppState`, returning both the semantic protocol outcome and any host/OS action.
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, AppAction) {
    match node_id {
        sem_id::BTN_RESCAN => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Rescan)
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_UP => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                if state.up_folder() {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_RESET => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                if state.reset_root() {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_DRILL => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                if state.drill_down(state.selected_id) {
                    state.set_view(ViewTab::TreemapTree);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::TAB_TREEMAP | sem_id::TAB_LARGEST | sem_id::TAB_EXTENSIONS => {
            let tab = match node_id {
                sem_id::TAB_TREEMAP => ViewTab::TreemapTree,
                sem_id::TAB_LARGEST => ViewTab::LargestFiles,
                _ => ViewTab::Extensions,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.focused_node = Some(node_id);
                    state.set_view(tab);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(node_id);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        sem_id::CHK_LABELS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.focused_node = Some(node_id);
                state.toggle_labels();
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::CHK_CUSHION => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.focused_node = Some(node_id);
                state.toggle_cushion();
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::PANEL_TREEMAP if state.view == ViewTab::TreemapTree => match action {
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        id if state.view == ViewTab::TreemapTree
            && id >= sem_id::TREE_ROW_BASE
            && id < sem_id::TREE_ROW_BASE + VISIBLE_TREE_ROWS as u32 =>
        {
            let vis = (id - sem_id::TREE_ROW_BASE) as usize;
            let idx = state.tree_scroll + vis;
            let Some(row) = state.tree_rows.get(idx).copied() else {
                return (SemanticOutcome::NotFound, AppAction::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    state.focused_node = Some(id);
                    state.select_node(row.node_id, false);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Toggle => {
                    state.focused_node = Some(id);
                    state.select_node(row.node_id, false);
                    if row.has_children && row.node_id != state.root_id {
                        let _ = state.toggle_expand(row.node_id);
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                }
                SemanticAction::Invoke => {
                    state.focused_node = Some(id);
                    if row.is_dir && row.node_id != state.root_id {
                        let _ = state.drill_down(row.node_id);
                    } else {
                        state.select_node(row.node_id, false);
                    }
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::SetValue(_) => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        id if matches!(state.view, ViewTab::TreemapTree | ViewTab::Extensions)
            && id >= sem_id::EXT_ROW_BASE
            && id < sem_id::EXT_ROW_BASE + VISIBLE_EXT_ROWS_FULL as u32 =>
        {
            let max_vis = if state.view == ViewTab::Extensions {
                VISIBLE_EXT_ROWS_FULL
            } else {
                VISIBLE_EXT_ROWS_SPLIT
            };
            let vis = (id - sem_id::EXT_ROW_BASE) as usize;
            if vis >= max_vis {
                return (SemanticOutcome::NotFound, AppAction::None);
            }
            let idx = state.ext_scroll + vis;
            let Some(stat) = state.ext_stats.get(idx) else {
                return (SemanticOutcome::NotFound, AppAction::None);
            };
            let ext = stat.ext.clone();
            match action {
                SemanticAction::Select | SemanticAction::Toggle => {
                    state.focused_node = Some(id);
                    state.toggle_ext_filter(&ext);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Invoke => {
                    state.focused_node = Some(id);
                    if state.view == ViewTab::Extensions {
                        state.ext_filter = Some(ext);
                        state.set_view(ViewTab::TreemapTree);
                    } else {
                        state.toggle_ext_filter(&ext);
                    }
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(id);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::SetValue(_) => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        id if state.view == ViewTab::LargestFiles
            && id >= sem_id::LARGEST_ROW_BASE
            && id < sem_id::LARGEST_ROW_BASE + VISIBLE_LARGEST_ROWS as u32 =>
        {
            let vis = (id - sem_id::LARGEST_ROW_BASE) as usize;
            let idx = state.largest_scroll + vis;
            let Some(&nid) = state.largest_files.get(idx) else {
                return (SemanticOutcome::NotFound, AppAction::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    state.focused_node = Some(id);
                    state.select_node(nid, false);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Invoke => {
                    state.focused_node = Some(id);
                    if let Some(parent) = state.tree.get(nid).and_then(|n| n.parent) {
                        if parent != state.root_id {
                            let _ = state.drill_down(parent);
                        }
                    }
                    state.set_view(ViewTab::TreemapTree);
                    state.select_node(nid, true);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        sem_id::LIST_TREE
        | sem_id::LIST_EXT
        | sem_id::LIST_LARGEST
        | sem_id::LABEL_ROOT
        | sem_id::LABEL_STATUS => (SemanticOutcome::Unsupported, AppAction::None),
        _ => (SemanticOutcome::NotFound, AppAction::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{WIN_H, WIN_W};
    use crate::scanner::build_sample_tree;
    use app_semantic::{Role, ST_CHECKED, ST_ENABLED, ST_SECRET, ST_SELECTED};

    #[test]
    fn semantic_tree_is_valid_across_all_views_and_zero_secrets() {
        let mut st = AppState::new(build_sample_tree());
        for tab in ViewTab::ALL {
            st.set_view(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            if tab == ViewTab::TreemapTree {
                assert_eq!(tree.len(), 28);
            }
            assert!(tree.len() >= 15, "expected rich semantic nodes in {:?}", tab);
            // Zero secret nodes or leaked values
            for n in tree.nodes() {
                assert_ne!(n.role, Role::Password);
                assert_eq!(n.states & ST_SECRET, 0);
            }
        }
    }

    #[test]
    fn semantic_act_switches_tabs_and_toggles_checkboxes() {
        let mut st = AppState::new(build_sample_tree());

        // Toggle Show Labels via Toggle
        let (out, act) = handle_semantic_act(&mut st, sem_id::CHK_LABELS, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert!(!st.show_labels);

        // Toggle Cushion Shading via Invoke
        let (out, act) = handle_semantic_act(&mut st, sem_id::CHK_CUSHION, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert!(!st.show_cushion);

        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(sem_id::CHK_LABELS).unwrap().states & ST_CHECKED, 0);
        assert_eq!(tree.find(sem_id::CHK_CUSHION).unwrap().states & ST_CHECKED, 0);

        // Switch to Largest Files via Select
        let (out, _) = handle_semantic_act(&mut st, sem_id::TAB_LARGEST, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.view, ViewTab::LargestFiles);

        // Switch to Extensions via Invoke
        let (out, _) = handle_semantic_act(&mut st, sem_id::TAB_EXTENSIONS, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.view, ViewTab::Extensions);
        let ext_tree = build_semantic_tree(&st);
        ext_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(ext_tree.find(sem_id::TAB_EXTENSIONS).unwrap().states & ST_SELECTED, 0);
    }

    #[test]
    fn semantic_act_tree_drill_down_up_and_reset() {
        let mut st = AppState::new(build_sample_tree());
        // Up Folder is disabled at root
        let tree0 = build_semantic_tree(&st);
        assert_eq!(tree0.find(sem_id::BTN_UP).unwrap().states & ST_ENABLED, 0);

        // Find first directory row below root (index 1) and Invoke to drill down
        assert!(st.tree_rows.len() > 1);
        let dir_row_id = sem_id::TREE_ROW_BASE + 1;
        let target_dir = st.tree_rows[1].node_id;
        assert!(st.tree.get(target_dir).unwrap().is_dir);

        let (out, act) = handle_semantic_act(&mut st, dir_row_id, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert_eq!(st.root_id, target_dir);

        let tree1 = build_semantic_tree(&st);
        tree1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree1.find(sem_id::BTN_UP).unwrap().states & ST_ENABLED, 0);

        // Go back up via BTN_UP
        let (out, _) = handle_semantic_act(&mut st, sem_id::BTN_UP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.root_id, 0);
    }

    #[test]
    fn semantic_act_handles_rescan_ext_filter_and_unknown_nodes() {
        let mut st = AppState::new(build_sample_tree());

        // Rescan triggers AppAction::Rescan
        let (out, act) = handle_semantic_act(&mut st, sem_id::BTN_RESCAN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Rescan);

        // Selecting an extension row sets ext_filter
        let expected_ext = st.ext_stats[0].ext.clone();
        let (out, _) = handle_semantic_act(&mut st, sem_id::EXT_ROW_BASE, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.ext_filter.as_deref(), Some(expected_ext.as_str()));

        // Focusing treemap panel succeeds
        let (out, _) = handle_semantic_act(&mut st, sem_id::PANEL_TREEMAP, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.focused_node, Some(sem_id::PANEL_TREEMAP));

        // Unknown node ID returns NotFound, unsupported action returns Unsupported
        let (out, _) = handle_semantic_act(&mut st, 9999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
        let (out, _) = handle_semantic_act(
            &mut st,
            sem_id::BTN_RESCAN,
            SemanticAction::SetValue("invalid"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        // Alt+F4 helper works consistently
        assert!(app_semantic::is_alt_f4(app_semantic::VK_F4, app_semantic::MOD_ALT_BIT));
        assert!(!app_semantic::is_alt_f4(app_semantic::VK_F4, 0));
    }

    #[test]
    fn semantic_act_largest_files_invoke_drills_into_parent() {
        let mut st = AppState::new(build_sample_tree());
        st.set_view(ViewTab::LargestFiles);
        let top_file = st.largest_files[0];
        let expected_parent = st.tree.get(top_file).unwrap().parent.unwrap();

        let (out, act) =
            handle_semantic_act(&mut st, sem_id::LARGEST_ROW_BASE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert_eq!(st.view, ViewTab::TreemapTree);
        assert_eq!(st.root_id, expected_parent);
        assert_eq!(st.selected_id, top_file);

        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
    }
}
