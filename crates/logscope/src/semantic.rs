//! LogScope — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, strictly
//! in-bounds & pairwise non-overlapping `Rect`s, reserved `NID_APP_CTL` `id=1`,
//! `CAP_*` bits, `ScrollArea` parent + `Slider` position control, declarative
//! `COMMANDS` + `schema_json`) and full 8-action `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, SemanticAction, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, LogDocument};
use crate::layout::{self, HIST_BUCKETS, SERVICE_SLOT_COUNT, STATUS_RECT, VISIBLE_LOG_ROWS};
use crate::model::{format_axis_time, FocusField, InspectorTab, Severity};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
pub const NID_PATH_INPUT: u32 = 10;
pub const NID_LOAD_LOG: u32 = 11;
pub const NID_SAVE_SESSION: u32 = 12;
pub const NID_RELOAD_DEMO: u32 = 13;
pub const NID_EXPORT_CSV: u32 = 14;
pub const NID_EXPORT_MD: u32 = 15;
pub const NID_EXPORT_JSONL: u32 = 16;
pub const NID_NEXT_ERROR: u32 = 17;
pub const NID_TOGGLE_BOOKMARK: u32 = 18;
pub const NID_BOOKMARKS_ONLY: u32 = 19;
pub const NID_RESET_FILTERS: u32 = 20;

pub const NID_SEARCH_INPUT: u32 = 22;
pub const NID_CLEAR_SEARCH: u32 = 23;
pub const NID_SEV_ALL: u32 = 24;
pub const NID_SEV_BASE: u32 = 25; // 25..=29 (FATAL, ERROR, WARN, INFO, DEBUG)

pub const NID_SVC_ALL: u32 = 30;
pub const NID_SVC_BASE: u32 = 31; // 31..=35 (5 services)
pub const NID_CLEAR_BUCKET: u32 = 36;

pub const NID_KPI_BURST: u32 = 40;
pub const NID_KPI_SERVICE: u32 = 41;
pub const NID_KPI_LATENCY: u32 = 42;
pub const NID_KPI_ERRRATE: u32 = 43;

pub const NID_BUCKET_BASE: u32 = 50; // 50..=65 (16 histogram buckets)

pub const NID_LOG_SCROLL: u32 = 68;
pub const NID_LOG_SLIDER: u32 = 69;
pub const NID_LOG_ROW_BASE: u32 = 70; // 70..=81 (up to 12 visible rows, parent = NID_LOG_SCROLL)
pub const NID_SCROLL_UP: u32 = 82;
pub const NID_SCROLL_DOWN: u32 = 83;

pub const NID_TAB_FIELDS: u32 = 84;
pub const NID_TAB_RAW: u32 = 85;
pub const NID_PREV_ERROR: u32 = 86;
pub const NID_NEXT_BOOKMARK: u32 = 87;
pub const NID_INSPECTOR_SUMMARY: u32 = 88;
pub const NID_INSPECTOR_BODY: u32 = 89;

pub const NID_STATUS: u32 = 90;

