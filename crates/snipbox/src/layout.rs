//! Deterministic integer layout geometry, hit-testing, and text wrapping for SnipBox.
//! Shared by both the FreeModOS bare-metal renderer/event-loop and host unit tests.

use alloc::string::String;
use alloc::vec::Vec;
use gui_core::Rect;

use crate::engine::{AppState, Category, FilterCategory};

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const SIDEBAR_ROWS: usize = 6;
pub const MAX_VISIBLE_VARS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    SearchBox,
    SearchClear,
    FilterTab(FilterCategory),
    BtnNew,
    BtnEditToggle,
    SortToggle,
    SnippetRow(usize),
    PagePrev,
    PageNext,
    // Expand mode controls:
    BtnPin,
    BtnDuplicate,
    BtnDelete,
    BtnCopyExpanded,
    BtnPasteClip,
    BtnResetVars,
    VarField(usize),
    BtnCopyRaw,
    TemplateArea,
    BtnExportTxt,
    // Editor mode controls:
    EditSave,
    EditCancel,
    EditTitleField,
    EditTriggerField,
    EditCat(Category),
    EditTagsField,
    EditInsertVar,
    EditBodyField,
}

// --- Top toolbar geometry ---

pub const fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIDTH as i32, TITLEBAR_H)
}

pub const fn search_rect() -> Rect {
    Rect::from_xywh(12, 41, 246, 30)
}

pub const fn search_clear_rect() -> Rect {
    Rect::from_xywh(234, 45, 20, 22)
}

pub const fn filter_tab_rect(idx: usize) -> Rect {
    const X: [i32; 6] = [268, 324, 376, 440, 504, 566];
    const W: [i32; 6] = [50, 46, 58, 58, 56, 70];
    Rect::from_xywh(X[idx], 42, W[idx], 28)
}

pub const fn btn_new_rect() -> Rect {
    Rect::from_xywh(656, 42, 72, 28)
}

pub const fn btn_edit_toggle_rect() -> Rect {
    Rect::from_xywh(734, 42, 74, 28)
}

// --- Left sidebar geometry ---

pub const fn sidebar_panel_rect() -> Rect {
    Rect::from_xywh(12, 80, 246, 446)
}

pub const fn sort_toggle_rect() -> Rect {
    Rect::from_xywh(174, 84, 78, 22)
}

pub const fn snippet_row_rect(slot: usize) -> Rect {
    let y = 112 + (slot as i32) * 64;
    Rect::from_xywh(18, y, 234, 59)
}

pub const fn page_prev_rect() -> Rect {
    Rect::from_xywh(18, 498, 56, 22)
}

pub const fn page_next_rect() -> Rect {
    Rect::from_xywh(196, 498, 56, 22)
}

// --- Right workspace geometry (Expand Mode) ---

pub const fn workspace_rect() -> Rect {
    Rect::from_xywh(268, 80, 540, 446)
}

pub const fn header_card_rect() -> Rect {
    Rect::from_xywh(268, 80, 540, 62)
}

pub const fn btn_pin_rect() -> Rect {
    Rect::from_xywh(532, 95, 52, 30)
}

pub const fn btn_dup_rect() -> Rect {
    Rect::from_xywh(590, 95, 44, 30)
}

pub const fn btn_del_rect() -> Rect {
    Rect::from_xywh(640, 95, 44, 30)
}

pub const fn btn_copy_expanded_rect() -> Rect {
    Rect::from_xywh(690, 95, 108, 30)
}

pub const fn vars_card_rect() -> Rect {
    Rect::from_xywh(268, 148, 540, 118)
}

pub const fn btn_paste_clip_rect() -> Rect {
    Rect::from_xywh(618, 152, 86, 21)
}

pub const fn btn_reset_vars_rect() -> Rect {
    Rect::from_xywh(710, 152, 88, 21)
}

pub const fn var_field_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    let x = 280 + col * 264;
    let y = 193 + row * 44;
    Rect::from_xywh(x, y, 252, 24)
}

pub const fn var_label_pos(idx: usize) -> (i32, i32) {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    (282 + col * 264, 177 + row * 44)
}

pub const fn template_card_rect() -> Rect {
    Rect::from_xywh(268, 272, 540, 114)
}

pub const fn btn_copy_raw_rect() -> Rect {
    Rect::from_xywh(716, 275, 82, 20)
}

pub const fn template_body_rect() -> Rect {
    Rect::from_xywh(278, 300, 520, 80)
}

