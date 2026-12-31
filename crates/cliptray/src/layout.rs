#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! Deterministic pixel layout and hit-testing for ClipTray (820x560 window).
//! Compiles on both host (`cargo test`) and FreeModOS (`target_os = "none"`).

use gui_core::Rect;

use crate::engine::{FilterTab, TransformKind};

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_ROWS: usize = 7;
pub const PREVIEW_VISIBLE_LINES: usize = 11;
pub const PREVIEW_MAX_COLS: usize = 39;

// Reserved root Command/Action Controller rect (titlebar band, non-overlapping)
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H);

// Top toolbar (y = 32..80)
pub const TOOLBAR_RECT: Rect = Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, 80);
pub const SEARCH_BOX: Rect = Rect::from_xywh(14, 40, 380, 32);
pub const SEARCH_CLEAR_BTN: Rect = Rect::from_xywh(366, 44, 24, 24);
pub const BTN_POLL: Rect = Rect::from_xywh(404, 40, 102, 32);
pub const BTN_CAPTURE: Rect = Rect::from_xywh(514, 40, 92, 32);
pub const BTN_NEW: Rect = Rect::from_xywh(614, 40, 92, 32);
pub const BTN_CLEAR: Rect = Rect::from_xywh(714, 40, 92, 32);

// Filter & Sort bar (y = 80..114)
pub const FILTER_BAR: Rect = Rect::new(1, 80, WIN_W as i32 - 1, 114);
pub const COUNT_LABEL_RECT: Rect = Rect::new(472, 85, 668, 109);
pub const BTN_SORT: Rect = Rect::from_xywh(676, 85, 130, 24);

// Split workspace (y = 114..528)
pub const LIST_PANEL: Rect = Rect::new(14, 122, 444, 520);
pub const LIST_SCROLLBAR: Rect = Rect::new(432, 130, 441, 512);
pub const DETAIL_PANEL: Rect = Rect::new(454, 122, 806, 520);

// Inspector widgets inside right pane (x = 464..796, w = 332)
pub const INSPECTOR_BADGES: Rect = Rect::new(464, 130, 796, 152);
pub const INSPECTOR_META: Rect = Rect::new(464, 154, 796, 172);
pub const PREVIEW_BOX: Rect = Rect::new(464, 176, 796, 396);
pub const PREVIEW_UP_BTN: Rect = Rect::from_xywh(774, 180, 18, 18);
pub const PREVIEW_DN_BTN: Rect = Rect::from_xywh(774, 374, 18, 18);

pub const BTN_XFORM_TRIM: Rect = Rect::from_xywh(464, 404, 56, 30);
pub const BTN_XFORM_UPPER: Rect = Rect::from_xywh(526, 404, 64, 30);
pub const BTN_XFORM_LOWER: Rect = Rect::from_xywh(596, 404, 62, 30);
pub const BTN_XFORM_1LINE: Rect = Rect::from_xywh(664, 404, 68, 30);
pub const BTN_EDIT: Rect = Rect::from_xywh(738, 404, 58, 30);

pub const BTN_COPY: Rect = Rect::from_xywh(464, 442, 168, 36);
pub const BTN_PIN: Rect = Rect::from_xywh(640, 442, 74, 36);
pub const BTN_DELETE: Rect = Rect::from_xywh(722, 442, 74, 36);
pub const SHORTCUT_STRIP: Rect = Rect::new(464, 488, 796, 512);

// Compose widgets inside right pane (when composing/editing)
pub const COMPOSE_BOX: Rect = Rect::new(464, 174, 796, 400);
pub const COMPOSE_PIN_CHECK: Rect = Rect::from_xywh(464, 408, 172, 26);
pub const BTN_COMPOSE_SAVE_COPY: Rect = Rect::from_xywh(464, 442, 140, 36);
pub const BTN_COMPOSE_SAVE: Rect = Rect::from_xywh(612, 442, 92, 36);
pub const BTN_COMPOSE_CANCEL: Rect = Rect::from_xywh(712, 442, 84, 36);

