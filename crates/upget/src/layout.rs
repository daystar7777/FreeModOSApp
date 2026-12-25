//! Integer pixel geometry and hit-testing for UpGet (`900x600` at `(60, 44)`, zero-float).

#![deny(clippy::float_arithmetic)]

use gui_core::Rect;

use crate::engine::VISIBLE_LIST_ROWS;

pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;
pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;

pub const HEADER_BAR: Rect = Rect::from_xywh(0, 32, WIN_W, 38);
pub const LEFT_PANE: Rect = Rect::from_xywh(12, 74, 332, 494);
pub const STATUS_BAR: Rect = Rect::from_xywh(0, 572, WIN_W, 28);

// Top bar category pills (5)
pub const CAT_PILLS: [Rect; 5] = [
    Rect::from_xywh(12, 38, 70, 26),
    Rect::from_xywh(86, 38, 78, 26),
    Rect::from_xywh(168, 38, 76, 26),
    Rect::from_xywh(248, 38, 86, 26),
    Rect::from_xywh(338, 38, 86, 26),
];

// Quick runtime jump pills (Node, Python, Mesa)
pub const RUNTIME_JUMP_PILLS: [Rect; 3] = [
    Rect::from_xywh(444, 38, 66, 26),
    Rect::from_xywh(514, 38, 74, 26),
    Rect::from_xywh(592, 38, 66, 26),
];

pub const BTN_REFRESH: Rect = Rect::from_xywh(714, 38, 82, 26);
pub const BTN_CLEAR_LOG: Rect = Rect::from_xywh(802, 38, 86, 26);

// Left pane controls
pub const SEARCH_INPUT: Rect = Rect::from_xywh(16, 78, 272, 26);
pub const BTN_CLEAR_SEARCH: Rect = Rect::from_xywh(292, 78, 48, 26);

pub const TIER_PILLS: [Rect; 4] = [
    Rect::from_xywh(16, 108, 66, 22),
    Rect::from_xywh(86, 108, 78, 22),
    Rect::from_xywh(168, 108, 76, 22),
    Rect::from_xywh(248, 108, 92, 22),
];

pub const LIST_AREA: Rect = Rect::from_xywh(16, 136, 324, 396);
pub const LIST_ROW_PITCH: i32 = 44;
pub const LIST_ROW_H: i32 = 40;

pub const BTN_LIST_FIRST: Rect = Rect::from_xywh(16, 538, 52, 24);
pub const BTN_LIST_PREV: Rect = Rect::from_xywh(72, 538, 58, 24);
pub const LIST_PAGE_LABEL: Rect = Rect::from_xywh(134, 538, 88, 24);
pub const BTN_LIST_NEXT: Rect = Rect::from_xywh(226, 538, 58, 24);
pub const BTN_LIST_LAST: Rect = Rect::from_xywh(288, 538, 52, 24);

// Right pane cards
pub const DETAIL_HEADER_CARD: Rect = Rect::from_xywh(354, 76, 534, 82);
pub const BTN_RECIPE_PREV: Rect = Rect::from_xywh(766, 82, 56, 22);
pub const BTN_RECIPE_NEXT: Rect = Rect::from_xywh(826, 82, 56, 22);

pub const DETAIL_SOURCE_CARD: Rect = Rect::from_xywh(354, 164, 534, 122);
pub const BTN_INSTALL_DEP: Rect = Rect::from_xywh(708, 224, 172, 24);
pub const LOCAL_PATH_INPUT: Rect = Rect::from_xywh(416, 254, 360, 26);
pub const BTN_RESET_LOCAL_HINT: Rect = Rect::from_xywh(782, 254, 98, 26);

pub const DETAIL_ACTION_CARD: Rect = Rect::from_xywh(354, 292, 534, 108);
pub const CHK_CONSENT: Rect = Rect::from_xywh(364, 298, 516, 26);
pub const BTN_INSTALL_OFFICIAL: Rect = Rect::from_xywh(364, 330, 292, 30);
pub const BTN_INSTALL_LOCAL: Rect = Rect::from_xywh(664, 330, 216, 30);
pub const BTN_LAUNCH: Rect = Rect::from_xywh(364, 366, 154, 28);
pub const BTN_VERIFY: Rect = Rect::from_xywh(524, 366, 98, 28);
pub const BTN_REMOVE: Rect = Rect::from_xywh(628, 366, 102, 28);
pub const BTN_COPY_URL: Rect = Rect::from_xywh(736, 366, 144, 28);

