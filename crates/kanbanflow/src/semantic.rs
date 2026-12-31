//! KanbanFlow — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, strictly
//! disjoint in-bounds `Rect`s, `NID_APP_CTL = 1`, `Role::Slider` WIP control, per-column
//! `Role::ScrollArea` containers with `parent_id` links, declarative `COMMANDS` +
//! `schema_json`) and zero-coordinate `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, BoardDocument, MAX_VISIBLE_PER_COL, WIP_LIMIT_MAX, WIP_LIMIT_MIN};
use crate::layout::{self, STATUS_RECT};
use crate::model::{
    Column, FocusField, Priority, PriorityFilter, Tag, TagFilter, COLUMN_COUNT, STORY_POINTS,
    SUBTASK_COUNT,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved by app_semantic)
pub const NID_ADD_CARD: u32 = 10;
pub const NID_UNDO: u32 = 11;
pub const NID_REDO: u32 = 12;
pub const NID_SAVE_JSON: u32 = 13;
pub const NID_LOAD_JSON: u32 = 14;
pub const NID_EXPORT_MD: u32 = 15;
pub const NID_EXPORT_CSV: u32 = 16;
pub const NID_EXPORT_PDF: u32 = 17;
pub const NID_RELOAD_DEMO: u32 = 18;
pub const NID_SEARCH: u32 = 19;
pub const NID_FILTER_PRI_BASE: u32 = 20; // 20..=22 (All, P0, P1)
pub const NID_RESET_FILTERS: u32 = 23;

pub const NID_FILTER_TAG_BASE: u32 = 24; // 24..=29 (All, Feature, Bug, AI, Security, Design)
pub const NID_WIP_BADGE: u32 = 30; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NID_SPRINT_METRICS: u32 = 31;

pub const NID_COL_HDR_BASE: u32 = 32; // 32..=35
pub const NID_COL_ADD_BASE: u32 = 36; // 36..=39
pub const NID_COL_SCROLL_UP_BASE: u32 = 40; // 40..=43
pub const NID_COL_SCROLL_DN_BASE: u32 = 44; // 44..=47
pub const NID_CARD_SLOT_BASE: u32 = 50; // 50..=65 (col * 4 + slot, child of NID_COL_SCROLL_AREA_BASE + col)

pub const NID_MOVE_LEFT: u32 = 70;
pub const NID_MOVE_RIGHT: u32 = 71;
pub const NID_MOVE_UP: u32 = 72;
pub const NID_MOVE_DOWN: u32 = 73;
pub const NID_DUP_CARD: u32 = 74;
pub const NID_DEL_CARD: u32 = 75;

pub const NID_INSP_TITLE: u32 = 76;
pub const NID_INSP_ASSIGNEE: u32 = 77;
pub const NID_INSP_DUE: u32 = 78;
pub const NID_INSP_PRI_BASE: u32 = 80; // 80..=83 (P0..P3)
pub const NID_INSP_TAG_BASE: u32 = 84; // 84..=88 (5 tags)
pub const NID_INSP_PTS_BASE: u32 = 89; // 89..=93 (1, 2, 3, 5, 8)
pub const NID_INSP_DESC: u32 = 94;
pub const NID_INSP_SUBTASK_BASE: u32 = 95; // 95..=97 (3 subtask checkboxes)

