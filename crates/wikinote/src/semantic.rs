//! OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` handler for WikiNote.
//! Pure `no_std + alloc`, compiles on both host (`cargo test`) and `x86_64-unknown-none`.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::{
    engine::{extract_outline, FocusArea, VaultEngine},
    layout::{
        self, QuickInsert, ViewMode, INSPECTOR_VISIBLE_BACKLINKS, INSPECTOR_VISIBLE_OUTGOING,
        INSPECTOR_VISIBLE_OUTLINE, SIDEBAR_VISIBLE_NOTES, SIDEBAR_VISIBLE_TAGS,
    },
};

// ============================================================================
// Stable Semantic Node IDs (10..139)
// ============================================================================

// View Mode Tabs (10..19)
pub const NODE_TAB_SPLIT: u32 = 10;
pub const NODE_TAB_EDIT: u32 = 11;
pub const NODE_TAB_PREVIEW: u32 = 12;
pub const NODE_TAB_GRAPH: u32 = 13;

// Toolbar & Action Controls (30..59)
pub const NODE_BTN_NAV_BACK: u32 = 30;
pub const NODE_BTN_NAV_FORWARD: u32 = 31;
pub const NODE_BTN_NEW_NOTE: u32 = 32;
pub const NODE_BTN_SAVE_NOTE: u32 = 33;
pub const NODE_CHK_PIN_NOTE: u32 = 34;
pub const NODE_BTN_DELETE_NOTE: u32 = 35;
pub const NODE_BTN_INS_H2: u32 = 36;
pub const NODE_BTN_INS_BOLD: u32 = 37;
pub const NODE_BTN_INS_WIKILINK: u32 = 38;
pub const NODE_BTN_INS_TASK: u32 = 39;
pub const NODE_BTN_INS_TAG: u32 = 40;
pub const NODE_BTN_SEARCH_CLEAR: u32 = 41;
pub const NODE_BTN_TAG_CLEAR: u32 = 42;
pub const NODE_BTN_UNDO: u32 = 43;
pub const NODE_BTN_REDO: u32 = 44;
pub const NODE_BTN_GRAPH_OPEN: u32 = 45;

// Inputs, Document Editor & Live Preview (60..79)
pub const NODE_INPUT_SEARCH: u32 = 60;
pub const NODE_INPUT_TITLE: u32 = 61;
pub const NODE_DOC_EDITOR: u32 = 62;
pub const NODE_PANEL_PREVIEW: u32 = 63;

// Visible Lists & Graph Nodes (80..119)
pub const NODE_NOTE_ROW_BASE: u32 = 80; // 80..87 (up to 8 visible notes)
pub const NODE_TAG_PILL_BASE: u32 = 88; // 88..95 (up to 8 visible tags)
pub const NODE_BACKLINK_ROW_BASE: u32 = 96; // 96..100 (up to 5 backlinks)
pub const NODE_OUTGOING_ROW_BASE: u32 = 101; // 101..105 (up to 5 outgoing links)
pub const NODE_OUTLINE_ROW_BASE: u32 = 106; // 106..109 (up to 4 outline items)
pub const NODE_GRAPH_NODE_BASE: u32 = 110; // 110..119 (up to 10 graph nodes)
pub const MAX_SEMANTIC_GRAPH_NODES: usize = 10;

// Readable Status, Metrics & Output Readouts (120..139)
pub const NODE_OUT_STATUS: u32 = 120;
pub const NODE_OUT_VAULT_SUMMARY: u32 = 121;
pub const NODE_OUT_ACTIVE_META: u32 = 122;
pub const NODE_OUT_NOTE_STATS: u32 = 123;
pub const NODE_OUT_FILTER_STATE: u32 = 124;
pub const NODE_OUT_GRAPH_NOTES: u32 = 125;
pub const NODE_OUT_GRAPH_LINKS: u32 = 126;
pub const NODE_OUT_GRAPH_TAGS: u32 = 127;
pub const NODE_OUT_GRAPH_STUBS: u32 = 128;
pub const NODE_OUT_GRAPH_SUMMARY: u32 = 129;

/// Side effect requested by a handled semantic action for bare-metal persistence/UI sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    SyncScroll,
    SaveConfig,
    SaveActiveAndConfig,
    SaveActiveNow,
    RenameAndSave { old_slug: String, new_slug: String },
    DeleteFile { slug: String },
}