/// Complete declarative Semantic Control v3 command surface on `NID_APP_CTL`.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "source",
        args: "<demo|path>",
        summary: "Load log/session file from path or reload 48-event demo",
    },
    CommandSpec {
        verb: "level",
        args: "<all|fatal|error|warn|info|debug> [on|off|toggle|only]",
        summary: "Toggle, enable, disable, or isolate severity level",
    },
    CommandSpec {
        verb: "service",
        args: "<all|name|0..4>",
        summary: "Filter log stream by service name or slot",
    },
    CommandSpec {
        verb: "search",
        args: "<QUERY|clear>",
        summary: "Set substring, *wildcard*, or !negate search query",
    },
    CommandSpec {
        verb: "regex",
        args: "<PATTERN|clear>",
        summary: "Set wildcard/pattern filter query",
    },
    CommandSpec {
        verb: "bucket",
        args: "<1..16|all|peak>",
        summary: "Isolate timeline histogram bucket or clear window",
    },
    CommandSpec {
        verb: "tail",
        args: "<on|off|toggle|now>",
        summary: "Toggle tail-follow mode or jump to latest events",
    },
    CommandSpec {
        verb: "select",
        args: "<line_id|row=N|first|last>",
        summary: "Select log event by line id or visible row",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N|=N>",
        summary: "Scroll filtered log stream viewport",
    },
    CommandSpec {
        verb: "jump",
        args: "<next_error|prev_error|next_bookmark>",
        summary: "Jump selection to error or bookmarked event",
    },
    CommandSpec {
        verb: "bookmark",
        args: "<toggle|only_on|only_off|only_toggle>",
        summary: "Toggle bookmark on selected line or bookmarks-only filter",
    },
    CommandSpec {
        verb: "inspector",
        args: "<fields|raw|toggle>",
        summary: "Switch event inspector tab",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset all severity, service, search, bucket, and bookmark filters",
    },
    CommandSpec {
        verb: "export",
        args: "<csv|md|jsonl>",
        summary: "Export filtered logs as CSV, Postmortem MD, or JSONL",
    },
    CommandSpec {
        verb: "session.save",
        args: "[path]",
        summary: "Save lossless .logscope.json session file",
    },
    CommandSpec {
        verb: "session.load",
        args: "[path]",
        summary: "Load .logscope.json session or log file",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available LogScope commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full log analytics and filter summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for LogScope.
pub fn schema_json(doc: &LogDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("logscope", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the deterministic, bounded (`<= 96` nodes, strictly in-bounds and pairwise
/// non-overlapping) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &LogDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {}/{} evt | {} err | p95 {}ms | tail:{}",
        doc.source_name,
        doc.filtered_indices.len(),
        doc.entries.len(),
        doc.anomaly.error_count,
        doc.anomaly.p95_latency_ms.unwrap_or(0),
        if doc.tail_mode { "on" } else { "off" }
    );
    tree.app_control(layout::app_control_rect(), "LogScope Control", &ctl_summary);

    // 1. Top Toolbar (11 interactive controls)
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Log or Session File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_LOAD_LOG, layout::load_log_rect(), "Load Log/Session File", true, false);
    tree.button(NID_SAVE_SESSION, layout::save_session_rect(), "Save Session (.logscope.json)", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload 48-Event Incident Demo", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Filtered CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Postmortem Markdown", true, false);
    tree.button(NID_EXPORT_JSONL, layout::export_jsonl_rect(), "Export Filtered JSONL", true, false);
    tree.button(NID_NEXT_ERROR, layout::next_error_rect(), "Jump to Next Error (E)", doc.anomaly.error_count > 0, false);
    tree.button(
        NID_TOGGLE_BOOKMARK,
        layout::toggle_bookmark_rect(),
        "Toggle Bookmark on Selected Line (B)",
        doc.selected_entry().is_some(),
        doc.selected_entry().map(|e| e.bookmarked).unwrap_or(false),
    );
    let bm_lbl = format!("Bookmarks Only ({})", doc.bookmark_count);
    tree.checkbox(NID_BOOKMARKS_ONLY, layout::bookmarks_only_rect(), &bm_lbl, doc.bookmarks_only, true);
    tree.button(NID_RESET_FILTERS, layout::reset_filters_rect(), "Reset All Filters", true, false);

    // 2. Filter Bar (15 interactive controls)
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search Filter (text, *wild*, !negate)",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::clear_search_rect(),
        "Clear Search Filter",
        !doc.search_query.is_empty(),
        false,
    );

    let all_sev_lbl = format!("Severity ALL ({})", doc.severity_total_facet);
    tree.button(
        NID_SEV_ALL,
        layout::sev_all_rect(),
        &all_sev_lbl,
        true,
        doc.severity_mask == Severity::ALL_MASK,
    );
    for sev in Severity::ALL {
        let lbl = format!("Severity {} ({})", sev.label(), doc.severity_counts[sev.index()]);
        tree.checkbox(
            NID_SEV_BASE + sev.index() as u32,
            layout::sev_pill_rect(sev.index()),
            &lbl,
            doc.severity_enabled(sev),
            true,
        );
    }

    tree.button(
        NID_SVC_ALL,
        layout::svc_all_rect(),
        "Service: All",
        true,
        doc.service_filter.is_none(),
    );
    for i in 0..SERVICE_SLOT_COUNT {
        let svc = &doc.service_slots[i];
        let lbl = format!("Service: {svc}");
        let active = doc
            .service_filter
            .as_deref()
            .map(|s| s.eq_ignore_ascii_case(svc))
            .unwrap_or(false);
        tree.button(NID_SVC_BASE + i as u32, layout::svc_pill_rect(i), &lbl, true, active);
    }
    let bkt_clear_lbl = match doc.selected_bucket {
        Some(b) => format!("Clear Time Bucket (Bin {})", b + 1),
        None => String::from("Time Window: All Buckets"),
    };
    tree.button(
        NID_CLEAR_BUCKET,
        layout::clear_bucket_rect(),
        &bkt_clear_lbl,
        doc.selected_bucket.is_some(),
        doc.selected_bucket.is_some(),
    );

    // 3. Anomaly Summary KPIs (4 read-only labels)
    tree.label_val(
        NID_KPI_BURST,
        layout::kpi_burst_rect(),
        "Error Burst",
        &doc.anomaly.peak_burst_str(),
    );
    tree.label_val(
        NID_KPI_SERVICE,
        layout::kpi_service_rect(),
        "Top Failing Service",
        &doc.anomaly.top_service_str(),
    );
    tree.label_val(
        NID_KPI_LATENCY,
        layout::kpi_latency_rect(),
        "Latency p50 / p95",
        &doc.anomaly.latency_str(),
    );
    let err_val = format!(
        "{} ({}/{})",
        doc.anomaly.error_rate_str(),
        doc.anomaly.error_count,
        doc.anomaly.total_matching
    );
    tree.label_val(NID_KPI_ERRRATE, layout::kpi_errrate_rect(), "Error Rate", &err_val);

    // 4. 16-Bucket Stacked Severity Timeline Histogram (16 interactive buttons)
    for i in 0..HIST_BUCKETS {
        let b = doc.buckets[i];
        let t0 = format_axis_time(b.start_ms, doc.all_relative_ts);
        let lbl = format!("Timeline Bucket {} ({t0}, {} evt, {} err)", i + 1, b.total(), b.error_total());
        tree.button(
            NID_BUCKET_BASE + i as u32,
            layout::bucket_rect(i),
            &lbl,
            true,
            doc.selected_bucket == Some(i),
        );
    }

    // 5. Log Stream ScrollArea container, Slider position, up to 12 ListItems (parent = NID_LOG_SCROLL), & 2 Scroll buttons
    let vis_rows = doc.visible_rows_count();
    let max_scroll = doc.max_list_scroll();
    let stream_val = format!(
        "{} matching (rows {}-{}, scroll {}/{})",
        doc.filtered_indices.len(),
        if vis_rows == 0 { 0 } else { doc.list_scroll + 1 },
        doc.list_scroll + vis_rows,
        doc.list_scroll,
        max_scroll
    );
    tree.scrollarea(
        NID_LOG_SCROLL,
        layout::log_header_rect(),
        "Log Stream",
        &stream_val,
    );
    let slider_val = format!("{}/{}", doc.list_scroll, max_scroll);
    tree.slider(
        NID_LOG_SLIDER,
        layout::scroll_track_rect(),
        "Log Stream Position",
        &slider_val,
        max_scroll > 0,
        false,
    );

    for r in 0..vis_rows {
        let entry_idx = doc.filtered_indices[doc.list_scroll + r];
        let e = &doc.entries[entry_idx];
        let bm_tag = if e.bookmarked { "* " } else { "" };
        let lbl = format!("{bm_tag}#{} [{}] {}", e.id, e.level.label(), e.service);
        let val = format!("{} | {}", e.ts_display, e.message);
        tree.list_item_in(
            NID_LOG_ROW_BASE + r as u32,
            NID_LOG_SCROLL,
            layout::log_row_rect(r),
            &lbl,
            &val,
            doc.selected_entry_id == Some(e.id),
        );
    }
    let can_up = doc.list_scroll > 0;
    let can_down = doc.list_scroll + vis_rows < doc.filtered_indices.len();
    tree.button(NID_SCROLL_UP, layout::scroll_up_rect(), "Scroll Log Up", can_up, false);
    tree.button(NID_SCROLL_DOWN, layout::scroll_down_rect(), "Scroll Log Down", can_down, false);

    // 6. Structured Field Inspector (4 interactive controls + 2 summary/body nodes)
    let (summary_val, body_val) = if let Some(e) = doc.selected_entry() {
        let lat = e
            .latency_ms
            .map(|v| format!(" {v}ms"))
            .unwrap_or_default();
        let sum = format!(
            "#{} {} [{}] {}{} ({})",
            e.id,
            e.ts_display,
            e.level.label(),
            e.service,
            lat,
            e.format.badge()
        );
        let body = if doc.inspector_tab == InspectorTab::Fields {
            let mut parts = String::new();
            for (i, f) in e.fields.iter().take(6).enumerate() {
                if i > 0 {
                    parts.push_str(", ");
                }
                parts.push_str(&f.key);
                parts.push('=');
                parts.push_str(&f.value);
            }
            if parts.is_empty() {
                e.message.clone()
            } else {
                parts
            }
        } else {
            e.raw.clone()
        };
        (sum, body)
    } else {
        (String::from("No matching event"), String::from("Adjust filters to inspect events"))
    };

    tree.label_val(
        NID_INSPECTOR_SUMMARY,
        layout::inspector_summary_rect(),
        "Selected Event",
        &summary_val,
    );
    tree.tab(
        NID_TAB_FIELDS,
        layout::tab_fields_rect(),
        "Inspector: Fields",
        doc.inspector_tab == InspectorTab::Fields,
        false,
    );
    tree.tab(
        NID_TAB_RAW,
        layout::tab_raw_rect(),
        "Inspector: Raw & Context",
        doc.inspector_tab == InspectorTab::Raw,
        false,
    );
    tree.button(
        NID_PREV_ERROR,
        layout::prev_error_rect(),
        "Previous Error",
        doc.anomaly.error_count > 0,
        false,
    );
    tree.button(
        NID_NEXT_BOOKMARK,
        layout::next_bookmark_rect(),
        "Next Bookmark",
        doc.bookmark_count > 0,
        false,
    );
    tree.panel(
        NID_INSPECTOR_BODY,
        layout::inspector_body_rect(),
        "Structured Field Inspector",
        &body_val,
    );

    // 7. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote_arg(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn handle_stream_scroll(doc: &mut LogDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = doc.max_list_scroll();
    if verb_eq(s, "up") {
        doc.scroll_list(-4);
    } else if verb_eq(s, "down") {
        doc.scroll_list(4);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_list(-(VISIBLE_LOG_ROWS as isize));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_list(VISIBLE_LOG_ROWS as isize);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.set_scroll(0);
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.set_scroll(max_s);
    } else if let Some(next) = parse_adjust_delta(s, doc.list_scroll as i32, 4, 0, max_s as i32) {
        doc.set_scroll(next.max(0) as usize);
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Log stream scroll {}/{}", doc.list_scroll, max_s);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command on `NID_APP_CTL` (or `NID_LOG_SCROLL`).
pub fn execute_command(
    doc: &mut LogDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "source") {
        let target = parse_kv_arg(args, "path").unwrap_or_else(|| unquote_arg(args));
        if target.is_empty() || verb_eq(target, "demo") {
            doc.reload_demo();
            doc.sem_log.log_cmd(now_ms(), LogActor::Agent, 0, "source", "demo", "48 events");
            return SemanticOutcome::Ok;
        }
        doc.file_path = String::from(target);
        if let Err(e) = doc.load_file_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "level") {
        let (lvl_tok, mode_tok) = parse_command_line(args);
        if lvl_tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(lvl_tok, "all") {
            doc.set_all_severities();
            return SemanticOutcome::Ok;
        }
        let Some(sev) = Severity::from_token(lvl_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let mode = mode_tok.trim();
        if mode.is_empty() || verb_eq(mode, "toggle") {
            doc.toggle_severity(sev);
        } else if verb_eq(mode, "on") || mode == "1" || verb_eq(mode, "true") {
            doc.set_severity_enabled(sev, true);
        } else if verb_eq(mode, "off") || mode == "0" || verb_eq(mode, "false") {
            doc.set_severity_enabled(sev, false);
        } else if verb_eq(mode, "only") {
            doc.isolate_severity(sev);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "service") {
        let arg = unquote_arg(args);
        if arg.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(arg, "all") {
            doc.select_service_all();
            return SemanticOutcome::Ok;
        }
        if let Ok(slot) = arg.parse::<usize>() {
            if slot < SERVICE_SLOT_COUNT {
                doc.select_service_slot(slot);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        doc.set_service_filter_name(arg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "search") || verb_eq(verb, "regex") {
        let arg = parse_kv_arg(args, "query")
            .or_else(|| parse_kv_arg(args, "pattern"))
            .unwrap_or_else(|| unquote_arg(args));
        if arg.is_empty() || verb_eq(arg, "clear") {
            doc.clear_search();
        } else {
            doc.set_search_query(arg);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bucket") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(a, "all") || verb_eq(a, "clear") {
            doc.clear_bucket();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "peak") {
            if let Some(b) = doc.anomaly.peak_burst_bucket {
                doc.selected_bucket = None;
                doc.toggle_bucket(b);
                return SemanticOutcome::Ok;
            }
            doc.status = String::from("No peak error bucket available");
            return SemanticOutcome::Ok;
        }
        let Ok(one_based) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if (1..=HIST_BUCKETS).contains(&one_based) {
            doc.toggle_bucket(one_based - 1);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tail") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_tail_mode();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_tail_mode(true);
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_tail_mode(false);
        } else if verb_eq(a, "now") || verb_eq(a, "jump") {
            doc.jump_tail();
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(a, "first") {
            if let Some(&idx) = doc.filtered_indices.first() {
                let id = doc.entries[idx].id;
                doc.select_entry_by_id(id);
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "last") {
            doc.jump_tail();
            return SemanticOutcome::Ok;
        }
        if let Some(row_s) = parse_kv_arg(a, "row") {
            let Ok(r) = row_s.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            return if doc.select_visible_row(r) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            };
        }
        let id_str = a.strip_prefix('#').unwrap_or(a);
        let Ok(line_id) = id_str.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.select_entry_by_id(line_id) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }

    if verb_eq(verb, "scroll") {
        return handle_stream_scroll(doc, args);
    }

    if verb_eq(verb, "jump") {
        let a = args.trim();
        if verb_eq(a, "next_error") || verb_eq(a, "error") || verb_eq(a, "next") {
            doc.jump_next_error();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev_error") || verb_eq(a, "prev") {
            doc.jump_prev_error();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "next_bookmark") || verb_eq(a, "bookmark") {
            doc.jump_next_bookmark();
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "bookmark") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_bookmark_selected();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "only_toggle") || verb_eq(a, "only") {
            doc.toggle_bookmarks_only();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "only_on") {
            if !doc.bookmarks_only {
                doc.toggle_bookmarks_only();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "only_off") {
            if doc.bookmarks_only {
                doc.toggle_bookmarks_only();
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "inspector") {
        let a = args.trim();
        if verb_eq(a, "fields") {
            doc.inspector_tab = InspectorTab::Fields;
            doc.status = String::from("Inspector: Structured Fields");
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "raw") || verb_eq(a, "context") {
            doc.inspector_tab = InspectorTab::Raw;
            doc.status = String::from("Inspector: Raw Line & Surrounding Context");
            return SemanticOutcome::Ok;
        }
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.inspector_tab = match doc.inspector_tab {
                InspectorTab::Fields => InspectorTab::Raw,
                InspectorTab::Raw => InspectorTab::Fields,
            };
            doc.status = match doc.inspector_tab {
                InspectorTab::Fields => String::from("Inspector: Structured Fields"),
                InspectorTab::Raw => String::from("Inspector: Raw Line & Surrounding Context"),
            };
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "reset") {
        doc.reset_all_filters();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let a = args.trim();
        if verb_eq(a, "csv") {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "md") || verb_eq(a, "markdown") || verb_eq(a, "report") {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "jsonl") || verb_eq(a, "json") {
            if let Err(e) = doc.export_jsonl_to_fs(fs) {
                doc.status = format!("JSONL export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "session.save") {
        let path = parse_kv_arg(args, "path").unwrap_or_else(|| unquote_arg(args));
        if !path.is_empty() {
            doc.file_path = String::from(path);
        }
        if let Err(e) = doc.save_session_to_fs(fs) {
            doc.status = format!("Session save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "session.load") {
        let path = parse_kv_arg(args, "path").unwrap_or_else(|| unquote_arg(args));
        if !path.is_empty() {
            doc.file_path = String::from(path);
        }
        if let Err(e) = doc.load_file_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: source level service search regex bucket tail select scroll jump bookmark inspector reset export session.* status",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {}/{} evt | {} err ({}) | p95 {}ms | svc:{} | tail:{}",
            doc.source_name,
            doc.filtered_indices.len(),
            doc.entries.len(),
            doc.anomaly.error_count,
            doc.anomaly.error_rate_str(),
            doc.anomaly.p95_latency_ms.unwrap_or(0),
            doc.service_filter.as_deref().unwrap_or("all"),
            if doc.tail_mode { "on" } else { "off" }
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants)
/// directly against `LogDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut LogDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val);
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_LOG => {
            if is_click {
                if let Err(e) = doc.load_file_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SAVE_SESSION => {
            if is_click {
                if let Err(e) = doc.save_session_to_fs(fs) {
                    doc.status = format!("Session save failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_RELOAD_DEMO => {
            if is_click {
                doc.reload_demo();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_CSV => {
            if is_click {
                if let Err(e) = doc.export_csv_to_fs(fs) {
                    doc.status = format!("CSV export failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_MD => {
            if is_click {
                if let Err(e) = doc.export_markdown_to_fs(fs) {
                    doc.status = format!("Markdown export failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_JSONL => {
            if is_click {
                if let Err(e) = doc.export_jsonl_to_fs(fs) {
                    doc.status = format!("JSONL export failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_NEXT_ERROR => {
            if is_click {
                doc.jump_next_error();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_TOGGLE_BOOKMARK => {
            if is_toggle {
                doc.toggle_bookmark_selected();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_BOOKMARKS_ONLY => {
            if is_toggle {
                doc.toggle_bookmarks_only();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_RESET_FILTERS => {
            if is_click {
                doc.reset_all_filters();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SEARCH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.set_search_query(val);
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEARCH => {
            if is_click {
                doc.clear_search();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SEV_ALL => {
            if is_click {
                doc.set_all_severities();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_SEV_BASE..NID_SEV_BASE + 5).contains(&id) => {
            if is_toggle {
                let idx = (id - NID_SEV_BASE) as usize;
                doc.toggle_severity(Severity::ALL[idx]);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SVC_ALL => {
            if is_click {
                doc.select_service_all();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_SVC_BASE..NID_SVC_BASE + SERVICE_SLOT_COUNT as u32).contains(&id) => {
            if is_click {
                let slot = (id - NID_SVC_BASE) as usize;
                doc.select_service_slot(slot);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_CLEAR_BUCKET => {
            if is_click {
                doc.clear_bucket();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_BUCKET_BASE..NID_BUCKET_BASE + HIST_BUCKETS as u32).contains(&id) => {
            if is_click {
                let b = (id - NID_BUCKET_BASE) as usize;
                doc.toggle_bucket(b);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_LOG_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_stream_scroll(doc, arg)
            }
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOG_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) | SemanticAction::Scroll(arg) => {
                handle_stream_scroll(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LOG_ROW_BASE..NID_LOG_ROW_BASE + VISIBLE_LOG_ROWS as u32).contains(&id) => {
            match action {
                SemanticAction::Scroll(arg) => handle_stream_scroll(doc, arg),
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    let r = (id - NID_LOG_ROW_BASE) as usize;
                    if doc.select_visible_row(r) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_list(-4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_stream_scroll(doc, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCROLL_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_list(4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_stream_scroll(doc, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_FIELDS => {
            if is_click {
                doc.inspector_tab = InspectorTab::Fields;
                doc.status = String::from("Inspector: Structured Fields");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_TAB_RAW => {
            if is_click {
                doc.inspector_tab = InspectorTab::Raw;
                doc.status = String::from("Inspector: Raw Line & Surrounding Context");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_PREV_ERROR => {
            if is_click {
                doc.jump_prev_error();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_NEXT_BOOKMARK => {
            if is_click {
                doc.jump_next_bookmark();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_KPI_BURST
        | NID_KPI_SERVICE
        | NID_KPI_LATENCY
        | NID_KPI_ERRRATE
        | NID_INSPECTOR_SUMMARY
        | NID_INSPECTOR_BODY
        | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