pub const NID_STATUS: u32 = 99;
pub const NID_COL_SCROLL_AREA_BASE: u32 = 100; // 100..=103 (Role::ScrollArea per column)

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "board.rename",
        args: "<NAME>",
        summary: "Rename active sprint board",
    },
    CommandSpec {
        verb: "wip",
        args: "<+N|-N|=N|N|inc|dec|min|max>",
        summary: "Adjust In Progress WIP limit (1..20)",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload showcase sprint board",
    },
    CommandSpec {
        verb: "card.add",
        args: "[col=<C>] [title=<T>] [priority=<P>] [tag=<G>] [points=<N>]",
        summary: "Add card with optional metadata",
    },
    CommandSpec {
        verb: "card.select",
        args: "<id|FM-NNN|col:slot>",
        summary: "Select card by id, key, or col:slot",
    },
    CommandSpec {
        verb: "card.edit",
        args: "[title=<T>] [assignee=<A>] [due=<D>] [desc=<N>] [priority=<P>] [tag=<G>] [points=<N>]",
        summary: "Update fields on selected card",
    },
    CommandSpec {
        verb: "card.move",
        args: "<left|right|up|down|backlog|in_progress|review|done>",
        summary: "Move or reorder selected card",
    },
    CommandSpec {
        verb: "card.duplicate",
        args: "",
        summary: "Duplicate selected card",
    },
    CommandSpec {
        verb: "card.delete",
        args: "",
        summary: "Delete selected card",
    },
    CommandSpec {
        verb: "card.subtask",
        args: "<1..3> [toggle|on|off|title=<T>]",
        summary: "Toggle or rename selected subtask",
    },
    CommandSpec {
        verb: "col.scroll",
        args: "<col> <up|down|top|bottom|+N|-N>",
        summary: "Scroll cards in a kanban column",
    },
    CommandSpec {
        verb: "nav",
        args: "<left|right|up|down>",
        summary: "Move card selection on board",
    },
    CommandSpec {
        verb: "filter.search",
        args: "[QUERY]",
        summary: "Set or clear search query filter",
    },
    CommandSpec {
        verb: "filter.priority",
        args: "<all|p0|p1>",
        summary: "Filter cards by priority level",
    },
    CommandSpec {
        verb: "filter.tag",
        args: "<all|feature|bug|ai|security|design>",
        summary: "Filter cards by tag category",
    },
    CommandSpec {
        verb: "filter.reset",
        args: "",
        summary: "Reset search, priority, and tag filters",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last board change",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone board change",
    },
    CommandSpec {
        verb: "save",
        args: "[path=<FILE>]",
        summary: "Save lossless .kanban.json board",
    },
    CommandSpec {
        verb: "load",
        args: "[path=<FILE>]",
        summary: "Load .kanban.json board file",
    },
    CommandSpec {
        verb: "export.md",
        args: "",
        summary: "Export Markdown sprint board",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export RFC 4180 CSV issue table",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export A4 sprint report PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List KanbanFlow commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh board metrics & WIP status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for KanbanFlow.
pub fn schema_json(doc: &BoardDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("kanbanflow", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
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
}

/// Build the bounded (`<= 96` nodes, strictly non-overlapping `Rect`s) Semantic Control v3 tree.
pub fn build_semantic_tree(doc: &BoardDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let m = doc.metrics();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let sel_key = doc.selected_card().map(|c| c.key.as_str()).unwrap_or("--");
    let ctl_summary = format!(
        "{} | {} cards | {}/{}pts ({}%) | WIP {}/{} | sel={}",
        doc.board_name,
        m.total_cards,
        m.done_points,
        m.total_points,
        m.completion_pct,
        m.in_progress_count,
        m.wip_limit,
        sel_key
    );
    tree.app_control(layout::app_control_rect(), "KanbanFlow Control", &ctl_summary);

    // 1. Top Toolbar (14 interactive controls)
    tree.button(NID_ADD_CARD, layout::add_card_rect(), "Add Card (Ctrl+N)", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SAVE_JSON, layout::save_json_rect(), "Save Board (.kanban.json)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_json_rect(), "Load Board (.kanban.json)", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Markdown Board (.md)", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export CSV Issue Table (.csv)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Sprint Report (.pdf)", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Sprint Showcase", true, false);
    tree.textbox(
        NID_SEARCH,
        layout::search_rect(),
        "Search Cards",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    for (i, &pf) in PriorityFilter::ALL_MODES.iter().enumerate() {
        let lbl = format!("Filter Priority: {}", pf.label());
        tree.button(
            NID_FILTER_PRI_BASE + i as u32,
            layout::filter_pri_rect(i),
            &lbl,
            true,
            doc.priority_filter == pf,
        );
    }
    tree.button(
        NID_RESET_FILTERS,
        layout::reset_filters_rect(),
        "Reset All Filters",
        doc.has_active_filter(),
        false,
    );

    // 2. Tag Filter Ribbon, WIP Limit Slider (`Role::Slider`), & Sprint Metrics Readout
    for (i, &tf) in TagFilter::ALL_MODES.iter().enumerate() {
        let lbl = format!("Filter Tag: {}", tf.label());
        tree.button(
            NID_FILTER_TAG_BASE + i as u32,
            layout::filter_tag_rect(i),
            &lbl,
            true,
            doc.tag_filter == tf,
        );
    }

    let wip_val = if m.wip_exceeded {
        format!("WIP {}/{} OVER", m.in_progress_count, m.wip_limit)
    } else {
        format!("WIP {}/{} OK", m.in_progress_count, m.wip_limit)
    };
    tree.slider(
        NID_WIP_BADGE,
        layout::wip_badge_rect(),
        "WIP Limit",
        &wip_val,
        true,
        false,
    );

    let metrics_val = format!(
        "{}/{} pts ({}%) | Done {}/{} | Tasks {}/{} | Rem {}p",
        m.done_points,
        m.total_points,
        m.completion_pct,
        m.done_cards,
        m.total_cards,
        m.subtasks_done,
        m.subtasks_total,
        m.remaining_points
    );
    tree.label_val(
        NID_SPRINT_METRICS,
        layout::sprint_metrics_rect(),
        &doc.board_name,
        &metrics_val,
    );

    // 3. 4-Column Kanban Board (4 hdrs + 4 add + 4 ScrollArea + 8 scroll btns + up to 16 child cards)
    for col in Column::ALL {
        let ci = col.index();
        let all_filtered = doc.filtered_ids_in_col(col);
        let vis_ids = doc.visible_ids_in_col(col);
        let hdr_val = if col == Column::InProgress {
            format!(
                "{}/{} WIP{} | {} pts",
                m.col_cards[ci],
                m.wip_limit,
                if m.wip_exceeded { "!" } else { "" },
                m.col_points[ci]
            )
        } else {
            format!("{} cards | {} pts", m.col_cards[ci], m.col_points[ci])
        };
        tree.label_val(
            NID_COL_HDR_BASE + ci as u32,
            layout::col_header_label_rect(ci),
            col.name(),
            &hdr_val,
        );
        tree.button(
            NID_COL_ADD_BASE + ci as u32,
            layout::col_add_rect(ci),
            &format!("Add Card to {}", col.name()),
            true,
            false,
        );

        let col_scroll_nid = NID_COL_SCROLL_AREA_BASE + ci as u32;
        let scroll_val = if all_filtered.is_empty() {
            String::from("0/0")
        } else {
            let first = doc.col_scroll[ci] + 1;
            let last = (doc.col_scroll[ci] + vis_ids.len()).min(all_filtered.len());
            format!("{first}-{last}/{}", all_filtered.len())
        };
        tree.scrollarea(
            col_scroll_nid,
            layout::col_page_label_rect(ci),
            &format!("{} Column Scroll", col.name()),
            &scroll_val,
        );

        for (slot, &card_id) in vis_ids.iter().take(MAX_VISIBLE_PER_COL).enumerate() {
            if let Some(card) = doc.card_by_id(card_id) {
                let nid = NID_CARD_SLOT_BASE + (ci * MAX_VISIBLE_PER_COL + slot) as u32;
                let lbl = format!("[{}] {}", card.key, card.title);
                let val = format!(
                    "{} | {} | {}pt | {}/{}",
                    card.priority.code(),
                    card.tag.name(),
                    card.points,
                    card.subtasks_done(),
                    SUBTASK_COUNT
                );
                tree.list_item_in(
                    nid,
                    col_scroll_nid,
                    layout::card_rect(ci, slot),
                    &lbl,
                    &val,
                    doc.selected_card_id == Some(card.id),
                );
            }
        }

        let can_up = doc.col_scroll[ci] > 0;
        let can_dn = doc.col_scroll[ci] + MAX_VISIBLE_PER_COL < all_filtered.len();
        tree.button(
            NID_COL_SCROLL_UP_BASE + ci as u32,
            layout::col_scroll_up_rect(ci),
            &format!("Scroll {} Up", col.name()),
            can_up,
            false,
        );
        tree.button(
            NID_COL_SCROLL_DN_BASE + ci as u32,
            layout::col_scroll_dn_rect(ci),
            &format!("Scroll {} Down", col.name()),
            can_dn,
            false,
        );
    }

    // 4. Right Card Inspector (27 interactive controls)
    let sel = doc.selected_card();
    let has_sel = sel.is_some();
    let can_left = sel.map(|c| c.column.prev().is_some()).unwrap_or(false);
    let can_right = sel.map(|c| c.column.next().is_some()).unwrap_or(false);

    tree.button(NID_MOVE_LEFT, layout::move_left_rect(), "Move Card Left ([)", can_left, false);
    tree.button(NID_MOVE_RIGHT, layout::move_right_rect(), "Move Card Right (])", can_right, false);
    tree.button(NID_MOVE_UP, layout::move_up_rect(), "Move Card Up Priority", has_sel, false);
    tree.button(NID_MOVE_DOWN, layout::move_down_rect(), "Move Card Down Priority", has_sel, false);
    tree.button(NID_DUP_CARD, layout::dup_card_rect(), "Duplicate Card", has_sel, false);
    tree.button(NID_DEL_CARD, layout::del_card_rect(), "Delete Card", has_sel, false);

    let title_val = sel.map(|c| c.title.as_str()).unwrap_or("");
    let assignee_val = sel.map(|c| c.assignee.as_str()).unwrap_or("");
    let due_val = sel.map(|c| c.due_date.as_str()).unwrap_or("");
    let desc_val = sel.map(|c| c.description.as_str()).unwrap_or("");

    tree.textbox(
        NID_INSP_TITLE,
        layout::insp_title_rect(),
        "Card Title",
        title_val,
        doc.focus == FocusField::Title,
    );
    tree.textbox(
        NID_INSP_ASSIGNEE,
        layout::insp_assignee_rect(),
        "Card Assignee",
        assignee_val,
        doc.focus == FocusField::Assignee,
    );
    tree.textbox(
        NID_INSP_DUE,
        layout::insp_due_rect(),
        "Card Due Date",
        due_val,
        doc.focus == FocusField::DueDate,
    );

    for (i, &pri) in Priority::ALL.iter().enumerate() {
        let active = sel.map(|c| c.priority == pri).unwrap_or(false);
        tree.button(
            NID_INSP_PRI_BASE + i as u32,
            layout::insp_priority_rect(i),
            &format!("Priority: {}", pri.label()),
            has_sel,
            active,
        );
    }

    for (i, &tag) in Tag::ALL.iter().enumerate() {
        let active = sel.map(|c| c.tag == tag).unwrap_or(false);
        tree.button(
            NID_INSP_TAG_BASE + i as u32,
            layout::insp_tag_rect(i),
            &format!("Tag: {}", tag.name()),
            has_sel,
            active,
        );
    }

    for (i, &pts) in STORY_POINTS.iter().enumerate() {
        let active = sel.map(|c| c.points == pts).unwrap_or(false);
        tree.button(
            NID_INSP_PTS_BASE + i as u32,
            layout::insp_points_rect(i),
            &format!("Story Points: {pts}"),
            has_sel,
            active,
        );
    }

    tree.textbox(
        NID_INSP_DESC,
        layout::insp_desc_rect(),
        "Card Description",
        desc_val,
        doc.focus == FocusField::Description,
    );

    for i in 0..SUBTASK_COUNT {
        let (lbl, checked) = match sel {
            Some(c) => (
                format!("Subtask {}: {}", i + 1, c.subtasks[i].title),
                c.subtasks[i].done,
            ),
            None => (format!("Subtask {}", i + 1), false),
        };
        tree.checkbox(
            NID_INSP_SUBTASK_BASE + i as u32,
            layout::insp_subtask_rect(i),
            &lbl,
            checked,
            has_sel,
        );
    }

    // 5. Status Bar (1 readout)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_col_token(tok: &str) -> Option<Column> {
    let t = tok.trim();
    if let Ok(idx) = t.parse::<usize>() {
        if idx < COLUMN_COUNT {
            return Some(Column::from_index(idx));
        }
    }
    Column::from_name(t).or_else(|| match t.to_ascii_lowercase().as_str() {
        "inprog" | "in-progress" | "wip" => Some(Column::InProgress),
        "todo" => Some(Column::Backlog),
        _ => None,
    })
}

fn parse_priority_filter(tok: &str) -> Option<PriorityFilter> {
    match tok.trim().to_ascii_lowercase().as_str() {
        "all" | "any" => Some(PriorityFilter::All),
        "p0" | "urgent" => Some(PriorityFilter::P0),
        "p1" | "high" => Some(PriorityFilter::P1),
        _ => None,
    }
}

fn parse_tag_filter(tok: &str) -> Option<TagFilter> {
    let low = tok.trim().to_ascii_lowercase();
    if low == "all" || low == "any" {
        return Some(TagFilter::All);
    }
    Tag::from_name(&low).map(TagFilter::Only)
}

fn apply_col_scroll(doc: &mut BoardDocument, col: Column, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    let count = doc.filtered_ids_in_col(col).len();
    let max_scroll = count.saturating_sub(MAX_VISIBLE_PER_COL) as i32;
    let cur = doc.col_scroll[col.index()] as i32;
    let low = s.to_ascii_lowercase();
    let target = match low.as_str() {
        "up" | "prev" | "dec" => cur - 1,
        "down" | "next" | "inc" => cur + 1,
        "page_up" | "pageup" => cur - (MAX_VISIBLE_PER_COL as i32),
        "page_down" | "pagedown" => cur + (MAX_VISIBLE_PER_COL as i32),
        "top" | "min" | "start" => 0,
        "bottom" | "max" | "end" => max_scroll,
        _ => match parse_adjust_delta(s, cur, 1, 0, max_scroll) {
            Some(v) => v,
            None => return SemanticOutcome::Unsupported,
        },
    };
    doc.col_scroll[col.index()] = target.clamp(0, max_scroll) as usize;
    doc.status = format!(
        "Scrolled {} to offset {}",
        col.name(),
        doc.col_scroll[col.index()]
    );
    SemanticOutcome::Ok
}

fn strip_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn handle_command(
    doc: &mut BoardDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let outcome = if verb_eq(verb, "board.rename") {
        let name = parse_kv_arg(args, "name").unwrap_or_else(|| strip_quotes(args));
        if doc.rename_board(name) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "wip") {
        let val_arg = parse_kv_arg(args, "limit").unwrap_or(args).trim();
        if let Some(next) = parse_adjust_delta(
            val_arg,
            doc.wip_limit as i32,
            1,
            WIP_LIMIT_MIN as i32,
            WIP_LIMIT_MAX as i32,
        ) {
            doc.set_wip_limit(next as usize);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "demo") || verb_eq(verb, "reload") {
        doc.reload_showcase();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "card.add") {
        let col = if let Some(c) = parse_kv_arg(args, "col").or_else(|| parse_kv_arg(args, "column"))
        {
            match parse_col_token(c) {
                Some(col) => col,
                None => return SemanticOutcome::Unsupported,
            }
        } else {
            doc.selected_card()
                .map(|c| c.column)
                .unwrap_or(Column::Backlog)
        };
        if doc.add_card_in_column(col).is_none() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(t) = parse_kv_arg(args, "title") {
            doc.set_selected_title(t);
        }
        if let Some(a) = parse_kv_arg(args, "assignee") {
            doc.set_selected_assignee(a);
        }
        if let Some(d) = parse_kv_arg(args, "due") {
            doc.set_selected_due_date(d);
        }
        if let Some(desc) = parse_kv_arg(args, "desc") {
            doc.set_selected_description(desc);
        }
        if let Some(p) = parse_kv_arg(args, "priority") {
            if let Some(pri) = Priority::from_code(p) {
                doc.set_selected_priority(pri);
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(g) = parse_kv_arg(args, "tag") {
            if let Some(tag) = Tag::from_name(g) {
                doc.set_selected_tag(tag);
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(pts_s) = parse_kv_arg(args, "points") {
            if let Ok(pts) = pts_s.parse::<u8>() {
                doc.set_selected_points(pts);
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "card.select") {
        let tok = parse_kv_arg(args, "id")
            .or_else(|| parse_kv_arg(args, "key"))
            .unwrap_or(args)
            .trim();
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Some((col_s, slot_s)) = tok.split_once(':') {
            let Some(col) = parse_col_token(col_s) else {
                return SemanticOutcome::Unsupported;
            };
            let Ok(slot) = slot_s.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            let vis = doc.visible_ids_in_col(col);
            if let Some(&cid) = vis.get(slot) {
                doc.select_card(cid);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        } else if doc.select_card_by_key(tok) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "card.edit") {
        if doc.selected_card().is_none() {
            return SemanticOutcome::NotFound;
        }
        let mut touched = false;
        if let Some(t) = parse_kv_arg(args, "title") {
            doc.set_selected_title(t);
            touched = true;
        }
        if let Some(a) = parse_kv_arg(args, "assignee") {
            doc.set_selected_assignee(a);
            touched = true;
        }
        if let Some(d) = parse_kv_arg(args, "due") {
            doc.set_selected_due_date(d);
            touched = true;
        }
        if let Some(desc) = parse_kv_arg(args, "desc") {
            doc.set_selected_description(desc);
            touched = true;
        }
        if let Some(p) = parse_kv_arg(args, "priority") {
            match Priority::from_code(p) {
                Some(pri) => {
                    doc.set_selected_priority(pri);
                    touched = true;
                }
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(g) = parse_kv_arg(args, "tag") {
            match Tag::from_name(g) {
                Some(tag) => {
                    doc.set_selected_tag(tag);
                    touched = true;
                }
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(pts_s) = parse_kv_arg(args, "points") {
            match pts_s.parse::<u8>() {
                Ok(pts) => {
                    doc.set_selected_points(pts);
                    touched = true;
                }
                Err(_) => return SemanticOutcome::Unsupported,
            }
        }
        if touched {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "card.move") {
        if doc.selected_card().is_none() {
            return SemanticOutcome::NotFound;
        }
        let dir = parse_kv_arg(args, "to").unwrap_or(args).trim();
        match dir.to_ascii_lowercase().as_str() {
            "left" => {
                doc.move_selected_left();
                SemanticOutcome::Ok
            }
            "right" => {
                doc.move_selected_right();
                SemanticOutcome::Ok
            }
            "up" => {
                doc.move_selected_up();
                SemanticOutcome::Ok
            }
            "down" => {
                doc.move_selected_down();
                SemanticOutcome::Ok
            }
            other => match parse_col_token(other) {
                Some(col) => {
                    doc.move_selected_to_column(col);
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
        }
    } else if verb_eq(verb, "card.duplicate") {
        if doc.duplicate_selected().is_some() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "card.delete") {
        if doc.delete_selected() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "card.subtask") {
        if doc.selected_card().is_none() {
            return SemanticOutcome::NotFound;
        }
        let (idx_tok, rest) = parse_command_line(args);
        let Ok(one_based) = idx_tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(1..=SUBTASK_COUNT).contains(&one_based) {
            return SemanticOutcome::Unsupported;
        }
        let si = one_based - 1;
        if let Some(title) = parse_kv_arg(rest, "title") {
            doc.set_subtask_title(si, title);
            SemanticOutcome::Ok
        } else {
            match rest.trim().to_ascii_lowercase().as_str() {
                "" | "toggle" => {
                    doc.toggle_subtask(si);
                    SemanticOutcome::Ok
                }
                "on" | "true" | "done" | "check" => {
                    doc.set_subtask_done(si, true);
                    SemanticOutcome::Ok
                }
                "off" | "false" | "undone" | "uncheck" => {
                    doc.set_subtask_done(si, false);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
    } else if verb_eq(verb, "col.scroll") {
        let (col_tok, scroll_arg) = parse_command_line(args);
        let Some(col) = parse_col_token(col_tok) else {
            return SemanticOutcome::Unsupported;
        };
        if scroll_arg.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        apply_col_scroll(doc, col, scroll_arg)
    } else if verb_eq(verb, "nav") {
        match args.trim().to_ascii_lowercase().as_str() {
            "left" => {
                doc.select_adjacent_column(-1);
                SemanticOutcome::Ok
            }
            "right" => {
                doc.select_adjacent_column(1);
                SemanticOutcome::Ok
            }
            "up" => {
                doc.select_prev_in_column();
                SemanticOutcome::Ok
            }
            "down" => {
                doc.select_next_in_column();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "filter.search") {
        let q = parse_kv_arg(args, "q")
            .or_else(|| parse_kv_arg(args, "query"))
            .unwrap_or_else(|| strip_quotes(args));
        doc.set_search(q);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "filter.priority") {
        let Some(pf) = parse_priority_filter(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_priority_filter(pf);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "filter.tag") {
        let Some(tf) = parse_tag_filter(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_tag_filter(tf);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "filter.reset") {
        doc.reset_filters();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "undo") {
        doc.undo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "redo") {
        doc.redo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "save") {
        if let Some(p) = parse_kv_arg(args, "path").or_else(|| {
            let t = strip_quotes(args);
            if t.is_empty() { None } else { Some(t) }
        }) {
            doc.json_path = String::from(p);
        }
        if let Err(e) = doc.save_json_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("Save failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "load") {
        if let Some(p) = parse_kv_arg(args, "path").or_else(|| {
            let t = strip_quotes(args);
            if t.is_empty() { None } else { Some(t) }
        }) {
            doc.json_path = String::from(p);
        }
        if let Err(e) = doc.load_json_from_fs_as(fs, LogActor::Agent) {
            doc.status = format!("Load failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export.md") {
        if let Err(e) = doc.export_markdown_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("Markdown export failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export.csv") {
        if let Err(e) = doc.export_csv_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("CSV export failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export.pdf") {
        if let Err(e) = doc.export_pdf_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("PDF export failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON",
            COMMANDS.len(),
            json.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        let m = doc.metrics();
        let sel = doc.selected_card().map(|c| c.key.as_str()).unwrap_or("--");
        doc.status = format!(
            "{} | {} cards ({} vis) | {}/{} pts ({}%) | WIP {}/{} | sel={}",
            doc.board_name,
            m.total_cards,
            m.visible_cards,
            m.done_points,
            m.total_points,
            m.completion_pct,
            m.in_progress_count,
            m.wip_limit,
            sel
        );
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    };

    if outcome == SemanticOutcome::Ok {
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, verb, "kanbanflow", args);
    }
    outcome
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly
/// against `BoardDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut BoardDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_command(doc, fs, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Focus | SemanticAction::Select => {
                handle_command(doc, fs, "status")
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_WIP_BADGE => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if let Some(next) = parse_adjust_delta(
                    arg,
                    doc.wip_limit as i32,
                    1,
                    WIP_LIMIT_MIN as i32,
                    WIP_LIMIT_MAX as i32,
                ) {
                    doc.set_wip_limit(next as usize);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                let next = if doc.wip_limit >= WIP_LIMIT_MAX {
                    WIP_LIMIT_MIN
                } else {
                    doc.wip_limit + 1
                };
                doc.set_wip_limit(next);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_COL_SCROLL_AREA_BASE..NID_COL_SCROLL_AREA_BASE + COLUMN_COUNT as u32)
            .contains(&id) =>
        {
            let col = Column::from_index((id - NID_COL_SCROLL_AREA_BASE) as usize);
            match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    apply_col_scroll(doc, col, arg)
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_ADD_CARD if is_click => {
            doc.add_card();
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_SAVE_JSON => match action {
            SemanticAction::SetValue(path) => {
                if !path.trim().is_empty() {
                    doc.json_path = String::from(path.trim());
                }
                if let Err(e) = doc.save_json_to_fs_as(fs, LogActor::Agent) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.save_json_to_fs_as(fs, LogActor::Agent) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_JSON => match action {
            SemanticAction::SetValue(path) => {
                if !path.trim().is_empty() {
                    doc.json_path = String::from(path.trim());
                }
                if let Err(e) = doc.load_json_from_fs_as(fs, LogActor::Agent) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.load_json_from_fs_as(fs, LogActor::Agent) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs_as(fs, LogActor::Agent) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs_as(fs, LogActor::Agent) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs_as(fs, LogActor::Agent) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_SEARCH => match action {
            SemanticAction::SetValue(q) => {
                doc.set_search(q);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILTER_PRI_BASE..NID_FILTER_PRI_BASE + PriorityFilter::ALL_MODES.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let idx = (id - NID_FILTER_PRI_BASE) as usize;
            doc.set_priority_filter(PriorityFilter::ALL_MODES[idx]);
            SemanticOutcome::Ok
        }
        NID_RESET_FILTERS if is_click => {
            doc.reset_filters();
            SemanticOutcome::Ok
        }
        id if (NID_FILTER_TAG_BASE..NID_FILTER_TAG_BASE + TagFilter::ALL_MODES.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let idx = (id - NID_FILTER_TAG_BASE) as usize;
            doc.set_tag_filter(TagFilter::ALL_MODES[idx]);
            SemanticOutcome::Ok
        }
        id if (NID_COL_ADD_BASE..NID_COL_ADD_BASE + COLUMN_COUNT as u32).contains(&id)
            && is_click =>
        {
            let col = Column::from_index((id - NID_COL_ADD_BASE) as usize);
            doc.add_card_in_column(col);
            SemanticOutcome::Ok
        }
        id if (NID_COL_SCROLL_UP_BASE..NID_COL_SCROLL_UP_BASE + COLUMN_COUNT as u32)
            .contains(&id) =>
        {
            let col = Column::from_index((id - NID_COL_SCROLL_UP_BASE) as usize);
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.scroll_column(col, -1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => apply_col_scroll(doc, col, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_COL_SCROLL_DN_BASE..NID_COL_SCROLL_DN_BASE + COLUMN_COUNT as u32)
            .contains(&id) =>
        {
            let col = Column::from_index((id - NID_COL_SCROLL_DN_BASE) as usize);
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.scroll_column(col, 1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => apply_col_scroll(doc, col, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_CARD_SLOT_BASE
            ..NID_CARD_SLOT_BASE + (COLUMN_COUNT * MAX_VISIBLE_PER_COL) as u32)
            .contains(&id) =>
        {
            let rel = (id - NID_CARD_SLOT_BASE) as usize;
            let ci = rel / MAX_VISIBLE_PER_COL;
            let slot = rel % MAX_VISIBLE_PER_COL;
            let col = Column::from_index(ci);
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    let vis = doc.visible_ids_in_col(col);
                    if let Some(&card_id) = vis.get(slot) {
                        doc.select_card(card_id);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SemanticAction::Scroll(arg) => apply_col_scroll(doc, col, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_MOVE_LEFT if is_click => {
            doc.move_selected_left();
            SemanticOutcome::Ok
        }
        NID_MOVE_RIGHT if is_click => {
            doc.move_selected_right();
            SemanticOutcome::Ok
        }
        NID_MOVE_UP if is_click => {
            doc.move_selected_up();
            SemanticOutcome::Ok
        }
        NID_MOVE_DOWN if is_click => {
            doc.move_selected_down();
            SemanticOutcome::Ok
        }
        NID_DUP_CARD if is_click => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_DEL_CARD if is_click => {
            doc.delete_selected();
            SemanticOutcome::Ok
        }
        NID_INSP_TITLE => match action {
            SemanticAction::SetValue(v) => {
                if doc.set_selected_title(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Title;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSP_ASSIGNEE => match action {
            SemanticAction::SetValue(v) => {
                if doc.set_selected_assignee(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Assignee;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSP_DUE => match action {
            SemanticAction::SetValue(v) => {
                if doc.set_selected_due_date(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::DueDate;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSP_DESC => match action {
            SemanticAction::SetValue(v) => {
                if doc.set_selected_description(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Description;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_INSP_PRI_BASE..NID_INSP_PRI_BASE + Priority::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let pri = Priority::from_index((id - NID_INSP_PRI_BASE) as usize);
            doc.set_selected_priority(pri);
            SemanticOutcome::Ok
        }
        id if (NID_INSP_TAG_BASE..NID_INSP_TAG_BASE + Tag::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let tag = Tag::from_index((id - NID_INSP_TAG_BASE) as usize);
            doc.set_selected_tag(tag);
            SemanticOutcome::Ok
        }
        id if (NID_INSP_PTS_BASE..NID_INSP_PTS_BASE + STORY_POINTS.len() as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let pts = STORY_POINTS[(id - NID_INSP_PTS_BASE) as usize];
                    doc.set_selected_points(pts);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    let Some(cur_pts) = doc.selected_card().map(|c| c.points) else {
                        return SemanticOutcome::NotFound;
                    };
                    let cur_idx = STORY_POINTS
                        .iter()
                        .position(|&p| p == cur_pts)
                        .unwrap_or(2) as i32;
                    let Some(next_idx) =
                        parse_adjust_delta(arg, cur_idx, 1, 0, (STORY_POINTS.len() - 1) as i32)
                    else {
                        return SemanticOutcome::Unsupported;
                    };
                    doc.set_selected_points(STORY_POINTS[next_idx as usize]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_INSP_SUBTASK_BASE..NID_INSP_SUBTASK_BASE + SUBTASK_COUNT as u32)
            .contains(&id) =>
        {
            let si = (id - NID_INSP_SUBTASK_BASE) as usize;
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke | SemanticAction::Select => {
                    if doc.toggle_subtask(si) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SemanticAction::SetValue(title) => {
                    if doc.set_subtask_title(si, title) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