fn tab_node_id(mode: ViewMode) -> u32 {
    match mode {
        ViewMode::Split => NODE_TAB_SPLIT,
        ViewMode::Edit => NODE_TAB_EDIT,
        ViewMode::Preview => NODE_TAB_PREVIEW,
        ViewMode::Graph => NODE_TAB_GRAPH,
    }
}

fn tab_label(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Split => "Split View",
        ViewMode::Edit => "Edit View",
        ViewMode::Preview => "Preview View",
        ViewMode::Graph => "Graph View",
    }
}

fn quick_insert_node_id(kind: QuickInsert) -> u32 {
    match kind {
        QuickInsert::Heading2 => NODE_BTN_INS_H2,
        QuickInsert::Bold => NODE_BTN_INS_BOLD,
        QuickInsert::WikiLink => NODE_BTN_INS_WIKILINK,
        QuickInsert::Task => NODE_BTN_INS_TASK,
        QuickInsert::Tag => NODE_BTN_INS_TAG,
    }
}

fn quick_insert_label(kind: QuickInsert) -> &'static str {
    match kind {
        QuickInsert::Heading2 => "Insert Heading H2",
        QuickInsert::Bold => "Insert Bold",
        QuickInsert::WikiLink => "Insert Wikilink",
        QuickInsert::Task => "Insert Task Checkbox",
        QuickInsert::Tag => "Insert Tag",
    }
}

fn compact_excerpt(body: &str) -> String {
    let mut out = String::new();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(" | ");
        }
        out.push_str(t);
        if out.len() >= 96 {
            break;
        }
    }
    out
}