pub const fn preview_card_rect() -> Rect {
    Rect::from_xywh(268, 392, 540, 134)
}

pub const fn btn_export_txt_rect() -> Rect {
    Rect::from_xywh(716, 395, 82, 20)
}

pub const fn preview_body_rect() -> Rect {
    Rect::from_xywh(278, 420, 520, 100)
}

// --- Right workspace geometry (Editor Mode) ---

pub const fn edit_cancel_rect() -> Rect {
    Rect::from_xywh(610, 90, 78, 28)
}

pub const fn edit_save_rect() -> Rect {
    Rect::from_xywh(694, 90, 104, 28)
}

pub const fn edit_title_rect() -> Rect {
    Rect::from_xywh(280, 146, 336, 28)
}

pub const fn edit_trigger_rect() -> Rect {
    Rect::from_xywh(628, 146, 168, 28)
}

pub const fn edit_cat_rect(idx: usize) -> Rect {
    Rect::from_xywh(280 + (idx as i32) * 64, 198, 58, 26)
}

pub const fn edit_tags_rect() -> Rect {
    Rect::from_xywh(544, 198, 252, 26)
}

pub const fn edit_insert_var_rect() -> Rect {
    Rect::from_xywh(698, 232, 98, 22)
}

pub const fn edit_body_rect() -> Rect {
    Rect::from_xywh(280, 260, 516, 202)
}

pub const fn status_bar_rect() -> Rect {
    Rect::from_xywh(1, 532, 818, 27)
}

/// Computes the interactive target under local window coordinates `(x, y)`.
pub fn hit_test(state: &AppState, x: i32, y: i32) -> Option<Hit> {
    if !state.search.is_empty() && search_clear_rect().contains_point(x, y) {
        return Some(Hit::SearchClear);
    }
    if search_rect().contains_point(x, y) {
        return Some(Hit::SearchBox);
    }
    for (i, &tab) in FilterCategory::TABS.iter().enumerate() {
        if filter_tab_rect(i).contains_point(x, y) {
            return Some(Hit::FilterTab(tab));
        }
    }
    if btn_new_rect().contains_point(x, y) {
        return Some(Hit::BtnNew);
    }
    if btn_edit_toggle_rect().contains_point(x, y) {
        return Some(Hit::BtnEditToggle);
    }
    if sort_toggle_rect().contains_point(x, y) {
        return Some(Hit::SortToggle);
    }
    if page_prev_rect().contains_point(x, y) {
        return Some(Hit::PagePrev);
    }
    if page_next_rect().contains_point(x, y) {
        return Some(Hit::PageNext);
    }
    let filtered = state.filtered_ids();
    let visible_rows = filtered.len().saturating_sub(state.list_scroll).min(SIDEBAR_ROWS);
    for slot in 0..visible_rows {
        if snippet_row_rect(slot).contains_point(x, y) {
            return Some(Hit::SnippetRow(slot));
        }
    }

    if state.editor.is_some() {
        if edit_save_rect().contains_point(x, y) {
            return Some(Hit::EditSave);
        }
        if edit_cancel_rect().contains_point(x, y) {
            return Some(Hit::EditCancel);
        }
        if edit_title_rect().contains_point(x, y) {
            return Some(Hit::EditTitleField);
        }
        if edit_trigger_rect().contains_point(x, y) {
            return Some(Hit::EditTriggerField);
        }
        for (i, &cat) in Category::ALL.iter().enumerate() {
            if edit_cat_rect(i).contains_point(x, y) {
                return Some(Hit::EditCat(cat));
            }
        }
        if edit_tags_rect().contains_point(x, y) {
            return Some(Hit::EditTagsField);
        }
        if edit_insert_var_rect().contains_point(x, y) {
            return Some(Hit::EditInsertVar);
        }
        if edit_body_rect().contains_point(x, y) {
            return Some(Hit::EditBodyField);
        }
        return None;
    }

    // Expand mode hit targets:
    if btn_pin_rect().contains_point(x, y) {
        return Some(Hit::BtnPin);
    }
    if btn_dup_rect().contains_point(x, y) {
        return Some(Hit::BtnDuplicate);
    }
    if btn_del_rect().contains_point(x, y) {
        return Some(Hit::BtnDelete);
    }
    if btn_copy_expanded_rect().contains_point(x, y) {
        return Some(Hit::BtnCopyExpanded);
    }
    if btn_paste_clip_rect().contains_point(x, y) {
        return Some(Hit::BtnPasteClip);
    }
    if btn_reset_vars_rect().contains_point(x, y) {
        return Some(Hit::BtnResetVars);
    }
    let var_count = state.var_specs.len().min(MAX_VISIBLE_VARS);
    for i in 0..var_count {
        if var_field_rect(i).contains_point(x, y) {
            return Some(Hit::VarField(i));
        }
    }
    if btn_copy_raw_rect().contains_point(x, y) {
        return Some(Hit::BtnCopyRaw);
    }
    if template_body_rect().contains_point(x, y) {
        return Some(Hit::TemplateArea);
    }
    if btn_export_txt_rect().contains_point(x, y) {
        return Some(Hit::BtnExportTxt);
    }
    None
}

