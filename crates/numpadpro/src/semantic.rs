//! NumPad Pro — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Publishes `<= 96` deterministic, non-overlapping nodes (61 labeled interactive
//! controls on the 14-line Power User Mix) for zero-coordinate AI/OS automation.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::doc::{FocusField, NumPadDoc, PRESETS, PRESET_COUNT, SNIPPETS, SNIPPET_COUNT};
use crate::eval::AnswerKind;
use crate::layout::{self, STATUS_RECT, VISIBLE_ROWS};

// Unique stable non-zero semantic node IDs
pub const NID_PRESET_BASE: u32 = 10; // 10..=13 (4 sheet preset tabs)
pub const NID_UNDO: u32 = 14;
pub const NID_REDO: u32 = 15;
pub const NID_ADD_LINE: u32 = 16;
pub const NID_CLEAR: u32 = 17;
pub const NID_COPY_SEL: u32 = 18;
pub const NID_SAVE_JSON: u32 = 19;
pub const NID_LOAD_JSON: u32 = 20;
pub const NID_EXPORT_MD: u32 = 21;
pub const NID_EXPORT_TXT: u32 = 22;
pub const NID_CSS_BASE: u32 = 23;

pub const NID_DUP_LINE: u32 = 24;
pub const NID_DEL_LINE: u32 = 25;
pub const NID_MOVE_UP: u32 = 26;
pub const NID_MOVE_DOWN: u32 = 27;
pub const NID_SNIPPET_BASE: u32 = 30; // 30..=39 (10 quick insert snippets)
pub const NID_SCROLL_UP: u32 = 40;
pub const NID_SCROLL_DOWN: u32 = 41;

pub const NID_LINE_EXPR_BASE: u32 = 50; // 50..=63 (14 visible expression textboxes)
pub const NID_LINE_ANS_BASE: u32 = 70; // 70..=83 (14 visible live answer copy buttons)

pub const NID_PATH_INPUT: u32 = 90;
pub const NID_COPY_ALL: u32 = 91;
pub const NID_INSERT_SUM: u32 = 92;
pub const NID_SUMMARY: u32 = 93;
pub const NID_STATUS: u32 = 94;

pub fn visible_line_count(doc: &NumPadDoc) -> usize {
    doc.lines
        .len()
        .saturating_sub(doc.scroll_top)
        .min(VISIBLE_ROWS)
}