/// Build the complete deterministic semantic UI tree from `VaultEngine` state.
pub fn build_semantic_tree(eng: &VaultEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = eng.active_note();
    let gs = eng.graph_stats();
    let filtered = eng.filtered_note_indices();
    let tags = eng.all_tags();
    let bl = eng.backlinks_for(eng.active_idx);
    let out = eng.outgoing_links_for(eng.active_idx);
    let outline = extract_outline(&active.body);

    // 1. Top Toolbar: Navigation, Note Actions, View Tabs, Quick Insert
    tree.button(
        NODE_BTN_NAV_BACK,
        layout::nav_back_rect(),
        "Navigate Back",
        eng.can_go_back(),
        false,
    );
    tree.button(
        NODE_BTN_NAV_FORWARD,
        layout::nav_forward_rect(),
        "Navigate Forward",
        eng.can_go_forward(),
        false,
    );
    tree.button(
        NODE_BTN_NEW_NOTE,
        layout::new_note_rect(),
        "New Note",
        true,
        false,
    );
    tree.button(
        NODE_BTN_SAVE_NOTE,
        layout::save_note_rect(),
        "Save Note",
        true,
        active.dirty,
    );
    tree.checkbox(
        NODE_CHK_PIN_NOTE,
        layout::pin_note_rect(),
        "Pin Note",
        active.pinned,
        true,
    );
    tree.button(
        NODE_BTN_DELETE_NOTE,
        layout::delete_note_rect(),
        if eng.delete_armed {
            "Confirm Delete Note"
        } else {
            "Delete Note"
        },
        eng.notes.len() > 1,
        eng.delete_armed,
    );

    for mode in ViewMode::ALL {
        tree.tab(
            tab_node_id(mode),
            layout::view_tab_rect(mode),
            tab_label(mode),
            eng.view_mode == mode,
            false,
        );
    }

    for ins in QuickInsert::ALL {
        tree.button(
            quick_insert_node_id(ins),
            layout::quick_insert_rect(ins),
            quick_insert_label(ins),
            true,
            false,
        );
    }

    // 2. Left Sidebar: Search, Notes List, Tags, Vault Summary
    tree.textbox(
        NODE_INPUT_SEARCH,
        layout::search_input_rect(),
        "Search Notes",
        &eng.search_query,
        eng.focus == FocusArea::Search,
    );
    if !eng.search_query.is_empty() {
        tree.button(
            NODE_BTN_SEARCH_CLEAR,
            layout::search_clear_rect(),
            "Clear Search",
            true,
            false,
        );
    }

    let filter_desc = match (&eng.active_tag, eng.search_query.trim().is_empty()) {
        (Some(tag), false) => format!(
            "{} of {} notes (tag #{}, query '{}')",
            filtered.len(),
            eng.notes.len(),
            tag,
            eng.search_query.trim()
        ),
        (Some(tag), true) => format!(
            "{} of {} notes (tag #{})",
            filtered.len(),
            eng.notes.len(),
            tag
        ),
        (None, false) => format!(
            "{} of {} notes (query '{}')",
            filtered.len(),
            eng.notes.len(),
            eng.search_query.trim()
        ),
        (None, true) => format!("{} of {} notes", filtered.len(), eng.notes.len()),
    };
    tree.label_val(
        NODE_OUT_FILTER_STATE,
        layout::notes_header_rect(),
        "Notes Filter",
        &filter_desc,
    );

    let max_scroll = filtered.len().saturating_sub(SIDEBAR_VISIBLE_NOTES);
    let start = eng.note_list_scroll.min(max_scroll);
    for (row, &note_idx) in filtered
        .iter()
        .skip(start)
        .take(SIDEBAR_VISIBLE_NOTES)
        .enumerate()
    {
        let n = &eng.notes[note_idx];
        let deg = eng.link_degree(note_idx);
        let dup_title = filtered
            .iter()
            .skip(start)
            .take(SIDEBAR_VISIBLE_NOTES)
            .filter(|&&i| eng.notes[i].title == n.title)
            .count()
            > 1;
        let lbl = if dup_title {
            format!("Note: {} ({})", n.title, n.slug)
        } else {
            format!("Note: {}", n.title)
        };
        let mut val = format!("{} links, {}", deg, n.filename());
        if n.pinned {
            val.push_str(", pinned");
        }
        if n.dirty {
            val.push_str(", unsaved");
        }
        tree.list_item(
            NODE_NOTE_ROW_BASE + row as u32,
            layout::note_row_rect(row),
            &lbl,
            &val,
            note_idx == eng.active_idx,
        );
    }

    if eng.active_tag.is_some() {
        tree.button(
            NODE_BTN_TAG_CLEAR,
            layout::tag_clear_rect(),
            "Clear Tag Filter",
            true,
            true,
        );
    }

    for (idx, tc) in tags.iter().take(SIDEBAR_VISIBLE_TAGS).enumerate() {
        let is_selected = eng.active_tag.as_deref() == Some(tc.tag.as_str());
        let lbl = format!("Tag #{} ({})", tc.tag, tc.count);
        tree.button(
            NODE_TAG_PILL_BASE + idx as u32,
            layout::tag_pill_rect(idx),
            &lbl,
            true,
            is_selected,
        );
    }

    let vault_summary = format!(
        "{} notes, {} links, {} tags, {} stubs, {} orphans",
        gs.total_notes, gs.total_links, gs.unique_tags, gs.unresolved_count, gs.orphan_count
    );
    tree.label_val(
        NODE_OUT_VAULT_SUMMARY,
        layout::sidebar_stats_rect(),
        "Vault Summary",
        &vault_summary,
    );

    // 3. Center Workspace (Split / Edit / Preview vs Graph)
    if eng.view_mode == ViewMode::Graph {
        tree.label_val(
            NODE_OUT_GRAPH_NOTES,
            layout::graph_stat_card_rect(0),
            "Graph Notes",
            &format!("{}", gs.total_notes),
        );
        tree.label_val(
            NODE_OUT_GRAPH_LINKS,
            layout::graph_stat_card_rect(1),
            "Graph Links",
            &format!("{}", gs.total_links),
        );
        tree.label_val(
            NODE_OUT_GRAPH_TAGS,
            layout::graph_stat_card_rect(2),
            "Graph Tags",
            &format!("{}", gs.unique_tags),
        );
        tree.label_val(
            NODE_OUT_GRAPH_STUBS,
            layout::graph_stat_card_rect(3),
            "Graph Stubs and Orphans",
            &format!("{} stubs, {} orphans", gs.unresolved_count, gs.orphan_count),
        );

        let canvas = layout::graph_canvas_rect();
        let graph = eng.compute_graph_layout(canvas);
        for (idx, node) in graph.nodes.iter().take(MAX_SEMANTIC_GRAPH_NODES).enumerate() {
            let r = Rect::from_xywh(
                node.cx - node.radius,
                node.cy - node.radius,
                node.radius * 2,
                node.radius * 2,
            )
            .intersect(canvas);
            if r.width() > 0 && r.height() > 0 {
                let lbl = if node.note_idx.is_some() {
                    format!("Graph Node: {}", node.label)
                } else {
                    format!("Graph Stub: {}", node.label)
                };
                let state_note = if node.is_active {
                    "selected"
                } else if node.note_idx.is_none() {
                    "unresolved stub"
                } else if node.is_neighbor {
                    "neighbor"
                } else {
                    "note"
                };
                let val = format!("{} links ({})", node.degree, state_note);
                tree.list_item(
                    NODE_GRAPH_NODE_BASE + idx as u32,
                    r,
                    &lbl,
                    &val,
                    node.is_active,
                );
            }
        }

        let graph_summary = format!(
            "Selected: {} ({} out, {} in); Hub: {} ({}L)",
            active.title,
            out.len(),
            bl.len(),
            gs.top_hub_title,
            gs.top_hub_degree
        );
        tree.panel(
            NODE_OUT_GRAPH_SUMMARY,
            layout::graph_footer_info_rect(),
            "Graph Summary",
            &graph_summary,
        );
        tree.button(
            NODE_BTN_GRAPH_OPEN,
            layout::graph_open_selected_rect(),
            "Open Selected Note",
            true,
            false,
        );
    } else {
        let title_val = if eng.focus == FocusArea::Title {
            &eng.title_draft
        } else {
            &active.title
        };
        tree.textbox(
            NODE_INPUT_TITLE,
            layout::title_input_rect(),
            "Note Title",
            title_val,
            eng.focus == FocusArea::Title,
        );

        let (ln, col) = eng.cursor_line_col();
        let meta_val = format!(
            "{}{}, Ln {} Col {}, {}",
            active.filename(),
            if active.dirty { " (unsaved)" } else { "" },
            ln,
            col,
            eng.view_mode.label()
        );
        tree.label_val(
            NODE_OUT_ACTIVE_META,
            layout::active_file_rect(),
            "Active File",
            &meta_val,
        );

        tree.button(
            NODE_BTN_UNDO,
            layout::undo_rect(),
            "Undo",
            eng.can_undo(),
            false,
        );
        tree.button(
            NODE_BTN_REDO,
            layout::redo_rect(),
            "Redo",
            eng.can_redo(),
            false,
        );

        let excerpt = compact_excerpt(&active.body);
        let ed_rect = layout::editor_pane_rect(eng.view_mode);
        if !ed_rect.is_empty() {
            tree.document(
                NODE_DOC_EDITOR,
                ed_rect,
                "Markdown Editor",
                &excerpt,
                eng.focus == FocusArea::Editor,
            );
        }
        let pv_rect = layout::preview_pane_rect(eng.view_mode);
        if !pv_rect.is_empty() {
            tree.panel(NODE_PANEL_PREVIEW, pv_rect, "Live Preview", &excerpt);
        }
    }

    // 4. Right Inspector: Backlinks, Outgoing Links, Outline, Note Stats
    for (row, b) in bl.iter().take(INSPECTOR_VISIBLE_BACKLINKS).enumerate() {
        let lbl = format!("Backlink: {}", b.source_title);
        tree.list_item(
            NODE_BACKLINK_ROW_BASE + row as u32,
            layout::backlink_row_rect(row),
            &lbl,
            &b.snippet,
            false,
        );
    }

    for (row, link) in out.iter().take(INSPECTOR_VISIBLE_OUTGOING).enumerate() {
        let (lbl, val) = if link.resolved_idx.is_some() {
            (format!("Link: {}", link.target), "resolved")
        } else {
            (format!("Create Stub: {}", link.target), "unresolved stub")
        };
        tree.list_item(
            NODE_OUTGOING_ROW_BASE + row as u32,
            layout::outgoing_row_rect(row),
            &lbl,
            val,
            false,
        );
    }

    for (row, item) in outline.iter().take(INSPECTOR_VISIBLE_OUTLINE).enumerate() {
        let lbl = format!("Outline H{}: {}", item.level, item.text);
        let val = format!("Line {}", item.line_idx + 1);
        tree.list_item(
            NODE_OUTLINE_ROW_BASE + row as u32,
            layout::outline_row_rect(row),
            &lbl,
            &val,
            false,
        );
    }

    let (done, total) = active.task_counts();
    let note_stats = format!(
        "{}w, {} lines, tasks {}/{}, {} backlinks, {} outgoing",
        active.word_count(),
        active.line_count(),
        done,
        total,
        bl.len(),
        out.len()
    );
    tree.label_val(
        NODE_OUT_NOTE_STATS,
        layout::inspector_stats_rect(),
        "Note Stats",
        &note_stats,
    );

    // 5. Status Bar Readout
    tree.label_val(
        NODE_OUT_STATUS,
        layout::status_rect(),
        "Status",
        &eng.status_msg,
    );

    tree
}