/// Wraps monospace text to a fixed maximum character width per line, preserving explicit `\n`.
/// When `max_lines` is `0`, returns all wrapped lines without truncation.
pub fn wrap_mono_lines(text: &str, max_cols: usize, max_lines: usize) -> Vec<String> {
    let cols = max_cols.max(8);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            if max_lines > 0 && lines.len() >= max_lines {
                return lines;
            }
            continue;
        }
        let mut current = String::new();
        let mut cur_len = 0usize;
        for ch in raw_line.chars() {
            if cur_len >= cols {
                lines.push(core::mem::take(&mut current));
                cur_len = 0;
                if max_lines > 0 && lines.len() >= max_lines {
                    return lines;
                }
            }
            current.push(ch);
            cur_len += 1;
        }
        lines.push(current);
        if max_lines > 0 && lines.len() >= max_lines {
            return lines;
        }
    }
    lines
}

/// Truncates a string to at most `max_chars` characters, adding `...` if shortened.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return String::from(s);
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_widgets_fit_within_window_and_dont_overlap_titlebar() {
        let win = Rect::from_xywh(0, TITLEBAR_H, WIDTH as i32, HEIGHT as i32 - TITLEBAR_H);
        let rects = [
            search_rect(),
            btn_new_rect(),
            btn_edit_toggle_rect(),
            sidebar_panel_rect(),
            header_card_rect(),
            vars_card_rect(),
            template_card_rect(),
            preview_card_rect(),
            status_bar_rect(),
        ];
        for r in rects {
            assert_eq!(r.intersect(win), r, "rect {:?} exceeds client area", r);
        }
        for i in 0..6 {
            let t = filter_tab_rect(i);
            assert_eq!(t.intersect(win), t);
            if i + 1 < 6 {
                assert!(t.right < filter_tab_rect(i + 1).left);
            }
        }
        for slot in 0..SIDEBAR_ROWS {
            let row = snippet_row_rect(slot);
            assert_eq!(row.intersect(sidebar_panel_rect()), row);
            assert!(row.bottom < page_prev_rect().top);
        }
    }

    #[test]
    fn hit_test_matches_second_snippet_row_and_copy_button() {
        let st = AppState::new(None);
        let row1 = snippet_row_rect(1);
        let cx = (row1.left + row1.right) / 2;
        let cy = (row1.top + row1.bottom) / 2;
        assert_eq!(hit_test(&st, cx, cy), Some(Hit::SnippetRow(1)));
        // Exact screen coordinate for QEMU interact_click:
        assert_eq!((WIN_X + cx, WIN_Y + cy), (225, 260));

        let copy = btn_copy_expanded_rect();
        assert_eq!(
            hit_test(&st, copy.left + 10, copy.top + 10),
            Some(Hit::BtnCopyExpanded)
        );
        assert_eq!(
            hit_test(&st, var_field_rect(0).left + 5, var_field_rect(0).top + 5),
            Some(Hit::VarField(0))
        );
    }

    #[test]
    fn wrap_mono_lines_respects_columns_and_newlines() {
        let wrapped = wrap_mono_lines("alpha beta gamma\nsecond", 10, 5);
        assert_eq!(wrapped.len(), 3);
        assert_eq!(wrapped[0], "alpha beta");
        assert_eq!(wrapped[1], " gamma");
        assert_eq!(wrapped[2], "second");
        assert_eq!(truncate_chars("short", 10), "short");
        assert_eq!(truncate_chars("very long snippet title", 10), "very lo...");
        assert!(workspace_rect().contains_point(var_label_pos(0).0, var_label_pos(0).1));
        assert!(workspace_rect().contains_point(preview_body_rect().left + 1, preview_body_rect().top + 1));
    }
}