// Bottom status bar (y = 528..559)
pub const STATUS_BAR: Rect = Rect::new(1, 528, WIN_W as i32 - 1, WIN_H as i32 - 1);
pub const STATUS_LEFT_RECT: Rect = Rect::new(1, 528, 536, WIN_H as i32 - 1);
pub const STATUS_RIGHT_RECT: Rect = Rect::new(536, 528, WIN_W as i32 - 1, WIN_H as i32 - 1);

pub const fn tab_rect(tab: FilterTab) -> Rect {
    match tab {
        FilterTab::All => Rect::from_xywh(14, 85, 76, 24),
        FilterTab::Pinned => Rect::from_xywh(96, 85, 92, 24),
        FilterTab::Code => Rect::from_xywh(194, 85, 62, 24),
        FilterTab::Urls => Rect::from_xywh(262, 85, 62, 24),
        FilterTab::Commands => Rect::from_xywh(330, 85, 66, 24),
        FilterTab::Text => Rect::from_xywh(402, 85, 62, 24),
    }
}

pub const fn row_rect(slot: usize) -> Rect {
    Rect::from_xywh(20, 133 + (slot as i32) * 54, 408, 50)
}

pub const fn row_pin_rect(slot: usize) -> Rect {
    let r = row_rect(slot);
    Rect::from_xywh(r.right - 30, r.top + 11, 26, 28)
}

