//! LogScope — Deterministic pure-integer `880 x 580` at `(68, 46)` layout shared
//! by `ui.rs` (rendering + hit-testing) and `semantic.rs` (OS-native semantic UI).
//! Every semantic rectangle is strictly inside `0..880 x 32..580` and pairwise disjoint.

use gui_core::Rect;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const FILTER_BAR_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, 66);
pub const TIMELINE_PANEL_RECT: Rect = Rect::from_xywh(0, 134, WIN_W, 100);
pub const LOG_PANE_RECT: Rect = Rect::from_xywh(0, 234, 578, 320);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(578, 234, WIN_W - 578, 320);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const HIST_BUCKETS: usize = 16;
pub const VISIBLE_LOG_ROWS: usize = 12;
pub const SERVICE_SLOT_COUNT: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    PathInput,
    LoadLog,
    SaveSession,
    ReloadDemo,
    ExportCsv,
    ExportMd,
    ExportJsonl,
    NextError,
    ToggleBookmark,
    BookmarksOnly,
    ResetFilters,

    // Filter Bar
    SearchInput,
    ClearSearch,
    SevAll,
    SevLevel(usize), // 0=FATAL, 1=ERROR, 2=WARN, 3=INFO, 4=DEBUG
    SvcAll,
    SvcSlot(usize), // 0..5
    ClearBucket,

    // Timeline Histogram
    Bucket(usize), // 0..16

    // Log Table
    LogRow(usize), // 0..12
    ScrollUp,
    ScrollDown,

    // Inspector
    TabFields,
    TabRaw,
    PrevError,
    NextBookmark,
}

// ============================================================================
// Row 0: Reserved Root Command/Action Controller in Titlebar (`y = 4..28`)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, WIN_W - 88, 24) }

// ============================================================================
// Row 1: Top Action & File Toolbar (`y = 37..63`, `h = 26`)
// ============================================================================

pub fn path_input_rect() -> Rect { Rect::from_xywh(8, 37, 186, 26) }
pub fn load_log_rect() -> Rect { Rect::from_xywh(198, 37, 50, 26) }
pub fn save_session_rect() -> Rect { Rect::from_xywh(252, 37, 64, 26) }
pub fn reload_demo_rect() -> Rect { Rect::from_xywh(320, 37, 52, 26) }

pub fn export_csv_rect() -> Rect { Rect::from_xywh(384, 37, 48, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(436, 37, 72, 26) }
pub fn export_jsonl_rect() -> Rect { Rect::from_xywh(512, 37, 58, 26) }

pub fn next_error_rect() -> Rect { Rect::from_xywh(582, 37, 88, 26) }
pub fn toggle_bookmark_rect() -> Rect { Rect::from_xywh(674, 37, 76, 26) }
pub fn bookmarks_only_rect() -> Rect { Rect::from_xywh(754, 37, 64, 26) }
pub fn reset_filters_rect() -> Rect { Rect::from_xywh(822, 37, 50, 26) }

// ============================================================================
// Row 2: Search + Severity Pills + Service Pills (`y = 68..134`)
// ============================================================================

pub fn search_input_rect() -> Rect { Rect::from_xywh(8, 73, 296, 26) }
pub fn clear_search_rect() -> Rect { Rect::from_xywh(308, 73, 44, 26) }

pub fn sev_all_rect() -> Rect { Rect::from_xywh(362, 73, 78, 26) }
pub fn sev_pill_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(444, 73, 80, 26),
        1 => Rect::from_xywh(528, 73, 84, 26),
        2 => Rect::from_xywh(616, 73, 84, 26),
        3 => Rect::from_xywh(704, 73, 82, 26),
        _ => Rect::from_xywh(790, 73, 82, 26),
    }
}

pub fn svc_all_rect() -> Rect { Rect::from_xywh(64, 104, 56, 24) }
pub fn svc_pill_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(124, 104, 94, 24),
        1 => Rect::from_xywh(222, 104, 74, 24),
        2 => Rect::from_xywh(300, 104, 80, 24),
        3 => Rect::from_xywh(384, 104, 74, 24),
        _ => Rect::from_xywh(462, 104, 74, 24),
    }
}
pub fn format_summary_rect() -> Rect { Rect::from_xywh(544, 104, 228, 24) }
pub fn clear_bucket_rect() -> Rect { Rect::from_xywh(778, 104, 94, 24) }

// ============================================================================
// Row 3: Anomaly KPI Strip + 16-Bucket Stacked Severity Histogram (`y = 134..234`)
// ============================================================================

pub fn kpi_burst_rect() -> Rect { Rect::from_xywh(8, 139, 139, 42) }
pub fn kpi_service_rect() -> Rect { Rect::from_xywh(151, 139, 141, 42) }
pub fn kpi_latency_rect() -> Rect { Rect::from_xywh(8, 185, 139, 42) }
pub fn kpi_errrate_rect() -> Rect { Rect::from_xywh(151, 185, 141, 42) }

pub fn hist_card_rect() -> Rect { Rect::from_xywh(300, 139, 572, 88) }

