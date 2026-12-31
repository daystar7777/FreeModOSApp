//! Pure window geometry and pointer hit-testing for QuickFind (`840x560` at `(90, 55)`).

use crate::engine::Scope;
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 560;

/// Reserved titlebar rect for `NID_APP_CTL` (`id=1`), strictly in-bounds.
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, 420, 32);
pub const HEADING_TITLE_RECT: Rect = Rect::from_xywh(428, 4, 340, 24);

pub const ROW_H: i32 = 36;
pub const VISIBLE_ROWS: usize = 10;
pub const PRESET_ROW_H: i32 = 24;
pub const VISIBLE_PRESETS: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorTab {
    Preview,
    Queries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    SearchInput,
    ClearBtn,
    ReindexBtn,
    ScopeTab(Scope),
    SizeFilterBtn,
    SortBtn,
    ModeBtn,
    ResultRow(usize),
    ActionOpen,
    ActionCopy,
    ActionPin,
    InspectorTabBtn(InspectorTab),
    PresetQueryRow(usize),
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub search_input: Rect,
    pub clear_btn: Rect,
    pub reindex_btn: Rect,
    pub scope_tabs: [(Scope, Rect); 6],
    pub size_btn: Rect,
    pub sort_btn: Rect,
    pub mode_btn: Rect,
    pub results_panel: Rect,
    pub results_header: Rect,
    pub result_rows: [Rect; VISIBLE_ROWS],
    pub scrollbar_track: Rect,
    pub inspector_panel: Rect,
    pub inspector_header: Rect,
    pub action_open: Rect,
    pub action_copy: Rect,
    pub action_pin: Rect,
    pub meta_card: Rect,
    pub preview_card: Rect,
    pub tab_preview: Rect,
    pub tab_queries: Rect,
    pub preview_body: Rect,
    pub preset_rows: [Rect; VISIBLE_PRESETS],
    pub status_bar: Rect,
}

impl Layout {
    pub fn compute() -> Self {
        let search_input = Rect::from_xywh(14, 42, 616, 38);
        let clear_btn = Rect::from_xywh(638, 44, 66, 34);
        let reindex_btn = Rect::from_xywh(712, 44, 114, 34);

        // Scope filter tabs across left of toolbar row (y = 88..116)
        let tab_specs: [(Scope, i32, i32); 6] = [
            (Scope::All, 14, 58),
            (Scope::Apps, 78, 66),
            (Scope::Docs, 150, 66),
            (Scope::Code, 222, 66),
            (Scope::Media, 294, 72),
            (Scope::Pinned, 372, 76),
        ];
        let scope_tabs = core::array::from_fn(|i| {
            let (s, x, w) = tab_specs[i];
            (s, Rect::from_xywh(x, 88, w, 28))
        });

        let size_btn = Rect::from_xywh(464, 88, 96, 28);
        let sort_btn = Rect::from_xywh(566, 88, 124, 28);
        let mode_btn = Rect::from_xywh(696, 88, 130, 28);

        // Main split pane (y = 124..524, h = 400)
        let results_panel = Rect::from_xywh(14, 124, 504, 400);
        let results_header = Rect::from_xywh(15, 125, 502, 28);
        let result_rows =
            core::array::from_fn(|i| Rect::from_xywh(18, 156 + (i as i32) * ROW_H, 488, ROW_H - 2));
        let scrollbar_track = Rect::from_xywh(509, 156, 5, 360);

        let inspector_panel = Rect::from_xywh(526, 124, 300, 400);
        let inspector_header = Rect::from_xywh(534, 132, 284, 54);
        let action_open = Rect::from_xywh(534, 192, 92, 30);
        let action_copy = Rect::from_xywh(632, 192, 92, 30);
        let action_pin = Rect::from_xywh(730, 192, 88, 30);

        let meta_card = Rect::from_xywh(534, 230, 284, 74);
        let preview_card = Rect::from_xywh(534, 312, 284, 204);
        let tab_preview = Rect::from_xywh(540, 318, 86, 22);
        let tab_queries = Rect::from_xywh(632, 318, 86, 22);
        let preview_body = Rect::from_xywh(540, 344, 272, 166);
        let preset_rows = core::array::from_fn(|i| {
            Rect::from_xywh(542, 346 + (i as i32) * PRESET_ROW_H, 268, PRESET_ROW_H - 2)
        });

        let status_bar = Rect::from_xywh(1, 530, (WIN_W as i32) - 2, 29);

        Self {
            search_input,
            clear_btn,
            reindex_btn,
            scope_tabs,
            size_btn,
            sort_btn,
            mode_btn,
            results_panel,
            results_header,
            result_rows,
            scrollbar_track,
            inspector_panel,
            inspector_header,
            action_open,
            action_copy,
            action_pin,
            meta_card,
            preview_card,
            tab_preview,
            tab_queries,
            preview_body,
            preset_rows,
            status_bar,
        }
    }

