//! Deterministic integer layout & hit-testing geometry for Batch Renamer (820x560).
//! Shared by both host unit tests and bare-metal FreeModOS `uitk` rendering.

use crate::engine::{ApplyScope, CaseMode, NumberPos, PresetKind};
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_ROWS: usize = 12;
pub const ROW_H: i32 = 28;

pub const fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputField {
    Path,
    Find,
    Replace,
    Prefix,
    Suffix,
}

impl InputField {
    pub const fn next(self) -> Self {
        match self {
            Self::Path => Self::Find,
            Self::Find => Self::Replace,
            Self::Replace => Self::Prefix,
            Self::Prefix => Self::Suffix,
            Self::Suffix => Self::Path,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Path => Self::Suffix,
            Self::Find => Self::Path,
            Self::Replace => Self::Find,
            Self::Prefix => Self::Replace,
            Self::Suffix => Self::Prefix,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    NavSamples,
    NavHome,
    NavUp,
    Input(InputField),
    BtnRefresh,
    BtnResetLab,
    Preset(PresetKind),
    ToggleMatchCase,
    ToggleWildcards,
    Case(CaseMode),
    Scope(ApplyScope),
    NumPos(NumberPos),
    NumStartDec,
    NumStartInc,
    NumPadDec,
    NumPadInc,
    ToggleIncludeDirs,
    ToggleSelectAll,
    FilterAll,
    FilterChanged,
    ToggleSort,
    RowCheck(usize),
    RowBody(usize),
    BtnUndo,
    BtnApply,
}

pub struct Layout {
    // Top bar
    pub topbar: Rect,
    pub nav_samples: Rect,
    pub nav_home: Rect,
    pub nav_up: Rect,
    pub input_path: Rect,
    pub btn_refresh: Rect,
    pub btn_reset_lab: Rect,

    // Left panel (rules)
    pub left_panel: Rect,
    pub presets: [Rect; 4],
    pub input_find: Rect,
    pub input_replace: Rect,
    pub toggle_match_case: Rect,
    pub toggle_wildcards: Rect,
    pub input_prefix: Rect,
    pub input_suffix: Rect,
    pub case_btns: [Rect; 6],
    pub scope_btns: [Rect; 3],
    pub num_pos_btns: [Rect; 3],
    pub num_start_dec: Rect,
    pub num_start_val: Rect,
    pub num_start_inc: Rect,
    pub num_pad_dec: Rect,
    pub num_pad_val: Rect,
    pub num_pad_inc: Rect,
    pub toggle_include_dirs: Rect,

    // Right panel (preview table)
    pub right_panel: Rect,
    pub preview_header: Rect,
    pub select_all_box: Rect,
    pub summary_badge_area: Rect,
    pub filter_all: Rect,
    pub filter_changed: Rect,
    pub sort_btn: Rect,
    pub table_cols: Rect,
    pub table_body: Rect,
    pub scrollbar_track: Rect,
    pub preview_footer: Rect,

    // Bottom bar
    pub bottom_bar: Rect,
    pub status_area: Rect,
    pub btn_undo: Rect,
    pub btn_apply: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        let w = WIN_W as i32;
        let h = WIN_H as i32;

        // Top nav bar: y = 32..74
        let topbar = Rect::new(1, TITLEBAR_H, w - 1, 74);
        let nav_samples = Rect::from_xywh(12, 40, 74, 26);
        let nav_home = Rect::from_xywh(92, 40, 56, 26);
        let nav_up = Rect::from_xywh(154, 40, 36, 26);
        let input_path = Rect::from_xywh(198, 40, 436, 26);
        let btn_refresh = Rect::from_xywh(642, 40, 74, 26);
        let btn_reset_lab = Rect::from_xywh(722, 40, 86, 26);

        // Left panel: x = 10..286, y = 80..506 (276 x 426)
        let left_panel = Rect::new(10, 80, 286, 506);
        let lx = 22;
        let lw = 252; // 22..274

        let presets = [
            Rect::from_xywh(lx, 102, 123, 21),
            Rect::from_xywh(lx + 129, 102, 123, 21),
            Rect::from_xywh(lx, 127, 123, 21),
            Rect::from_xywh(lx + 129, 127, 123, 21),
        ];

        let input_find = Rect::from_xywh(lx, 174, lw, 24);
        let input_replace = Rect::from_xywh(lx, 218, lw, 24);
        let toggle_match_case = Rect::from_xywh(lx, 248, 118, 20);
        let toggle_wildcards = Rect::from_xywh(lx + 124, 248, 128, 20);

        let input_prefix = Rect::from_xywh(lx, 292, 122, 24);
        let input_suffix = Rect::from_xywh(lx + 130, 292, 122, 24);

        // Case buttons: 2 rows x 3 cols (width 81 each, gap 4..5)
        let case_btns = [
            Rect::from_xywh(lx, 342, 81, 20),
            Rect::from_xywh(lx + 85, 342, 81, 20),
            Rect::from_xywh(lx + 170, 342, 82, 20),
            Rect::from_xywh(lx, 366, 81, 20),
            Rect::from_xywh(lx + 85, 366, 81, 20),
            Rect::from_xywh(lx + 170, 366, 82, 20),
        ];

        // Scope row: 3 pills right of "Scope" label (x = 76..274)
        let scope_btns = [
            Rect::from_xywh(76, 393, 62, 20),
            Rect::from_xywh(142, 393, 62, 20),
            Rect::from_xywh(208, 393, 66, 20),
        ];

        // Numbering mode: 3 pills right of "Number" label (x = 76..274)
        let num_pos_btns = [
            Rect::from_xywh(76, 426, 62, 20),
            Rect::from_xywh(142, 426, 62, 20),
            Rect::from_xywh(208, 426, 66, 20),
        ];

        // Start & Pad steppers (y = 452..474)
        let num_start_dec = Rect::from_xywh(64, 452, 22, 22);
        let num_start_val = Rect::from_xywh(88, 452, 34, 22);
        let num_start_inc = Rect::from_xywh(124, 452, 22, 22);

        let num_pad_dec = Rect::from_xywh(192, 452, 22, 22);
        let num_pad_val = Rect::from_xywh(216, 452, 34, 22);
        let num_pad_inc = Rect::from_xywh(252, 452, 22, 22);

        let toggle_include_dirs = Rect::from_xywh(lx, 480, lw, 20);

        // Right panel: x = 296..810, y = 80..506 (514 x 426)
        let right_panel = Rect::new(296, 80, w - 10, 506);
        let preview_header = Rect::new(297, 81, w - 11, 113);
        let select_all_box = Rect::from_xywh(302, 85, 24, 24);
        let summary_badge_area = Rect::new(332, 84, 644, 110);
        let filter_all = Rect::from_xywh(648, 86, 42, 22);
        let filter_changed = Rect::from_xywh(694, 86, 68, 22);
        let sort_btn = Rect::from_xywh(766, 86, 36, 22);

        let table_cols = Rect::new(297, 113, w - 11, 137);
        let table_body = Rect::new(297, 137, w - 20, 137 + VISIBLE_ROWS as i32 * ROW_H);
        let scrollbar_track = Rect::new(w - 19, 139, w - 13, 137 + VISIBLE_ROWS as i32 * ROW_H - 2);
        let preview_footer = Rect::new(297, 476, w - 11, 505);

        // Bottom bar: y = 512..559
        let bottom_bar = Rect::new(1, 512, w - 1, h - 1);
        let status_area = Rect::new(36, 518, 516, 552);
        let btn_undo = Rect::from_xywh(524, 521, 112, 28);
        let btn_apply = Rect::from_xywh(644, 521, 164, 28);

        Self {
            topbar,
            nav_samples,
            nav_home,
            nav_up,
            input_path,
            btn_refresh,
            btn_reset_lab,
            left_panel,
            presets,
            input_find,
            input_replace,
            toggle_match_case,
            toggle_wildcards,
            input_prefix,
            input_suffix,
            case_btns,
            scope_btns,
            num_pos_btns,
            num_start_dec,
            num_start_val,
            num_start_inc,
            num_pad_dec,
            num_pad_val,
            num_pad_inc,
            toggle_include_dirs,
            right_panel,
            preview_header,
            select_all_box,
            summary_badge_area,
            filter_all,
            filter_changed,
            sort_btn,
            table_cols,
            table_body,
            scrollbar_track,
            preview_footer,
            bottom_bar,
            status_area,
            btn_undo,
            btn_apply,
        }
    }

    pub const fn row_rect(&self, visible_idx: usize) -> Rect {
        let y = self.table_body.top + (visible_idx as i32) * ROW_H;
        Rect::new(self.table_body.left, y, self.table_body.right, y + ROW_H)
    }

    pub const fn row_check_rect(&self, visible_idx: usize) -> Rect {
        let y = self.table_body.top + (visible_idx as i32) * ROW_H;
        Rect::from_xywh(306, y + 6, 16, 16)
    }

    pub fn hit_test(&self, x: i32, y: i32, visible_row_count: usize) -> Option<Hit> {
        if self.nav_samples.contains_point(x, y) {
            return Some(Hit::NavSamples);
        }
        if self.nav_home.contains_point(x, y) {
            return Some(Hit::NavHome);
        }
        if self.nav_up.contains_point(x, y) {
            return Some(Hit::NavUp);
        }
        if self.input_path.contains_point(x, y) {
            return Some(Hit::Input(InputField::Path));
        }
        if self.btn_refresh.contains_point(x, y) {
            return Some(Hit::BtnRefresh);
        }
        if self.btn_reset_lab.contains_point(x, y) {
            return Some(Hit::BtnResetLab);
        }

        for (i, r) in self.presets.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Preset(PresetKind::ALL[i]));
            }
        }
        if self.input_find.contains_point(x, y) {
            return Some(Hit::Input(InputField::Find));
        }
        if self.input_replace.contains_point(x, y) {
            return Some(Hit::Input(InputField::Replace));
        }
        if self.toggle_match_case.contains_point(x, y) {
            return Some(Hit::ToggleMatchCase);
        }
        if self.toggle_wildcards.contains_point(x, y) {
            return Some(Hit::ToggleWildcards);
        }
        if self.input_prefix.contains_point(x, y) {
            return Some(Hit::Input(InputField::Prefix));
        }
        if self.input_suffix.contains_point(x, y) {
            return Some(Hit::Input(InputField::Suffix));
        }
        for (i, r) in self.case_btns.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Case(CaseMode::ALL[i]));
            }
        }
        for (i, r) in self.scope_btns.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Scope(ApplyScope::ALL[i]));
            }
        }
        for (i, r) in self.num_pos_btns.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::NumPos(NumberPos::ALL[i]));
            }
        }
        if self.num_start_dec.contains_point(x, y) {
            return Some(Hit::NumStartDec);
        }
        if self.num_start_inc.contains_point(x, y) {
            return Some(Hit::NumStartInc);
        }
        if self.num_pad_dec.contains_point(x, y) {
            return Some(Hit::NumPadDec);
        }
        if self.num_pad_inc.contains_point(x, y) {
            return Some(Hit::NumPadInc);
        }
        if self.toggle_include_dirs.contains_point(x, y) {
            return Some(Hit::ToggleIncludeDirs);
        }

        if self.select_all_box.contains_point(x, y) {
            return Some(Hit::ToggleSelectAll);
        }
        if self.filter_all.contains_point(x, y) {
            return Some(Hit::FilterAll);
        }
        if self.filter_changed.contains_point(x, y) {
            return Some(Hit::FilterChanged);
        }
        if self.sort_btn.contains_point(x, y) {
            return Some(Hit::ToggleSort);
        }

        if self.table_body.contains_point(x, y) {
            let rel = (y - self.table_body.top) / ROW_H;
            if rel >= 0 {
                let idx = rel as usize;
                if idx < visible_row_count.min(VISIBLE_ROWS) {
                    // Checkbox column hit zone
                    if x < 332 {
                        return Some(Hit::RowCheck(idx));
                    }
                    return Some(Hit::RowBody(idx));
                }
            }
        }

        if self.btn_undo.contains_point(x, y) {
            return Some(Hit::BtnUndo);
        }
        if self.btn_apply.contains_point(x, y) {
            return Some(Hit::BtnApply);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn all_controls_fit_inside_window_and_never_overlap() {
        let l = Layout::compute();
        let client = Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1);
        let controls = vec![
            (l.nav_samples, Hit::NavSamples),
            (l.nav_home, Hit::NavHome),
            (l.nav_up, Hit::NavUp),
            (l.input_path, Hit::Input(InputField::Path)),
            (l.btn_refresh, Hit::BtnRefresh),
            (l.btn_reset_lab, Hit::BtnResetLab),
            (l.presets[0], Hit::Preset(PresetKind::PhotoWeb)),
            (l.presets[1], Hit::Preset(PresetKind::Numbered)),
            (l.presets[2], Hit::Preset(PresetKind::DraftFinal)),
            (l.presets[3], Hit::Preset(PresetKind::Clear)),
            (l.input_find, Hit::Input(InputField::Find)),
            (l.input_replace, Hit::Input(InputField::Replace)),
            (l.toggle_match_case, Hit::ToggleMatchCase),
            (l.toggle_wildcards, Hit::ToggleWildcards),
            (l.input_prefix, Hit::Input(InputField::Prefix)),
            (l.input_suffix, Hit::Input(InputField::Suffix)),
            (l.case_btns[0], Hit::Case(CaseMode::Keep)),
            (l.case_btns[1], Hit::Case(CaseMode::Lower)),
            (l.case_btns[2], Hit::Case(CaseMode::Upper)),
            (l.case_btns[3], Hit::Case(CaseMode::Title)),
            (l.case_btns[4], Hit::Case(CaseMode::Snake)),
            (l.case_btns[5], Hit::Case(CaseMode::Kebab)),
            (l.scope_btns[0], Hit::Scope(ApplyScope::NameOnly)),
            (l.scope_btns[1], Hit::Scope(ApplyScope::NameAndExt)),
            (l.scope_btns[2], Hit::Scope(ApplyScope::ExtOnly)),
            (l.num_pos_btns[0], Hit::NumPos(NumberPos::Off)),
            (l.num_pos_btns[1], Hit::NumPos(NumberPos::Prefix)),
            (l.num_pos_btns[2], Hit::NumPos(NumberPos::Suffix)),
            (l.num_start_dec, Hit::NumStartDec),
            (l.num_start_inc, Hit::NumStartInc),
            (l.num_pad_dec, Hit::NumPadDec),
            (l.num_pad_inc, Hit::NumPadInc),
            (l.toggle_include_dirs, Hit::ToggleIncludeDirs),
            (l.select_all_box, Hit::ToggleSelectAll),
            (l.filter_all, Hit::FilterAll),
            (l.filter_changed, Hit::FilterChanged),
            (l.sort_btn, Hit::ToggleSort),
            (l.btn_undo, Hit::BtnUndo),
            (l.btn_apply, Hit::BtnApply),
        ];

        for (i, (r, expected_hit)) in controls.iter().enumerate() {
            assert!(!r.is_empty(), "control {i} is empty");
            assert_eq!(r.intersect(client), *r, "control {i} clips outside client");
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            assert_eq!(l.hit_test(cx, cy, 10), Some(*expected_hit));
            for (j, (other, _)) in controls.iter().enumerate().skip(i + 1) {
                assert!(
                    r.intersect(*other).is_empty(),
                    "control {i} ({r:?}) overlaps control {j} ({other:?})"
                );
            }
        }

        // Verify table row checkbox and body hit zones
        let rc = l.row_check_rect(2);
        assert_eq!(l.hit_test(rc.left + 4, rc.top + 4, 10), Some(Hit::RowCheck(2)));
        let rr = l.row_rect(2);
        assert_eq!(l.hit_test(400, rr.top + 8, 10), Some(Hit::RowBody(2)));
        assert_eq!(l.hit_test(400, rr.top + 8, 2), None);

        // Verify exact QEMU interact_click target for Preset(Numbered)
        let p1 = l.presets[1];
        let local_cx = (p1.left + p1.right) / 2;
        let local_cy = (p1.top + p1.bottom) / 2;
        assert_eq!(l.hit_test(local_cx, local_cy, 10), Some(Hit::Preset(PresetKind::Numbered)));
        assert_eq!((WIN_X + local_cx, WIN_Y + local_cy), (302, 167));

        // Verify summary badge area fits cleanly inside preview_header and doesn't overlap controls
        assert_eq!(l.summary_badge_area.intersect(l.preview_header), l.summary_badge_area);
        assert!(l.summary_badge_area.intersect(l.select_all_box).is_empty());
        assert!(l.summary_badge_area.intersect(l.filter_all).is_empty());

        // Verify Tab / Shift+Tab focus ring round-trip
        let fields = [
            InputField::Path,
            InputField::Find,
            InputField::Replace,
            InputField::Prefix,
            InputField::Suffix,
        ];
        for f in fields {
            assert_eq!(f.next().prev(), f);
            assert_eq!(f.prev().next(), f);
        }
    }
}