/// Pure host-testable semantic action handler (convenience wrapper ignoring VFS effect).
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    eng: &mut VaultEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    dispatch_with_effect(eng, node_id, action).0
}

/// Dispatch a semantic action against `VaultEngine` and return `(SemanticOutcome, SemanticEffect)`.
pub fn dispatch_with_effect(
    eng: &mut VaultEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Disarm delete confirmation if interacting with anything else
    if node_id != NODE_BTN_DELETE_NOTE {
        eng.delete_armed = false;
    }

    // View mode tabs
    if let Some(mode) = match node_id {
        NODE_TAB_SPLIT => Some(ViewMode::Split),
        NODE_TAB_EDIT => Some(ViewMode::Edit),
        NODE_TAB_PREVIEW => Some(ViewMode::Preview),
        NODE_TAB_GRAPH => Some(ViewMode::Graph),
        _ => None,
    } {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.set_view_mode(mode);
                (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Quick-insert buttons
    if let Some(kind) = match node_id {
        NODE_BTN_INS_H2 => Some(QuickInsert::Heading2),
        NODE_BTN_INS_BOLD => Some(QuickInsert::Bold),
        NODE_BTN_INS_WIKILINK => Some(QuickInsert::WikiLink),
        NODE_BTN_INS_TASK => Some(QuickInsert::Task),
        NODE_BTN_INS_TAG => Some(QuickInsert::Tag),
        _ => None,
    } {
        return match action {
            SemanticAction::Invoke => {
                if eng.apply_quick_insert(kind) {
                    (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NODE_BTN_NAV_BACK => match action {
            SemanticAction::Invoke => {
                if eng.nav_back() {
                    (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_NAV_FORWARD => match action {
            SemanticAction::Invoke => {
                if eng.nav_forward() {
                    (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_NEW_NOTE => match action {
            SemanticAction::Invoke => {
                eng.create_new_note();
                (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SAVE_NOTE => match action {
            SemanticAction::Invoke => {
                let renamed = if eng.focus == FocusArea::Title {
                    eng.commit_title_rename()
                } else {
                    None
                };
                let fname = eng.active_note().filename();
                eng.active_note_mut().dirty = false;
                eng.set_status(format!("Saved /home/.appdata/wikinote/{fname}"), true);
                let eff = match renamed {
                    Some((old_slug, new_slug)) => SemanticEffect::RenameAndSave { old_slug, new_slug },
                    None => SemanticEffect::SaveActiveNow,
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_CHK_PIN_NOTE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.toggle_pin_active();
                (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_DELETE_NOTE => match action {
            SemanticAction::Invoke => {
                if eng.notes.len() <= 1 {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                match eng.request_delete_active() {
                    Some(slug) => (SemanticOutcome::Ok, SemanticEffect::DeleteFile { slug }),
                    None => (SemanticOutcome::Ok, SemanticEffect::None),
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SEARCH_CLEAR => {
            if eng.search_query.is_empty() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.search_query.clear();
                    eng.note_list_scroll = 0;
                    eng.set_status("Cleared search filter", true);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_TAG_CLEAR => {
            if eng.active_tag.is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.active_tag = None;
                    eng.note_list_scroll = 0;
                    eng.set_status("Showing all tags", true);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_UNDO => {
            if eng.view_mode == ViewMode::Graph {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    if eng.undo() {
                        (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_REDO => {
            if eng.view_mode == ViewMode::Graph {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    if eng.redo() {
                        (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_GRAPH_OPEN => {
            if eng.view_mode != ViewMode::Graph {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.set_view_mode(ViewMode::Split);
                    (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_INPUT_SEARCH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.focus = FocusArea::Search;
                eng.set_status("Search notes and tags...", true);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(val) => {
                let clean: String = val
                    .chars()
                    .filter(|&c| c != '\n' && c != '\r')
                    .take(36)
                    .collect();
                eng.search_query = clean;
                eng.note_list_scroll = 0;
                eng.focus = FocusArea::Search;
                let matches = eng.filtered_note_indices().len();
                if eng.search_query.trim().is_empty() {
                    eng.set_status("Cleared search filter", true);
                } else {
                    eng.set_status(
                        format!("Search '{}' — {} matching notes", eng.search_query.trim(), matches),
                        true,
                    );
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_INPUT_TITLE => {
            if eng.view_mode == ViewMode::Graph {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    eng.focus = FocusArea::Title;
                    eng.set_status("Editing note title — Enter to rename, Esc to cancel", true);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    let clean: String = val
                        .chars()
                        .filter(|&c| c != '\n' && c != '\r')
                        .take(48)
                        .collect();
                    if clean.trim().is_empty() {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    }
                    eng.title_draft = clean;
                    let eff = match eng.commit_title_rename() {
                        Some((old_slug, new_slug)) => {
                            SemanticEffect::RenameAndSave { old_slug, new_slug }
                        }
                        None => SemanticEffect::SaveActiveAndConfig,
                    };
                    (SemanticOutcome::Ok, eff)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_DOC_EDITOR => {
            if !matches!(eng.view_mode, ViewMode::Split | ViewMode::Edit) {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    eng.focus = FocusArea::Editor;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    if eng.replace_active_body(val) {
                        eng.focus = FocusArea::Editor;
                        (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Sidebar visible notes (80..87)
        id if (NODE_NOTE_ROW_BASE..NODE_NOTE_ROW_BASE + SIDEBAR_VISIBLE_NOTES as u32)
            .contains(&id) =>
        {
            let row = (id - NODE_NOTE_ROW_BASE) as usize;
            let filtered = eng.filtered_note_indices();
            let max_scroll = filtered.len().saturating_sub(SIDEBAR_VISIBLE_NOTES);
            let start = eng.note_list_scroll.min(max_scroll);
            let Some(&note_idx) = filtered.get(start + row) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.select_note(note_idx, true);
                    (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Sidebar visible tag pills (88..95)
        id if (NODE_TAG_PILL_BASE..NODE_TAG_PILL_BASE + SIDEBAR_VISIBLE_TAGS as u32)
            .contains(&id) =>
        {
            let idx = (id - NODE_TAG_PILL_BASE) as usize;
            let tags = eng.all_tags();
            let Some(tc) = tags.get(idx) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                    eng.toggle_tag_filter(&tc.tag);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Inspector backlinks (96..100)
        id if (NODE_BACKLINK_ROW_BASE
            ..NODE_BACKLINK_ROW_BASE + INSPECTOR_VISIBLE_BACKLINKS as u32)
            .contains(&id) =>
        {
            let row = (id - NODE_BACKLINK_ROW_BASE) as usize;
            let bl = eng.backlinks_for(eng.active_idx);
            let Some(b) = bl.get(row) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.select_note(b.source_idx, true);
                    (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Inspector outgoing links (101..105)
        id if (NODE_OUTGOING_ROW_BASE
            ..NODE_OUTGOING_ROW_BASE + INSPECTOR_VISIBLE_OUTGOING as u32)
            .contains(&id) =>
        {
            let row = (id - NODE_OUTGOING_ROW_BASE) as usize;
            let out = eng.outgoing_links_for(eng.active_idx);
            let Some(link) = out.get(row) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let target = link.target.clone();
                    let created = eng.open_or_create_wikilink(&target).is_some();
                    let eff = if created {
                        SemanticEffect::SaveActiveAndConfig
                    } else {
                        SemanticEffect::SaveConfig
                    };
                    (SemanticOutcome::Ok, eff)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Inspector outline items (106..109)
        id if (NODE_OUTLINE_ROW_BASE..NODE_OUTLINE_ROW_BASE + INSPECTOR_VISIBLE_OUTLINE as u32)
            .contains(&id) =>
        {
            let row = (id - NODE_OUTLINE_ROW_BASE) as usize;
            let outline = extract_outline(&eng.active_note().body);
            let Some(item) = outline.get(row) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.jump_to_line(item.line_idx);
                    eng.set_status(format!("Jumped to '{}'", item.text), true);
                    (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Graph view interactive nodes (110..119)
        id if (NODE_GRAPH_NODE_BASE..NODE_GRAPH_NODE_BASE + MAX_SEMANTIC_GRAPH_NODES as u32)
            .contains(&id) =>
        {
            if eng.view_mode != ViewMode::Graph {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let idx = (id - NODE_GRAPH_NODE_BASE) as usize;
            let graph = eng.compute_graph_layout(layout::graph_canvas_rect());
            let Some(node) = graph.nodes.get(idx) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Select => {
                    if let Some(nidx) = node.note_idx {
                        eng.select_note(nidx, true);
                        eng.set_status(
                            format!(
                                "Selected '{}' ({} links) — click again or Open Note",
                                eng.active_note().title,
                                node.degree
                            ),
                            true,
                        );
                        (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                    } else {
                        let created = eng.open_or_create_wikilink(&node.label).is_some();
                        let eff = if created {
                            SemanticEffect::SaveActiveAndConfig
                        } else {
                            SemanticEffect::SaveConfig
                        };
                        (SemanticOutcome::Ok, eff)
                    }
                }
                SemanticAction::Invoke => {
                    if let Some(nidx) = node.note_idx {
                        if nidx == eng.active_idx {
                            eng.set_view_mode(ViewMode::Split);
                        } else {
                            eng.select_note(nidx, true);
                        }
                        (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                    } else {
                        let created = eng.open_or_create_wikilink(&node.label).is_some();
                        let eff = if created {
                            SemanticEffect::SaveActiveAndConfig
                        } else {
                            SemanticEffect::SaveConfig
                        };
                        (SemanticOutcome::Ok, eff)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Present read-only panels / labels return Unsupported rather than NotFound
        NODE_PANEL_PREVIEW => {
            if matches!(eng.view_mode, ViewMode::Split | ViewMode::Preview) {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }
        NODE_OUT_STATUS | NODE_OUT_VAULT_SUMMARY | NODE_OUT_NOTE_STATS | NODE_OUT_FILTER_STATE => {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
        NODE_OUT_ACTIVE_META => {
            if eng.view_mode != ViewMode::Graph {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }
        NODE_OUT_GRAPH_NOTES
        | NODE_OUT_GRAPH_LINKS
        | NODE_OUT_GRAPH_TAGS
        | NODE_OUT_GRAPH_STUBS
        | NODE_OUT_GRAPH_SUMMARY => {
            if eng.view_mode == ViewMode::Graph {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_across_all_views_and_filter_states() {
        let mut eng = VaultEngine::new_starter();

        for mode in ViewMode::ALL {
            eng.set_view_mode(mode);
            let tree = build_semantic_tree(&eng);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            assert!(tree.find(NODE_OUT_STATUS).is_some());
            assert!(tree.find(NODE_OUT_VAULT_SUMMARY).is_some());
            assert!(tree.find(NODE_OUT_NOTE_STATS).is_some());
            if mode == ViewMode::Graph {
                assert!(tree.find(NODE_OUT_GRAPH_SUMMARY).is_some());
                assert!(tree.find(NODE_BTN_GRAPH_OPEN).is_some());
                assert!(tree.find(NODE_GRAPH_NODE_BASE).is_some());
            } else {
                assert!(tree.find(NODE_INPUT_TITLE).is_some());
                assert!(tree.find(NODE_BTN_UNDO).is_some());
                assert!(tree.find(NODE_OUT_ACTIVE_META).is_some());
            }
        }

        // Filtered search + tag + armed delete + empty search state
        eng.set_view_mode(ViewMode::Split);
        eng.search_query = String::from("rust");
        eng.toggle_tag_filter("rust");
        let _ = eng.request_delete_active(); // arms delete
        let filtered_tree = build_semantic_tree(&eng);
        filtered_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(filtered_tree.find(NODE_BTN_SEARCH_CLEAR).is_some());
        assert!(filtered_tree.find(NODE_BTN_TAG_CLEAR).is_some());
        assert_eq!(
            filtered_tree.find(NODE_BTN_DELETE_NOTE).unwrap().label,
            "Confirm Delete Note"
        );

        // No search matches state
        eng.search_query = String::from("zzzz_no_such_note_zzzz");
        let empty_tree = build_semantic_tree(&eng);
        empty_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(empty_tree.find(NODE_NOTE_ROW_BASE).is_none());
    }

    #[test]
    fn semantic_actions_invoke_select_toggle_setvalue_focus_and_notfound() {
        let mut eng = VaultEngine::new_starter();
        let fp0 = build_semantic_tree(&eng).fingerprint();

        // 1. Invoke: switch to Graph View tab
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_GRAPH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.view_mode, ViewMode::Graph);
        let graph_tree = build_semantic_tree(&eng);
        graph_tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(graph_tree.fingerprint(), fp0);
        assert_ne!(graph_tree.find(NODE_TAB_GRAPH).unwrap().states & ST_SELECTED, 0);

        // Select a Graph Node & Invoke Open Selected Note
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_GRAPH_NODE_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_GRAPH_OPEN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.view_mode, ViewMode::Split);

        // 2. Toggle: Pin Note checkbox & Tag filter pill
        let was_pinned = eng.active_note().pinned;
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CHK_PIN_NOTE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().pinned, !was_pinned);
        let t_pin = build_semantic_tree(&eng);
        assert_eq!(
            (t_pin.find(NODE_CHK_PIN_NOTE).unwrap().states & ST_CHECKED) != 0,
            !was_pinned
        );

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAG_PILL_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(eng.active_tag.is_some());
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_TAG_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.active_tag.is_none());

        // 3. SetValue: Search Notes textbox -> updates filter & status readout
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_INPUT_SEARCH, SemanticAction::SetValue("rust")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.search_query, "rust");
        let t_search = build_semantic_tree(&eng);
        assert_eq!(t_search.find(NODE_INPUT_SEARCH).unwrap().value, "rust");
        assert_ne!(t_search.find(NODE_INPUT_SEARCH).unwrap().states & ST_FOCUSED, 0);

        // Select filtered note row
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_NOTE_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.search_query.is_empty());

        // 4. Focus + SetValue on Note Title and Markdown Editor + Undo/Redo
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_INPUT_TITLE, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.focus, FocusArea::Title);

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_NEW_NOTE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_INPUT_TITLE,
                SemanticAction::SetValue("Semantic QA Note")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().title, "Semantic QA Note");
        assert_eq!(eng.active_note().slug, "semantic-qa-note");

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_DOC_EDITOR,
                SemanticAction::SetValue("# Semantic QA Note\n\nVerified [[Welcome to WikiNote]] #qa\n")
            ),
            SemanticOutcome::Ok
        );
        assert!(eng.active_note().body.contains("#qa"));
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!eng.active_note().body.contains("#qa"));
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.active_note().body.contains("#qa"));

        // 5. Unknown ID returns NotFound & inactive contextual ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut eng, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_GRAPH_OPEN, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Unsupported action on existing node returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_NEW_NOTE, SemanticAction::SetValue("bad")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_OUT_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
    }

    #[test]
    fn semantic_inspector_links_show_all_five_and_create_stub() {
        let mut eng = VaultEngine::new_starter();
        let tree = build_semantic_tree(&eng);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);

        // Welcome to WikiNote has 5 backlinks and 5 outgoing links (5th is Scratchpad stub!)
        assert!(tree.find(NODE_BACKLINK_ROW_BASE + 4).is_some());
        let stub_node = tree
            .find(NODE_OUTGOING_ROW_BASE + 4)
            .expect("5th outgoing link (Scratchpad stub) should be visible in semantic tree");
        assert!(stub_node.label.contains("Scratchpad"));

        // Invoking the stub creates and opens the Scratchpad note
        let before = eng.notes.len();
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_OUTGOING_ROW_BASE + 4, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.notes.len(), before + 1);
        assert_eq!(eng.active_note().slug, "scratchpad");
        // Navigate Back returns to Welcome
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_NAV_BACK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().slug, "welcome");
    }

    #[test]
    fn semantic_interactive_labels_are_unique_and_non_empty() {
        let mut eng = VaultEngine::new_starter();
        for mode in ViewMode::ALL {
            eng.set_view_mode(mode);
            let tree = build_semantic_tree(&eng);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            let mut seen_labels: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
            for node in tree.nodes() {
                if (node.states & app_semantic::ST_INTERACTIVE) != 0 {
                    assert!(
                        !seen_labels.contains(&node.label.as_str()),
                        "duplicate interactive label '{}' in {:?}",
                        node.label,
                        mode
                    );
                    seen_labels.push(node.label.as_str());
                }
            }
        }
    }

    #[test]
    fn semantic_quick_insert_outline_delete_and_list_delta() {
        let mut eng = VaultEngine::new_starter();

        // Quick insert H2 + Outline jump
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_INS_H2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.active_note().body.contains("## Heading"));
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_OUTLINE_ROW_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );

        // Two-step safe delete via semantic Invoke
        let count_before = eng.notes.len();
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_DELETE_NOTE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(eng.delete_armed);
        assert_eq!(eng.notes.len(), count_before);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_DELETE_NOTE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!eng.delete_armed);
        assert_eq!(eng.notes.len(), count_before - 1);

        // Keyboard filtered list navigation cycles cleanly
        let first_slug = eng.active_note().slug.clone();
        assert!(eng.select_filtered_delta(1));
        assert_ne!(eng.active_note().slug, first_slug);
        assert!(eng.select_filtered_delta(-1));
        assert_eq!(eng.active_note().slug, first_slug);
    }
}
