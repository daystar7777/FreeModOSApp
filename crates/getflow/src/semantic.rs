//! Cross-target OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router for GetFlow.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`)
//! with zero floating-point arithmetic.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    format_bytes, format_bytes_compact, format_eta, format_speed, format_speed_compact,
    normalize_hex, ChecksumState, DownloadStatus, FilterTab, FocusField, InspectorTab, QueueState,
};
use crate::layout::{self, QUEUE_VISIBLE_ROWS};

// ============================================================================
// Stable Semantic Node IDs (unique, non-zero, <= 96 total nodes per window)
// ============================================================================

// 10..29: Navigation Filter Tabs & Inspector Tabs
pub const NODE_FILTER_BASE: u32 = 10; // 10..=14 (All, Active, Queued, Paused, Completed)
pub const NODE_INSPECTOR_TAB_BASE: u32 = 20; // 20..=23 (SpeedChart, Segments, Checksum, Details)

// 30..59: Toolbar, URL Bar, Sidebar Batch, Queue Scroll, Inspector Actions
pub const NODE_BTN_FETCH_LIVE: u32 = 30;
pub const NODE_BTN_TOGGLE_PAUSE: u32 = 31;
pub const NODE_BTN_STEP_TICK: u32 = 32;
pub const NODE_BTN_VERIFY_SHA: u32 = 33;
pub const NODE_BTN_MOVE_UP: u32 = 34;
pub const NODE_BTN_MOVE_DOWN: u32 = 35;
pub const NODE_BTN_REMOVE: u32 = 36;
pub const NODE_BTN_SPEED_CAP: u32 = 37;
pub const NODE_BTN_CONNS: u32 = 38;
pub const NODE_BTN_SAVE: u32 = 39;

pub const NODE_BTN_ENQUEUE: u32 = 40;
pub const NODE_BTN_PASTE_URL: u32 = 41;
pub const NODE_BTN_PRESET_URL: u32 = 42;

pub const NODE_BTN_START_ALL: u32 = 43;
pub const NODE_BTN_PAUSE_ALL: u32 = 44;

pub const NODE_BTN_SCROLL_UP: u32 = 45;
pub const NODE_BTN_SCROLL_DOWN: u32 = 46;

pub const NODE_BTN_PRIORITY: u32 = 47;

// Inspector tab-specific buttons
pub const NODE_BTN_COPY_SHA: u32 = 50;
pub const NODE_BTN_PASTE_SHA: u32 = 51;
pub const NODE_BTN_VERIFY_SHA_PANEL: u32 = 52;
pub const NODE_BTN_PIN_SHA: u32 = 53;
pub const NODE_BTN_CLEAR_SHA: u32 = 54;
pub const NODE_BTN_COPY_URL: u32 = 55;

// 60..79: Textboxes / Inputs
pub const NODE_INPUT_URL: u32 = 60;
pub const NODE_INPUT_SEARCH: u32 = 61;
pub const NODE_INPUT_EXPECTED_SHA: u32 = 62;

// 80..119: Queue List & Visible Queue Rows
pub const NODE_QUEUE_LIST: u32 = 80;
pub const NODE_QUEUE_ROW_BASE: u32 = 81; // 81..=86 (6 visible rows)

// 120..139: Readouts, Telemetry, Inspector Output & Status Bar
pub const NODE_SESSION_STATS: u32 = 120;
pub const NODE_SELECTED_SUMMARY: u32 = 121;
pub const NODE_CHART_SUMMARY: u32 = 122;
pub const NODE_ITEM_TELEMETRY: u32 = 123;
pub const NODE_PIECE_MAP: u32 = 124;
pub const NODE_SEGMENTS_DETAIL: u32 = 125;
pub const NODE_COMPUTED_SHA: u32 = 126;
pub const NODE_SHA_STATUS: u32 = 127;
pub const NODE_DETAILS_META: u32 = 128;
pub const NODE_DETAILS_LOG: u32 = 129;
pub const NODE_STATUS_BAR: u32 = 130;
pub const NODE_PERSISTENCE: u32 = 131;