pub const fn transform_rect(kind: TransformKind) -> Rect {
    match kind {
        TransformKind::Trim => BTN_XFORM_TRIM,
        TransformKind::Upper => BTN_XFORM_UPPER,
        TransformKind::Lower => BTN_XFORM_LOWER,
        TransformKind::SingleLine => BTN_XFORM_1LINE,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    SearchClear,
    SearchBox,
    TogglePoll,
    CaptureNow,
    NewClip,
    ClearHistory,
    FilterTab(FilterTab),
    CycleSort,
    ListScrollbar,
    RowPin(usize),
    Row(usize),
    PreviewUp,
    PreviewDown,
    Transform(TransformKind),
    EditSelected,
    CopySelected,
    PinSelected,
    DeleteSelected,
    ComposeBox,
    ComposePinToggle,
    ComposeSaveCopy,
    ComposeSave,
    ComposeCancel,
}

pub fn hit_test(
    x: i32,
    y: i32,
    has_query: bool,
    visible_row_count: usize,
    composing: bool,
    has_selected: bool,
    preview_scrollable: bool,
) -> Option<HitTarget> {
    if has_query && SEARCH_CLEAR_BTN.contains_point(x, y) {
        return Some(HitTarget::SearchClear);
    }
    if SEARCH_BOX.contains_point(x, y) {
        return Some(HitTarget::SearchBox);
    }
    if BTN_POLL.contains_point(x, y) {
        return Some(HitTarget::TogglePoll);
    }
    if BTN_CAPTURE.contains_point(x, y) {
        return Some(HitTarget::CaptureNow);
    }
    if BTN_NEW.contains_point(x, y) {
        return Some(HitTarget::NewClip);
    }
    if BTN_CLEAR.contains_point(x, y) {
        return Some(HitTarget::ClearHistory);
    }
    for tab in FilterTab::ALL {
        if tab_rect(tab).contains_point(x, y) {
            return Some(HitTarget::FilterTab(tab));
        }
    }
    if BTN_SORT.contains_point(x, y) {
        return Some(HitTarget::CycleSort);
    }
    if LIST_SCROLLBAR.contains_point(x, y) {
        return Some(HitTarget::ListScrollbar);
    }
    for slot in 0..visible_row_count.min(VISIBLE_ROWS) {
        if row_pin_rect(slot).contains_point(x, y) {
            return Some(HitTarget::RowPin(slot));
        }
        if row_rect(slot).contains_point(x, y) {
            return Some(HitTarget::Row(slot));
        }
    }

    if composing {
        if COMPOSE_BOX.contains_point(x, y) {
            return Some(HitTarget::ComposeBox);
        }
        if COMPOSE_PIN_CHECK.contains_point(x, y) {
            return Some(HitTarget::ComposePinToggle);
        }
        if BTN_COMPOSE_SAVE_COPY.contains_point(x, y) {
            return Some(HitTarget::ComposeSaveCopy);
        }
        if BTN_COMPOSE_SAVE.contains_point(x, y) {
            return Some(HitTarget::ComposeSave);
        }
        if BTN_COMPOSE_CANCEL.contains_point(x, y) {
            return Some(HitTarget::ComposeCancel);
        }
    } else if has_selected {
        if preview_scrollable && PREVIEW_UP_BTN.contains_point(x, y) {
            return Some(HitTarget::PreviewUp);
        }
        if preview_scrollable && PREVIEW_DN_BTN.contains_point(x, y) {
            return Some(HitTarget::PreviewDown);
        }
        for kind in [
            TransformKind::Trim,
            TransformKind::Upper,
            TransformKind::Lower,
            TransformKind::SingleLine,
        ] {
            if transform_rect(kind).contains_point(x, y) {
                return Some(HitTarget::Transform(kind));
            }
        }
        if BTN_EDIT.contains_point(x, y) {
            return Some(HitTarget::EditSelected);
        }
        if BTN_COPY.contains_point(x, y) {
            return Some(HitTarget::CopySelected);
        }
        if BTN_PIN.contains_point(x, y) {
            return Some(HitTarget::PinSelected);
        }
        if BTN_DELETE.contains_point(x, y) {
            return Some(HitTarget::DeleteSelected);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_controls_fit_inside_window_and_do_not_overlap() {
        let win = Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);
        let top_controls = [
            SEARCH_BOX,
            BTN_POLL,
            BTN_CAPTURE,
            BTN_NEW,
            BTN_CLEAR,
            BTN_SORT,
            tab_rect(FilterTab::All),
            tab_rect(FilterTab::Pinned),
            tab_rect(FilterTab::Code),
            tab_rect(FilterTab::Urls),
            tab_rect(FilterTab::Commands),
            tab_rect(FilterTab::Text),
            LIST_PANEL,
            DETAIL_PANEL,
            STATUS_BAR,
        ];
        for (i, &r) in top_controls.iter().enumerate() {
            assert_eq!(r.intersect(win), r, "rect #{i} out of bounds: {r:?}");
            for (j, &o) in top_controls.iter().enumerate().skip(i + 1) {
                assert!(r.intersect(o).is_empty(), "overlap between #{i} and #{j}: {r:?} vs {o:?}");
            }
        }

        let inspector_buttons = [
            BTN_XFORM_TRIM,
            BTN_XFORM_UPPER,
            BTN_XFORM_LOWER,
            BTN_XFORM_1LINE,
            BTN_EDIT,
            BTN_COPY,
            BTN_PIN,
            BTN_DELETE,
        ];
        for (i, &r) in inspector_buttons.iter().enumerate() {
            assert_eq!(r.intersect(DETAIL_PANEL), r);
            for (j, &o) in inspector_buttons.iter().enumerate().skip(i + 1) {
                assert!(r.intersect(o).is_empty(), "inspector overlap #{i} vs #{j}");
            }
        }

        for slot in 0..VISIBLE_ROWS {
            let r = row_rect(slot);
            assert_eq!(r.intersect(LIST_PANEL), r);
            assert_eq!(row_pin_rect(slot).intersect(r), row_pin_rect(slot));
        }
    }

    #[test]
    fn hit_test_resolves_toolbar_tabs_rows_and_copy_button() {
        assert_eq!(
            hit_test(548, 460, false, 7, false, true, false),
            Some(HitTarget::CopySelected)
        );
        assert_eq!(
            hit_test(139, 97, false, 7, false, true, false),
            Some(HitTarget::FilterTab(FilterTab::Pinned))
        );
        let pin0 = row_pin_rect(0);
        assert_eq!(
            hit_test(pin0.left + 5, pin0.top + 5, false, 7, false, true, false),
            Some(HitTarget::RowPin(0))
        );
        assert_eq!(
            hit_test(60, row_rect(2).top + 20, false, 7, false, true, false),
            Some(HitTarget::Row(2))
        );
        assert_eq!(
            hit_test(378, 56, true, 7, false, true, false),
            Some(HitTarget::SearchClear)
        );
        assert_eq!(
            hit_test(378, 56, false, 7, false, true, false),
            Some(HitTarget::SearchBox)
        );
    }
}
