//! Cross-target OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher
//! for DocView Reader (`app_semantic::SemanticTree`).
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    PendingIo, ReaderEngine, SidebarTab, SIDEBAR_VISIBLE_ROWS, ZOOM_LEVELS,
};

/// Stable, non-zero semantic node IDs for DocView Reader.
pub mod ids {
    // Top toolbar controls (10..29)
    pub const BTN_TOGGLE_OUTLINE: u32 = 10;
    pub const BTN_PREV_PAGE: u32 = 11;
    pub const INFO_PAGE: u32 = 12;
    pub const BTN_NEXT_PAGE: u32 = 13;
    pub const BTN_ZOOM_OUT: u32 = 14;
    pub const INFO_ZOOM: u32 = 15;
    pub const BTN_ZOOM_IN: u32 = 16;
    pub const BTN_BOOKMARK: u32 = 17;
    pub const CHK_PAPER_THEME: u32 = 18;
    pub const INPUT_SEARCH: u32 = 19;
    pub const INFO_SEARCH_COUNT: u32 = 20;
    pub const BTN_NEXT_HIT: u32 = 21;

    // Left sidebar tabs & items (30..59)
    pub const TAB_OUTLINE: u32 = 30;
    pub const TAB_FILES: u32 = 31;
    pub const TAB_BOOKMARKS: u32 = 32;
    pub const BTN_REFRESH_FILES: u32 = 33;
    pub const SIDEBAR_LIST: u32 = 34;
    pub const BTN_SB_UP: u32 = 35;
    pub const BTN_SB_DN: u32 = 36;
    pub const SIDEBAR_ITEM_BASE: u32 = 40; // 40..49 (SIDEBAR_VISIBLE_ROWS = 10)

    // Main document canvas & status bar (70..79)
    pub const DOC_PAGE_PREVIEW: u32 = 70;
    pub const INFO_STATUS: u32 = 71;
}

