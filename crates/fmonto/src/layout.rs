//! Pure integer window geometry and hit-testing for `fmonto` Ontology & AI Agent Memory Explorer.
//! Every control rectangle is strictly in-bounds `(0..WIN_W, 32..WIN_H)` and pairwise disjoint.

use gui_core::Rect;

pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 36;
pub const WIN_W: i32 = 920;
pub const WIN_H: i32 = 620;

pub const VISIBLE_ROWS: usize = 14;
pub const FILTER_TAB_COUNT: usize = 4;
pub const INSPECTOR_TAB_COUNT: usize = 3;

pub const LEFT_PANE_RECT: Rect = Rect::from_xywh(14, 112, 568, 472);
pub const RIGHT_PANE_RECT: Rect = Rect::from_xywh(592, 112, 314, 472);
pub const STATUS_RECT: Rect = Rect::from_xywh(14, 590, 892, 28);

/// Reserved root `NID_APP_CTL` (`id=1`) semantic command controller rect in the titlebar band
/// (strictly in-bounds and disjoint from caption buttons and Row 1 controls).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(14, 4, 820, 24);

// Row 1: Action toolbar (y = 38..68)
pub const fn btn_seed_demo() -> Rect {
    Rect::from_xywh(14, 38, 92, 30)
}
pub const fn btn_remember() -> Rect {
    Rect::from_xywh(112, 38, 106, 30)
}
pub const fn btn_reach() -> Rect {
    Rect::from_xywh(224, 38, 76, 30)
}
pub const fn btn_verify() -> Rect {
    Rect::from_xywh(306, 38, 76, 30)
}
pub const fn btn_export() -> Rect {
    Rect::from_xywh(388, 38, 86, 30)
}
pub const fn btn_reopen() -> Rect {
    Rect::from_xywh(480, 38, 76, 30)
}
pub const fn stat_commit_rect() -> Rect {
    Rect::from_xywh(568, 38, 108, 30)
}
pub const fn stat_facts_rect() -> Rect {
    Rect::from_xywh(682, 38, 110, 30)
}
pub const fn stat_storage_rect() -> Rect {
    Rect::from_xywh(798, 38, 108, 30)
}

// Row 2: Filter tabs + Search bar (y = 74..104)
pub const fn filter_tab_rect(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(14, 74, 86, 30),
        1 => Rect::from_xywh(104, 74, 86, 30),
        2 => Rect::from_xywh(194, 74, 86, 30),
        _ => Rect::from_xywh(284, 74, 96, 30),
    }
}
pub const fn search_input_rect() -> Rect {
    Rect::from_xywh(390, 74, 344, 30)
}
pub const fn btn_match_mode() -> Rect {
    Rect::from_xywh(740, 74, 92, 30)
}
pub const fn btn_clear_search() -> Rect {
    Rect::from_xywh(838, 74, 68, 30)
}

// Left Pane: scroll header + pagination + 14 visible fact rows
pub const fn left_header_rect() -> Rect {
    Rect::from_xywh(14, 112, 568, 28)
}
pub const fn facts_scroll_rect() -> Rect {
    Rect::from_xywh(16, 114, 442, 24)
}
pub const fn btn_prev_page() -> Rect {
    Rect::from_xywh(464, 114, 54, 24)
}
pub const fn btn_next_page() -> Rect {
    Rect::from_xywh(524, 114, 54, 24)
}
pub const fn fact_row_rect(i: usize) -> Rect {
    Rect::from_xywh(18, 144 + (i as i32) * 31, 560, 29)
}

// Right Pane: inspector tabs + selected fact card + body + passphrase + bottom action buttons
pub const fn inspector_tab_rect(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(592, 112, 102, 28),
        1 => Rect::from_xywh(698, 112, 102, 28),
        _ => Rect::from_xywh(804, 112, 102, 28),
    }
}
pub const fn selected_card_rect() -> Rect {
    Rect::from_xywh(596, 146, 306, 88)
}
pub const fn inspector_body_rect() -> Rect {
    Rect::from_xywh(596, 240, 306, 298)
}
pub const fn inspector_scroll_rect() -> Rect {
    Rect::from_xywh(596, 240, 306, 264)
}
pub const fn passphrase_input_rect() -> Rect {
    Rect::from_xywh(596, 508, 306, 30)
}
pub const fn btn_insp_primary() -> Rect {
    Rect::from_xywh(596, 546, 150, 30)
}
pub const fn btn_insp_secondary() -> Rect {
    Rect::from_xywh(752, 546, 150, 30)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    SeedDemo,
    Remember,
    Reach,
    Verify,
    Export,
    Reopen,
    FilterTab(usize),
    SearchInput,
    MatchMode,
    ClearSearch,
    PrevPage,
    NextPage,
    FactRow(usize),
    InspectorTab(usize),
    InspPrimary,
    InspSecondary,
}

pub fn hit_ui(x: i32, y: i32, visible_row_count: usize) -> Option<UiTarget> {
    if btn_seed_demo().contains_point(x, y) {
        return Some(UiTarget::SeedDemo);
    }
    if btn_remember().contains_point(x, y) {
        return Some(UiTarget::Remember);
    }
    if btn_reach().contains_point(x, y) {
        return Some(UiTarget::Reach);
    }
    if btn_verify().contains_point(x, y) {
        return Some(UiTarget::Verify);
    }
    if btn_export().contains_point(x, y) {
        return Some(UiTarget::Export);
    }
    if btn_reopen().contains_point(x, y) {
        return Some(UiTarget::Reopen);
    }
    for i in 0..FILTER_TAB_COUNT {
        if filter_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::FilterTab(i));
        }
    }
    if search_input_rect().contains_point(x, y) {
        return Some(UiTarget::SearchInput);
    }
    if btn_match_mode().contains_point(x, y) {
        return Some(UiTarget::MatchMode);
    }
    if btn_clear_search().contains_point(x, y) {
        return Some(UiTarget::ClearSearch);
    }
    if btn_prev_page().contains_point(x, y) {
        return Some(UiTarget::PrevPage);
    }
    if btn_next_page().contains_point(x, y) {
        return Some(UiTarget::NextPage);
    }
    let rows = visible_row_count.min(VISIBLE_ROWS);
    for i in 0..rows {
        if fact_row_rect(i).contains_point(x, y) {
            return Some(UiTarget::FactRow(i));
        }
    }
    for i in 0..INSPECTOR_TAB_COUNT {
        if inspector_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::InspectorTab(i));
        }
    }
    if btn_insp_primary().contains_point(x, y) {
        return Some(UiTarget::InspPrimary);
    }
    if btn_insp_secondary().contains_point(x, y) {
        return Some(UiTarget::InspSecondary);
    }
    None
}