pub fn bucket_rect(idx: usize) -> Rect {
    let i = idx.min(HIST_BUCKETS - 1) as i32;
    Rect::from_xywh(308 + i * 35, 158, 31, 56)
}

// ============================================================================
// Row 4a: Left Log Stream Table (`x = 0..578, y = 234..554`)
// ============================================================================

pub fn log_header_rect() -> Rect { Rect::from_xywh(6, 236, 566, 22) }

pub fn log_row_rect(row: usize) -> Rect {
    let r = row.min(VISIBLE_LOG_ROWS - 1) as i32;
    Rect::from_xywh(6, 260 + r * 24, 548, 23)
}

pub fn scroll_up_rect() -> Rect { Rect::from_xywh(558, 260, 16, 24) }
pub fn scroll_track_rect() -> Rect { Rect::from_xywh(558, 288, 16, 232) }
pub fn scroll_down_rect() -> Rect { Rect::from_xywh(558, 524, 16, 24) }

// Log table column bounds (absolute X inside each row `x = 6..554`)
pub const COL_MARK_X: i32 = 10;
pub const COL_MARK_W: i32 = 24;
pub const COL_TIME_X: i32 = 36;
pub const COL_TIME_W: i32 = 82;
pub const COL_LVL_X: i32 = 120;
pub const COL_LVL_W: i32 = 42;
pub const COL_SVC_X: i32 = 166;
pub const COL_SVC_W: i32 = 72;
pub const COL_LAT_X: i32 = 242;
pub const COL_LAT_W: i32 = 48;
pub const COL_MSG_X: i32 = 294;
pub const COL_MSG_W: i32 = 256;

// ============================================================================
// Row 4b: Right Structured Field Inspector (`x = 578..880, y = 234..554`)
// ============================================================================

pub fn inspector_header_rect() -> Rect { Rect::from_xywh(586, 236, 286, 28) }
pub fn inspector_summary_rect() -> Rect { Rect::from_xywh(586, 268, 286, 50) }

pub fn tab_fields_rect() -> Rect { Rect::from_xywh(586, 322, 92, 22) }
pub fn tab_raw_rect() -> Rect { Rect::from_xywh(682, 322, 92, 22) }
pub fn prev_error_rect() -> Rect { Rect::from_xywh(778, 322, 46, 22) }
pub fn next_bookmark_rect() -> Rect { Rect::from_xywh(828, 322, 44, 22) }

pub fn inspector_body_rect() -> Rect { Rect::from_xywh(586, 348, 286, 200) }

// ============================================================================
// Pointer Hit Testing (strictly aligned with semantic rects)
// ============================================================================

pub fn hit_ui(x: i32, y: i32, visible_rows: usize) -> Option<UiTarget> {
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
    if load_log_rect().contains_point(x, y) { return Some(UiTarget::LoadLog); }
    if save_session_rect().contains_point(x, y) { return Some(UiTarget::SaveSession); }
    if reload_demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if export_jsonl_rect().contains_point(x, y) { return Some(UiTarget::ExportJsonl); }
    if next_error_rect().contains_point(x, y) { return Some(UiTarget::NextError); }
    if toggle_bookmark_rect().contains_point(x, y) { return Some(UiTarget::ToggleBookmark); }
    if bookmarks_only_rect().contains_point(x, y) { return Some(UiTarget::BookmarksOnly); }
    if reset_filters_rect().contains_point(x, y) { return Some(UiTarget::ResetFilters); }

    if search_input_rect().contains_point(x, y) { return Some(UiTarget::SearchInput); }
    if clear_search_rect().contains_point(x, y) { return Some(UiTarget::ClearSearch); }
    if sev_all_rect().contains_point(x, y) { return Some(UiTarget::SevAll); }
    for i in 0..5 {
        if sev_pill_rect(i).contains_point(x, y) {
            return Some(UiTarget::SevLevel(i));
        }
    }

    if svc_all_rect().contains_point(x, y) { return Some(UiTarget::SvcAll); }
    for i in 0..SERVICE_SLOT_COUNT {
        if svc_pill_rect(i).contains_point(x, y) {
            return Some(UiTarget::SvcSlot(i));
        }
    }
    if clear_bucket_rect().contains_point(x, y) { return Some(UiTarget::ClearBucket); }

    for i in 0..HIST_BUCKETS {
        if bucket_rect(i).contains_point(x, y) {
            return Some(UiTarget::Bucket(i));
        }
    }

    let rows = visible_rows.min(VISIBLE_LOG_ROWS);
    for r in 0..rows {
        if log_row_rect(r).contains_point(x, y) {
            return Some(UiTarget::LogRow(r));
        }
    }
    if scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ScrollUp); }
    if scroll_down_rect().contains_point(x, y) { return Some(UiTarget::ScrollDown); }

    if tab_fields_rect().contains_point(x, y) { return Some(UiTarget::TabFields); }
    if tab_raw_rect().contains_point(x, y) { return Some(UiTarget::TabRaw); }
    if prev_error_rect().contains_point(x, y) { return Some(UiTarget::PrevError); }
    if next_bookmark_rect().contains_point(x, y) { return Some(UiTarget::NextBookmark); }

    None
}
