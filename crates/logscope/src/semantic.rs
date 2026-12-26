//! LogScope — OS-Native Semantic UI tree builder (`<= 96` nodes, strictly
//! in-bounds & pairwise non-overlapping `Rect`s) and `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::LogDocument;
use crate::layout::{self, HIST_BUCKETS, SERVICE_SLOT_COUNT, STATUS_RECT};
use crate::model::{format_axis_time, FocusField, InspectorTab, Severity};

// Stable unique non-zero semantic node IDs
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

pub const NID_LOG_ROW_BASE: u32 = 70; // 70..=81 (up to 12 visible rows)
pub const NID_SCROLL_UP: u32 = 82;
pub const NID_SCROLL_DOWN: u32 = 83;

pub const NID_TAB_FIELDS: u32 = 84;
pub const NID_TAB_RAW: u32 = 85;
pub const NID_PREV_ERROR: u32 = 86;
pub const NID_NEXT_BOOKMARK: u32 = 87;
pub const NID_INSPECTOR_SUMMARY: u32 = 88;
pub const NID_INSPECTOR_BODY: u32 = 89;

pub const NID_STATUS: u32 = 90;

/// Build the deterministic, bounded (`<= 96` nodes, `35-80` interactive controls,
/// strictly in-bounds and pairwise non-overlapping) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &LogDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // 5. Log Stream Table (up to 12 ListItems + 2 Scroll buttons)
    let vis_rows = doc.visible_rows_count();
    for r in 0..vis_rows {
        let entry_idx = doc.filtered_indices[doc.list_scroll + r];
        let e = &doc.entries[entry_idx];
        let bm_tag = if e.bookmarked { "* " } else { "" };
        let lbl = format!("{bm_tag}#{} [{}] {}", e.id, e.level.label(), e.service);
        let val = format!("{} | {}", e.ts_display, e.message);
        tree.list_item(
            NID_LOG_ROW_BASE + r as u32,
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

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `LogDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut LogDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
        NID_LOAD_LOG if is_click => {
            if let Err(e) = doc.load_file_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_SESSION if is_click => {
            if let Err(e) = doc.save_session_to_fs(fs) {
                doc.status = format!("Session save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_demo();
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_JSONL if is_click => {
            if let Err(e) = doc.export_jsonl_to_fs(fs) {
                doc.status = format!("JSONL export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_NEXT_ERROR if is_click => {
            doc.jump_next_error();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_BOOKMARK if is_toggle => {
            doc.toggle_bookmark_selected();
            SemanticOutcome::Ok
        }
        NID_BOOKMARKS_ONLY if is_toggle => {
            doc.toggle_bookmarks_only();
            SemanticOutcome::Ok
        }
        NID_RESET_FILTERS if is_click => {
            doc.reset_all_filters();
            SemanticOutcome::Ok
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
        NID_CLEAR_SEARCH if is_click => {
            doc.clear_search();
            SemanticOutcome::Ok
        }
        NID_SEV_ALL if is_click => {
            doc.set_all_severities();
            SemanticOutcome::Ok
        }
        id if (NID_SEV_BASE..NID_SEV_BASE + 5).contains(&id) && is_toggle => {
            let idx = (id - NID_SEV_BASE) as usize;
            doc.toggle_severity(Severity::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_SVC_ALL if is_click => {
            doc.select_service_all();
            SemanticOutcome::Ok
        }
        id if (NID_SVC_BASE..NID_SVC_BASE + SERVICE_SLOT_COUNT as u32).contains(&id) && is_click => {
            let slot = (id - NID_SVC_BASE) as usize;
            doc.select_service_slot(slot);
            SemanticOutcome::Ok
        }
        NID_CLEAR_BUCKET if is_click => {
            doc.clear_bucket();
            SemanticOutcome::Ok
        }
        id if (NID_BUCKET_BASE..NID_BUCKET_BASE + HIST_BUCKETS as u32).contains(&id) && is_click => {
            let b = (id - NID_BUCKET_BASE) as usize;
            doc.toggle_bucket(b);
            SemanticOutcome::Ok
        }
        id if (NID_LOG_ROW_BASE..NID_LOG_ROW_BASE + layout::VISIBLE_LOG_ROWS as u32).contains(&id)
            && is_click =>
        {
            let r = (id - NID_LOG_ROW_BASE) as usize;
            if doc.select_visible_row(r) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_SCROLL_UP if is_click => {
            doc.scroll_list(-4);
            SemanticOutcome::Ok
        }
        NID_SCROLL_DOWN if is_click => {
            doc.scroll_list(4);
            SemanticOutcome::Ok
        }
        NID_TAB_FIELDS if is_click => {
            doc.inspector_tab = InspectorTab::Fields;
            doc.status = String::from("Inspector: Structured Fields");
            SemanticOutcome::Ok
        }
        NID_TAB_RAW if is_click => {
            doc.inspector_tab = InspectorTab::Raw;
            doc.status = String::from("Inspector: Raw Line & Surrounding Context");
            SemanticOutcome::Ok
        }
        NID_PREV_ERROR if is_click => {
            doc.jump_prev_error();
            SemanticOutcome::Ok
        }
        NID_NEXT_BOOKMARK if is_click => {
            doc.jump_next_bookmark();
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::NotFound,
    }
}
