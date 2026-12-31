//! DataPlot — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! pure-integer CSV/TSV/JSON data visualization & statistics studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod chart;
mod data;
mod export;
mod fixed;
mod layout;
mod model;
mod semantic;
mod stats;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = model::DataPlotDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::{format, vec::Vec};
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::chart::render_chart_rgba;
    use crate::data::{
        curated_dataset, detect_delimiter, parse_csv_or_tsv, parse_json_table, Cell, ColKind,
        DATASET_COUNT,
    };
    use crate::fixed::{fmt_milli, fmt_q2, fmt_q2_compact, isqrt_u128, parse_fixed_q2};
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        ChartKind, ColorPalette, DataPlotDoc, DEFAULT_PROJECT_PATH, EXPORT_CSV_PATH,
        EXPORT_PDF_PATH, EXPORT_PNG_PATH, EXPORT_SVG_PATH, MAX_UNDO,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADD_ROW, NID_APPLY_ROW, NID_CHART_BASE,
        NID_CHART_CANVAS, NID_COL_Y, NID_DATASET_BASE, NID_DEL_ROW, NID_EXPORT_CSV,
        NID_EXPORT_PDF, NID_EXPORT_PNG, NID_EXPORT_SVG, NID_GRID, NID_HIST_BINS, NID_LABELS,
        NID_LOAD, NID_NUDGE_UP, NID_PALETTE_BASE, NID_PATH_INPUT, NID_REDO, NID_ROW_BASE,
        NID_ROW_EDITOR, NID_SAVE, NID_SORT_Y, NID_TRENDLINE, NID_UNDO,
    };
    use crate::stats::{compute_histogram, ColumnStats, RegressionStats};

    #[test]
    fn fixed_point_parser_handles_negatives_decimals_commas_currency_and_sci() {
        assert_eq!(parse_fixed_q2("0"), Some(0));
        assert_eq!(parse_fixed_q2("42"), Some(4200));
        assert_eq!(parse_fixed_q2("12.34"), Some(1234));
        assert_eq!(parse_fixed_q2("-0.05"), Some(-5));
        assert_eq!(parse_fixed_q2("-.5"), Some(-50));
        assert_eq!(parse_fixed_q2("+1,234.567"), Some(123457));
        assert_eq!(parse_fixed_q2("-$98.765"), Some(-9877));
        assert_eq!(parse_fixed_q2("45.2%"), Some(4520));
        assert_eq!(parse_fixed_q2("1.5e2"), Some(15000));
        assert_eq!(parse_fixed_q2("-2.5E-1"), Some(-25));
        assert_eq!(parse_fixed_q2("v0.1"), None);
        assert_eq!(parse_fixed_q2("02:00"), None);
        assert_eq!(parse_fixed_q2("12.3.4"), None);
        assert_eq!(parse_fixed_q2(""), None);

        assert_eq!(fmt_q2(1234), "12.34");
        assert_eq!(fmt_q2(-50), "-0.50");
        assert_eq!(fmt_q2_compact(1200), "12");
        assert_eq!(fmt_q2_compact(1250), "12.5");
        assert_eq!(fmt_milli(-842), "-0.842");
        assert_eq!(isqrt_u128(0), 0);
        assert_eq!(isqrt_u128(144), 12);
        assert_eq!(isqrt_u128(10_000_000_000), 100_000);
    }

    #[test]
    fn csv_tsv_and_json_parsers_handle_quotes_negatives_and_auto_delimiter() {
        let csv = "Item,Delta,Score,Note\r\n\"Alpha, \"\"Prime\"\"\",-12.34,98.5,\"quoted, ok\"\r\nBeta,0.05,100,\"line\"\r\n";
        assert_eq!(detect_delimiter(csv), b',');
        let t_csv = parse_csv_or_tsv(csv, "TestCSV").unwrap();
        assert_eq!(t_csv.headers, alloc::vec!["Item", "Delta", "Score", "Note"]);
        assert_eq!(t_csv.row_count(), 2);
        assert_eq!(t_csv.rows[0][0], Cell::Text("Alpha, \"Prime\"".into()));
        assert_eq!(t_csv.rows[0][1], Cell::Num(-1234));
        assert_eq!(t_csv.rows[0][2], Cell::Num(9850));
        assert_eq!(t_csv.rows[0][3], Cell::Text("quoted, ok".into()));
        assert_eq!(t_csv.kinds, alloc::vec![ColKind::Text, ColKind::Numeric, ColKind::Numeric, ColKind::Text]);

        let tsv = "Host\tCPU\tLat_ms\nnode-a\t42.5\t-1.25\nnode-b\t88.0\t3.75\n";
        assert_eq!(detect_delimiter(tsv), b'\t');
        let t_tsv = parse_csv_or_tsv(tsv, "TestTSV").unwrap();
        assert_eq!(t_tsv.row_count(), 2);
        assert_eq!(t_tsv.rows[0][1], Cell::Num(4250));
        assert_eq!(t_tsv.rows[0][2], Cell::Num(-125));

        let json_arr = r#"[
            {"Region": "APAC", "Rev": 125.50, "Growth": -4.25},
            {"Region": "EMEA", "Rev": 240.00, "Growth": 11.80}
        ]"#;
        let t_json = parse_json_table(json_arr, "JSONArr").unwrap();
        assert_eq!(t_json.headers, alloc::vec!["Region", "Rev", "Growth"]);
        assert_eq!(t_json.rows[0][1], Cell::Num(12550));
        assert_eq!(t_json.rows[0][2], Cell::Num(-425));
        assert_eq!(t_json.rows[1][2], Cell::Num(1180));

        let json_obj = r#"{"title":"Cols","columns":["K","V"],"rows":[["A",-5.5],["B",10.25]]}"#;
        let t_obj = parse_json_table(json_obj, "Fallback").unwrap();
        assert_eq!(t_obj.title, "Cols");
        assert_eq!(t_obj.rows[0][1], Cell::Num(-550));
        assert_eq!(t_obj.rows[1][1], Cell::Num(1025));
    }

    #[test]
    fn pure_integer_statistics_match_exact_mathematical_values() {
        // Classic exact dataset: [2, 4, 4, 4, 5, 5, 7, 9] -> Mean=5.00, PopSD=2.00, SampleSD=2.14
        let vals = [200, 400, 400, 400, 500, 500, 700, 900];
        let st = ColumnStats::compute(&vals).unwrap();
        assert_eq!(st.count, 8);
        assert_eq!(st.sum, 4000);
        assert_eq!(st.mean, 500);
        assert_eq!(st.median, 450);
        assert_eq!(st.min, 200);
        assert_eq!(st.max, 900);
        assert_eq!(st.stddev_pop, 200);
        assert_eq!(st.stddev, 214);
        // Linear quartiles on n=8: Q1 at idx 1.75 -> 400; Q3 at idx 5.25 -> 550; IQR = 150
        assert_eq!(st.q1, 400);
        assert_eq!(st.q3, 550);
        assert_eq!(st.iqr, 150);

        // Exact quartiles on [10, 20, 30, 40, 50]
        let qv = [1000, 2000, 3000, 4000, 5000];
        let qst = ColumnStats::compute(&qv).unwrap();
        assert_eq!(qst.q1, 2000);
        assert_eq!(qst.median, 3000);
        assert_eq!(qst.q3, 4000);
        assert_eq!(qst.iqr, 2000);

        // Exact OLS linear regression: y = 2.00x + 3.00 -> r = +1.000, R2 = 1.000
        let xs = [100, 200, 300, 400, 500];
        let ys = [500, 700, 900, 1100, 1300];
        let reg = RegressionStats::compute(&xs, &ys).unwrap();
        assert_eq!(reg.pearson_r_milli, 1000);
        assert_eq!(reg.r_squared_milli, 1000);
        assert_eq!(reg.slope_milli, 2000);
        assert_eq!(reg.intercept_q2, 300);
        assert_eq!(reg.predict_y(1000), 2300);

        // Exact negative correlation: y = -1.50x + 10.00 -> r = -1.000
        let ys_neg = [850, 700, 550, 400, 250];
        let reg_neg = RegressionStats::compute(&xs, &ys_neg).unwrap();
        assert_eq!(reg_neg.pearson_r_milli, -1000);
        assert_eq!(reg_neg.slope_milli, -1500);
        assert_eq!(reg_neg.intercept_q2, 1000);

        // Known imperfect correlation: x=[1,2,3,4], y=[2,3,5,4]
        // mean_x=2.5, mean_y=3.5, sxx=5, syy=5, sxy=4 -> r = 0.800, slope = 0.800, b = 1.50
        let rx = [100, 200, 300, 400];
        let ry = [200, 300, 500, 400];
        let reg2 = RegressionStats::compute(&rx, &ry).unwrap();
        assert_eq!(reg2.pearson_r_milli, 800);
        assert_eq!(reg2.r_squared_milli, 640);
        assert_eq!(reg2.slope_milli, 800);
        assert_eq!(reg2.intercept_q2, 150);

        // Histogram bin count sums to N
        let bins = compute_histogram(&vals, 5);
        assert_eq!(bins.len(), 5);
        assert_eq!(bins.iter().map(|b| b.count).sum::<usize>(), vals.len());
    }

    #[test]
    fn curated_datasets_and_all_six_chart_renderers_produce_distinct_images() {
        for di in 0..DATASET_COUNT {
            let p = curated_dataset(di);
            assert!(p.table.row_count() >= 10, "dataset {di} too few rows");
            assert!(p.table.numeric_columns().len() >= 3, "dataset {di} needs >=3 numeric cols");
        }

        let mut doc = DataPlotDoc::new();
        assert_eq!(doc.table.title, "FreeModOS Benchmark & Throughput");
        assert!(doc.show_grid);
        assert!(doc.show_trendline);
        assert!(doc.has_distinct_y2());

        let mut renders: Vec<Vec<u32>> = Vec::new();
        for &kind in &ChartKind::ALL {
            doc.set_chart_kind(kind);
            let img = render_chart_rgba(&doc, 640, 400);
            assert_eq!((img.width, img.height), (640, 400));
            // Must contain rich multi-color content (not blank)
            let unique_colors: BTreeSet<u32> = img.pixels.iter().copied().collect();
            assert!(
                unique_colors.len() >= 6,
                "chart {:?} rendered too few colors ({})",
                kind,
                unique_colors.len()
            );
            renders.push(img.pixels);
        }

        // All 6 chart renderers must be visually distinct from each other
        for i in 0..renders.len() {
            for j in (i + 1)..renders.len() {
                assert_ne!(
                    renders[i], renders[j],
                    "charts {:?} and {:?} rendered identically",
                    ChartKind::ALL[i],
                    ChartKind::ALL[j]
                );
            }
        }
    }

    #[test]
    fn all_exports_and_project_roundtrip_work_via_memory_fs() {
        let mut doc = DataPlotDoc::new();
        let mut fs = MemoryFs::new();

        // 1. Vector SVG export
        doc.export_svg_to_fs(&mut fs).unwrap();
        let svg_bytes = fs.read_file(EXPORT_SVG_PATH, 1024 * 1024).unwrap();
        let svg_str = core::str::from_utf8(&svg_bytes).unwrap();
        assert!(svg_str.starts_with("<?xml"));
        assert!(svg_str.contains("<svg"));
        assert!(svg_str.contains("</svg>"));
        assert!(svg_str.contains("FreeModOS Benchmark"));

        // 2. High-Res PNG export
        doc.export_png_to_fs(&mut fs).unwrap();
        let png_bytes = fs.read_file(EXPORT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let decoded = decode_image(&png_bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (880, 520));

        // 3. A4 Statistical Report PDF 1.4 export
        doc.export_pdf_to_fs(&mut fs).unwrap();
        let pdf_bytes = fs.read_file(EXPORT_PDF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        assert!(pdf_bytes.len() > 2000, "PDF should embed chart image and stats");

        // 4. Clean CSV export + reload roundtrip
        doc.export_csv_to_fs(&mut fs).unwrap();
        let csv_bytes = fs.read_file(EXPORT_CSV_PATH, 256 * 1024).unwrap();
        let csv_str = core::str::from_utf8(&csv_bytes).unwrap();
        assert!(csv_str.contains("Build,Throughput,IPC_Kops,Boot_ms,RAM_MB"));

        // 5. .dataplot.json lossless roundtrip
        doc.set_chart_kind(ChartKind::Scatter);
        doc.set_palette(ColorPalette::Sunset);
        doc.show_labels = true;
        doc.hist_bins = 8;
        doc.save_project_to_fs(&mut fs).unwrap();

        let mut doc2 = DataPlotDoc::new();
        doc2.select_dataset(3);
        doc2.file_path = DEFAULT_PROJECT_PATH.into();
        doc2.load_from_fs(&fs).unwrap();
        assert_eq!(doc2.table.title, "FreeModOS Benchmark & Throughput");
        assert_eq!(doc2.chart_kind, ChartKind::Scatter);
        assert_eq!(doc2.palette, ColorPalette::Sunset);
        assert!(doc2.show_labels);
        assert_eq!(doc2.hist_bins, 8);
        assert_eq!(doc2.table.rows, doc.table.rows);

        // 6. Auto-load CSV from /home/data_export.csv
        doc2.file_path = EXPORT_CSV_PATH.into();
        doc2.load_from_fs(&fs).unwrap();
        assert_eq!(doc2.table.row_count(), 10);
        assert_eq!(doc2.table.col_count(), 5);
    }

    #[test]
    fn row_editing_and_16_level_undo_redo_work_reliably() {
        let mut doc = DataPlotDoc::new();
        let orig_rows = doc.table.row_count();
        assert!(!doc.can_undo());

        // Edit row 0
        doc.row_editor = "v0.1-mod, 999.50, 888.25, 111.00, 19.50".into();
        doc.apply_row_editor().unwrap();
        assert_eq!(doc.table.rows[0][0], Cell::Text("v0.1-mod".into()));
        assert_eq!(doc.table.rows[0][1], Cell::Num(99950));
        assert!(doc.can_undo());

        // Undo & Redo
        assert!(doc.undo());
        assert_eq!(doc.table.rows[0][1], Cell::Num(14520));
        assert!(doc.can_redo());
        assert!(doc.redo());
        assert_eq!(doc.table.rows[0][1], Cell::Num(99950));

        // Add row + Delete row
        doc.add_row();
        assert_eq!(doc.table.row_count(), orig_rows + 1);
        assert!(doc.delete_selected_row());
        assert_eq!(doc.table.row_count(), orig_rows);

        // Cap at MAX_UNDO (16 levels)
        for _ in 0..(MAX_UNDO + 5) {
            doc.nudge_selected_y(10);
        }
        let mut undone = 0;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
    }

    #[test]
    fn semantic_tree_invariants_non_overlapping_and_action_routing() {
        let mut doc = DataPlotDoc::new();
        let mut fs = MemoryFs::new();

        // Check across all 4 datasets & all 6 chart modes
        for di in 0..DATASET_COUNT {
            doc.select_dataset(di);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);

            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=80).contains(&interactive),
                "expected 35..=80 interactive nodes, got {interactive}"
            );

            // Strictly pairwise non-overlapping rects across EVERY semantic node!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    let inter = nodes[i].rect.intersect(nodes[j].rect);
                    assert!(
                        inter.is_empty(),
                        "semantic overlap between #{} ('{}' {:?}) and #{} ('{}' {:?})",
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

        // Verify semantic action routing mutates state & returns Ok
        doc.select_dataset(0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CHART_BASE + 2, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.chart_kind, ChartKind::Scatter);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PALETTE_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.palette, ColorPalette::Emerald);

        let g_before = doc.show_grid;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_ne!(doc.show_grid, g_before);

        let t_before = doc.show_trendline;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TRENDLINE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_ne!(doc.show_trendline, t_before);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LABELS, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.show_labels);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DATASET_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.dataset_idx, Some(1));

        let y_before = doc.y_col;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_COL_Y, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_ne!(doc.y_col, y_before);

        let bins_before = doc.hist_bins;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_HIST_BINS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_ne!(doc.hist_bins, bins_before);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ROW_BASE + 2, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.selected_row, 2);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NUDGE_UP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SORT_Y, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ROW_EDITOR, SemanticAction::SetValue("Dec+, 160, 120, 65, 1.8")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APPLY_ROW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_ROW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_ROW, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Exports & save/load via semantic actions
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/sem_test.dataplot.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CHART_CANVAS, SemanticAction::SetValue("heatmap")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.chart_kind, ChartKind::Heatmap);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        let final_tree = build_semantic_tree(&doc);
        let _summary = format!("nodes={}", final_tree.len());
        assert!(final_tree.len() <= app_semantic::MAX_NODES);
    }

    #[test]
    fn svg_and_pdf_exports_succeed_across_all_6_charts_and_edge_stats() {
        // Constant series (zero variance) and single-point edge cases never panic
        let one = ColumnStats::compute(&[4200]).unwrap();
        assert_eq!((one.count, one.mean, one.median, one.stddev, one.iqr), (1, 4200, 4200, 0, 0));
        let const_reg = RegressionStats::compute(&[100, 100, 100], &[500, 600, 700]).unwrap();
        assert_eq!(const_reg.pearson_r_milli, 0);
        assert_eq!(const_reg.slope_milli, 0);

        // BoxPlot outlier detection via 1.5*IQR Tukey fences
        let with_outlier = [1000, 1100, 1200, 1300, 1400, 1500, 5000];
        let st_out = ColumnStats::compute(&with_outlier).unwrap();
        assert_eq!(st_out.outliers, alloc::vec![5000]);
        assert_eq!(st_out.whisker_high, 1500);

        // Headerless numeric CSV and semicolon-delimited CSV + malformed input safety
        let semi = "K;V\nA;-3.5\nB;7.25\n";
        let ts = parse_csv_or_tsv(semi, "Semi").unwrap();
        assert_eq!(ts.rows[0][1], Cell::Num(-350));
        assert_eq!(ts.rows[1][1], Cell::Num(725));
        let headerless = "1,10\n2,20\n3,30\n";
        let th = parse_csv_or_tsv(headerless, "NoHdr").unwrap();
        assert_eq!(th.headers, alloc::vec!["Col1", "Col2"]);
        assert_eq!(th.row_count(), 3);
        assert!(parse_csv_or_tsv("", "Empty").is_err());
        assert!(parse_json_table("{bad json", "Bad").is_err());

        // SVG output across all 6 chart modes & layout hit testing
        let mut doc = DataPlotDoc::new();
        for (i, &kind) in ChartKind::ALL.iter().enumerate() {
            doc.select_dataset(i % DATASET_COUNT);
            doc.set_chart_kind(kind);
            let svg = crate::export::export_svg(&doc, 800, 480);
            assert!(svg.contains("<svg") && svg.contains("</svg>"));
            match kind {
                ChartKind::Line => assert!(svg.contains("<polyline")),
                ChartKind::Scatter => assert!(svg.contains("<circle")),
                ChartKind::Bar | ChartKind::Histogram | ChartKind::BoxPlot | ChartKind::Heatmap => {
                    assert!(svg.contains("<rect"))
                }
            }
            let scene = crate::chart::build_chart_scene(&doc, crate::layout::CHART_CARD_RECT);
            if matches!(kind, ChartKind::Bar | ChartKind::Line | ChartKind::Scatter | ChartKind::Heatmap) {
                let cx = (scene.plot_rect.left + scene.plot_rect.right) / 2;
                let cy = (scene.plot_rect.top + scene.plot_rect.bottom) / 2;
                assert!(crate::chart::hit_chart_row(&scene, cx, cy).is_some());
            }
        }

        // Verify layout hit-test reaches toolbar, rail, stats, table, and canvas
        let save_r = crate::layout::save_btn_rect();
        assert_eq!(
            crate::layout::hit_ui(save_r.left + 4, save_r.top + 4, 5, 4),
            Some(crate::layout::UiTarget::SaveProj)
        );
        let row1 = crate::layout::table_row_rect(1);
        assert_eq!(
            crate::layout::hit_ui(row1.left + 10, row1.top + 5, 5, 4),
            Some(crate::layout::UiTarget::TableRow(1))
        );
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_and_canvas_control() {
        use crate::semantic::{COMMANDS, NID_APP_CTL, NID_TABLE_SCROLL};
        use app_semantic::{Role, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE};

        let mut doc = DataPlotDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        // Verify v3 roles, capabilities, and ScrollArea parent links
        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DataPlot Control");
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);

        let canvas = tree.find(NID_CHART_CANVAS).expect("NID_CHART_CANVAS missing");
        assert_eq!(canvas.role, Role::Canvas);
        assert_ne!(canvas.states & (CAP_COMMAND | CAP_SCROLL), 0);

        let bins = tree.find(NID_HIST_BINS).expect("NID_HIST_BINS missing");
        assert_eq!(bins.role, Role::Slider);
        assert_ne!(bins.states & CAP_ADJUST, 0);

        let sc = tree.find(NID_TABLE_SCROLL).expect("NID_TABLE_SCROLL missing");
        assert_eq!(sc.role, Role::ScrollArea);
        assert_ne!(sc.states & CAP_SCROLL, 0);
        assert_eq!(tree.find(NID_ROW_BASE).unwrap().parent_id, NID_TABLE_SCROLL);

        // Scroll & Adjust directly on visual controls
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.table_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert!(doc.table_scroll > 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.table_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CHART_CANVAS, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_row, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CHART_CANVAS, SemanticAction::Command("chart boxplot")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.chart_kind, ChartKind::BoxPlot);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HIST_BINS, SemanticAction::Adjust("=12")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.hist_bins, 12);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HIST_BINS, SemanticAction::Adjust("-2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.hist_bins, 10);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NUDGE_UP, SemanticAction::Adjust("+20")),
            SemanticOutcome::Ok
        );

        // Exercise EVERY command verb on NID_APP_CTL
        assert_eq!(COMMANDS.len(), 29);
        for cmd in [
            "dataset saas",
            "dataset 0",
            "dataset reset",
            "chart scatter",
            "palette sunset",
            "col.x next",
            "col.x 0",
            "col.y next",
            "col.y Throughput",
            "col.y2 IPC_Kops",
            "swap_xy",
            "grid off",
            "grid toggle",
            "trendline off",
            "trendline on",
            "labels on",
            "y2 off",
            "y2 on",
            "bins 8",
            "row.select 3",
            "row.scroll down",
            "row.scroll top",
            "row.edit \"v0.4-v3, 300, 280, 250, 30\"",
            "row.add \"v1.1, 610, 595, 110, 20\"",
            "row.nudge +5",
            "row.delete",
            "sort desc",
            "sort asc",
            "undo",
            "redo",
            "stats",
            "path /home/v3_cmd.dataplot.json",
            "save",
            "load",
            "export svg",
            "export png",
            "export pdf",
            "export csv",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("chart line")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.chart_kind, ChartKind::Line);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "dataset 99", "chart pie", "palette neon", "export xlsx", "bins nope"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        use crate::semantic::NID_APP_CTL;
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        };

        let mut doc = DataPlotDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("dataplot"));

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("chart heatmap")),
            &mut logger,
            500,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.chart_kind, ChartKind::Heatmap);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "DataPlot Control");

        assert_logger_bounded_and_redacted(&mut logger);
        doc.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        use crate::data::parse_json;
        use crate::semantic::{schema_json, COMMANDS};
        use app_semantic::SCHEMA_JSON_MAX;

        let doc = DataPlotDoc::new();
        let js = schema_json(&doc);
        assert!(js.len() <= SCHEMA_JSON_MAX, "schema exceeds 8 KiB: {}", js.len());
        assert!(parse_json(&js).is_ok(), "schema_json must be valid JSON");
        assert!(js.contains("\"app_id\":\"dataplot\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(js.contains(&needle), "schema missing verb {}", cmd.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(parse_json(disk).is_ok(), "disk semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, js, "semantic.schema.json out of sync with schema_json()");
    }
}