/// Bare-metal side effect requested by a semantic action (clipboard, storage, live HTTP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    FetchLive,
    VerifySha,
    SaveQueue,
    CopySha,
    PasteUrl,
    PasteSha,
    CopyUrl,
}

/// Builds the complete, deterministic, bounded window-local `SemanticTree` for `QueueState`.
pub fn build_semantic_tree(state: &QueueState) -> SemanticTree {
    let mut t = SemanticTree::new();
    let has_sel = state.selected_item().is_some();

    // --- Row 1 Action Toolbar ---
    let fetch_label = if state.fetching_live {
        "Fetching..."
    } else {
        "Fetch Live"
    };
    t.button(
        NODE_BTN_FETCH_LIVE,
        layout::rect_fetch_live(),
        fetch_label,
        has_sel && !state.fetching_live,
        state.fetching_live,
    );

    let pause_label = match state.selected_item().map(|i| i.status) {
        Some(DownloadStatus::Active) => "Pause",
        Some(DownloadStatus::Completed) => "Restart",
        _ => "Resume",
    };
    t.button(
        NODE_BTN_TOGGLE_PAUSE,
        layout::rect_toggle_pause(),
        pause_label,
        has_sel,
        false,
    );

    t.button(
        NODE_BTN_STEP_TICK,
        layout::rect_step_tick(),
        "Step +",
        !state.items.is_empty(),
        false,
    );

    t.button(
        NODE_BTN_VERIFY_SHA,
        layout::rect_verify_sha(),
        "Verify SHA",
        has_sel,
        false,
    );

    t.button(
        NODE_BTN_MOVE_UP,
        layout::rect_move_up(),
        "Move Up",
        has_sel,
        false,
    );

    t.button(
        NODE_BTN_MOVE_DOWN,
        layout::rect_move_down(),
        "Move Down",
        has_sel,
        false,
    );

    t.button(
        NODE_BTN_REMOVE,
        layout::rect_remove_item(),
        "Remove",
        has_sel,
        false,
    );

    let cap_label = format!("Speed {}", state.speed_limit.button_label());
    t.button(
        NODE_BTN_SPEED_CAP,
        layout::rect_speed_cap(),
        &cap_label,
        true,
        false,
    );

    let split_label = format!("Split Connections: {}", state.default_conns);
    t.button(
        NODE_BTN_CONNS,
        layout::rect_conns(),
        &split_label,
        true,
        false,
    );

    let save_label = if state.dirty {
        "Save Queue *"
    } else {
        "Save Queue"
    };
    t.button(
        NODE_BTN_SAVE,
        layout::rect_save_queue(),
        save_label,
        true,
        state.dirty,
    );

    // --- Row 2 Quick URL & Search Filter Bar ---
    t.textbox(
        NODE_INPUT_URL,
        layout::rect_url_input(),
        "Download URL",
        &state.url_input,
        state.focus == FocusField::UrlInput,
    );

    t.button(
        NODE_BTN_ENQUEUE,
        layout::rect_add_url(),
        "Enqueue URL",
        true,
        false,
    );

    t.button(
        NODE_BTN_PASTE_URL,
        layout::rect_paste_url(),
        "Paste URL",
        true,
        false,
    );

    t.button(
        NODE_BTN_PRESET_URL,
        layout::rect_preset_url(),
        "Cycle Preset URL",
        true,
        false,
    );

    t.textbox(
        NODE_INPUT_SEARCH,
        layout::rect_search_input(),
        "Queue Search Filter",
        &state.search_query,
        state.focus == FocusField::SearchInput,
    );

    // --- Left Sidebar: Filter Tabs + Session Stats + Start/Pause All ---
    let filters = [
        FilterTab::All,
        FilterTab::Active,
        FilterTab::Queued,
        FilterTab::Paused,
        FilterTab::Completed,
    ];
    for (idx, tab) in filters.iter().enumerate() {
        let label = format!("Filter: {} ({})", tab.label(), state.count_for_filter(*tab));
        t.tab(
            NODE_FILTER_BASE + idx as u32,
            layout::rect_filter_tab(idx),
            &label,
            state.filter == *tab,
            false,
        );
    }

    let agg_speed = state.aggregate_speed_bps();
    let agg_str = if agg_speed == 0 {
        String::from("0.00 MB/s")
    } else {
        format_speed(agg_speed)
    };
    let stats_val = format!(
        "{} | Peak {} | Active {}/{} | Done {}/{} | SHA OK {}",
        agg_str,
        format_speed_compact(state.global_peak_bps),
        state.count_for_filter(FilterTab::Active),
        state.items.len(),
        format_bytes_compact(state.total_downloaded_bytes()),
        format_bytes_compact(state.total_queue_bytes()),
        state.verified_count(),
    );
    t.panel(
        NODE_SESSION_STATS,
        layout::rect_session_stats_box(),
        "Session Stats",
        &stats_val,
    );

    t.button(
        NODE_BTN_START_ALL,
        layout::rect_start_all(),
        "Start All",
        !state.items.is_empty(),
        false,
    );
    t.button(
        NODE_BTN_PAUSE_ALL,
        layout::rect_pause_all(),
        "Pause All",
        state.count_for_filter(FilterTab::Active) > 0,
        false,
    );

    // --- Upper Panel: Download Queue Table ---
    let vis = state.visible_indices();
    let queue_val = if state.search_query.is_empty() {
        format!(
            "{} shown ({} total, {} active, {} done)",
            vis.len(),
            state.items.len(),
            state.count_for_filter(FilterTab::Active),
            state.count_for_filter(FilterTab::Completed)
        )
    } else {
        format!(
            "{} matches for '{}' ({} total)",
            vis.len(),
            state.search_query,
            state.items.len()
        )
    };
    t.list(
        NODE_QUEUE_LIST,
        layout::rect_queue_panel(),
        "Download Queue",
        &queue_val,
    );

    for row_slot in 0..QUEUE_VISIBLE_ROWS {
        let Some(&item_idx) = vis.get(state.queue_scroll + row_slot) else {
            break;
        };
        let item = &state.items[item_idx];
        let is_sel = state.selected_id == Some(item.id);
        let row_label = format!("#{} {}", item.id, item.name);
        let row_val = format!(
            "{}% | {}/{} | {} | {} | {}",
            item.percent(),
            format_bytes_compact(item.downloaded_bytes),
            format_bytes_compact(item.total_bytes),
            format_speed_compact(item.speed_bps),
            item.status.badge_label(item.checksum_state),
            item.priority.label(),
        );
        t.list_item(
            NODE_QUEUE_ROW_BASE + row_slot as u32,
            layout::rect_queue_row(row_slot),
            &row_label,
            &row_val,
            is_sel,
        );
    }

    let can_scroll_up = state.queue_scroll > 0;
    let can_scroll_down = state.queue_scroll + QUEUE_VISIBLE_ROWS < vis.len();
    t.button(
        NODE_BTN_SCROLL_UP,
        layout::rect_queue_scroll_up(),
        "Scroll Queue Up",
        can_scroll_up,
        false,
    );
    t.button(
        NODE_BTN_SCROLL_DOWN,
        layout::rect_queue_scroll_down(),
        "Scroll Queue Down",
        can_scroll_down,
        false,
    );

    // --- Lower Panel: Inspector Tabs & Content ---
    let insp_tabs = [
        InspectorTab::SpeedChart,
        InspectorTab::Segments,
        InspectorTab::Checksum,
        InspectorTab::Details,
    ];
    for (idx, tab) in insp_tabs.iter().enumerate() {
        t.tab(
            NODE_INSPECTOR_TAB_BASE + idx as u32,
            layout::rect_inspector_tab(idx),
            tab.label(),
            state.inspector_tab == *tab,
            false,
        );
    }

    if let Some(item) = state.selected_item() {
        let sel_summary = format!(
            "{} | {}% | {} | {} | {} splits | SHA {}",
            item.name,
            item.percent(),
            item.status.badge_label(item.checksum_state),
            format_speed_compact(item.speed_bps),
            item.connections,
            item.checksum_state.short_label(),
        );
        t.label_val(
            NODE_SELECTED_SUMMARY,
            layout::rect_inspector_title(),
            "Selected Download",
            &sel_summary,
        );

        let pri_label = format!("Priority: {}", item.priority.label());
        t.button(
            NODE_BTN_PRIORITY,
            layout::rect_cycle_priority(),
            &pri_label,
            true,
            false,
        );

        match state.inspector_tab {
            InspectorTab::SpeedChart => {
                let chart_val = format!(
                    "Aggregate {} (Peak {}) | Selected {} (Tick #{})",
                    agg_str,
                    format_speed_compact(state.global_peak_bps),
                    format_speed(item.speed_bps),
                    state.tick_counter
                );
                t.panel(
                    NODE_CHART_SUMMARY,
                    layout::rect_chart_box(),
                    "Throughput Chart",
                    &chart_val,
                );

                let tele_val = format!(
                    "Rate {} | Avg {} | Peak {} | ETA {} | Segs {} | SHA {}",
                    format_speed(item.speed_bps),
                    format_speed(item.avg_speed_bps()),
                    format_speed(item.peak_bps),
                    format_eta(item.remaining_bytes(), item.speed_bps),
                    item.segments.len(),
                    item.checksum_state.short_label(),
                );
                t.panel(
                    NODE_ITEM_TELEMETRY,
                    layout::rect_telemetry_box(),
                    "Item Telemetry",
                    &tele_val,
                );
            }
            InspectorTab::Segments => {
                let done_segs = item.segments.iter().filter(|s| s.is_done()).count();
                let map_val = format!(
                    "{}/{} segments complete ({} split workers)",
                    done_segs,
                    item.segments.len(),
                    item.connections
                );
                t.panel(
                    NODE_PIECE_MAP,
                    layout::rect_piece_map(),
                    "Multi-Connection Piece Map",
                    &map_val,
                );

                let mut seg_summary = String::new();
                for (i, seg) in item.segments.iter().take(8).enumerate() {
                    if i > 0 {
                        seg_summary.push(' ');
                    }
                    let st = if seg.is_done() {
                        "OK"
                    } else if seg.active {
                        "DL"
                    } else {
                        "--"
                    };
                    seg_summary.push_str(&format!("C{:02}:{}%({})", seg.id, seg.percent(), st));
                }
                t.label_val(
                    NODE_SEGMENTS_DETAIL,
                    layout::rect_segments_grid(),
                    "Segment Workers",
                    &seg_summary,
                );
            }
            InspectorTab::Checksum => {
                let comp_val = if item.computed_sha256.is_empty() {
                    "(not computed yet)"
                } else {
                    item.computed_sha256.as_str()
                };
                t.label_val(
                    NODE_COMPUTED_SHA,
                    layout::rect_computed_sha_box(),
                    "Computed SHA-256",
                    comp_val,
                );
                t.button(
                    NODE_BTN_COPY_SHA,
                    layout::rect_copy_sha_btn(),
                    "Copy SHA-256",
                    !item.computed_sha256.is_empty(),
                    false,
                );
                t.textbox(
                    NODE_INPUT_EXPECTED_SHA,
                    layout::rect_expected_sha_input(),
                    "Expected SHA-256",
                    &item.expected_sha256,
                    state.focus == FocusField::ExpectedSha,
                );
                t.button(
                    NODE_BTN_PASTE_SHA,
                    layout::rect_paste_sha_btn(),
                    "Paste Expected SHA-256",
                    true,
                    false,
                );
                t.button(
                    NODE_BTN_VERIFY_SHA_PANEL,
                    layout::rect_verify_sha_btn(),
                    "Verify Checksum",
                    true,
                    false,
                );
                t.button(
                    NODE_BTN_PIN_SHA,
                    layout::rect_pin_sha_btn(),
                    "Pin Expected SHA-256",
                    !item.computed_sha256.is_empty(),
                    false,
                );
                t.button(
                    NODE_BTN_CLEAR_SHA,
                    layout::rect_clear_sha_btn(),
                    "Clear Expected SHA-256",
                    !item.expected_sha256.is_empty(),
                    false,
                );
                t.label_val(
                    NODE_SHA_STATUS,
                    layout::rect_sha_badge(),
                    "Checksum Verification",
                    item.checksum_state.label(),
                );
            }
            InspectorTab::Details => {
                let http_str = if item.http_status > 0 {
                    format!("HTTP {}", item.http_status)
                } else {
                    String::from("Not fetched")
                };
                let meta_val = format!(
                    "{} | {} | {} / {} ({}%) | {}",
                    http_str,
                    item.url,
                    format_bytes(item.downloaded_bytes),
                    format_bytes(item.total_bytes),
                    item.percent(),
                    item.save_path,
                );
                t.label_val(
                    NODE_DETAILS_META,
                    layout::rect_details_meta(),
                    "Transfer Details",
                    &meta_val,
                );
                t.button(
                    NODE_BTN_COPY_URL,
                    layout::rect_copy_url_btn(),
                    "Copy Download URL",
                    !item.url.is_empty(),
                    false,
                );
                let log_val = if item.logs.is_empty() {
                    String::from("(no activity log entries)")
                } else {
                    let start = item.logs.len().saturating_sub(2);
                    item.logs[start..].join(" | ")
                };
                t.panel(
                    NODE_DETAILS_LOG,
                    layout::rect_log_box(),
                    "Activity Log",
                    &log_val,
                );
            }
        }
    } else {
        t.label_val(
            NODE_SELECTED_SUMMARY,
            layout::rect_inspector_title(),
            "Selected Download",
            "None selected",
        );
    }

    // --- Status Bar ---
    t.label_val(
        NODE_STATUS_BAR,
        layout::rect_status_msg(),
        "Status",
        &state.status_msg,
    );
    let persist_val = if state.dirty {
        "Queue: Unsaved * (Ctrl+S)"
    } else {
        "Queue: Persisted"
    };
    t.label_val(
        NODE_PERSISTENCE,
        layout::rect_status_persist(),
        "Persistence",
        persist_val,
    );

    t
}

