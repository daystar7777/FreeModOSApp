//! LogScope — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! structured log analyzer, timeline histogram & anomaly inspector.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod model;
mod semantic;
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::LogDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{
        integer_percentile_sorted, LogDocument, CSV_EXPORT_PATH, JSONL_EXPORT_PATH,
        MD_EXPORT_PATH, SESSION_EXPORT_PATH,
    };
    use crate::layout::{HIST_BUCKETS, WIN_H, WIN_W};
    use crate::model::{
        glob_match_ci, matches_query, parse_json_object, parse_log_line, parse_log_text,
        InspectorTab, LogFormat, Severity,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL,
        NID_BOOKMARKS_ONLY, NID_BUCKET_BASE, NID_CLEAR_BUCKET, NID_CLEAR_SEARCH, NID_EXPORT_CSV,
        NID_EXPORT_JSONL, NID_EXPORT_MD, NID_LOAD_LOG, NID_LOG_ROW_BASE, NID_LOG_SCROLL,
        NID_LOG_SLIDER, NID_NEXT_BOOKMARK, NID_NEXT_ERROR, NID_PATH_INPUT, NID_PREV_ERROR,
        NID_RELOAD_DEMO, NID_RESET_FILTERS, NID_SAVE_SESSION, NID_SCROLL_DOWN, NID_SCROLL_UP,
        NID_SEARCH_INPUT, NID_SEV_ALL, NID_SEV_BASE, NID_STATUS, NID_SVC_ALL, NID_SVC_BASE,
        NID_TAB_FIELDS, NID_TAB_RAW, NID_TOGGLE_BOOKMARK,
    };
    use crate::showcase::SHOWCASE_DEFAULT_SELECTED_ID;

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        !(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top)
    }

    fn assert_strictly_non_overlapping(tree: &app_semantic::SemanticTree) {
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i].rect, nodes[j].rect),
                    "semantic nodes {} ('{}', {:?}) and {} ('{}', {:?}) overlap!",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect
                );
            }
        }
    }

    #[test]
    fn showcase_initializes_48_mixed_events_and_selects_error_line() {
        let doc = LogDocument::new();
        assert_eq!(doc.entries.len(), 48, "must preload exactly 48 incident events");
        assert_eq!(doc.filtered_indices.len(), 48);

        // Must contain all 3 formats (JSONL, Syslog, FreeModOS COM2)
        assert!(doc.format_counts[0] >= 15, "expected JSONL events");
        assert!(doc.format_counts[1] >= 12, "expected Syslog events");
        assert!(doc.format_counts[2] >= 10, "expected FreeModOS COM2 events");
        assert_eq!(
            doc.format_counts[0] + doc.format_counts[1] + doc.format_counts[2] + doc.format_counts[3],
            48
        );

        // Must contain all 5 severities and all 5 services
        for sev in Severity::ALL {
            assert!(
                doc.severity_counts[sev.index()] > 0,
                "expected at least one {:?} event",
                sev
            );
        }
        for svc in ["store-api", "pkgd", "netsrv", "peldr", "authd"] {
            assert!(
                doc.entries.iter().any(|e| e.service == svc),
                "missing service {svc}"
            );
        }

        // Opens on selected ERROR line with structured fields
        assert_eq!(doc.selected_entry_id, Some(SHOWCASE_DEFAULT_SELECTED_ID));
        let sel = doc.selected_entry().expect("selected entry");
        assert_eq!(sel.level, Severity::Error);
        assert_eq!(sel.service, "store-api");
        assert_eq!(sel.format, LogFormat::Jsonl);
        assert_eq!(sel.latency_ms, Some(482));
        assert_eq!(sel.field_value("req_id"), Some("req-908"));
        assert_eq!(sel.field_value("err_code"), Some("E_TLS_POOL"));

        // Histogram bucket sum must equal 48
        let hist_sum: usize = doc.buckets.iter().map(|b| b.total()).sum();
        assert_eq!(hist_sum, 48);
    }

    #[test]
    fn multi_format_parser_detects_jsonl_syslog_rfc3164_com2_and_plain() {
        let jsonl = parse_log_line(
            1,
            r#"{"ts":"2026-12-26T11:42:08.412Z","level":"ERROR","service":"store-api","latency_ms":482,"msg":"Quote \"escaped\" retry","code":503}"#,
            0,
        );
        assert_eq!(jsonl.format, LogFormat::Jsonl);
        assert_eq!(jsonl.level, Severity::Error);
        assert_eq!(jsonl.service, "store-api");
        assert_eq!(jsonl.latency_ms, Some(482));
        assert_eq!(jsonl.ts_display, "11:42:08.412");
        assert_eq!(jsonl.message, "Quote \"escaped\" retry");
        assert_eq!(jsonl.field_value("code"), Some("503"));

        let syslog = parse_log_line(
            2,
            r#"2026-12-26T11:42:08Z [WARN] netsrv: TLS handshake retry host=cdn-kr-01 reason="peer reset" rtt_ms=296"#,
            0,
        );
        assert_eq!(syslog.format, LogFormat::Syslog);
        assert_eq!(syslog.level, Severity::Warn);
        assert_eq!(syslog.service, "netsrv");
        assert_eq!(syslog.latency_ms, Some(296));
        assert_eq!(syslog.field_value("host"), Some("cdn-kr-01"));
        assert_eq!(syslog.field_value("reason"), Some("peer reset"));

        let rfc3164 = parse_log_line(
            3,
            "Dec 26 11:42:15 node01 authd[412]: token validation failed err=EACCES dur=45ms",
            0,
        );
        assert_eq!(rfc3164.format, LogFormat::Syslog);
        assert_eq!(rfc3164.level, Severity::Error);
        assert_eq!(rfc3164.service, "authd");
        assert_eq!(rfc3164.latency_ms, Some(45));
        assert_eq!(rfc3164.field_value("err"), Some("EACCES"));

        let com2 = parse_log_line(
            4,
            "[12.408] peldr: loaded /bin/store-api segs=4 base=0x400000 dur_ms=18",
            0,
        );
        assert_eq!(com2.format, LogFormat::KernelCom2);
        assert_eq!(com2.level, Severity::Info);
        assert_eq!(com2.service, "peldr");
        assert_eq!(com2.ts_ms, 12_408);
        assert_eq!(com2.ts_display, "+12.408s");
        assert_eq!(com2.latency_ms, Some(18));
        assert_eq!(com2.field_value("segs"), Some("4"));

        let com2_err = parse_log_line(
            5,
            "[51.720] [ERROR] peldr: verify_sig failed pkg=store-api.fmp rc=-13 dur_ms=64",
            0,
        );
        assert_eq!(com2_err.format, LogFormat::KernelCom2);
        assert_eq!(com2_err.level, Severity::Error);
        assert_eq!(com2_err.service, "peldr");
        assert_eq!(com2_err.latency_ms, Some(64));

        let plain = parse_log_line(6, "unexpected timeout on worker took 310ms", 1000);
        assert_eq!(plain.format, LogFormat::Plain);
        assert_eq!(plain.level, Severity::Error);
        assert_eq!(plain.latency_ms, Some(310));

        // Mixed wall-clock + COM2 alignment keeps timestamps in same timeline window
        let mixed = parse_log_text(
            "2026-12-26T11:42:00Z [INFO] pkgd: start\n\
             [10.000] peldr: boot\n\
             [30.500] peldr: ready\n\
             2026-12-26T11:42:40Z [INFO] pkgd: done",
        );
        assert_eq!(mixed.len(), 4);
        assert_eq!(mixed[1].ts_ms, mixed[0].ts_ms);
        assert_eq!(mixed[2].ts_ms, mixed[0].ts_ms + 20_500);
        assert!(mixed[2].ts_ms < mixed[3].ts_ms);
    }

    #[test]
    fn severity_service_search_wildcard_negation_bucket_and_bookmark_filtering() {
        let mut doc = LogDocument::new();

        // Severity toggles + exact faceted counts
        let orig_err = doc.severity_counts[Severity::Error.index()];
        let orig_ftl = doc.severity_counts[Severity::Fatal.index()];
        doc.toggle_severity(Severity::Info);
        doc.toggle_severity(Severity::Debug);
        doc.toggle_severity(Severity::Warn);
        assert_eq!(doc.filtered_indices.len(), orig_err + orig_ftl);
        // Faceted count for INFO remains non-zero even while INFO is toggled off
        assert!(doc.severity_counts[Severity::Info.index()] > 0);
        assert!(doc
            .filtered_indices
            .iter()
            .all(|&i| doc.entries[i].level.is_error_or_fatal()));

        doc.set_all_severities();
        assert_eq!(doc.filtered_indices.len(), 48);

        // Service filter
        doc.select_service_slot(0); // store-api
        assert_eq!(doc.service_filter.as_deref(), Some("store-api"));
        assert!(!doc.filtered_indices.is_empty());
        assert!(doc
            .filtered_indices
            .iter()
            .all(|&i| doc.entries[i].service == "store-api"));
        doc.select_service_all();
        assert_eq!(doc.filtered_indices.len(), 48);

        // Wildcard & negation pattern filter
        assert!(glob_match_ci("tls*retry", "TLS handshake retry"));
        assert!(!glob_match_ci("tls*retry", "TLS pool healthy"));

        doc.set_search_query("cdn-kr-* !cdn-kr-02");
        assert!(!doc.filtered_indices.is_empty());
        for &idx in &doc.filtered_indices {
            let e = &doc.entries[idx];
            assert!(matches_query(e, "cdn-kr-* !cdn-kr-02"));
            assert!(!e.raw.contains("cdn-kr-02"));
        }

        doc.set_search_query("tls*exhausted");
        assert!(doc.filtered_indices.len() >= 2);
        doc.clear_search();
        assert_eq!(doc.filtered_indices.len(), 48);

        // Clickable 16-bucket histogram isolation
        let peak_b = doc.anomaly.peak_burst_bucket.expect("peak burst bucket");
        let expected_in_bucket = doc.buckets[peak_b].total();
        assert!(expected_in_bucket > 0);
        doc.toggle_bucket(peak_b);
        assert_eq!(doc.selected_bucket, Some(peak_b));
        assert_eq!(doc.filtered_indices.len(), expected_in_bucket);
        doc.toggle_bucket(peak_b);
        assert_eq!(doc.selected_bucket, None);
        assert_eq!(doc.filtered_indices.len(), 48);

        // Bookmarking (B) + Bookmarks Only + Next Error (E)
        let init_bm = doc.bookmark_count;
        doc.select_visible_row(0);
        assert!(doc.toggle_bookmark_selected());
        assert_eq!(doc.bookmark_count, init_bm + 1);
        doc.toggle_bookmarks_only();
        assert!(doc.bookmarks_only);
        assert_eq!(doc.filtered_indices.len(), doc.bookmark_count);
        assert!(doc.filtered_indices.iter().all(|&i| doc.entries[i].bookmarked));
        doc.toggle_bookmarks_only();
        assert_eq!(doc.filtered_indices.len(), 48);

        let before_id = doc.selected_entry_id;
        assert!(doc.jump_next_error());
        assert_ne!(doc.selected_entry_id, before_id);
        assert!(doc.selected_entry().unwrap().level.is_error_or_fatal());
    }

    #[test]
    fn exact_integer_p50_p95_latency_and_burst_anomaly_math() {
        // Nearest-rank integer percentile verification
        assert_eq!(integer_percentile_sorted(&[], 50), None);
        assert_eq!(integer_percentile_sorted(&[42], 50), Some(42));
        assert_eq!(integer_percentile_sorted(&[42], 95), Some(42));
        let ten: Vec<u32> = (1..=10).map(|x| x * 10).collect();
        assert_eq!(integer_percentile_sorted(&ten, 50), Some(50));
        assert_eq!(integer_percentile_sorted(&ten, 95), Some(100));
        let twenty: Vec<u32> = (1..=20).map(|x| x * 10).collect();
        assert_eq!(integer_percentile_sorted(&twenty, 50), Some(100));
        assert_eq!(integer_percentile_sorted(&twenty, 95), Some(190));

        // 48-event production incident anomaly metrics
        let doc = LogDocument::new();
        assert_eq!(doc.anomaly.total_matching, 48);
        assert_eq!(doc.anomaly.fatal_count, 2);
        assert_eq!(doc.anomaly.error_count, 14);
        assert_eq!(doc.anomaly.error_rate_tenths, 292); // 14/48 = 29.166% -> 29.2%
        assert_eq!(doc.anomaly.error_rate_str(), "29.2%");
        assert_eq!(doc.anomaly.top_failing_service, "store-api");
        assert_eq!(doc.anomaly.top_failing_errors, 6);
        assert!(doc.anomaly.peak_burst_bucket.is_some());
        assert!(doc.anomaly.peak_burst_errors >= 3);
        assert!(doc.anomaly.p50_latency_ms.is_some());
        assert!(doc.anomaly.p95_latency_ms.is_some());
        assert!(doc.anomaly.p95_latency_ms.unwrap() > doc.anomaly.p50_latency_ms.unwrap());
        assert_eq!(doc.anomaly.max_latency_ms, Some(1240));
    }

    #[test]
    fn exports_csv_markdown_jsonl_and_logscope_session_roundtrip_via_memory_fs() {
        let mut doc = LogDocument::new();
        let mut fs = MemoryFs::new();

        // Filter to ERROR+FATAL on all services + verify exports
        doc.toggle_severity(Severity::Info);
        doc.toggle_severity(Severity::Debug);
        doc.toggle_severity(Severity::Warn);
        let err_rows = doc.filtered_indices.len();
        assert_eq!(err_rows, 14);

        doc.export_csv_to_fs(&mut fs).expect("export CSV");
        doc.export_markdown_to_fs(&mut fs).expect("export Markdown");
        doc.export_jsonl_to_fs(&mut fs).expect("export JSONL");
        doc.save_session_to_fs(&mut fs).expect("save session");

        // 1. Validate CSV
        let csv_bytes = fs.read_file(CSV_EXPORT_PATH, 256 * 1024).expect("read CSV");
        let csv_str = core::str::from_utf8(&csv_bytes).unwrap();
        let csv_lines: Vec<&str> = csv_str.lines().collect();
        assert_eq!(csv_lines.len(), err_rows + 1);
        assert!(csv_lines[0].starts_with("line,timestamp,level,service,format,latency_ms"));
        assert!(csv_str.contains("store-api"));
        assert!(csv_str.contains("E_TLS_POOL"));

        // 2. Validate Postmortem Markdown
        let md_bytes = fs.read_file(MD_EXPORT_PATH, 256 * 1024).expect("read MD");
        let md_str = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md_str.contains("# LogScope Incident Postmortem Report"));
        assert!(md_str.contains("## Anomaly & Latency Summary"));
        assert!(md_str.contains("## Bookmarked Evidence"));
        assert!(md_str.contains("## Error & Fatal Timeline"));
        assert!(md_str.contains("p95 Latency"));
        assert!(md_str.contains("store-api"));

        // 3. Validate Filtered JSONL — every line must parse as a valid JSON object
        let jsonl_bytes = fs.read_file(JSONL_EXPORT_PATH, 256 * 1024).expect("read JSONL");
        let jsonl_str = core::str::from_utf8(&jsonl_bytes).unwrap();
        let jsonl_lines: Vec<&str> = jsonl_str.lines().collect();
        assert_eq!(jsonl_lines.len(), err_rows);
        for line in &jsonl_lines {
            let obj = parse_json_object(line).expect("exported JSONL line must be valid JSON");
            assert!(obj.iter().any(|(k, _)| k == "service"));
            assert!(obj.iter().any(|(k, _)| k == "level"));
            assert!(obj.iter().any(|(k, _)| k == "msg"));
        }

        // 4. Validate lossless `.logscope.json` session round-trip
        doc.select_service_slot(0); // store-api
        doc.set_search_query("circuit");
        doc.save_session_to_fs(&mut fs).expect("resave session");

        let mut restored = LogDocument::new();
        restored.file_path = alloc::string::String::from(SESSION_EXPORT_PATH);
        restored.load_file_from_fs(&fs).expect("load session");
        assert_eq!(restored.entries.len(), 48);
        assert_eq!(restored.severity_mask, doc.severity_mask);
        assert_eq!(restored.service_filter, doc.service_filter);
        assert_eq!(restored.search_query, "circuit");
        assert_eq!(restored.bookmark_count, doc.bookmark_count);
        assert_eq!(restored.filtered_indices, doc.filtered_indices);

        // 5. Validate loading an external mixed `.log` file from `/home`
        let ext_log = "[1.200] peldr: loaded /bin/demo dur_ms=7\n\
                       {\"ts\":\"2026-12-26T12:00:01Z\",\"level\":\"ERROR\",\"service\":\"billing\",\"latency_ms\":310,\"msg\":\"charge failed\"}\n\
                       2026-12-26T12:00:02Z [WARN] billing: retry attempt=1 rtt_ms=140\n";
        fs.insert_file("/home/billing.log", ext_log.as_bytes());
        restored.file_path = alloc::string::String::from("/home/billing.log");
        restored.load_file_from_fs(&fs).expect("load external .log");
        assert_eq!(restored.entries.len(), 3);
        assert_eq!(restored.anomaly.top_failing_service, "billing");
        assert_eq!(restored.anomaly.p95_latency_ms, Some(310));
    }

    #[test]
    fn semantic_ui_invariants_non_overlap_and_all_actions() {
        let mut doc = LogDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&tree);
        assert_eq!(tree.len(), 70);
        assert!(tree.len() <= app_semantic::MAX_NODES);
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(interactive_count, 63);
        assert!(
            (35..=80).contains(&interactive_count),
            "expected 35..=80 interactive controls, got {interactive_count}"
        );

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "LogScope Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let scroll_area = tree.find(NID_LOG_SCROLL).expect("NID_LOG_SCROLL");
        assert_eq!(scroll_area.role, Role::ScrollArea);
        assert_ne!(scroll_area.states & CAP_SCROLL, 0);
        assert_eq!(tree.find(NID_LOG_ROW_BASE).unwrap().parent_id, NID_LOG_SCROLL);

        let slider = tree.find(NID_LOG_SLIDER).expect("NID_LOG_SLIDER");
        assert_eq!(slider.role, Role::Slider);
        assert_ne!(slider.states & CAP_ADJUST, 0);

        let fp0 = tree.fingerprint();

        // Filter via semantic search input
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEARCH_INPUT, SemanticAction::SetValue("tls*")),
            SemanticOutcome::Ok
        );
        assert!(!doc.filtered_indices.is_empty());
        let t1 = build_semantic_tree(&doc);
        t1.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&t1);
        assert_ne!(t1.fingerprint(), fp0);

        // Clear search
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_SEARCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices.len(), 48);

        // Toggle severity & restore ALL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEV_BASE + 3, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.severity_enabled(Severity::Info));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEV_ALL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.severity_mask, Severity::ALL_MASK);

        // Service pill & All
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SVC_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.service_filter.as_deref(), Some("netsrv"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SVC_ALL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.service_filter, None);

        // Bucket isolation & clear
        let b = doc.anomaly.peak_burst_bucket.unwrap().min(HIST_BUCKETS - 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BUCKET_BASE + b as u32, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_bucket, Some(b));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_BUCKET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_bucket, None);

        // Row selection, scroll, bookmark toggle, bookmarks-only, jumps, inspector tabs
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCROLL_DOWN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCROLL_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_BOOKMARK, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOOKMARKS_ONLY, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.bookmarks_only);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET_FILTERS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!doc.bookmarks_only);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEXT_ERROR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREV_ERROR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEXT_BOOKMARK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_RAW, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.inspector_tab, InspectorTab::Raw);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_FIELDS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.inspector_tab, InspectorTab::Fields);

        // Exports, session save, and load via semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_JSONL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_SESSION, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue(SESSION_EXPORT_PATH)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_LOG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        let final_tree = build_semantic_tree(&doc);
        final_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&final_tree);
    }

    #[test]
    fn layout_hit_testing_matches_every_interactive_semantic_node_and_handles_empty_filter() {
        let mut doc = LogDocument::new();
        let tree = build_semantic_tree(&doc);
        let vis = doc.visible_rows_count();

        // Center of every clickable visual interactive semantic node must hit a valid UiTarget
        for node in tree.nodes() {
            if (node.states & ST_INTERACTIVE) != 0
                && node.id != NID_APP_CTL
                && !matches!(node.role, Role::ScrollArea | Role::Slider)
            {
                let cx = (node.rect.left + node.rect.right) / 2;
                let cy = (node.rect.top + node.rect.bottom) / 2;
                assert!(
                    crate::layout::hit_ui(cx, cy, vis).is_some(),
                    "interactive node {} ('{}') center ({cx},{cy}) missed layout::hit_ui",
                    node.id,
                    node.label
                );
            }
        }

        // Unmatched search query cleanly produces 0 results without panicking, keeping semantic tree valid
        doc.set_search_query("nonexistent_token_xyz_999");
        assert_eq!(doc.filtered_indices.len(), 0);
        assert_eq!(doc.visible_rows_count(), 0);
        assert_eq!(doc.anomaly.error_count, 0);
        assert_eq!(doc.anomaly.p50_latency_ms, None);
        assert_eq!(doc.anomaly.p95_latency_ms, None);
        assert!(!doc.jump_next_error());
        assert!(!doc.jump_prev_error());
        assert!(!doc.jump_next_bookmark());
        let empty_tree = build_semantic_tree(&doc);
        empty_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&empty_tree);
        let empty_interactive = empty_tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&empty_interactive),
            "even when filtered to 0 rows, expected 35..=80 interactive controls, got {empty_interactive}"
        );
    }

    #[test]
    fn v3_app_ctl_commands_set_value_fallback_scroll_adjust_and_errors() {
        let mut doc = LogDocument::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("level error only")),
            SemanticOutcome::Ok
        );
        assert!(doc.filtered_indices.iter().all(|&i| doc.entries[i].level == Severity::Error));

        // Level all + regex/search + service + bucket + tail + select + jump + bookmark + inspector
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("level all")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices.len(), 48);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("regex tls*")),
            SemanticOutcome::Ok
        );
        assert!(!doc.filtered_indices.is_empty());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("search clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("service store-api")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.service_filter.as_deref(), Some("store-api"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("service all")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bucket peak")),
            SemanticOutcome::Ok
        );
        assert!(doc.selected_bucket.is_some());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bucket all")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_bucket, None);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tail on")),
            SemanticOutcome::Ok
        );
        assert!(doc.tail_mode);
        assert_eq!(doc.list_scroll, doc.max_list_scroll());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tail off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.tail_mode);

        // Scroll & Adjust on NID_LOG_SCROLL and NID_LOG_SLIDER
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SLIDER, SemanticAction::Adjust("+8")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 8);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SLIDER, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SLIDER, SemanticAction::SetValue("=10")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 10);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, doc.max_list_scroll());

        // Select, jump, bookmark, inspector, export, session, source, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("select first")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("jump next_error")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bookmark toggle")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("inspector raw")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.inspector_tab, InspectorTab::Raw);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export csv")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export md")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export jsonl")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("session.save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("source demo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("source"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        // Unsupported & NotFound semantics
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("unknown_verb")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_schema_json_synced() {
        let mut doc = LogDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty(), "app.start must be recorded at startup");
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("logscope");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("search tls*")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "LogScope Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);

        // Schema JSON verification & disk sync
        let fresh_doc = LogDocument::new();
        let json = schema_json(&fresh_doc);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema_json too large: {}", json.len());
        assert!(parse_json_object(&json).is_some(), "schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"logscope\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema_json missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json(&LogDocument::new())");
    }

    #[test]
    fn pure_com2_log_and_home_auto_discovery_via_memory_fs() {
        let mut fs = MemoryFs::new();
        let com2_only = "[1.050] peldr: init abi=v3 dur_ms=4\n\
                         [4.200] [WARN] peldr: slow symbol lookup sym=vk_draw dur_ms=85\n\
                         [9.800] [ERROR] peldr: missing dep libfoo.so rc=-2 dur_ms=112\n";
        fs.insert_file("/home/com2_boot.log", com2_only.as_bytes());

        // Default path `/home/sample_incident.log` doesn't exist -> auto-discovers `/home/com2_boot.log`
        let mut doc = LogDocument::new();
        doc.load_file_from_fs(&fs).expect("auto-discover /home/com2_boot.log");
        assert_eq!(doc.file_path, "/home/com2_boot.log");
        assert_eq!(doc.entries.len(), 3);
        assert!(doc.all_relative_ts);
        assert_eq!(doc.format_counts[2], 3);
        assert_eq!(doc.anomaly.error_count, 1);
        assert_eq!(doc.anomaly.top_failing_service, "peldr");
        assert_eq!(doc.anomaly.p95_latency_ms, Some(112));
        assert_eq!(doc.selected_entry().unwrap().level, Severity::Error);
    }
}
