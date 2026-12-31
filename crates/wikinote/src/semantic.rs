//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for WikiNote.
//! Pure `no_std + alloc`, compiles on both host (`cargo test`) and `x86_64-unknown-none`.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, sanitize_utf8,
    verb_eq, CommandSpec, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_INVOKE, CAP_TOGGLE, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE, VALUE_MAX,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::{
    engine::{extract_outline, slugify_title, FocusArea, VaultEngine},
    layout::{
        self, QuickInsert, ViewMode, INSPECTOR_VISIBLE_BACKLINKS, INSPECTOR_VISIBLE_OUTGOING,
        INSPECTOR_VISIBLE_OUTLINE, SIDEBAR_VISIBLE_NOTES, SIDEBAR_VISIBLE_TAGS,
    },
};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved; 10..139 unique)
// ============================================================================

// View Mode Tabs (10..19)
pub const NODE_TAB_SPLIT: u32 = 10;
pub const NODE_TAB_EDIT: u32 = 11;
pub const NODE_TAB_PREVIEW: u32 = 12;
pub const NODE_TAB_GRAPH: u32 = 13;

// Toolbar & Action Controls (30..49)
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

// Hierarchical v3 Containers, Canvas & Scroll Sliders (50..59)
pub const NODE_SCROLL_NOTES: u32 = 50;
pub const NODE_LIST_TAGS: u32 = 51;
pub const NODE_LIST_BACKLINKS: u32 = 52;
pub const NODE_LIST_OUTGOING: u32 = 53;
pub const NODE_LIST_OUTLINE: u32 = 54;
pub const NODE_GRAPH_CANVAS: u32 = 55;
pub const NODE_SLIDER_EDITOR_SCROLL: u32 = 56;
pub const NODE_SLIDER_PREVIEW_SCROLL: u32 = 57;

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

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "note.new",
        args: "[title]",
        summary: "Create a new Markdown note",
    },
    CommandSpec {
        verb: "note.select",
        args: "<idx|title|slug>",
        summary: "Open note by index, title, or slug",
    },
    CommandSpec {
        verb: "note.rename",
        args: "<title>",
        summary: "Rename active note title and slug",
    },
    CommandSpec {
        verb: "note.body",
        args: "<markdown>",
        summary: "Replace active note Markdown body",
    },
    CommandSpec {
        verb: "note.append",
        args: "<text>",
        summary: "Append text to active note body",
    },
    CommandSpec {
        verb: "note.save",
        args: "",
        summary: "Save active note to vault disk",
    },
    CommandSpec {
        verb: "note.pin",
        args: "[on|off|toggle]",
        summary: "Pin or unpin active note",
    },
    CommandSpec {
        verb: "note.delete",
        args: "[force]",
        summary: "Arm or confirm deleting active note",
    },
    CommandSpec {
        verb: "note.next",
        args: "",
        summary: "Select next note in filtered list",
    },
    CommandSpec {
        verb: "note.prev",
        args: "",
        summary: "Select previous note in filtered list",
    },
    CommandSpec {
        verb: "link.open",
        args: "<target>",
        summary: "Follow [[wikilink]] or create stub note",
    },
    CommandSpec {
        verb: "link.insert",
        args: "<target>",
        summary: "Insert [[target]] wikilink at cursor",
    },
    CommandSpec {
        verb: "backlinks",
        args: "",
        summary: "Summarize active note backlinks and outgoing links",
    },
    CommandSpec {
        verb: "outline.jump",
        args: "<idx|line=N>",
        summary: "Jump to outline heading index or line number",
    },
    CommandSpec {
        verb: "task.toggle",
        args: "<idx|line=N>",
        summary: "Toggle checklist task in active note",
    },
    CommandSpec {
        verb: "insert",
        args: "<h2|bold|wikilink|task|tag>",
        summary: "Insert Markdown quick snippet",
    },
    CommandSpec {
        verb: "view",
        args: "<split|edit|preview|graph>",
        summary: "Switch Split, Edit, Preview, or Graph view",
    },
    CommandSpec {
        verb: "graph.open",
        args: "[idx|title]",
        summary: "Switch to Graph or open graph node",
    },
    CommandSpec {
        verb: "nav",
        args: "<back|forward>",
        summary: "Navigate note visit history",
    },
    CommandSpec {
        verb: "search",
        args: "<query>",
        summary: "Filter vault notes by full-text query",
    },
    CommandSpec {
        verb: "search.clear",
        args: "",
        summary: "Clear active search filter",
    },
    CommandSpec {
        verb: "tag.filter",
        args: "<tag|all|clear>",
        summary: "Filter vault notes by #tag",
    },
    CommandSpec {
        verb: "tag.add",
        args: "<tag>",
        summary: "Append #tag to active note",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last editor change",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone editor change",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N> [target=editor|preview|notes]",
        summary: "Scroll editor, preview, or notes list",
    },
    CommandSpec {
        verb: "export.md",
        args: "[active|vault] [path=<PATH>]",
        summary: "Export active note or full vault Markdown",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show WikiNote command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh vault, graph, and log status summary",
    },
];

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
    ExportMarkdown { path: String, content: String },
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for WikiNote.
pub fn schema_json(eng: &VaultEngine) -> String {
    let tree = build_semantic_tree(eng);
    format_schema_json("wikinote", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge inner domain log entries recorded during a semantic handler back into the main logger.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
            e.kind,
            e.level,
            e.actor,
            e.sensitive,
            e.no_coalesce,
            &e.verb,
            &e.target,
            &e.detail,
        );
    }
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