    pub fn preview_info_rect(&self) -> Rect {
        Rect::from_xywh(self.preview_body.left, self.preview_body.top, self.preview_body.width(), 20)
    }

    pub fn preview_snippet_rect(&self) -> Rect {
        Rect::from_xywh(
            self.preview_body.left,
            self.preview_body.top + 22,
            self.preview_body.width(),
            (self.preview_body.height() - 22).max(16),
        )
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        visible_result_count: usize,
        inspector_tab: InspectorTab,
        visible_preset_count: usize,
    ) -> Option<Hit> {
        if self.search_input.contains_point(x, y) {
            return Some(Hit::SearchInput);
        }
        if self.clear_btn.contains_point(x, y) {
            return Some(Hit::ClearBtn);
        }
        if self.reindex_btn.contains_point(x, y) {
            return Some(Hit::ReindexBtn);
        }
        for &(scope, rect) in &self.scope_tabs {
            if rect.contains_point(x, y) {
                return Some(Hit::ScopeTab(scope));
            }
        }
        if self.size_btn.contains_point(x, y) {
            return Some(Hit::SizeFilterBtn);
        }
        if self.sort_btn.contains_point(x, y) {
            return Some(Hit::SortBtn);
        }
        if self.mode_btn.contains_point(x, y) {
            return Some(Hit::ModeBtn);
        }
        if visible_result_count > 0 {
            if self.action_open.contains_point(x, y) {
                return Some(Hit::ActionOpen);
            }
            if self.action_copy.contains_point(x, y) {
                return Some(Hit::ActionCopy);
            }
            if self.action_pin.contains_point(x, y) {
                return Some(Hit::ActionPin);
            }
        }
        if self.tab_preview.contains_point(x, y) {
            return Some(Hit::InspectorTabBtn(InspectorTab::Preview));
        }
        if self.tab_queries.contains_point(x, y) {
            return Some(Hit::InspectorTabBtn(InspectorTab::Queries));
        }
        for (i, rect) in self
            .result_rows
            .iter()
            .enumerate()
            .take(visible_result_count.min(VISIBLE_ROWS))
        {
            if rect.contains_point(x, y) {
                return Some(Hit::ResultRow(i));
            }
        }
        if inspector_tab == InspectorTab::Queries {
            for (i, rect) in self
                .preset_rows
                .iter()
                .enumerate()
                .take(visible_preset_count.min(VISIBLE_PRESETS))
            {
                if rect.contains_point(x, y) {
                    return Some(Hit::PresetQueryRow(i));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_bounds_fit_cleanly_inside_window_and_1024x768() {
        assert!(WIN_X + (WIN_W as i32) <= 1024);
        assert!(WIN_Y + (WIN_H as i32) <= 768);
        let l = Layout::compute();
        let client = Rect::new(0, 32, WIN_W as i32, WIN_H as i32);
        for r in [
            l.search_input,
            l.clear_btn,
            l.reindex_btn,
            l.size_btn,
            l.sort_btn,
            l.mode_btn,
            l.results_panel,
            l.inspector_panel,
            l.action_open,
            l.action_copy,
            l.action_pin,
            l.preview_card,
            l.status_bar,
        ] {
            assert!(r.left >= client.left && r.right <= client.right, "{r:?}");
            assert!(r.top >= client.top && r.bottom <= client.bottom, "{r:?}");
        }
        // Panels do not overlap
        assert!(l.results_panel.right < l.inspector_panel.left);
        assert!(l.results_panel.bottom < l.status_bar.top);
    }

    #[test]
    fn hit_test_resolves_controls_rows_and_inspector_tabs() {
        let l = Layout::compute();
        assert_eq!(
            l.hit_test(100, 60, 5, InspectorTab::Preview, 6),
            Some(Hit::SearchInput)
        );
        assert_eq!(
            l.hit_test(110, 102, 5, InspectorTab::Preview, 6),
            Some(Hit::ScopeTab(Scope::Apps))
        );
        assert_eq!(
            l.hit_test(774, 207, 5, InspectorTab::Preview, 6),
            Some(Hit::ActionPin)
        );
        assert_eq!(
            l.hit_test(200, 170, 5, InspectorTab::Preview, 6),
            Some(Hit::ResultRow(0))
        );
        assert_eq!(
            l.hit_test(600, 360, 5, InspectorTab::Queries, 6),
            Some(Hit::PresetQueryRow(0))
        );
        assert_eq!(
            l.hit_test(600, 360, 5, InspectorTab::Preview, 6),
            None
        );
        // Hidden inspector action buttons must not respond when results are empty.
        assert_eq!(
            l.hit_test(774, 207, 0, InspectorTab::Preview, 6),
            None
        );
    }
}