pub const DETAIL_LOG_CARD: Rect = Rect::from_xywh(354, 406, 534, 158);
pub const PROGRESS_BAR_RECT: Rect = Rect::from_xywh(364, 430, 514, 14);
pub const LOG_VIEW_RECT: Rect = Rect::from_xywh(364, 450, 514, 108);

pub const fn list_row_rect(row: usize) -> Rect {
    Rect::from_xywh(
        LIST_AREA.left,
        LIST_AREA.top + (row as i32) * LIST_ROW_PITCH,
        LIST_AREA.width(),
        LIST_ROW_H,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    CategoryTab(usize),
    RuntimeJump(usize),
    Refresh,
    ClearLog,
    SearchInput,
    ClearSearch,
    TierFilter(usize),
    ListRow(usize),
    ListFirst,
    ListPrev,
    ListNext,
    ListLast,
    RecipePrev,
    RecipeNext,
    InstallDep,
    LocalPathInput,
    ResetLocalHint,
    ConsentCheckbox,
    InstallOfficial,
    InstallLocal,
    Launch,
    Verify,
    Remove,
    CopyUrl,
}

pub fn hit_test(x: i32, y: i32, visible_rows: usize) -> Option<HitTarget> {
    for (i, r) in CAT_PILLS.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(HitTarget::CategoryTab(i));
        }
    }
    for (i, r) in RUNTIME_JUMP_PILLS.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(HitTarget::RuntimeJump(i));
        }
    }
    if BTN_REFRESH.contains_point(x, y) {
        return Some(HitTarget::Refresh);
    }
    if BTN_CLEAR_LOG.contains_point(x, y) {
        return Some(HitTarget::ClearLog);
    }
    if SEARCH_INPUT.contains_point(x, y) {
        return Some(HitTarget::SearchInput);
    }
    if BTN_CLEAR_SEARCH.contains_point(x, y) {
        return Some(HitTarget::ClearSearch);
    }
    for (i, r) in TIER_PILLS.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(HitTarget::TierFilter(i));
        }
    }
    let rows = visible_rows.min(VISIBLE_LIST_ROWS);
    for row in 0..rows {
        if list_row_rect(row).contains_point(x, y) {
            return Some(HitTarget::ListRow(row));
        }
    }
    if BTN_LIST_FIRST.contains_point(x, y) {
        return Some(HitTarget::ListFirst);
    }
    if BTN_LIST_PREV.contains_point(x, y) {
        return Some(HitTarget::ListPrev);
    }
    if BTN_LIST_NEXT.contains_point(x, y) {
        return Some(HitTarget::ListNext);
    }
    if BTN_LIST_LAST.contains_point(x, y) {
        return Some(HitTarget::ListLast);
    }
    if BTN_RECIPE_PREV.contains_point(x, y) {
        return Some(HitTarget::RecipePrev);
    }
    if BTN_RECIPE_NEXT.contains_point(x, y) {
        return Some(HitTarget::RecipeNext);
    }
    if BTN_INSTALL_DEP.contains_point(x, y) {
        return Some(HitTarget::InstallDep);
    }
    if LOCAL_PATH_INPUT.contains_point(x, y) {
        return Some(HitTarget::LocalPathInput);
    }
    if BTN_RESET_LOCAL_HINT.contains_point(x, y) {
        return Some(HitTarget::ResetLocalHint);
    }
    if CHK_CONSENT.contains_point(x, y) {
        return Some(HitTarget::ConsentCheckbox);
    }
    if BTN_INSTALL_OFFICIAL.contains_point(x, y) {
        return Some(HitTarget::InstallOfficial);
    }
    if BTN_INSTALL_LOCAL.contains_point(x, y) {
        return Some(HitTarget::InstallLocal);
    }
    if BTN_LAUNCH.contains_point(x, y) {
        return Some(HitTarget::Launch);
    }
    if BTN_VERIFY.contains_point(x, y) {
        return Some(HitTarget::Verify);
    }
    if BTN_REMOVE.contains_point(x, y) {
        return Some(HitTarget::Remove);
    }
    if BTN_COPY_URL.contains_point(x, y) {
        return Some(HitTarget::CopyUrl);
    }
    None
}
