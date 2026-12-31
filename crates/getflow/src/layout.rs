//! Pure integer layout geometry and hit-testing for GetFlow.
//! Shared by both the bare-metal renderer (`ui.rs`) and host unit tests.

#![deny(clippy::float_arithmetic)]

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 560;
#[cfg_attr(target_os = "none", allow(dead_code))]
pub const TITLEBAR_H: i32 = 32;

pub const QUEUE_VISIBLE_ROWS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Row 1 toolbar
    FetchLive,
    TogglePause,
    StepTick,
    VerifySha,
    MoveUp,
    MoveDown,
    RemoveItem,
    CycleSpeedCap,
    CycleConns,
    SaveQueue,

    // Row 2 URL & search bar
    UrlInput,
    AddUrl,
    PasteUrl,
    CyclePresetUrl,
    SearchInput,

    // Sidebar
    FilterTab(usize),
    StartAll,
    PauseAll,

    // Queue table
    QueueRow(usize),
    QueueScrollUp,
    QueueScrollDown,

    // Inspector header
    InspectorTab(usize),
    CyclePriority,

    // Inspector Tab 2 (SHA-256)
    CopySha,
    ExpectedShaInput,
    PasteSha,
    VerifyShaBtn,
    PinExpectedSha,
    ClearExpectedSha,

    // Inspector Tab 3 (Details)
    CopyUrl,
}

// --- Root App Control (Semantic v3 NID_APP_CTL) ---
pub fn rect_app_control() -> Rect { Rect::from_xywh(0, 0, WIDTH as i32, TITLEBAR_H) }

// --- Row 1 Action Toolbar ---
pub fn rect_fetch_live() -> Rect { Rect::from_xywh(10, 38, 92, 28) }
pub fn rect_toggle_pause() -> Rect { Rect::from_xywh(108, 38, 76, 28) }
pub fn rect_step_tick() -> Rect { Rect::from_xywh(190, 38, 72, 28) }
pub fn rect_verify_sha() -> Rect { Rect::from_xywh(268, 38, 90, 28) }
pub fn rect_move_up() -> Rect { Rect::from_xywh(364, 38, 32, 28) }
pub fn rect_move_down() -> Rect { Rect::from_xywh(400, 38, 34, 28) }
pub fn rect_remove_item() -> Rect { Rect::from_xywh(440, 38, 72, 28) }
pub fn rect_speed_cap() -> Rect { Rect::from_xywh(528, 38, 108, 28) }
pub fn rect_conns() -> Rect { Rect::from_xywh(642, 38, 86, 28) }
pub fn rect_save_queue() -> Rect { Rect::from_xywh(734, 38, 76, 28) }

// --- Row 2 Quick URL & Queue Search Bar ---
pub fn rect_url_badge() -> Rect { Rect::from_xywh(10, 72, 38, 26) }
pub fn rect_url_input() -> Rect { Rect::from_xywh(52, 72, 386, 26) }
pub fn rect_add_url() -> Rect { Rect::from_xywh(442, 72, 80, 26) }
pub fn rect_paste_url() -> Rect { Rect::from_xywh(526, 72, 52, 26) }
pub fn rect_preset_url() -> Rect { Rect::from_xywh(582, 72, 56, 26) }
pub fn rect_search_input() -> Rect { Rect::from_xywh(646, 72, 164, 26) }

// --- Left Sidebar ---
pub fn rect_sidebar() -> Rect { Rect::from_xywh(10, 106, 152, 422) }
pub fn rect_filter_tab(idx: usize) -> Rect {
    Rect::from_xywh(16, 132 + (idx as i32) * 32, 140, 28)
}
pub fn rect_session_stats_box() -> Rect { Rect::from_xywh(16, 326, 140, 132) }
pub fn rect_start_all() -> Rect { Rect::from_xywh(16, 466, 140, 26) }
pub fn rect_pause_all() -> Rect { Rect::from_xywh(16, 496, 140, 26) }