fn app_control_summary(eng: &VaultEngine) -> String {
    let active = eng.active_note();
    let gs = eng.graph_stats();
    let s = format!(
        "{} | {} | {}n {}L {}t | {}",
        active.title,
        eng.view_mode.label(),
        gs.total_notes,
        gs.total_links,
        gs.unique_tags,
        eng.status_msg
    );
    sanitize_utf8(&s, VALUE_MAX)
}

fn editor_max_scroll(eng: &VaultEngine) -> usize {
    eng.active_note().line_count().saturating_sub(1)
}

fn preview_max_scroll(eng: &VaultEngine) -> i32 {
    ((eng.active_note().line_count() as i32) * 22).max(200)
}

/// Build the complete deterministic Semantic Control v3 tree from `VaultEngine` state.
pub fn build_semantic_tree(eng: &VaultEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = eng.active_note();
    let gs = eng.graph_stats();
    let filtered = eng.filtered_note_indices();
    let tags = eng.all_tags();
    let bl = eng.backlinks_for(eng.active_idx);
    let out = eng.outgoing_links_for(eng.active_idx);
    let outline = extract_outline(&active.body);

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    tree.app_control(
        layout::app_control_rect(),
        "WikiNote Control",
        &app_control_summary(eng),
    );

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

    // 2. Left Sidebar: Search, Notes ScrollArea, Tags List, Vault Summary
    let has_search = !eng.search_query.is_empty();
    tree.textbox(
        NODE_INPUT_SEARCH,
        layout::search_input_semantic_rect(has_search),
        "Search Notes",
        &eng.search_query,
        eng.focus == FocusArea::Search,
    );
    if has_search {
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
    let notes_scroll_val = format!("{} notes (scroll {}/{})", filtered.len(), start, max_scroll);
    tree.scrollarea(
        NODE_SCROLL_NOTES,
        layout::notes_list_rect(),
        "Notes List",
        &notes_scroll_val,
    );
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
        tree.list_item_in(
            NODE_NOTE_ROW_BASE + row as u32,
            NODE_SCROLL_NOTES,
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

    let tags_val = format!("{} tags", tags.len());
    tree.list(
        NODE_LIST_TAGS,
        layout::tags_list_rect(),
        "Vault Tags",
        &tags_val,
    );
    for (idx, tc) in tags.iter().take(SIDEBAR_VISIBLE_TAGS).enumerate() {
        let is_selected = eng.active_tag.as_deref() == Some(tc.tag.as_str());
        let lbl = format!("Tag #{} ({})", tc.tag, tc.count);
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
        if is_selected {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NODE_TAG_PILL_BASE + idx as u32,
            NODE_LIST_TAGS,
            Role::Button,
            st,
            layout::tag_pill_rect(idx),
            &lbl,
            "",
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
        let canvas_val = format!(
            "{} nodes, {} edges | Active: {}",
            graph.nodes.len(),
            graph.edges.len(),
            active.title
        );
        tree.canvas(
            NODE_GRAPH_CANVAS,
            canvas,
            "Knowledge Graph Canvas",
            &canvas_val,
            eng.focus == FocusArea::None,
        );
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
                tree.list_item_in(
                    NODE_GRAPH_NODE_BASE + idx as u32,
                    NODE_GRAPH_CANVAS,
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
        let ed_rect = layout::editor_doc_rect(eng.view_mode);
        if !ed_rect.is_empty() {
            tree.document(
                NODE_DOC_EDITOR,
                ed_rect,
                "Markdown Editor",
                &excerpt,
                eng.focus == FocusArea::Editor,
            );
            let ed_scroll_val = format!("line {} / {}", eng.editor_scroll, editor_max_scroll(eng));
            tree.slider(
                NODE_SLIDER_EDITOR_SCROLL,
                layout::editor_scrollbar_rect(eng.view_mode),
                "Editor Scroll",
                &ed_scroll_val,
                true,
                false,
            );
        }
        let pv_rect = layout::preview_scroll_rect(eng.view_mode);
        if !pv_rect.is_empty() {
            tree.scrollarea(NODE_PANEL_PREVIEW, pv_rect, "Live Preview", &excerpt);
            let pv_scroll_val = format!("{}px / {}px", eng.preview_scroll, preview_max_scroll(eng));
            tree.slider(
                NODE_SLIDER_PREVIEW_SCROLL,
                layout::preview_scrollbar_rect(eng.view_mode),
                "Preview Scroll",
                &pv_scroll_val,
                true,
                false,
            );
        }
    }

    // 4. Right Inspector: Backlinks, Outgoing Links, Outline, Note Stats
    tree.list(
        NODE_LIST_BACKLINKS,
        layout::backlinks_list_rect(),
        "Backlinks",
        &format!("{} incoming", bl.len()),
    );
    for (row, b) in bl.iter().take(INSPECTOR_VISIBLE_BACKLINKS).enumerate() {
        let lbl = format!("Backlink: {}", b.source_title);
        tree.list_item_in(
            NODE_BACKLINK_ROW_BASE + row as u32,
            NODE_LIST_BACKLINKS,
            layout::backlink_row_rect(row),
            &lbl,
            &b.snippet,
            false,
        );
    }

    tree.list(
        NODE_LIST_OUTGOING,
        layout::outgoing_list_rect(),
        "Outgoing Links",
        &format!("{} outgoing", out.len()),
    );
    for (row, link) in out.iter().take(INSPECTOR_VISIBLE_OUTGOING).enumerate() {
        let (lbl, val) = if link.resolved_idx.is_some() {
            (format!("Link: {}", link.target), "resolved")
        } else {
            (format!("Create Stub: {}", link.target), "unresolved stub")
        };
        tree.list_item_in(
            NODE_OUTGOING_ROW_BASE + row as u32,
            NODE_LIST_OUTGOING,
            layout::outgoing_row_rect(row),
            &lbl,
            val,
            false,
        );
    }

    tree.list(
        NODE_LIST_OUTLINE,
        layout::outline_list_rect(),
        "Outline",
        &format!("{} headings", outline.len()),
    );
    for (row, item) in outline.iter().take(INSPECTOR_VISIBLE_OUTLINE).enumerate() {
        let lbl = format!("Outline H{}: {}", item.level, item.text);
        let val = format!("Line {}", item.line_idx + 1);
        tree.list_item_in(
            NODE_OUTLINE_ROW_BASE + row as u32,
            NODE_LIST_OUTLINE,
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

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn scroll_editor(eng: &mut VaultEngine, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = editor_max_scroll(eng);
    if verb_eq(s, "up") {
        eng.editor_scroll = eng.editor_scroll.saturating_sub(3);
    } else if verb_eq(s, "down") {
        eng.editor_scroll = (eng.editor_scroll + 3).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.editor_scroll = eng.editor_scroll.saturating_sub(12);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.editor_scroll = (eng.editor_scroll + 12).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.editor_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.editor_scroll = max_s;
    } else if let Some(next) = parse_adjust_delta(s, eng.editor_scroll as i32, 3, 0, max_s as i32) {
        eng.editor_scroll = next.max(0) as usize;
    } else {
        return false;
    }
    eng.set_status(format!("Editor scroll line {}/{}", eng.editor_scroll, max_s), true);
    true
}

fn scroll_preview(eng: &mut VaultEngine, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = preview_max_scroll(eng);
    if verb_eq(s, "up") {
        eng.preview_scroll = (eng.preview_scroll - 48).max(0);
    } else if verb_eq(s, "down") {
        eng.preview_scroll = (eng.preview_scroll + 48).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.preview_scroll = (eng.preview_scroll - 160).max(0);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.preview_scroll = (eng.preview_scroll + 160).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.preview_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.preview_scroll = max_s;
    } else {
        let clean = s.strip_suffix("px").unwrap_or(s).trim();
        let Some(next) = parse_adjust_delta(clean, eng.preview_scroll, 48, 0, max_s) else {
            return false;
        };
        eng.preview_scroll = next;
    }
    eng.set_status(format!("Preview scroll {}px", eng.preview_scroll), true);
    true
}

fn scroll_notes_list(eng: &mut VaultEngine, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let filtered_n = eng.filtered_note_indices().len();
    let max_s = filtered_n.saturating_sub(SIDEBAR_VISIBLE_NOTES);
    if verb_eq(s, "up") {
        eng.note_list_scroll = eng.note_list_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        eng.note_list_scroll = (eng.note_list_scroll + 1).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.note_list_scroll = eng.note_list_scroll.saturating_sub(SIDEBAR_VISIBLE_NOTES);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.note_list_scroll = (eng.note_list_scroll + SIDEBAR_VISIBLE_NOTES).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.note_list_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.note_list_scroll = max_s;
    } else if let Some(next) = parse_adjust_delta(s, eng.note_list_scroll as i32, 1, 0, max_s as i32) {
        eng.note_list_scroll = next.max(0) as usize;
    } else {
        return false;
    }
    eng.set_status(format!("Notes scroll {}/{}", eng.note_list_scroll, max_s), true);
    true
}

fn scroll_active_pane(eng: &mut VaultEngine, raw: &str) -> bool {
    match eng.view_mode {
        ViewMode::Preview => scroll_preview(eng, raw),
        ViewMode::Graph => {
            let s = raw.trim();
            if verb_eq(s, "up") || verb_eq(s, "left") || verb_eq(s, "dec") || verb_eq(s, "prev") {
                eng.select_filtered_delta(-1)
            } else if verb_eq(s, "down") || verb_eq(s, "right") || verb_eq(s, "inc") || verb_eq(s, "next") {
                eng.select_filtered_delta(1)
            } else {
                scroll_notes_list(eng, s)
            }
        }
        ViewMode::Split | ViewMode::Edit => scroll_editor(eng, raw),
    }
}

/// Execute a Semantic Control v3 command on `NID_APP_CTL`.
pub fn execute_command(eng: &mut VaultEngine, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if !verb_eq(verb, "note.delete") {
        eng.delete_armed = false;
    }

    if verb_eq(verb, "note.new") {
        let title = unquote_if_wrapped(args);
        eng.create_note_titled(if title.is_empty() { None } else { Some(title) }, None);
        return (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig);
    }

    if verb_eq(verb, "note.select") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Ok(idx) = q.parse::<usize>() {
            let filtered = eng.filtered_note_indices();
            if let Some(&note_idx) = filtered.get(idx) {
                eng.select_note(note_idx, true);
                return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
            }
            if idx < eng.notes.len() {
                eng.select_note(idx, true);
                return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
            }
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        if let Some(idx) = eng.resolve_link_target(q) {
            eng.select_note(idx, true);
            return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
        }
        let low = q.to_ascii_lowercase();
        if let Some(idx) = eng
            .notes
            .iter()
            .position(|n| n.title.to_ascii_lowercase().contains(&low) || n.slug.contains(&low))
        {
            eng.select_note(idx, true);
            return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
        }
        return (SemanticOutcome::NotFound, SemanticEffect::None);
    }

    if verb_eq(verb, "note.rename") {
        let title = unquote_if_wrapped(args);
        let clean: String = title
            .chars()
            .filter(|&c| c != '\n' && c != '\r')
            .take(48)
            .collect();
        if clean.trim().is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.title_draft = clean;
        let eff = match eng.commit_title_rename() {
            Some((old_slug, new_slug)) => SemanticEffect::RenameAndSave { old_slug, new_slug },
            None => SemanticEffect::SaveActiveAndConfig,
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "note.body") {
        let text = unquote_if_wrapped(args);
        let unescaped = text.replace("\\n", "\n");
        if eng.replace_active_body(&unescaped) {
            return (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "note.append") {
        let text = unquote_if_wrapped(args);
        let unescaped = text.replace("\\n", "\n");
        if eng.append_active_body(&unescaped) {
            return (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "note.save") || verb_eq(verb, "save") {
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
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "note.pin") {
        let mode = args.trim();
        if mode.is_empty() || verb_eq(mode, "toggle") {
            eng.toggle_pin_active();
        } else if verb_eq(mode, "on") || verb_eq(mode, "true") || mode == "1" {
            eng.set_pin_active(true);
        } else if verb_eq(mode, "off") || verb_eq(mode, "false") || mode == "0" {
            eng.set_pin_active(false);
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
    }

    if verb_eq(verb, "note.delete") {
        if eng.notes.len() <= 1 {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let arg = args.trim();
        if verb_eq(arg, "force") || verb_eq(arg, "confirm") {
            eng.delete_armed = true;
        }
        return match eng.request_delete_active() {
            Some(slug) => (SemanticOutcome::Ok, SemanticEffect::DeleteFile { slug }),
            None => (SemanticOutcome::Ok, SemanticEffect::None),
        };
    }

    if verb_eq(verb, "note.next") {
        return if eng.select_filtered_delta(1) {
            (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "note.prev") {
        return if eng.select_filtered_delta(-1) {
            (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "link.open") {
        let target = unquote_if_wrapped(args);
        if target.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let created = eng.open_or_create_wikilink(target).is_some();
        let eff = if created {
            SemanticEffect::SaveActiveAndConfig
        } else {
            SemanticEffect::SaveConfig
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "link.insert") {
        let target = unquote_if_wrapped(args);
        if target.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let snippet = format!("[[{target}]]");
        if eng.insert_text(&snippet) {
            eng.set_status(format!("Inserted [[{target}]]"), true);
            return (SemanticOutcome::Ok, SemanticEffect::SyncScroll);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "backlinks") {
        let bl = eng.backlinks_for(eng.active_idx);
        let out = eng.outgoing_links_for(eng.active_idx);
        let bl_names: Vec<&str> = bl.iter().take(4).map(|b| b.source_title.as_str()).collect();
        let bl_list = if bl_names.is_empty() {
            String::from("none")
        } else {
            bl_names.join(", ")
        };
        eng.set_status(
            format!("{} backlinks ({}) | {} outgoing", bl.len(), bl_list, out.len()),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "outline.jump") {
        let arg = args.trim();
        if arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Some(line_str) = parse_kv_arg(arg, "line") {
            let Ok(line_1) = line_str.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            let line_0 = line_1.saturating_sub(1);
            if line_0 >= eng.active_note().line_count() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            eng.jump_to_line(line_0);
            eng.set_status(format!("Jumped to line {}", line_0 + 1), true);
            return (SemanticOutcome::Ok, SemanticEffect::SyncScroll);
        }
        let outline = extract_outline(&eng.active_note().body);
        if let Ok(idx) = arg.parse::<usize>() {
            let Some(item) = outline.get(idx) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            eng.jump_to_line(item.line_idx);
            eng.set_status(format!("Jumped to '{}'", item.text), true);
            return (SemanticOutcome::Ok, SemanticEffect::SyncScroll);
        }
        let q = unquote_if_wrapped(arg).to_ascii_lowercase();
        if let Some(item) = outline
            .iter()
            .find(|o| o.text.to_ascii_lowercase().contains(&q))
        {
            eng.jump_to_line(item.line_idx);
            eng.set_status(format!("Jumped to '{}'", item.text), true);
            return (SemanticOutcome::Ok, SemanticEffect::SyncScroll);
        }
        return (SemanticOutcome::NotFound, SemanticEffect::None);
    }

    if verb_eq(verb, "task.toggle") {
        let arg = args.trim();
        if let Some(line_str) = parse_kv_arg(arg, "line") {
            let Ok(line_1) = line_str.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            if eng.toggle_checkbox_at_line(line_1.saturating_sub(1)) {
                return (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig);
            }
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        let Ok(task_idx) = arg.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if eng.toggle_task_by_index(task_idx) {
            return (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig);
        }
        return (SemanticOutcome::NotFound, SemanticEffect::None);
    }

    if verb_eq(verb, "insert") {
        let k = args.trim();
        let kind = if verb_eq(k, "h2") || verb_eq(k, "heading") {
            QuickInsert::Heading2
        } else if verb_eq(k, "bold") {
            QuickInsert::Bold
        } else if verb_eq(k, "wikilink") || verb_eq(k, "link") {
            QuickInsert::WikiLink
        } else if verb_eq(k, "task") || verb_eq(k, "checkbox") {
            QuickInsert::Task
        } else if verb_eq(k, "tag") {
            QuickInsert::Tag
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        return if eng.apply_quick_insert(kind) {
            (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "view") {
        let v = args.trim();
        let mode = if verb_eq(v, "split") {
            ViewMode::Split
        } else if verb_eq(v, "edit") {
            ViewMode::Edit
        } else if verb_eq(v, "preview") {
            ViewMode::Preview
        } else if verb_eq(v, "graph") {
            ViewMode::Graph
        } else if verb_eq(v, "next") || verb_eq(v, "toggle") {
            ViewMode::from_index((eng.view_mode.index() + 1) % ViewMode::ALL.len())
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_view_mode(mode);
        return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
    }

    if verb_eq(verb, "graph.open") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() {
            if eng.view_mode == ViewMode::Graph {
                eng.set_view_mode(ViewMode::Split);
            } else {
                eng.set_view_mode(ViewMode::Graph);
            }
            return (SemanticOutcome::Ok, SemanticEffect::SaveConfig);
        }
        let graph = eng.compute_graph_layout(layout::graph_canvas_rect());
        let node = if let Ok(idx) = q.parse::<usize>() {
            graph.nodes.get(idx)
        } else {
            let low = q.to_ascii_lowercase();
            graph
                .nodes
                .iter()
                .find(|n| n.label.to_ascii_lowercase() == low || n.label.to_ascii_lowercase().contains(&low))
        };
        let Some(node) = node else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return if let Some(nidx) = node.note_idx {
            eng.select_note(nidx, true);
            eng.set_view_mode(ViewMode::Split);
            (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
        } else {
            let created = eng.open_or_create_wikilink(&node.label).is_some();
            let eff = if created {
                SemanticEffect::SaveActiveAndConfig
            } else {
                SemanticEffect::SaveConfig
            };
            (SemanticOutcome::Ok, eff)
        };
    }

    if verb_eq(verb, "nav") {
        let d = args.trim();
        let ok = if verb_eq(d, "back") {
            eng.nav_back()
        } else if verb_eq(d, "forward") || verb_eq(d, "fwd") {
            eng.nav_forward()
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        return if ok {
            (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "search") {
        let q = unquote_if_wrapped(args);
        let clean: String = q.chars().filter(|&c| c != '\n' && c != '\r').take(36).collect();
        eng.search_query = clean;
        eng.note_list_scroll = 0;
        let matches = eng.filtered_note_indices().len();
        if eng.search_query.trim().is_empty() {
            eng.set_status("Cleared search filter", true);
        } else {
            eng.set_status(
                format!("Search '{}' — {} matching notes", eng.search_query.trim(), matches),
                true,
            );
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "search.clear") {
        eng.search_query.clear();
        eng.note_list_scroll = 0;
        eng.set_status("Cleared search filter", true);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "tag.filter") {
        let raw_tag = unquote_if_wrapped(args).trim();
        if raw_tag.is_empty() || verb_eq(raw_tag, "all") || verb_eq(raw_tag, "clear") {
            eng.active_tag = None;
            eng.note_list_scroll = 0;
            eng.set_status("Showing all tags", true);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let clean = raw_tag.trim_start_matches('#').to_ascii_lowercase();
        if clean.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.active_tag = Some(clean.clone());
        eng.note_list_scroll = 0;
        let count = eng.filtered_note_indices().len();
        eng.set_status(format!("Filtered by #{clean} ({count} notes)"), true);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "tag.add") {
        let raw_tag = unquote_if_wrapped(args).trim().trim_start_matches('#');
        let clean: String = raw_tag
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(24)
            .collect();
        if clean.is_empty() || !clean.as_bytes()[0].is_ascii_alphabetic() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let lower = clean.to_ascii_lowercase();
        if eng.append_active_body(&format!("#{lower}")) {
            eng.set_status(format!("Added tag #{lower}"), true);
            return (SemanticOutcome::Ok, SemanticEffect::SaveActiveAndConfig);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "undo") {
        return if eng.undo() {
            (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "redo") {
        return if eng.redo() {
            (SemanticOutcome::Ok, SemanticEffect::SyncScroll)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "scroll") {
        let target = parse_kv_arg(args, "target").unwrap_or("active");
        let dir = args
            .split_whitespace()
            .find(|tok| !tok.contains('='))
            .unwrap_or("");
        let ok = if verb_eq(target, "editor") {
            scroll_editor(eng, dir)
        } else if verb_eq(target, "preview") {
            scroll_preview(eng, dir)
        } else if verb_eq(target, "notes") || verb_eq(target, "sidebar") {
            scroll_notes_list(eng, dir)
        } else if verb_eq(target, "active") {
            scroll_active_pane(eng, dir)
        } else {
            false
        };
        return if ok {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "export.md") {
        let scope = args
            .split_whitespace()
            .find(|tok| !tok.contains('='))
            .unwrap_or("active");
        let is_vault = if verb_eq(scope, "vault") || verb_eq(scope, "all") {
            true
        } else if verb_eq(scope, "active") || scope.is_empty() {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let path = match parse_kv_arg(args, "path") {
            Some(p) if !p.trim().is_empty() => String::from(p.trim()),
            _ if is_vault => String::from("/home/wikinote-vault.md"),
            _ => format!("/home/{}.md", slugify_title(&eng.active_note().slug)),
        };
        let content = if is_vault {
            eng.export_vault_markdown()
        } else {
            eng.export_active_markdown()
        };
        eng.set_status(format!("Exported Markdown ({} B) -> {path}", content.len()), true);
        return (
            SemanticOutcome::Ok,
            SemanticEffect::ExportMarkdown { path, content },
        );
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().take(10).map(|c| c.verb).collect();
        eng.set_status(
            format!(
                "Commands ({}): {} ...",
                COMMANDS.len(),
                verbs.join(", ")
            ),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(eng);
        eng.set_status(
            format!(
                "Schema v3: {} cmds, {} bytes (<= 8192)",
                COMMANDS.len(),
                s.len()
            ),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let gs = eng.graph_stats();
        let log_sum = eng.sem_log.summary_text();
        let msg = if log_sum.is_empty() {
            format!(
                "{} | {} | {} notes, {} links, {} tags",
                eng.active_note().title,
                eng.view_mode.label(),
                gs.total_notes,
                gs.total_links,
                gs.unique_tags
            )
        } else {
            format!(
                "{} | {} | {}n {}L | {}",
                eng.active_note().title,
                eng.view_mode.label(),
                gs.total_notes,
                gs.total_links,
                log_sum
            )
        };
        eng.set_status(msg, true);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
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
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(eng, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                execute_command(eng, "status")
            }
            SemanticAction::Toggle => {
                let next = ViewMode::from_index((eng.view_mode.index() + 1) % ViewMode::ALL.len());
                eng.set_view_mode(next);
                (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_active_pane(eng, dir) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
        };
    }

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
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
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
                    Some((old_slug, new_slug)) => {
                        SemanticEffect::RenameAndSave { old_slug, new_slug }
                    }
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
        NODE_SCROLL_NOTES => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_notes_list(eng, dir) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GRAPH_CANVAS => {
            if eng.view_mode != ViewMode::Graph {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    eng.focus = FocusArea::None;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Command(cmd) => execute_command(eng, cmd),
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if scroll_active_pane(eng, dir) {
                        (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_SLIDER_EDITOR_SCROLL => {
            if !matches!(eng.view_mode, ViewMode::Split | ViewMode::Edit) {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Adjust(arg)
                | SemanticAction::SetValue(arg)
                | SemanticAction::Scroll(arg) => {
                    if scroll_editor(eng, arg) {
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_SLIDER_PREVIEW_SCROLL => {
            if !matches!(eng.view_mode, ViewMode::Split | ViewMode::Preview) {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Adjust(arg)
                | SemanticAction::SetValue(arg)
                | SemanticAction::Scroll(arg) => {
                    if scroll_preview(eng, arg) {
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                        format!(
                            "Search '{}' — {} matching notes",
                            eng.search_query.trim(),
                            matches
                        ),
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
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if scroll_editor(eng, dir) {
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_PANEL_PREVIEW => {
            if !matches!(eng.view_mode, ViewMode::Split | ViewMode::Preview) {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if scroll_preview(eng, dir) {
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.select_note(note_idx, true);
                    (SemanticOutcome::Ok, SemanticEffect::SaveConfig)
                }
                SemanticAction::Scroll(dir) => {
                    if scroll_notes_list(eng, dir) {
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    }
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
        // Present read-only lists / panels / labels return Unsupported rather than NotFound
        NODE_LIST_TAGS
        | NODE_LIST_BACKLINKS
        | NODE_LIST_OUTGOING
        | NODE_LIST_OUTLINE
        | NODE_OUT_STATUS
        | NODE_OUT_VAULT_SUMMARY
        | NODE_OUT_NOTE_STATS
        | NODE_OUT_FILTER_STATE => (SemanticOutcome::Unsupported, SemanticEffect::None),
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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SCHEMA_JSON_MAX,
        ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    fn assert_no_overlapping_interactive_siblings(tree: &SemanticTree) {
        let interactive: Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();
        for (i, a) in interactive.iter().enumerate() {
            for b in &interactive[i + 1..] {
                if a.parent_id == b.parent_id {
                    let inter = a.rect.intersect(b.rect);
                    assert!(
                        inter.width() <= 0 || inter.height() <= 0,
                        "overlapping sibling interactive nodes {} ('{}', {:?}) and {} ('{}', {:?}) with parent {}",
                        a.id, a.label, a.rect, b.id, b.label, b.rect, a.parent_id
                    );
                }
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_views_and_filter_states() {
        let mut eng = VaultEngine::new_starter();

        for mode in ViewMode::ALL {
            eng.set_view_mode(mode);
            let tree = build_semantic_tree(&eng);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            assert_no_overlapping_interactive_siblings(&tree);
            assert!(tree.find(NID_APP_CTL).is_some());
            assert!(tree.find(NODE_SCROLL_NOTES).is_some());
            assert!(tree.find(NODE_LIST_TAGS).is_some());
            assert!(tree.find(NODE_LIST_BACKLINKS).is_some());
            assert!(tree.find(NODE_LIST_OUTGOING).is_some());
            assert!(tree.find(NODE_LIST_OUTLINE).is_some());
            assert!(tree.find(NODE_OUT_STATUS).is_some());
            assert!(tree.find(NODE_OUT_VAULT_SUMMARY).is_some());
            assert!(tree.find(NODE_OUT_NOTE_STATS).is_some());
            if mode == ViewMode::Graph {
                assert!(tree.find(NODE_GRAPH_CANVAS).is_some());
                assert!(tree.find(NODE_OUT_GRAPH_SUMMARY).is_some());
                assert!(tree.find(NODE_BTN_GRAPH_OPEN).is_some());
                assert!(tree.find(NODE_GRAPH_NODE_BASE).is_some());
                assert_eq!(
                    tree.find(NODE_GRAPH_NODE_BASE).unwrap().parent_id,
                    NODE_GRAPH_CANVAS
                );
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
        filtered_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&filtered_tree);
        assert!(filtered_tree.find(NODE_BTN_SEARCH_CLEAR).is_some());
        assert!(filtered_tree.find(NODE_BTN_TAG_CLEAR).is_some());
        assert_eq!(
            filtered_tree.find(NODE_BTN_DELETE_NOTE).unwrap().label,
            "Confirm Delete Note"
        );

        // No search matches state
        eng.search_query = String::from("zzzz_no_such_note_zzzz");
        let empty_tree = build_semantic_tree(&eng);
        empty_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&empty_tree);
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
        graph_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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

        // 5. Scroll & Adjust actions on Editor, Preview, Sliders, and Notes List
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_DOC_EDITOR, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SLIDER_EDITOR_SCROLL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.editor_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_PANEL_PREVIEW, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(eng.preview_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SLIDER_PREVIEW_SCROLL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.preview_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SCROLL_NOTES, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );

        // 6. Unknown ID returns NotFound & inactive contextual ID returns NotFound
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
    fn semantic_v3_commands_and_all_eight_actions() {
        let mut eng = VaultEngine::new_starter();

        // SetValue fallback on NID_APP_CTL -> executes command identically
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::SetValue("view graph")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.view_mode, ViewMode::Graph);

        // Command on Graph Canvas
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_GRAPH_CANVAS,
                SemanticAction::Command("graph.open Architecture")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.view_mode, ViewMode::Split);
        assert_eq!(eng.active_note().slug, "architecture");

        // Create, rename, body, append, tag, wikilink, task toggle, pin, save
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.new Design Spec")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().title, "Design Spec");
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.rename Kernel Spec")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().title, "Kernel Spec");
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("note.body \"# Kernel Spec\\n\\n## Tasks\\n- [ ] Ship v3\\n\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.append \"- [ ] Verify logs\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("task.toggle 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().task_counts(), (1, 2));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("link.insert Welcome to WikiNote")),
            SemanticOutcome::Ok
        );
        assert!(eng.active_note().body.contains("[[Welcome to WikiNote]]"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("tag.add release")),
            SemanticOutcome::Ok
        );
        assert!(eng.active_note().body.contains("#release"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.pin on")),
            SemanticOutcome::Ok
        );
        assert!(eng.active_note().pinned);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.save")),
            SemanticOutcome::Ok
        );

        // Outline jump, backlinks summary, quick insert, undo/redo
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("outline.jump 1")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("backlinks")),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("backlinks"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("insert bold")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );

        // Search, tag filter, note.next/prev, nav back/forward
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search kernel")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.search_query, "kernel");
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search.clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("tag.filter #release")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_tag.as_deref(), Some("release"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("tag.filter clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("link.open Welcome to WikiNote")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().slug, "welcome");
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("nav back")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().slug, "kernel-spec");
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("nav forward")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_note().slug, "welcome");
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.next")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.prev")),
            SemanticOutcome::Ok
        );

        // Markdown export (active & vault)
        let (o1, eff1) = dispatch_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("export.md active path=/home/out.md"));
        assert_eq!(o1, SemanticOutcome::Ok);
        assert!(matches!(eff1, SemanticEffect::ExportMarkdown { ref path, ref content } if path == "/home/out.md" && content.contains("# ")));
        let (o2, eff2) = dispatch_with_effect(&mut eng, NID_APP_CTL, SemanticAction::Command("export.md vault"));
        assert_eq!(o2, SemanticOutcome::Ok);
        assert!(matches!(eff2, SemanticEffect::ExportMarkdown { ref path, ref content } if path == "/home/wikinote-vault.md" && content.contains("WikiNote Vault Export")));

        // Scroll command, delete force, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("scroll down target=preview")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.select kernel-spec")),
            SemanticOutcome::Ok
        );
        let before = eng.notes.len();
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("note.delete force")),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.notes.len(), before - 1);

        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        // Toggle & Scroll & Adjust & Invoke on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Invalid commands return Unsupported cleanly
        for bad in ["", "bogus", "view 3d", "insert video", "export.md docx", "nav sideways"] {
            assert_eq!(
                handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&eng).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut eng = VaultEngine::new_starter();
        let tree = build_semantic_tree(&eng);
        let mut logger = SemanticLogger::new("wikinote");

        let out = dispatch_action_logged(
            NID_APP_CTL,
            77,
            Some(SemanticAction::SetValue("view preview")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.view_mode, ViewMode::Preview);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "WikiNote Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut eng.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        let eng = VaultEngine::new_starter();
        let json = schema_json(&eng);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"wikinote\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_engine)"
        );
    }

    #[test]
    fn semantic_inspector_links_show_all_five_and_create_stub() {
        let mut eng = VaultEngine::new_starter();
        let tree = build_semantic_tree(&eng);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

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
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            let mut seen_labels: Vec<&str> = Vec::new();
            for node in tree.nodes() {
                if (node.states & ST_INTERACTIVE) != 0 {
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