/// Build the complete, bounded window-local semantic tree matching exact painted rects.
pub fn build_semantic_tree(eng: &ReaderEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = eng.layout();

    // --- Top Toolbar ---
    tree.button(
        ids::BTN_TOGGLE_OUTLINE,
        lay.btn_outline,
        "Toggle Outline Sidebar",
        true,
        eng.sidebar_open,
    );
    tree.button(
        ids::BTN_PREV_PAGE,
        lay.btn_prev,
        "Previous Page",
        eng.current_page > 0,
        false,
    );
    let page_val = format!("{} / {}", eng.current_page + 1, eng.page_count());
    tree.label_val(ids::INFO_PAGE, lay.page_badge, "Page", &page_val);
    tree.button(
        ids::BTN_NEXT_PAGE,
        lay.btn_next,
        "Next Page",
        eng.current_page + 1 < eng.page_count(),
        false,
    );

    tree.button(
        ids::BTN_ZOOM_OUT,
        lay.btn_zoom_out,
        "Zoom Out",
        eng.zoom_idx > 0,
        false,
    );
    let zoom_val = format!("{}%", eng.zoom_pct());
    tree.label_val(ids::INFO_ZOOM, lay.zoom_badge, "Zoom", &zoom_val);
    tree.button(
        ids::BTN_ZOOM_IN,
        lay.btn_zoom_in,
        "Zoom In",
        eng.zoom_idx + 1 < ZOOM_LEVELS.len(),
        false,
    );

    let is_bm = eng.is_current_page_bookmarked();
    tree.button(
        ids::BTN_BOOKMARK,
        lay.btn_bookmark,
        if is_bm { "Remove Bookmark" } else { "Bookmark Page" },
        true,
        is_bm,
    );
    tree.checkbox(
        ids::CHK_PAPER_THEME,
        lay.btn_theme,
        "Paper Light Theme",
        eng.paper_theme,
        true,
    );

    tree.textbox(
        ids::INPUT_SEARCH,
        lay.search_input,
        "Search Document",
        &eng.search_query,
        eng.search_focused,
    );
    let search_val = eng.search_counter_text();
    tree.label_val(
        ids::INFO_SEARCH_COUNT,
        lay.search_badge,
        "Search Matches",
        &search_val,
    );
    tree.button(
        ids::BTN_NEXT_HIT,
        lay.btn_next_hit,
        "Next Search Match",
        !eng.search_hits.is_empty(),
        false,
    );

    // --- Left Sidebar (when open) ---
    if eng.sidebar_open {
        tree.tab(
            ids::TAB_OUTLINE,
            lay.tab_outline,
            "Outline",
            eng.sidebar_tab == SidebarTab::Outline,
            false,
        );
        tree.tab(
            ids::TAB_FILES,
            lay.tab_files,
            "Files",
            eng.sidebar_tab == SidebarTab::Files,
            false,
        );
        tree.tab(
            ids::TAB_BOOKMARKS,
            lay.tab_bookmarks,
            "Bookmarks",
            eng.sidebar_tab == SidebarTab::Bookmarks,
            false,
        );

        if eng.sidebar_tab == SidebarTab::Files {
            tree.button(
                ids::BTN_REFRESH_FILES,
                lay.btn_refresh_files,
                "Refresh /home Files",
                true,
                false,
            );
        }

        let total_items = eng.sidebar_item_count();
        let (list_label, list_val) = match eng.sidebar_tab {
            SidebarTab::Outline => ("Document Outline", format!("{} headings", total_items)),
            SidebarTab::Files => ("/home Documents", format!("{} files", total_items)),
            SidebarTab::Bookmarks => ("Page Bookmarks", format!("{} bookmarks", total_items)),
        };
        tree.list(ids::SIDEBAR_LIST, lay.sidebar_subhdr, list_label, &list_val);

        for vis in 0..SIDEBAR_VISIBLE_ROWS {
            let abs = eng.sidebar_scroll + vis;
            let row_rect = lay.sidebar_row(vis);
            let node_id = ids::SIDEBAR_ITEM_BASE + (vis as u32);
            match eng.sidebar_tab {
                SidebarTab::Outline => {
                    if let Some(item) = eng.doc.outline.get(abs) {
                        let val = format!("Page {}", item.page_index + 1);
                        let selected = item.page_index == eng.current_page;
                        tree.list_item(node_id, row_rect, &item.title, &val, selected);
                    }
                }
                SidebarTab::Files => {
                    if let Some(f) = eng.files.get(abs) {
                        let val = format!("{} | {} B", f.format.short_label(), f.size);
                        let selected = f.path == eng.doc.meta.source_path;
                        tree.list_item(node_id, row_rect, &f.name, &val, selected);
                    }
                }
                SidebarTab::Bookmarks => {
                    let bms = eng.current_doc_bookmarks();
                    if let Some(bm) = bms.get(abs) {
                        let val = format!("Page {}", bm.page_index + 1);
                        let selected = bm.page_index == eng.current_page;
                        tree.list_item(node_id, row_rect, &bm.label, &val, selected);
                    }
                }
            }
        }

        let max_off = total_items.saturating_sub(SIDEBAR_VISIBLE_ROWS);
        tree.button(
            ids::BTN_SB_UP,
            lay.btn_sb_up,
            "Scroll Sidebar Up",
            eng.sidebar_scroll > 0,
            false,
        );
        tree.button(
            ids::BTN_SB_DN,
            lay.btn_sb_dn,
            "Scroll Sidebar Down",
            eng.sidebar_scroll < max_off,
            false,
        );
    }

    // --- Active Page Canvas (`Role::Document`) ---
    let doc_label = format!(
        "Page {} of {}: {}",
        eng.current_page + 1,
        eng.page_count(),
        eng.doc.meta.title
    );
    let doc_preview = eng.active_page_preview_text();
    tree.document(
        ids::DOC_PAGE_PREVIEW,
        lay.viewport,
        &doc_label,
        &doc_preview,
        !eng.search_focused,
    );

    // --- Status Bar ---
    let theme_lbl = if eng.paper_theme { "Paper Light" } else { "Dark" };
    let status_val = format!(
        "{} | {} | {} | {}",
        eng.doc.meta.format.short_label(),
        page_val,
        theme_lbl,
        eng.status_msg
    );
    tree.label_val(ids::INFO_STATUS, lay.status_bar, "Status", &status_val);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `SetValue`, `Focus`).