// --- Upper Panel: Download Queue Table ---
pub fn rect_queue_panel() -> Rect { Rect::from_xywh(170, 106, 640, 218) }
pub fn rect_queue_header() -> Rect { Rect::from_xywh(171, 107, 638, 23) }
pub fn rect_queue_row(vis_idx: usize) -> Rect {
    Rect::from_xywh(172, 132 + (vis_idx as i32) * 31, 616, 30)
}
pub fn rect_queue_scroll_up() -> Rect { Rect::from_xywh(790, 132, 18, 22) }
pub fn rect_queue_scroll_down() -> Rect { Rect::from_xywh(790, 296, 18, 22) }

// --- Lower Panel: Aria2 Inspector ---
pub fn rect_inspector_panel() -> Rect { Rect::from_xywh(170, 332, 640, 196) }
pub fn rect_inspector_tab(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(176, 336, 98, 24),
        1 => Rect::from_xywh(278, 336, 84, 24),
        2 => Rect::from_xywh(366, 336, 78, 24),
        _ => Rect::from_xywh(448, 336, 74, 24),
    }
}
pub fn rect_inspector_title() -> Rect { Rect::from_xywh(528, 336, 180, 24) }
pub fn rect_cycle_priority() -> Rect { Rect::from_xywh(714, 336, 90, 24) }

// Inspector Tab 0: Speed Chart
pub fn rect_chart_box() -> Rect { Rect::from_xywh(178, 370, 444, 148) }
pub fn rect_chart_plot() -> Rect { Rect::from_xywh(236, 388, 378, 112) }
pub fn rect_telemetry_box() -> Rect { Rect::from_xywh(628, 370, 174, 148) }

// Inspector Tab 1: Segments
pub fn rect_piece_map() -> Rect { Rect::from_xywh(178, 386, 624, 14) }
pub fn rect_segments_grid() -> Rect { Rect::from_xywh(178, 406, 624, 116) }
pub fn rect_segment_card(slot: usize, cols: usize) -> Rect {
    let col = (slot % cols) as i32;
    let row = (slot / cols) as i32;
    let total_w = 624;
    let gap_x = 8;
    let card_w = (total_w - gap_x * (cols as i32 - 1)) / (cols as i32);
    let card_h = if cols == 4 { 26 } else { 26 };
    let gap_y = 4;
    let x = 178 + col * (card_w + gap_x);
    let y = 406 + row * (card_h + gap_y);
    Rect::from_xywh(x, y, card_w, card_h)
}

// Inspector Tab 2: SHA-256
pub fn rect_computed_sha_box() -> Rect { Rect::from_xywh(216, 394, 526, 26) }
pub fn rect_copy_sha_btn() -> Rect { Rect::from_xywh(748, 394, 54, 26) }
pub fn rect_expected_sha_input() -> Rect { Rect::from_xywh(216, 426, 526, 26) }
pub fn rect_paste_sha_btn() -> Rect { Rect::from_xywh(748, 426, 54, 26) }
pub fn rect_verify_sha_btn() -> Rect { Rect::from_xywh(178, 464, 128, 28) }
pub fn rect_pin_sha_btn() -> Rect { Rect::from_xywh(312, 464, 120, 28) }
pub fn rect_clear_sha_btn() -> Rect { Rect::from_xywh(438, 464, 92, 28) }
pub fn rect_sha_badge() -> Rect { Rect::from_xywh(538, 464, 264, 28) }

// Inspector Tab 3: Details & Log
pub fn rect_details_meta() -> Rect { Rect::from_xywh(178, 370, 540, 60) }
pub fn rect_copy_url_btn() -> Rect { Rect::from_xywh(724, 370, 78, 22) }
pub fn rect_log_box() -> Rect { Rect::from_xywh(178, 434, 624, 84) }

// Status Bar
pub fn rect_status_bar() -> Rect { Rect::from_xywh(0, 532, WIDTH as i32, 28) }
pub fn rect_status_msg() -> Rect { Rect::from_xywh(8, 534, 628, 24) }
pub fn rect_status_persist() -> Rect { Rect::from_xywh(640, 534, 172, 24) }

