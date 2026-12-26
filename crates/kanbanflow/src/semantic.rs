//! KanbanFlow — OS-Native Semantic UI tree builder (`<= 96` nodes, 65–75 interactive
//! controls with strictly disjoint in-bounds `Rect`s) and zero-coordinate `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{BoardDocument, MAX_VISIBLE_PER_COL};
use crate::layout::{self, STATUS_RECT};
use crate::model::{
    Column, FocusField, Priority, PriorityFilter, Tag, TagFilter, COLUMN_COUNT, STORY_POINTS,
    SUBTASK_COUNT,
};

// Stable unique non-zero semantic node IDs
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
pub const NID_WIP_BADGE: u32 = 30;
pub const NID_SPRINT_METRICS: u32 = 31;

pub const NID_COL_HDR_BASE: u32 = 32; // 32..=35
pub const NID_COL_ADD_BASE: u32 = 36; // 36..=39
pub const NID_COL_SCROLL_UP_BASE: u32 = 40; // 40..=43
pub const NID_COL_SCROLL_DN_BASE: u32 = 44; // 44..=47
pub const NID_CARD_SLOT_BASE: u32 = 50; // 50..=65 (col * 4 + slot)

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

/// Build the bounded (`<= 96` nodes, strictly non-overlapping `Rect`s) semantic tree.
pub fn build_semantic_tree(doc: &BoardDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let m = doc.metrics();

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

    // 2. Tag Filter Ribbon & Sprint Metrics Readouts (6 interactive + 2 readouts)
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
    tree.label_val(NID_WIP_BADGE, layout::wip_badge_rect(), "WIP Status", &wip_val);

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

    // 3. 4-Column Kanban Board (4 hdrs + 4 add + 8 scroll + up to 16 cards)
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
                tree.list_item(
                    nid,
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

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `BoardDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut BoardDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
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
                if let Err(e) = doc.save_json_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.save_json_to_fs(fs) {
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
                if let Err(e) = doc.load_json_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.load_json_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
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
            .contains(&id)
            && is_click =>
        {
            let col = Column::from_index((id - NID_COL_SCROLL_UP_BASE) as usize);
            doc.scroll_column(col, -1);
            SemanticOutcome::Ok
        }
        id if (NID_COL_SCROLL_DN_BASE..NID_COL_SCROLL_DN_BASE + COLUMN_COUNT as u32)
            .contains(&id)
            && is_click =>
        {
            let col = Column::from_index((id - NID_COL_SCROLL_DN_BASE) as usize);
            doc.scroll_column(col, 1);
            SemanticOutcome::Ok
        }
        id if (NID_CARD_SLOT_BASE
            ..NID_CARD_SLOT_BASE + (COLUMN_COUNT * MAX_VISIBLE_PER_COL) as u32)
            .contains(&id)
            && is_click =>
        {
            let rel = (id - NID_CARD_SLOT_BASE) as usize;
            let ci = rel / MAX_VISIBLE_PER_COL;
            let slot = rel % MAX_VISIBLE_PER_COL;
            let vis = doc.visible_ids_in_col(Column::from_index(ci));
            if let Some(&card_id) = vis.get(slot) {
                doc.select_card(card_id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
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
        id if (NID_INSP_PTS_BASE..NID_INSP_PTS_BASE + STORY_POINTS.len() as u32).contains(&id)
            && is_click =>
        {
            let pts = STORY_POINTS[(id - NID_INSP_PTS_BASE) as usize];
            doc.set_selected_points(pts);
            SemanticOutcome::Ok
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
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ if is_toggle => SemanticOutcome::NotFound,
        _ => SemanticOutcome::NotFound,
    }
}