pub fn handle_semantic_act(
    eng: &mut ReaderEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingIo>) {
    match node_id {
        ids::BTN_TOGGLE_OUTLINE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.search_focused = false;
                eng.toggle_sidebar();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_PREV_PAGE => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.prev_page();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_NEXT_PAGE => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.next_page();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.zoom_out();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.zoom_in();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_BOOKMARK => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.search_focused = false;
                eng.toggle_bookmark();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::CHK_PAPER_THEME => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.toggle_theme();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INPUT_SEARCH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.search_focused = true;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(val) => {
                eng.search_focused = true;
                eng.set_search_query(val);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_NEXT_HIT => match action {
            SemanticAction::Invoke => {
                eng.next_search_hit();
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::TAB_OUTLINE => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    eng.search_focused = false;
                    eng.set_sidebar_tab(SidebarTab::Outline);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::TAB_FILES => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    eng.search_focused = false;
                    eng.set_sidebar_tab(SidebarTab::Files);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::TAB_BOOKMARKS => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    eng.search_focused = false;
                    eng.set_sidebar_tab(SidebarTab::Bookmarks);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_REFRESH_FILES => {
            if !eng.sidebar_open || eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, Some(PendingIo::RefreshFiles))
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_SB_UP => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.scroll_sidebar(-3);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_SB_DN => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.scroll_sidebar(3);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        id if (ids::SIDEBAR_ITEM_BASE..ids::SIDEBAR_ITEM_BASE + SIDEBAR_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            let vis = (id - ids::SIDEBAR_ITEM_BASE) as usize;
            let abs = eng.sidebar_scroll + vis;
            if abs >= eng.sidebar_item_count() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.search_focused = false;
                    let op = eng.activate_sidebar_item(abs);
                    (SemanticOutcome::Ok, op)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::DOC_PAGE_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Select | SemanticAction::Invoke => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        _ => (SemanticOutcome::NotFound, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED};
    use crate::engine::{WIN_H, WIN_W};

    #[test]
    fn semantic_tree_valid_on_launch_and_sidebar_closed() {
        let mut eng = ReaderEngine::new();
        let tree_open = build_semantic_tree(&eng);
        tree_open.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree_open.len(), 30);

        // Verify key controls are present with exact expected roles.
        assert_eq!(tree_open.find(ids::CHK_PAPER_THEME).unwrap().role, Role::Checkbox);
        assert_ne!(tree_open.find(ids::CHK_PAPER_THEME).unwrap().states & ST_CHECKED, 0);
        assert_eq!(tree_open.find(ids::INPUT_SEARCH).unwrap().role, Role::Textbox);
        assert_eq!(tree_open.find(ids::DOC_PAGE_PREVIEW).unwrap().role, Role::Document);
        assert_eq!(tree_open.find(ids::TAB_OUTLINE).unwrap().role, Role::Tab);
        assert_ne!(tree_open.find(ids::TAB_OUTLINE).unwrap().states & ST_SELECTED, 0);
        assert_eq!(tree_open.find(ids::INFO_PAGE).unwrap().value, "1 / 3");

        // Zero secrets leaked anywhere in semantic tree.
        for n in tree_open.nodes() {
            assert_ne!(n.role, Role::Password);
            assert_eq!(n.states & ST_SECRET, 0);
        }

        // Toggle sidebar closed and re-validate bounds & IDs.
        eng.toggle_sidebar();
        let tree_closed = build_semantic_tree(&eng);
        tree_closed.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(tree_closed.find(ids::TAB_OUTLINE).is_none());
        assert!(tree_closed.find(ids::DOC_PAGE_PREVIEW).is_some());
    }

    #[test]
    fn semantic_act_drives_navigation_zoom_theme_and_search() {
        let mut eng = ReaderEngine::new();

        // Next page via Invoke
        let (out, op) = handle_semantic_act(&mut eng, ids::BTN_NEXT_PAGE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(op.is_none());
        assert_eq!(eng.current_page, 1);

        // Toggle Paper Light -> Dark via Toggle
        let (out, _) = handle_semantic_act(&mut eng, ids::CHK_PAPER_THEME, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.paper_theme);
        let t = build_semantic_tree(&eng);
        assert_eq!(t.find(ids::CHK_PAPER_THEME).unwrap().states & ST_CHECKED, 0);

        // SetValue on Search box
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_SEARCH,
            SemanticAction::SetValue("FlateDecode"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.search_query, "FlateDecode");
        assert!(!eng.search_hits.is_empty());

        let t2 = build_semantic_tree(&eng);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t2.find(ids::INPUT_SEARCH).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(t2.find(ids::INPUT_SEARCH).unwrap().value, "FlateDecode");

        // Focus document canvas unfocuses search
        let (out, _) = handle_semantic_act(&mut eng, ids::DOC_PAGE_PREVIEW, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.search_focused);
    }

    #[test]
    fn semantic_act_switches_tabs_selects_files_and_handles_missing_ids() {
        let mut eng = ReaderEngine::new();
        eng.refresh_home_files(&[(
            alloc::string::String::from("spec.pdf"),
            alloc::string::String::from("/home/spec.pdf"),
            2048,
        )]);

        let (out, _) = handle_semantic_act(&mut eng, ids::TAB_FILES, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.sidebar_tab, SidebarTab::Files);

        let tree = build_semantic_tree(&eng);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(tree.find(ids::BTN_REFRESH_FILES).is_some());

        // Select second file row (index 1 -> spec.pdf)
        let (out, op) = handle_semantic_act(
            &mut eng,
            ids::SIDEBAR_ITEM_BASE + 1,
            SemanticAction::Select,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(
            op,
            Some(PendingIo::LoadFile {
                name: alloc::string::String::from("spec.pdf"),
                path: alloc::string::String::from("/home/spec.pdf"),
            })
        );

        // Out-of-range row returns NotFound
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::SIDEBAR_ITEM_BASE + 9,
            SemanticAction::Invoke,
        );
        assert_eq!(out, SemanticOutcome::NotFound);

        // Unsupported action returns Unsupported
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::BTN_ZOOM_IN,
            SemanticAction::SetValue("200"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        // Unknown ID returns NotFound
        let (out, _) = handle_semantic_act(&mut eng, 9999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
    }

    #[test]
    fn semantic_act_bookmark_and_outline_toggle() {
        let mut eng = ReaderEngine::new();
        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_BOOKMARK, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.is_current_page_bookmarked());

        let (out, _) = handle_semantic_act(&mut eng, ids::TAB_BOOKMARKS, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        let t = build_semantic_tree(&eng);
        t.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t.find(ids::SIDEBAR_ITEM_BASE).is_some());

        let (out, _) =
            handle_semantic_act(&mut eng, ids::BTN_TOGGLE_OUTLINE, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.sidebar_open);

        // Closed sidebar tabs return NotFound
        let (out, _) = handle_semantic_act(&mut eng, ids::TAB_OUTLINE, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::NotFound);
    }

    #[test]
    fn semantic_tree_updates_fingerprint_and_document_preview_across_pages() {
        let mut eng = ReaderEngine::new();
        let t1 = build_semantic_tree(&eng);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        let fp1 = t1.fingerprint();
        let doc1 = t1.find(ids::DOC_PAGE_PREVIEW).unwrap();
        assert!(doc1.label.contains("Page 1 of 3"));
        assert!(doc1.value.contains("FreeModOS DocView Reader"));

        // Invoke Next Page & verify fingerprint and Role::Document preview change cleanly
        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_NEXT_PAGE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        let t2 = build_semantic_tree(&eng);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t2.fingerprint(), fp1);
        let doc2 = t2.find(ids::DOC_PAGE_PREVIEW).unwrap();
        assert!(doc2.label.contains("Page 2 of 3"));
        assert!(doc2.value.contains("Keyboard Shortcuts"));
    }
}