/// Build the bounded (`<= 96` nodes, ~61 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &NumPadDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Row 1 Toolbar (14 interactive controls)
    for (i, preset) in PRESETS.iter().enumerate() {
        tree.tab(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            preset.full_name,
            doc.preset_idx == i,
            false,
        );
    }
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_ADD_LINE, layout::add_line_rect(), "Add Calculation Line", true, false);
    tree.button(NID_CLEAR, layout::clear_rect(), "Clear Sheet", true, false);
    tree.button(NID_COPY_SEL, layout::copy_rect(), "Copy Selected Answer", true, false);
    tree.button(NID_SAVE_JSON, layout::save_rect(), "Save Sheet (.numpad.json)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_rect(), "Load Sheet (.numpad.json)", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Markdown Report (.md)", true, false);
    tree.button(NID_EXPORT_TXT, layout::export_txt_rect(), "Export Plain Text Sheet (.txt)", true, false);
    let base_lbl = format!("CSS Root Base {}px", doc.css_base_px);
    tree.button(NID_CSS_BASE, layout::css_base_rect(), &base_lbl, true, false);

    // 2. Row 2 Line Tools & Quick Snippets (16 interactive controls)
    tree.button(NID_DUP_LINE, layout::dup_line_rect(), "Duplicate Selected Line", true, false);
    tree.button(NID_DEL_LINE, layout::del_line_rect(), "Delete Selected Line", true, false);
    tree.button(NID_MOVE_UP, layout::move_up_rect(), "Move Line Up", doc.selected_line > 0, false);
    tree.button(
        NID_MOVE_DOWN,
        layout::move_down_rect(),
        "Move Line Down",
        doc.selected_line + 1 < doc.lines.len(),
        false,
    );
    for (i, sn) in SNIPPETS.iter().enumerate() {
        tree.button(NID_SNIPPET_BASE + i as u32, layout::snippet_rect(i), sn.desc, true, false);
    }
    tree.button(NID_SCROLL_UP, layout::scroll_up_rect(), "Scroll Sheet Up", doc.scroll_top > 0, false);
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Sheet Down",
        doc.scroll_top + VISIBLE_ROWS < doc.lines.len(),
        false,
    );

    // 3. Main Split-Column Calculation Sheet (up to 14 x 2 = 28 interactive controls)
    let vis = visible_line_count(doc);
    for row in 0..vis {
        let line_idx = doc.scroll_top + row;
        let line_txt = &doc.lines[line_idx];
        let is_sel = doc.selected_line == line_idx;
        let expr_lbl = format!("Line {} Expression", line_idx + 1);
        tree.textbox(
            NID_LINE_EXPR_BASE + row as u32,
            layout::line_expr_rect(row),
            &expr_lbl,
            line_txt,
            is_sel && doc.focus == FocusField::Sheet,
        );

        let ev = &doc.evals[line_idx];
        let copyable = !ev.display.is_empty() && ev.kind != AnswerKind::Error;
        let ans_lbl = if ev.display.is_empty() {
            format!("Line {} Answer (empty)", line_idx + 1)
        } else {
            format!("Line {} Answer: {}", line_idx + 1, ev.display)
        };
        tree.button(
            NID_LINE_ANS_BASE + row as u32,
            layout::line_ans_rect(row),
            &ans_lbl,
            copyable,
            is_sel,
        );
    }

    // 4. Bottom Path Input, Utility Buttons, Summary & Status (5 nodes: 3 interactive + 2 labels)
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Sheet File Path (.numpad.json)",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_COPY_ALL, layout::copy_all_rect(), "Copy All Answers", true, false);
    tree.button(NID_INSERT_SUM, layout::insert_sum_rect(), "Insert Running Sum", true, false);
    tree.label_val(NID_SUMMARY, layout::summary_rect(), "Sheet Summary", &doc.summary_text());
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `NumPadDoc` and `FsBackend`.
/// Returns `(SemanticOutcome, Option<String>)` where the optional `String` carries text
/// to mirror onto the OS clipboard when a copy action occurred.
pub fn handle_semantic_act(
    doc: &mut NumPadDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<String>) {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle);

    if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&node_id) {
        if is_click {
            doc.load_preset((node_id - NID_PRESET_BASE) as usize);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if (NID_SNIPPET_BASE..NID_SNIPPET_BASE + SNIPPET_COUNT as u32).contains(&node_id) {
        if is_click {
            doc.insert_snippet((node_id - NID_SNIPPET_BASE) as usize);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if (NID_LINE_EXPR_BASE..NID_LINE_EXPR_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let row = (node_id - NID_LINE_EXPR_BASE) as usize;
        let line_idx = doc.scroll_top + row;
        if line_idx >= doc.lines.len() {
            return (SemanticOutcome::NotFound, None);
        }
        match action {
            SemanticAction::SetValue(text) => {
                doc.set_line_text(line_idx, text);
                return (SemanticOutcome::Ok, None);
            }
            SemanticAction::Focus | SemanticAction::Select | SemanticAction::Invoke => {
                doc.select_line(line_idx);
                return (SemanticOutcome::Ok, None);
            }
            _ => return (SemanticOutcome::Unsupported, None),
        }
    }

    if (NID_LINE_ANS_BASE..NID_LINE_ANS_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let row = (node_id - NID_LINE_ANS_BASE) as usize;
        let line_idx = doc.scroll_top + row;
        if line_idx >= doc.lines.len() {
            return (SemanticOutcome::NotFound, None);
        }
        if is_click {
            let copied = doc.copy_line_answer(line_idx);
            return (SemanticOutcome::Ok, copied);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    match node_id {
        NID_UNDO if is_click => {
            doc.undo();
            (SemanticOutcome::Ok, None)
        }
        NID_REDO if is_click => {
            doc.redo();
            (SemanticOutcome::Ok, None)
        }
        NID_ADD_LINE if is_click => {
            doc.add_line_after_selected("");
            (SemanticOutcome::Ok, None)
        }
        NID_CLEAR if is_click => {
            doc.clear_sheet();
            (SemanticOutcome::Ok, None)
        }
        NID_COPY_SEL if is_click => {
            let copied = doc.copy_selected_answer();
            (SemanticOutcome::Ok, copied)
        }
        NID_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_json_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_json_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("MD export failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_EXPORT_TXT if is_click => {
            if let Err(e) = doc.export_plain_text_to_fs(fs) {
                doc.status = format!("TXT export failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_CSS_BASE if is_click => {
            doc.cycle_css_base();
            (SemanticOutcome::Ok, None)
        }
        NID_DUP_LINE if is_click => {
            doc.duplicate_selected_line();
            (SemanticOutcome::Ok, None)
        }
        NID_DEL_LINE if is_click => {
            doc.delete_selected_line();
            (SemanticOutcome::Ok, None)
        }
        NID_MOVE_UP if is_click => {
            doc.move_line_up();
            (SemanticOutcome::Ok, None)
        }
        NID_MOVE_DOWN if is_click => {
            doc.move_line_down();
            (SemanticOutcome::Ok, None)
        }
        NID_SCROLL_UP if is_click => {
            doc.scroll_by(-3, VISIBLE_ROWS);
            (SemanticOutcome::Ok, None)
        }
        NID_SCROLL_DOWN if is_click => {
            doc.scroll_by(3, VISIBLE_ROWS);
            (SemanticOutcome::Ok, None)
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("File path set: {}", doc.file_path);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_COPY_ALL if is_click => {
            let text = doc.copy_all_answers();
            (SemanticOutcome::Ok, Some(text))
        }
        NID_INSERT_SUM if is_click => {
            doc.add_line_after_selected("sum");
            (SemanticOutcome::Ok, None)
        }
        NID_SUMMARY | NID_STATUS => (SemanticOutcome::Unsupported, None),
        _ => (SemanticOutcome::NotFound, None),
    }
}