/// Deterministic hit-testing across all interactive regions.
pub fn hit_test(
    x: i32,
    y: i32,
    inspector_tab: usize,
    visible_queue_rows: usize,
) -> Option<HitTarget> {
    // Row 1 toolbar
    if rect_fetch_live().contains_point(x, y) { return Some(HitTarget::FetchLive); }
    if rect_toggle_pause().contains_point(x, y) { return Some(HitTarget::TogglePause); }
    if rect_step_tick().contains_point(x, y) { return Some(HitTarget::StepTick); }
    if rect_verify_sha().contains_point(x, y) { return Some(HitTarget::VerifySha); }
    if rect_move_up().contains_point(x, y) { return Some(HitTarget::MoveUp); }
    if rect_move_down().contains_point(x, y) { return Some(HitTarget::MoveDown); }
    if rect_remove_item().contains_point(x, y) { return Some(HitTarget::RemoveItem); }
    if rect_speed_cap().contains_point(x, y) { return Some(HitTarget::CycleSpeedCap); }
    if rect_conns().contains_point(x, y) { return Some(HitTarget::CycleConns); }
    if rect_save_queue().contains_point(x, y) { return Some(HitTarget::SaveQueue); }

    // Row 2 URL & search bar
    if rect_url_input().contains_point(x, y) { return Some(HitTarget::UrlInput); }
    if rect_add_url().contains_point(x, y) { return Some(HitTarget::AddUrl); }
    if rect_paste_url().contains_point(x, y) { return Some(HitTarget::PasteUrl); }
    if rect_preset_url().contains_point(x, y) { return Some(HitTarget::CyclePresetUrl); }
    if rect_search_input().contains_point(x, y) { return Some(HitTarget::SearchInput); }

    // Sidebar
    for i in 0..5 {
        if rect_filter_tab(i).contains_point(x, y) {
            return Some(HitTarget::FilterTab(i));
        }
    }
    if rect_start_all().contains_point(x, y) { return Some(HitTarget::StartAll); }
    if rect_pause_all().contains_point(x, y) { return Some(HitTarget::PauseAll); }

    // Queue table scroll & rows
    if rect_queue_scroll_up().contains_point(x, y) { return Some(HitTarget::QueueScrollUp); }
    if rect_queue_scroll_down().contains_point(x, y) { return Some(HitTarget::QueueScrollDown); }
    let rows = visible_queue_rows.min(QUEUE_VISIBLE_ROWS);
    for i in 0..rows {
        if rect_queue_row(i).contains_point(x, y) {
            return Some(HitTarget::QueueRow(i));
        }
    }

    // Inspector header
    for i in 0..4 {
        if rect_inspector_tab(i).contains_point(x, y) {
            return Some(HitTarget::InspectorTab(i));
        }
    }
    if rect_cycle_priority().contains_point(x, y) { return Some(HitTarget::CyclePriority); }

    // Inspector tab-specific controls
    match inspector_tab {
        2 => {
            if rect_copy_sha_btn().contains_point(x, y) { return Some(HitTarget::CopySha); }
            if rect_expected_sha_input().contains_point(x, y) { return Some(HitTarget::ExpectedShaInput); }
            if rect_paste_sha_btn().contains_point(x, y) { return Some(HitTarget::PasteSha); }
            if rect_verify_sha_btn().contains_point(x, y) { return Some(HitTarget::VerifyShaBtn); }
            if rect_pin_sha_btn().contains_point(x, y) { return Some(HitTarget::PinExpectedSha); }
            if rect_clear_sha_btn().contains_point(x, y) { return Some(HitTarget::ClearExpectedSha); }
        }
        3 => {
            if rect_copy_url_btn().contains_point(x, y) { return Some(HitTarget::CopyUrl); }
        }
        _ => {}
    }

    None
}