/// Routes a direct semantic action (`OP_SEMANTIC_ACT`) against `QueueState` and reports
/// any host/bare-metal side effect needed (e.g., disk save, live HTTP fetch, clipboard).
pub fn handle_semantic_act_with_effect(
    state: &mut QueueState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // 1. Sidebar Filter Tabs (10..=14)
    if (NODE_FILTER_BASE..NODE_FILTER_BASE + 5).contains(&node_id) {
        let idx = (node_id - NODE_FILTER_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.focus = FocusField::None;
                state.set_filter(FilterTab::from_idx(idx));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 2. Inspector Tabs (20..=23)
    if (NODE_INSPECTOR_TAB_BASE..NODE_INSPECTOR_TAB_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_INSPECTOR_TAB_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.focus = FocusField::None;
                state.inspector_tab = InspectorTab::from_idx(idx);
                state.status_msg = format!("Inspector: {}", state.inspector_tab.label());
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 3. Visible Queue Rows (81..=86)
    if (NODE_QUEUE_ROW_BASE..NODE_QUEUE_ROW_BASE + QUEUE_VISIBLE_ROWS as u32).contains(&node_id) {
        let vis_slot = (node_id - NODE_QUEUE_ROW_BASE) as usize;
        let vis_len = state.visible_indices().len();
        if state.queue_scroll.saturating_add(vis_slot) >= vis_len {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.focus = FocusField::None;
                state.select_visible_row(vis_slot);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Toggle => {
                state.focus = FocusField::None;
                state.select_visible_row(vis_slot);
                state.toggle_pause_selected();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        // --- Row 1 Toolbar Buttons ---
        NODE_BTN_FETCH_LIVE => match action {
            SemanticAction::Invoke => {
                if state.selected_item().is_none() || state.fetching_live {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                (SemanticOutcome::Ok, SemanticEffect::FetchLive)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_TOGGLE_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                if state.selected_item().is_none() {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                state.toggle_pause_selected();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_STEP_TICK => match action {
            SemanticAction::Invoke => {
                if state.items.is_empty() {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                state.step_simulation();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_VERIFY_SHA => match action {
            SemanticAction::Invoke => {
                if state.selected_item().is_none() {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                state.inspector_tab = InspectorTab::Checksum;
                (SemanticOutcome::Ok, SemanticEffect::VerifySha)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_MOVE_UP => match action {
            SemanticAction::Invoke => {
                if state.selected_item().is_none() {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                state.move_selected_order(true);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_MOVE_DOWN => match action {
            SemanticAction::Invoke => {
                if state.selected_item().is_none() {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                state.move_selected_order(false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_REMOVE => match action {
            SemanticAction::Invoke => {
                if state.selected_item().is_none() {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                }
                state.focus = FocusField::None;
                state.remove_selected();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SPEED_CAP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                state.focus = FocusField::None;
                state.cycle_speed_limit();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_CONNS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                state.focus = FocusField::None;
                state.cycle_connections();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                (SemanticOutcome::Ok, SemanticEffect::SaveQueue)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Row 2 URL & Search Controls ---
        NODE_INPUT_URL => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::UrlInput;
                state.url_cursor = state.url_input.len();
                state.status_msg = String::from("Focus: Download URL");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(val) => {
                let mut clean = String::new();
                for ch in val.chars() {
                    if ch.is_ascii() && !ch.is_ascii_control() {
                        clean.push(ch);
                        if clean.len() >= 240 {
                            break;
                        }
                    }
                }
                state.url_input = clean;
                state.url_cursor = state.url_input.len();
                state.focus = FocusField::UrlInput;
                state.status_msg = format!("URL input set: {}", state.url_input);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_ENQUEUE => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.add_url_from_input();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_PASTE_URL => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::PasteUrl),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_PRESET_URL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusField::None;
                state.cycle_preset_url();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_INPUT_SEARCH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::SearchInput;
                state.search_cursor = state.search_query.len();
                state.status_msg = String::from("Focus: Queue Search Filter");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.focus = FocusField::SearchInput;
                state.set_search_query(val);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Sidebar Batch Actions ---
        NODE_BTN_START_ALL => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.start_all();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_PAUSE_ALL => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.pause_all();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Queue List & Scroll ---
        NODE_QUEUE_LIST => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::None;
                state.status_msg = String::from("Focus: Queue Table");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.scroll_queue(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.scroll_queue(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Inspector Priority ---
        NODE_BTN_PRIORITY => {
            if state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                    state.focus = FocusField::None;
                    state.cycle_selected_priority();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // --- Inspector Tab 2 (Checksum) Controls ---
        NODE_BTN_COPY_SHA => {
            if state.inspector_tab != InspectorTab::Checksum || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::CopySha),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_INPUT_EXPECTED_SHA => {
            if state.inspector_tab != InspectorTab::Checksum || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusField::ExpectedSha;
                    state.sha_cursor = state
                        .selected_item()
                        .map(|i| i.expected_sha256.len())
                        .unwrap_or(0);
                    state.status_msg = String::from("Focus: Expected SHA-256");
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    let clean: String = normalize_hex(val).chars().take(64).collect();
                    let new_state = if let Some(item) = state.selected_item_mut() {
                        item.expected_sha256 = clean;
                        item.evaluate_checksum();
                        let len = item.expected_sha256.len();
                        let cs = item.checksum_state;
                        state.sha_cursor = len;
                        cs
                    } else {
                        ChecksumState::NoDigest
                    };
                    state.focus = FocusField::ExpectedSha;
                    state.dirty = true;
                    state.status_msg = format!("Expected SHA-256 updated -> {}", new_state.label());
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PASTE_SHA => {
            if state.inspector_tab != InspectorTab::Checksum || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::PasteSha),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_VERIFY_SHA_PANEL => {
            if state.inspector_tab != InspectorTab::Checksum || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.focus = FocusField::None;
                    (SemanticOutcome::Ok, SemanticEffect::VerifySha)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PIN_SHA => {
            if state.inspector_tab != InspectorTab::Checksum || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.focus = FocusField::None;
                    state.pin_computed_as_expected();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_CLEAR_SHA => {
            if state.inspector_tab != InspectorTab::Checksum || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.focus = FocusField::None;
                    state.clear_expected_sha();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // --- Inspector Tab 3 (Details) Controls ---
        NODE_BTN_COPY_URL => {
            if state.inspector_tab != InspectorTab::Details || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::CopyUrl),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Pure host-testable semantic action entry point (executes in-memory verification fallback).
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut QueueState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let (outcome, effect) = handle_semantic_act_with_effect(state, node_id, action);
    if outcome == SemanticOutcome::Ok {
        match effect {
            SemanticEffect::VerifySha => state.verify_selected_checksum(None),
            SemanticEffect::SaveQueue => {
                state.dirty = false;
                state.status_msg = format!("Saved {} downloads", state.items.len());
            }
            _ => {}
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{sha256_hex, SpeedLimit};
    use crate::layout::{HEIGHT, WIDTH};
    use alloc::vec::Vec;
    use app_semantic::{ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut seen: Vec<&str> = Vec::new();
        for node in tree.nodes() {
            if (node.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !seen.contains(&node.label.as_str()),
                    "duplicate interactive label '{}' (node {})",
                    node.label,
                    node.id
                );
                seen.push(node.label.as_str());
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_inspector_tabs_and_empty_search() {
        let mut st = QueueState::new(None);

        // Default state (Speed Chart)
        let t0 = build_semantic_tree(&st);
        t0.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t0);
        assert!(t0.find(NODE_CHART_SUMMARY).is_some());
        assert!(t0.find(NODE_ITEM_TELEMETRY).is_some());
        assert!(t0.find(NODE_SESSION_STATS).is_some());
        assert!(t0.find(NODE_STATUS_BAR).is_some());

        // Segments tab
        st.inspector_tab = InspectorTab::Segments;
        let t1 = build_semantic_tree(&st);
        t1.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t1);
        assert!(t1.find(NODE_PIECE_MAP).is_some());
        assert!(t1.find(NODE_SEGMENTS_DETAIL).is_some());

        // SHA-256 tab
        st.inspector_tab = InspectorTab::Checksum;
        let t2 = build_semantic_tree(&st);
        t2.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t2);
        assert!(t2.find(NODE_INPUT_EXPECTED_SHA).is_some());
        assert!(t2.find(NODE_COMPUTED_SHA).is_some());
        assert!(t2.find(NODE_SHA_STATUS).is_some());

        // Details tab
        st.inspector_tab = InspectorTab::Details;
        let t3 = build_semantic_tree(&st);
        t3.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t3);
        assert!(t3.find(NODE_DETAILS_META).is_some());
        assert!(t3.find(NODE_DETAILS_LOG).is_some());
        assert!(t3.find(NODE_BTN_COPY_URL).is_some());

        // Empty search result (zero visible rows, no selected item)
        st.set_search_query("nonexistent-xyz-package");
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_empty);
        assert!(t_empty.find(NODE_QUEUE_ROW_BASE).is_none());
        assert_eq!(
            t_empty.find(NODE_SELECTED_SUMMARY).unwrap().value,
            "None selected"
        );
    }

    #[test]
    fn focus_cycling_search_editing_and_filtered_reorder() {
        let mut st = QueueState::new(None);
        assert_eq!(st.focus, FocusField::None);

        st.cycle_focus(false);
        assert_eq!(st.focus, FocusField::UrlInput);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusField::SearchInput);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusField::None);

        // On Checksum tab, ExpectedSha is included in Tab cycle
        st.inspector_tab = InspectorTab::Checksum;
        st.cycle_focus(true);
        assert_eq!(st.focus, FocusField::ExpectedSha);
        st.cycle_focus(true);
        assert_eq!(st.focus, FocusField::SearchInput);

        // Typing, backspace, and forward delete in SearchInput
        assert!(st.insert_str("rustx"));
        assert_eq!(st.search_query, "rustx");
        assert!(st.move_cursor_left());
        assert!(st.delete_char());
        assert_eq!(st.search_query, "rust");
        assert_eq!(st.visible_indices().len(), 1);
        assert_eq!(
            st.selected_item().unwrap().name,
            "rust-1.85.0-x86_64-unknown-none.tar.xz"
        );
        assert!(st.clear_search());
        assert_eq!(st.visible_indices().len(), 6);

        // Reordering while filtered by Active swaps adjacent visible items
        st.set_filter(FilterTab::Active);
        assert_eq!(st.visible_indices().len(), 2);
        let first_active_id = st.items[st.visible_indices()[0]].id;
        st.selected_id = Some(first_active_id);
        st.move_selected_order(false);
        assert_eq!(st.items[st.visible_indices()[1]].id, first_active_id);
    }

    #[test]
    fn semantic_act_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = QueueState::new(None);
        let before_dl = st.items[0].downloaded_bytes;

        // 1. Invoke Step + button
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_STEP_TICK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.items[0].downloaded_bytes > before_dl);

        // 2. Select Inspector tab -> Segments
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INSPECTOR_TAB_BASE + 1,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_tab, InspectorTab::Segments);

        // 3. Toggle Speed Cap and Toggle Pause/Resume
        assert_eq!(st.speed_limit, SpeedLimit::Unlimited);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SPEED_CAP, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.speed_limit, SpeedLimit::Cap8MB);

        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Active);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_TOGGLE_PAUSE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Paused);

        // 4. SetValue on URL input + Invoke Enqueue
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_URL,
                SemanticAction::SetValue("https://example.org/files/release-2.0.tar.zst")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.url_input, "https://example.org/files/release-2.0.tar.zst");
        assert_eq!(st.focus, FocusField::UrlInput);
        let tree_focused = build_semantic_tree(&st);
        assert_ne!(tree_focused.find(NODE_INPUT_URL).unwrap().states & ST_FOCUSED, 0);

        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ENQUEUE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[0].name, "release-2.0.tar.zst");

        // 5. SetValue on Queue Search Filter triggers live re-evaluation
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_SEARCH,
                SemanticAction::SetValue("noto-sans")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.visible_indices().len(), 1);
        assert_eq!(
            st.selected_item().unwrap().name,
            "noto-sans-cjk-kr-regular.mdf"
        );

        // Clear search filter
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INPUT_SEARCH, SemanticAction::SetValue("")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.visible_indices().len(), 7);

        // 6. Select Filter tab (Completed) & Focus queue row
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FILTER_BASE + 4, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, FilterTab::Completed);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_QUEUE_ROW_BASE, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        let tree_sel = build_semantic_tree(&st);
        assert_ne!(
            tree_sel.find(NODE_QUEUE_ROW_BASE).unwrap().states & ST_SELECTED,
            0
        );

        // 7. Switch to SHA-256 tab, SetValue Expected SHA-256, verify re-evaluation
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INSPECTOR_TAB_BASE + 2,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        let wrong_sha = sha256_hex(b"wrong");
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_EXPECTED_SHA,
                SemanticAction::SetValue(&wrong_sha)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            st.selected_item().unwrap().checksum_state,
            ChecksumState::Mismatch
        );

        // 8. Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab-specific node (Copy URL while on Checksum tab) returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_COPY_URL, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn row2_and_search_rects_fit_without_overlap() {
        let win = gui_core::Rect::from_xywh(
            0,
            layout::TITLEBAR_H,
            WIDTH as i32,
            HEIGHT as i32 - layout::TITLEBAR_H,
        );
        let row2 = [
            layout::rect_url_badge(),
            layout::rect_url_input(),
            layout::rect_add_url(),
            layout::rect_paste_url(),
            layout::rect_preset_url(),
            layout::rect_search_input(),
        ];
        for (i, &r) in row2.iter().enumerate() {
            assert_eq!(r.intersect(win), r, "row2 rect {i} out of bounds");
            for (j, &other) in row2.iter().enumerate().skip(i + 1) {
                assert!(r.intersect(other).is_empty(), "row2 {i} overlaps {j}");
            }
        }
    }
}
