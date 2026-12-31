//! Cross-target OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router for GetFlow.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`)
//! with zero floating-point arithmetic.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;

use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE, CAP_SELECT,
    CAP_SET_VALUE, CAP_TOGGLE, ST_BUSY, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    format_bytes, format_bytes_compact, format_eta, format_speed, format_speed_compact,
    normalize_hex, now_ms, ChecksumState, DownloadStatus, FilterTab, FocusField, InspectorTab,
    Priority, QueueState, SpeedLimit, PRESET_URLS,
};
use crate::layout::{self, QUEUE_VISIBLE_ROWS};

// ============================================================================
// Stable Semantic Node IDs (unique, non-zero; NID_APP_CTL = 1 is reserved)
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

// 80..119: Queue ScrollArea & Visible Queue Rows (parent_id = NODE_QUEUE_LIST)
pub const NODE_QUEUE_LIST: u32 = 80;
pub const NODE_QUEUE_ROW_BASE: u32 = 81; // 81..=86 (6 visible rows)

// 120..139: Readouts, Canvas, Telemetry, Inspector Output & Status Bar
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

/// Complete declarative Semantic Control v3 command surface for GetFlow.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "add",
        args: "url=<URL>",
        summary: "Enqueue HTTP/HTTPS download URL",
    },
    CommandSpec {
        verb: "fetch",
        args: "",
        summary: "Run live HTTP/HTTPS fetch on selected item",
    },
    CommandSpec {
        verb: "pause",
        args: "[id=<N>|all]",
        summary: "Pause selected download, by ID, or all active",
    },
    CommandSpec {
        verb: "resume",
        args: "[id=<N>|all]",
        summary: "Resume selected/paused download, by ID, or all",
    },
    CommandSpec {
        verb: "toggle",
        args: "[id=<N>]",
        summary: "Toggle pause/resume/restart on selected or ID",
    },
    CommandSpec {
        verb: "step",
        args: "[count=<N>]",
        summary: "Advance download simulation by 1..20 ticks",
    },
    CommandSpec {
        verb: "verify",
        args: "[expected=<HEX>]",
        summary: "Verify SHA-256 checksum for selected item",
    },
    CommandSpec {
        verb: "sha.set",
        args: "<HEX>",
        summary: "Set expected SHA-256 digest for selected item",
    },
    CommandSpec {
        verb: "sha.pin",
        args: "",
        summary: "Pin computed SHA-256 as expected checksum",
    },
    CommandSpec {
        verb: "sha.clear",
        args: "",
        summary: "Clear expected SHA-256 checksum",
    },
    CommandSpec {
        verb: "speed",
        args: "<unlim|8m|2m|512k|inc|dec|cycle>",
        summary: "Set or adjust global bandwidth cap",
    },
    CommandSpec {
        verb: "conns",
        args: "<4|8|16|+N|-N|inc|dec|cycle>",
        summary: "Set or adjust aria2 segment split connections",
    },
    CommandSpec {
        verb: "priority",
        args: "<low|normal|high|cycle>",
        summary: "Set or cycle selected download priority",
    },
    CommandSpec {
        verb: "select",
        args: "<id=<N>|row=<N>|next|prev|first|last>",
        summary: "Select download item by ID, row, or step",
    },
    CommandSpec {
        verb: "move",
        args: "<up|down>",
        summary: "Reorder selected download up or down",
    },
    CommandSpec {
        verb: "remove",
        args: "[id=<N>]",
        summary: "Remove selected download or item by ID",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|active|queued|paused|completed>",
        summary: "Switch sidebar queue filter tab",
    },
    CommandSpec {
        verb: "search",
        args: "[query=<TEXT>|clear]",
        summary: "Set or clear live queue search filter",
    },
    CommandSpec {
        verb: "tab",
        args: "<speed|segments|sha|details>",
        summary: "Switch lower aria2 inspector tab",
    },
    CommandSpec {
        verb: "preset",
        args: "[next|0..3]",
        summary: "Load preset URL into URL input bar",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|pgup|pgdn|top|bottom|+N|-N>",
        summary: "Scroll download queue table",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Persist queue state to queue.gfq",
    },
    CommandSpec {
        verb: "copy",
        args: "<url|sha>",
        summary: "Copy selected download URL or SHA-256",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full queue and throughput summary",
    },
];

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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for GetFlow.
pub fn schema_json(state: &QueueState) -> String {
    let tree = build_semantic_tree(state);
    app_semantic::format_schema_json("getflow", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Builds the complete, deterministic, bounded window-local Semantic v3 `SemanticTree` for `QueueState`.
pub fn build_semantic_tree(state: &QueueState) -> SemanticTree {
    let mut t = SemanticTree::new();
    let has_sel = state.selected_item().is_some();

    let agg_speed = state.aggregate_speed_bps();
    let agg_str = if agg_speed == 0 {
        String::from("0.00 MB/s")
    } else {
        format_speed(agg_speed)
    };

    // --- 0. Root Command/Action Controller (NID_APP_CTL = 1) ---
    let ctl_summary = format!(
        "{} items | {} active | {} | {} | {} splits",
        state.items.len(),
        state.count_for_filter(FilterTab::Active),
        agg_str,
        state.speed_limit.button_label(),
        state.default_conns,
    );
    t.app_control(layout::rect_app_control(), "GetFlow Control", &ctl_summary);

    // --- Row 1 Action Toolbar ---
    let fetch_label = if state.fetching_live {
        "Fetching..."
    } else {
        "Fetch Live"
    };
    let mut fetch_st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
    if has_sel && !state.fetching_live {
        fetch_st |= ST_ENABLED;
    }
    if state.fetching_live {
        fetch_st |= ST_SELECTED | ST_BUSY;
    }
    t.push(
        NODE_BTN_FETCH_LIVE,
        Role::Button,
        fetch_st,
        layout::rect_fetch_live(),
        fetch_label,
        "",
    );

    let pause_label = match state.selected_item().map(|i| i.status) {
        Some(DownloadStatus::Active) => "Pause",
        Some(DownloadStatus::Completed) => "Restart",
        _ => "Resume",
    };
    let mut pause_st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if has_sel {
        pause_st |= ST_ENABLED;
    }
    t.push(
        NODE_BTN_TOGGLE_PAUSE,
        Role::Button,
        pause_st,
        layout::rect_toggle_pause(),
        pause_label,
        "",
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

    // Bandwidth Cap Slider (CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE)
    t.push(
        NODE_BTN_SPEED_CAP,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        layout::rect_speed_cap(),
        "Speed Limit",
        state.speed_limit.button_label(),
    );

    // Split Connections Slider (CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE)
    let split_val = format!("{} splits", state.default_conns);
    t.push(
        NODE_BTN_CONNS,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        layout::rect_conns(),
        "Split Connections",
        &split_val,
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

    // --- Upper Panel: Download Queue ScrollArea + Child Rows ---
    let vis = state.visible_indices();
    let queue_val = if state.search_query.is_empty() {
        format!(
            "{} shown ({} total, {} active, {} done, off={})",
            vis.len(),
            state.items.len(),
            state.count_for_filter(FilterTab::Active),
            state.count_for_filter(FilterTab::Completed),
            state.queue_scroll,
        )
    } else {
        format!(
            "{} matches for '{}' ({} total)",
            vis.len(),
            state.search_query,
            state.items.len()
        )
    };
    t.scrollarea(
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
        t.list_item_in(
            NODE_QUEUE_ROW_BASE + row_slot as u32,
            NODE_QUEUE_LIST,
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

        t.push(
            NODE_BTN_PRIORITY,
            Role::Button,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_INVOKE
                | CAP_SELECT
                | CAP_ADJUST
                | CAP_SET_VALUE,
            layout::rect_cycle_priority(),
            "Priority",
            item.priority.label(),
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
                t.canvas(
                    NODE_CHART_SUMMARY,
                    layout::rect_chart_box(),
                    "Throughput Chart",
                    &chart_val,
                    false,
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

fn apply_queue_scroll(state: &mut QueueState, raw: &str) -> SemanticOutcome {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let vis_len = state.visible_indices().len();
    let max_scroll = vis_len.saturating_sub(QUEUE_VISIBLE_ROWS);
    match s.as_str() {
        "up" | "prev" => {
            state.scroll_queue(-1);
            SemanticOutcome::Ok
        }
        "down" | "next" => {
            state.scroll_queue(1);
            SemanticOutcome::Ok
        }
        "pgup" | "page_up" | "pageup" => {
            state.scroll_queue(-(QUEUE_VISIBLE_ROWS as isize));
            SemanticOutcome::Ok
        }
        "pgdn" | "page_down" | "pagedown" => {
            state.scroll_queue(QUEUE_VISIBLE_ROWS as isize);
            SemanticOutcome::Ok
        }
        "top" | "home" | "min" => {
            state.queue_scroll = 0;
            SemanticOutcome::Ok
        }
        "bottom" | "end" | "max" => {
            state.queue_scroll = max_scroll;
            SemanticOutcome::Ok
        }
        _ => {
            let Some(next) = parse_adjust_delta(
                &s,
                state.queue_scroll as i32,
                1,
                0,
                max_scroll as i32,
            ) else {
                return SemanticOutcome::Unsupported;
            };
            state.queue_scroll = next.max(0) as usize;
            SemanticOutcome::Ok
        }
    }
}

fn apply_speed_adjust(state: &mut QueueState, raw: &str) -> SemanticOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if trimmed.eq_ignore_ascii_case("cycle") {
        state.cycle_speed_limit();
        return SemanticOutcome::Ok;
    }
    if let Some(lim) = SpeedLimit::parse_str(trimmed) {
        state.set_speed_limit(lim);
        return SemanticOutcome::Ok;
    }
    if let Some(idx) = parse_adjust_delta(trimmed, state.speed_limit.to_step_index(), 1, 0, 3) {
        state.set_speed_limit(SpeedLimit::from_step_index(idx));
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn apply_conns_adjust(state: &mut QueueState, raw: &str) -> SemanticOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if trimmed.eq_ignore_ascii_case("cycle") {
        state.cycle_connections();
        return SemanticOutcome::Ok;
    }
    let clean = trimmed
        .strip_suffix("splits")
        .or_else(|| trimmed.strip_suffix("conns"))
        .unwrap_or(trimmed)
        .trim();
    if clean.eq_ignore_ascii_case("inc") {
        let next = match state.default_conns {
            4 => 8,
            _ => 16,
        };
        state.set_connections(next);
        return SemanticOutcome::Ok;
    }
    if clean.eq_ignore_ascii_case("dec") {
        let next = match state.default_conns {
            16 => 8,
            _ => 4,
        };
        state.set_connections(next);
        return SemanticOutcome::Ok;
    }
    let Some(val) = parse_adjust_delta(clean, state.default_conns as i32, 4, 4, 16) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_connections(val as u8);
    SemanticOutcome::Ok
}

fn apply_priority_adjust(state: &mut QueueState, raw: &str) -> SemanticOutcome {
    if state.selected_item().is_none() {
        return SemanticOutcome::Unsupported;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if trimmed.eq_ignore_ascii_case("cycle") {
        state.cycle_selected_priority();
        return SemanticOutcome::Ok;
    }
    let low = trimmed.to_ascii_lowercase();
    let cur = match state.selected_item().map(|i| i.priority) {
        Some(Priority::Low) => 0,
        Some(Priority::Normal) => 1,
        Some(Priority::High) => 2,
        None => return SemanticOutcome::Unsupported,
    };
    let target = match low.as_str() {
        "low" => Some(Priority::Low),
        "normal" | "norm" | "med" => Some(Priority::Normal),
        "high" => Some(Priority::High),
        _ => parse_adjust_delta(&low, cur, 1, 0, 2).map(|v| match v {
            0 => Priority::Low,
            1 => Priority::Normal,
            _ => Priority::High,
        }),
    };
    match target {
        Some(p) => {
            state.set_selected_priority(p);
            SemanticOutcome::Ok
        }
        None => SemanticOutcome::Unsupported,
    }
}

fn execute_command(state: &mut QueueState, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    let ts = now_ms();

    if verb_eq(verb, "add") || verb_eq(verb, "enqueue") {
        let url = parse_kv_arg(args, "url")
            .unwrap_or_else(|| args.trim().trim_matches('"').trim_matches('\''));
        if url.is_empty() {
            state.sem_log.log_error(ts, NID_APP_CTL, "cmd.add", "url", "missing url");
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.focus = FocusField::None;
        if state.add_url(url) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "add", url, "enqueued");
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "fetch") {
        if state.selected_item().is_none() || state.fetching_live {
            state.sem_log.log_error(
                ts,
                NID_APP_CTL,
                "cmd.fetch",
                "selected",
                "no selection or busy",
            );
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.focus = FocusField::None;
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "fetch", "selected", "requested");
        return (SemanticOutcome::Ok, SemanticEffect::FetchLive);
    }

    if verb_eq(verb, "pause") {
        state.focus = FocusField::None;
        if args.eq_ignore_ascii_case("all") {
            state.pause_all();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "pause", "all", &state.status_msg.clone());
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let target_id = if args.is_empty() {
            None
        } else if let Some(v) = parse_kv_arg(args, "id") {
            match v.parse::<u32>() {
                Ok(id) => Some(id),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        } else {
            match args.parse::<u32>() {
                Ok(id) => Some(id),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        };
        if state.pause_item(target_id) {
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "pause", "item", &msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "resume") || verb_eq(verb, "start") {
        state.focus = FocusField::None;
        if args.eq_ignore_ascii_case("all") {
            state.start_all();
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "resume", "all", &msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let target_id = if args.is_empty() {
            None
        } else if let Some(v) = parse_kv_arg(args, "id") {
            match v.parse::<u32>() {
                Ok(id) => Some(id),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        } else {
            match args.parse::<u32>() {
                Ok(id) => Some(id),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        };
        if state.resume_item(target_id) {
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "resume", "item", &msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "toggle") {
        state.focus = FocusField::None;
        if !args.is_empty() {
            let id_str = parse_kv_arg(args, "id").unwrap_or(args);
            let Ok(id) = id_str.parse::<u32>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            if !state.select_by_id(id) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
        if state.selected_item().is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.toggle_pause_selected();
        let msg = state.status_msg.clone();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "toggle", "item", &msg);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "step") {
        if state.items.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let count = if args.is_empty() {
            1usize
        } else {
            let s = parse_kv_arg(args, "count").unwrap_or(args);
            let Ok(n) = s.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            if n == 0 || n > 20 {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            n
        };
        state.focus = FocusField::None;
        for _ in 0..count {
            state.step_simulation();
        }
        let msg = state.status_msg.clone();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "step",
            &format!("x{count}"),
            &msg,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "verify") {
        if state.selected_item().is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.focus = FocusField::None;
        state.inspector_tab = InspectorTab::Checksum;
        if let Some(exp) = parse_kv_arg(args, "expected").or_else(|| {
            if !args.is_empty() {
                Some(args.trim())
            } else {
                None
            }
        }) {
            let clean: String = normalize_hex(exp).chars().take(64).collect();
            if clean.is_empty() {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            let mut new_len = None;
            if let Some(item) = state.selected_item_mut() {
                item.expected_sha256 = clean;
                new_len = Some(item.expected_sha256.len());
            }
            if let Some(l) = new_len {
                state.sha_cursor = l;
            }
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "verify", "sha256", "requested");
        return (SemanticOutcome::Ok, SemanticEffect::VerifySha);
    }

    if verb_eq(verb, "sha.set") {
        if state.selected_item().is_none() || args.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let raw_hex = parse_kv_arg(args, "hex").unwrap_or(args);
        let clean: String = normalize_hex(raw_hex).chars().take(64).collect();
        if clean.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.inspector_tab = InspectorTab::Checksum;
        let mut new_len = None;
        let new_cs = if let Some(item) = state.selected_item_mut() {
            item.expected_sha256 = clean;
            item.evaluate_checksum();
            new_len = Some(item.expected_sha256.len());
            item.checksum_state
        } else {
            ChecksumState::NoDigest
        };
        if let Some(l) = new_len {
            state.sha_cursor = l;
        }
        state.dirty = true;
        state.status_msg = format!("Expected SHA-256 updated -> {}", new_cs.label());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "sha.set", "sha256", new_cs.short_label());
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "sha.pin") {
        if state.selected_item().is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.inspector_tab = InspectorTab::Checksum;
        state.pin_computed_as_expected();
        let msg = state.status_msg.clone();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "sha.pin", "sha256", &msg);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "sha.clear") {
        if state.selected_item().is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.inspector_tab = InspectorTab::Checksum;
        state.clear_expected_sha();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "sha.clear", "sha256", "cleared");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "speed") {
        let arg = if args.is_empty() { "cycle" } else { args };
        let out = apply_speed_adjust(state, arg);
        if out == SemanticOutcome::Ok {
            let lbl = state.speed_limit.button_label();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "speed", "limit", lbl);
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "conns") {
        let arg = if args.is_empty() { "cycle" } else { args };
        let out = apply_conns_adjust(state, arg);
        if out == SemanticOutcome::Ok {
            let detail = format!("{} splits", state.default_conns);
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "conns", "splits", &detail);
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "priority") {
        let arg = if args.is_empty() { "cycle" } else { args };
        let out = apply_priority_adjust(state, arg);
        if out == SemanticOutcome::Ok {
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "priority", "selected", &msg);
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "select") {
        if args.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.focus = FocusField::None;
        if let Some(id_s) = parse_kv_arg(args, "id") {
            let Ok(id) = id_s.parse::<u32>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            if state.select_by_id(id) {
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "select", &format!("#{id}"), "ok");
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Some(row_s) = parse_kv_arg(args, "row") {
            let Ok(row) = row_s.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            let vis_len = state.visible_indices().len();
            if state.queue_scroll.saturating_add(row) >= vis_len {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            state.select_visible_row(row);
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "select", &format!("row={row}"), "ok");
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let low = args.to_ascii_lowercase();
        match low.as_str() {
            "next" | "down" => {
                state.move_selection(1);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            "prev" | "up" => {
                state.move_selection(-1);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            "first" | "top" => {
                state.select_edge(true);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            "last" | "bottom" => {
                state.select_edge(false);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            _ => {
                if let Ok(id) = low.parse::<u32>() {
                    if state.select_by_id(id) {
                        return (SemanticOutcome::Ok, SemanticEffect::None);
                    }
                }
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
    }

    if verb_eq(verb, "move") {
        if state.selected_item().is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let low = args.to_ascii_lowercase();
        match low.as_str() {
            "up" => {
                state.move_selected_order(true);
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "move", "up", &state.status_msg.clone());
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            "down" => {
                state.move_selected_order(false);
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "move", "down", &state.status_msg.clone());
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            _ => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    }

    if verb_eq(verb, "remove") || verb_eq(verb, "delete") {
        state.focus = FocusField::None;
        if args.is_empty() {
            if state.selected_item().is_none() {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            state.remove_selected();
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "remove", "selected", &msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let id_str = parse_kv_arg(args, "id").unwrap_or(args);
        let Ok(id) = id_str.parse::<u32>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if state.remove_by_id(id) {
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "remove", &format!("#{id}"), &msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "filter") {
        let low = args.to_ascii_lowercase();
        let tab = match low.as_str() {
            "all" | "0" => Some(FilterTab::All),
            "active" | "1" => Some(FilterTab::Active),
            "queued" | "2" => Some(FilterTab::Queued),
            "paused" | "3" => Some(FilterTab::Paused),
            "completed" | "done" | "4" => Some(FilterTab::Completed),
            _ => None,
        };
        let Some(tab) = tab else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.focus = FocusField::None;
        state.set_filter(tab);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "filter", tab.label(), &state.status_msg.clone());
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "search") {
        state.focus = FocusField::None;
        if args.is_empty() || args.eq_ignore_ascii_case("clear") {
            state.set_search_query("");
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "search", "clear", "cleared");
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let q = parse_kv_arg(args, "query")
            .unwrap_or_else(|| args.trim().trim_matches('"').trim_matches('\''));
        state.set_search_query(q);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "search", q, &state.status_msg.clone());
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "tab") {
        let low = args.to_ascii_lowercase();
        let tab = match low.as_str() {
            "speed" | "chart" | "speed_chart" | "0" => Some(InspectorTab::SpeedChart),
            "segments" | "segs" | "pieces" | "1" => Some(InspectorTab::Segments),
            "sha" | "sha256" | "checksum" | "2" => Some(InspectorTab::Checksum),
            "details" | "log" | "logs" | "3" => Some(InspectorTab::Details),
            _ => None,
        };
        let Some(tab) = tab else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.focus = FocusField::None;
        state.inspector_tab = tab;
        state.status_msg = format!("Inspector: {}", tab.label());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", tab.label(), "switched");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "preset") {
        state.focus = FocusField::None;
        if args.is_empty() || args.eq_ignore_ascii_case("next") {
            state.cycle_preset_url();
            let msg = state.status_msg.clone();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset", "next", &msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Ok(idx) = args.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if idx >= PRESET_URLS.len() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.set_preset_url(idx);
        let msg = state.status_msg.clone();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset", &format!("{idx}"), &msg);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "scroll") {
        let out = apply_queue_scroll(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "scroll",
                "queue",
                &format!("offset={}", state.queue_scroll),
            );
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "save") {
        state.focus = FocusField::None;
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "save", "queue.gfq", "requested");
        return (SemanticOutcome::Ok, SemanticEffect::SaveQueue);
    }

    if verb_eq(verb, "copy") {
        if state.selected_item().is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let low = args.to_ascii_lowercase();
        match low.as_str() {
            "url" => {
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "copy", "url", "requested");
                return (SemanticOutcome::Ok, SemanticEffect::CopyUrl);
            }
            "sha" | "sha256" | "checksum" => {
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "copy", "sha256", "requested");
                return (SemanticOutcome::Ok, SemanticEffect::CopySha);
            }
            _ => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        state.status_msg = format!("Commands ({}): {}", COMMANDS.len(), verbs);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "help",
            "commands",
            &format!("{} verbs", COMMANDS.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(state);
        state.status_msg = format!(
            "Schema v3: getflow v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            s.len()
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "v3",
            &format!("{} bytes", s.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let sel = state
            .selected_item()
            .map(|i| format!("#{} {} ({}%)", i.id, i.name, i.percent()))
            .unwrap_or_else(|| String::from("none"));
        state.status_msg = format!(
            "Queue: {} items ({} active, {} done) | {} | {} | Sel: {}",
            state.items.len(),
            state.count_for_filter(FilterTab::Active),
            state.count_for_filter(FilterTab::Completed),
            format_speed(state.aggregate_speed_bps()),
            state.speed_limit.button_label(),
            sel,
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "status",
            "queue",
            &format!("{} items", state.items.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    state.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown verb");
    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Routes a direct semantic action (`OP_SEMANTIC_ACT`) against `QueueState` and reports
/// any host/bare-metal side effect needed (e.g., disk save, live HTTP fetch, clipboard).
pub fn handle_semantic_act_with_effect(
    state: &mut QueueState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Invoke => execute_command(state, "status"),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            SemanticAction::Scroll(arg) => (apply_queue_scroll(state, arg), SemanticEffect::None),
            SemanticAction::Adjust(arg) => (apply_speed_adjust(state, arg), SemanticEffect::None),
            SemanticAction::Toggle | SemanticAction::Select => {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            }
        };
    }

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
            SemanticAction::Scroll(arg) => (apply_queue_scroll(state, arg), SemanticEffect::None),
            SemanticAction::SetValue(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SPEED_CAP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                state.focus = FocusField::None;
                state.cycle_speed_limit();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                state.focus = FocusField::None;
                (apply_speed_adjust(state, arg), SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_CONNS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                state.focus = FocusField::None;
                state.cycle_connections();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                state.focus = FocusField::None;
                (apply_conns_adjust(state, arg), SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                (SemanticOutcome::Ok, SemanticEffect::SaveQueue)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_PASTE_URL => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::PasteUrl),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_PRESET_URL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusField::None;
                state.cycle_preset_url();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_PAUSE_ALL => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.pause_all();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Queue ScrollArea & Scroll Buttons ---
        NODE_QUEUE_LIST => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::None;
                state.status_msg = String::from("Focus: Queue Table");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (apply_queue_scroll(state, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.scroll_queue(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.focus = FocusField::None;
                state.scroll_queue(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    state.focus = FocusField::None;
                    (apply_priority_adjust(state, arg), SemanticEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // --- Inspector Tab 0 (Throughput Chart Canvas) ---
        NODE_CHART_SUMMARY => {
            if state.inspector_tab != InspectorTab::SpeedChart || state.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Command(cmd) => execute_command(state, cmd),
                SemanticAction::Invoke => {
                    state.step_simulation();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Scroll(arg) => {
                    (apply_queue_scroll(state, arg), SemanticEffect::None)
                }
                SemanticAction::Adjust(arg) => {
                    (apply_speed_adjust(state, arg), SemanticEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Non-interactive readout nodes return Unsupported rather than NotFound
        NODE_SESSION_STATS
        | NODE_SELECTED_SUMMARY
        | NODE_ITEM_TELEMETRY
        | NODE_PIECE_MAP
        | NODE_SEGMENTS_DETAIL
        | NODE_COMPUTED_SHA
        | NODE_SHA_STATUS
        | NODE_DETAILS_META
        | NODE_DETAILS_LOG
        | NODE_STATUS_BAR
        | NODE_PERSISTENCE => (SemanticOutcome::Unsupported, SemanticEffect::None),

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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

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
    fn semantic_tree_v3_valid_across_all_inspector_tabs_and_empty_search() {
        let mut st = QueueState::new(None);

        // Default state (Speed Chart)
        let t0 = build_semantic_tree(&st);
        t0.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t0);

        let ctl = t0.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "GetFlow Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let speed_slider = t0.find(NODE_BTN_SPEED_CAP).unwrap();
        assert_eq!(speed_slider.role, Role::Slider);
        assert_ne!(speed_slider.states & CAP_ADJUST, 0);

        let conns_slider = t0.find(NODE_BTN_CONNS).unwrap();
        assert_eq!(conns_slider.role, Role::Slider);
        assert_ne!(conns_slider.states & CAP_ADJUST, 0);

        let queue_area = t0.find(NODE_QUEUE_LIST).unwrap();
        assert_eq!(queue_area.role, Role::ScrollArea);
        assert_ne!(queue_area.states & CAP_SCROLL, 0);
        assert_eq!(
            t0.find(NODE_QUEUE_ROW_BASE).unwrap().parent_id,
            NODE_QUEUE_LIST
        );

        let chart = t0.find(NODE_CHART_SUMMARY).unwrap();
        assert_eq!(chart.role, Role::Canvas);
        assert_ne!(chart.states & CAP_COMMAND, 0);
        assert_ne!(chart.states & CAP_SCROLL, 0);

        assert!(t0.find(NODE_ITEM_TELEMETRY).is_some());
        assert!(t0.find(NODE_SESSION_STATS).is_some());
        assert!(t0.find(NODE_STATUS_BAR).is_some());

        // Segments tab
        st.inspector_tab = InspectorTab::Segments;
        let t1 = build_semantic_tree(&st);
        t1.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t1);
        assert!(t1.find(NODE_PIECE_MAP).is_some());
        assert!(t1.find(NODE_SEGMENTS_DETAIL).is_some());

        // SHA-256 tab
        st.inspector_tab = InspectorTab::Checksum;
        let t2 = build_semantic_tree(&st);
        t2.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t2);
        assert!(t2.find(NODE_INPUT_EXPECTED_SHA).is_some());
        assert!(t2.find(NODE_COMPUTED_SHA).is_some());
        assert!(t2.find(NODE_SHA_STATUS).is_some());

        // Details tab
        st.inspector_tab = InspectorTab::Details;
        let t3 = build_semantic_tree(&st);
        t3.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t3);
        assert!(t3.find(NODE_DETAILS_META).is_some());
        assert!(t3.find(NODE_DETAILS_LOG).is_some());
        assert!(t3.find(NODE_BTN_COPY_URL).is_some());

        // Empty search result (zero visible rows, no selected item)
        st.set_search_query("nonexistent-xyz-package");
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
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
    fn semantic_act_all_8_variants_scroll_adjust_and_not_found() {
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

        // 3. Adjust Speed Limit slider & Split Connections slider & Priority
        assert_eq!(st.speed_limit, SpeedLimit::Unlimited);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SPEED_CAP, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.speed_limit, SpeedLimit::Cap8MB);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SPEED_CAP, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.speed_limit, SpeedLimit::Cap512KB);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SPEED_CAP, SemanticAction::SetValue("2m")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.speed_limit, SpeedLimit::Cap2MB);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SPEED_CAP, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.speed_limit, SpeedLimit::Unlimited);

        assert_eq!(st.default_conns, 8);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_CONNS, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.default_conns, 16);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_CONNS, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.default_conns, 4);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_CONNS, SemanticAction::SetValue("8")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.default_conns, 8);

        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_PRIORITY, SemanticAction::Adjust("low")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_item().unwrap().priority, Priority::Low);

        // 4. Toggle Pause/Resume
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Active);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_TOGGLE_PAUSE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_item().unwrap().status, DownloadStatus::Paused);

        // 5. SetValue on URL input + Invoke Enqueue (brings queue to 7 items -> scrollable!)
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
        assert_ne!(
            tree_focused.find(NODE_INPUT_URL).unwrap().states & ST_FOCUSED,
            0
        );

        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ENQUEUE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[0].name, "release-2.0.tar.zst");

        // 6. Scroll on NODE_QUEUE_LIST and queue row
        assert_eq!(
            handle_semantic_act(&mut st, NODE_QUEUE_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.queue_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_QUEUE_ROW_BASE, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.queue_scroll, 0);

        // 7. SetValue on Queue Search Filter triggers live re-evaluation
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

        // 8. Select Filter tab (Completed) & Focus queue row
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

        // 9. Switch to SHA-256 tab, SetValue Expected SHA-256, verify re-evaluation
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

        // 10. Unknown node ID returns NotFound; inactive tab control returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_COPY_URL, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn v3_commands_control_full_getflow_workflow_and_set_value_fallback() {
        let mut st = QueueState::new(None);

        // SetValue fallback on NID_APP_CTL -> Command
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("add url=https://cdn.freemodos.org/iso/os-2.0.iso")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[0].name, "os-2.0.iso");
        let added_id = st.items[0].id;

        // Command on NID_APP_CTL: pause, resume, toggle, pause all, resume all
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("pause id={added_id}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[0].status, DownloadStatus::Paused);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("resume id={added_id}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[0].status, DownloadStatus::Active);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pause all")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.count_for_filter(FilterTab::Active), 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("resume all")),
            SemanticOutcome::Ok
        );
        assert!(st.count_for_filter(FilterTab::Active) >= 3);

        // Speed, conns, priority, step, move, select
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("speed 8m")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.speed_limit, SpeedLimit::Cap8MB);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("conns 16")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.default_conns, 16);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("priority high")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_item().unwrap().priority, Priority::High);
        let dl_before = st.selected_item().unwrap().downloaded_bytes;
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("step 2")),
            SemanticOutcome::Ok
        );
        assert!(st.selected_item().unwrap().downloaded_bytes > dl_before);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("move down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[1].id, added_id);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("move up")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items[0].id, added_id);

        // SHA commands: verify, sha.set, sha.pin, sha.clear
        let dummy_sha = sha256_hex(b"dummy");
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("verify expected={dummy_sha}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_tab, InspectorTab::Checksum);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("sha.pin")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            st.selected_item().unwrap().checksum_state,
            ChecksumState::Verified
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("sha.clear")),
            SemanticOutcome::Ok
        );
        assert!(st.selected_item().unwrap().expected_sha256.is_empty());
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("sha.set {dummy_sha}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_item().unwrap().expected_sha256, dummy_sha);

        // Tabs, filter, search, preset, scroll, fetch/save/copy effects
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab speed")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_tab, InspectorTab::SpeedChart);
        // Canvas command on Throughput Chart
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_CHART_SUMMARY,
                SemanticAction::Command("step 1")
            ),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("preset 2")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.preset_cursor, 2);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scroll bottom")),
            SemanticOutcome::Ok
        );
        assert!(st.queue_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scroll top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.queue_scroll, 0);

        let (out_fetch, eff_fetch) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("fetch"),
        );
        assert_eq!((out_fetch, eff_fetch), (SemanticOutcome::Ok, SemanticEffect::FetchLive));

        let (out_save, eff_save) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("save"),
        );
        assert_eq!((out_save, eff_save), (SemanticOutcome::Ok, SemanticEffect::SaveQueue));

        let (out_copy, eff_copy) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("copy url"),
        );
        assert_eq!((out_copy, eff_copy), (SemanticOutcome::Ok, SemanticEffect::CopyUrl));

        // help, schema, status
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Queue:"));

        // Select + remove by ID
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("remove id={added_id}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.items.len(), 6);

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "add",
            "speed 999tb",
            "conns nope",
            "priority ultra",
            "step 99",
            "filter invalid",
            "tab bogus",
            "preset 99",
            "move sideways",
            "copy bogus",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command {:?}",
                bad
            );
        }

        let final_tree = build_semantic_tree(&st);
        final_tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_startup_dispatch_bounded_and_redacted() {
        let mut st = QueueState::new(None);
        // Startup event logged automatically
        assert!(!st.sem_log.is_empty());
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&st);
        let mut logger = SemanticLogger::new("getflow");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            77,
            Some(SemanticAction::SetValue("speed 2m")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.speed_limit, SpeedLimit::Cap2MB);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "GetFlow Control");

        assert_logger_bounded_and_redacted(&mut st.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = QueueState::new(None);
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"getflow\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state)"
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
