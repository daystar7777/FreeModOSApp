//! StencilStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! stencil design, automatic island/bridge checker & plotter/laser cutting preparation studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod export;
mod geom;
mod layout;
mod raster;
mod semantic;
mod stencil_font;
mod trace;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::StencilDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{InspectorTab, OpLayer, StencilDoc, StencilKind, Tool, UnitMode};
    use crate::export::{export_dxf, export_gcode, export_pdf, export_svg};
    use crate::layout::{WIN_H, WIN_W};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_AUTO_BRIDGE_ALL, NID_EXPORT_DXF,
        NID_EXPORT_GCODE, NID_EXPORT_PDF, NID_EXPORT_SVG, NID_MIRROR_VINYL, NID_OPEN_IMAGE,
        NID_OP_LAYER_BASE, NID_OUTPUT_PATH, NID_QUICK_ADD, NID_REG_MARKS, NID_RUN_ISLAND_CHECK,
        NID_TAB_EXPORT, NID_TAB_STENCIL, NID_TAB_TRACE, NID_TEXT_INPUT, NID_TOOL_BASE,
        NID_TRACE_DEMO, NID_UNITS_TOGGLE, NID_WEEDING_BOX,
    };
    use crate::trace::make_demo_trace_image;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{encode_png, parse_xml, FsBackend, MemoryFs};

    #[test]
    fn botanical_starter_detects_floating_island_and_auto_bridge_resolves_it() {
        let mut doc = StencilDoc::new();
        // Starter Botanical Badge must have Cut outer frame, Score fold lines, Engrave text,
        // and 1 intentional floating inner island!
        assert!(doc.items.iter().any(|i| i.layer == OpLayer::Cut));
        assert!(doc.items.iter().any(|i| i.layer == OpLayer::Score));
        assert!(doc.items.iter().any(|i| i.layer == OpLayer::Engrave));
        assert_eq!(
            doc.report.floating_islands.len(),
            1,
            "Botanical Badge starter must immediately flag 1 intentional floating inner island"
        );

        // One-click Auto-Bridge generates structural bridge bars & drops floating islands to 0
        let added = doc.auto_bridge_all();
        assert!(added >= 2, "Auto-Bridge should add opposing horizontal/vertical bridge bars");
        assert_eq!(doc.report.floating_islands.len(), 0, "All floating islands must be resolved");
        assert_eq!(doc.report.bridged_islands, 1);

        // Adding a Ring or Stencil-Letter 'O' immediately detects a new floating island!
        doc.add_quick_item(Tool::Ring);
        assert_eq!(doc.report.floating_islands.len(), 1);
        doc.text_draft = String::from("A");
        doc.add_quick_item(Tool::StencilLetter);
        assert_eq!(doc.report.floating_islands.len(), 2);

        // Auto-Bridge resolves both newly added islands cleanly!
        let added2 = doc.auto_bridge_all();
        assert!(added2 >= 4);
        assert_eq!(doc.report.floating_islands.len(), 0);
    }

    #[test]
    fn vinyl_horizontal_mirror_flips_all_coordinates_and_is_involution() {
        let mut doc = StencilDoc::new();
        // Add an off-center rectangle & stencil letter so horizontal reflection is non-trivial
        doc.add_quick_item(Tool::Rect);
        doc.nudge_selected(-45.0, 10.0);
        let id = doc.selected.unwrap();
        let before_bb = doc.selected_item().unwrap().bbox();
        let before_cx = before_bb.center().x;
        let before_cy = before_bb.center().y;
        assert!(before_cx < 130.0, "test item should be left of mat center");
        assert!(!doc.mirrored_htv);

        doc.mirror_horizontal();
        assert!(doc.mirrored_htv);
        let mid_bb = doc.selected_item().unwrap().bbox();
        assert!(
            ((mid_bb.center().x) - (doc.mat_w_mm - before_cx)).abs() < 0.05,
            "Mirrored X center must equal mat_w - orig_cx"
        );
        assert!((mid_bb.center().y - before_cy).abs() < 0.05);

        // Second horizontal mirror restores exact original coordinates
        doc.mirror_horizontal();
        assert!(!doc.mirrored_htv);
        let after_bb = doc.items.iter().find(|i| i.id == id).unwrap().bbox();
        assert!((after_bb.center().x - before_cx).abs() < 0.05);
        assert!((after_bb.center().y - before_cy).abs() < 0.05);
    }

    #[test]
    fn cut_path_length_and_time_calculation_accuracy() {
        let mut doc = StencilDoc::new();
        doc.new_blank_mat();
        doc.weeding_box = false;

        // Place an exact 100 x 50 mm unrounded rectangle on Cut layer (perimeter = 300.0 mm)
        doc.items.push(crate::engine::StencilItem {
            id: 100,
            name: String::from("100x50 Test Rect"),
            layer: OpLayer::Cut,
            kind: StencilKind::Rect { cx: 150.0, cy: 150.0, w: 100.0, h: 50.0, r: 0.0 },
            rotation_deg: 0.0,
            mirrored: false,
        });
        doc.recompute_analysis();
        assert!(
            (doc.report.cut_length_mm - 300.0).abs() < 0.5,
            "Expected 300.0 mm cut perimeter, got {:.2}",
            doc.report.cut_length_mm
        );
        assert!(doc.report.est_time_sec > 18.0 && doc.report.est_time_sec < 30.0);

        // Enabling Weeding Box increases cut length by the padded box perimeter
        doc.weeding_box = true;
        doc.recompute_analysis();
        assert!(doc.report.cut_length_mm > 650.0, "Weeding box must add outer cut perimeter");
    }

    #[test]
    fn svg_cutting_export_has_exact_mm_units_and_color_coded_layers() {
        let mut doc = StencilDoc::new();
        doc.auto_bridge_all();
        let svg = export_svg(&doc);

        assert!(svg.contains("width=\"300.00mm\""));
        assert!(svg.contains("height=\"300.00mm\""));
        assert!(svg.contains("viewBox=\"0 0 300.00 300.00\""));
        assert!(svg.contains("id=\"layer-cut\"") && svg.contains("stroke=\"#ef4444\""));
        assert!(svg.contains("id=\"layer-score\"") && svg.contains("stroke=\"#3b82f6\""));
        assert!(svg.contains("id=\"layer-engrave\"") && svg.contains("stroke=\"#f59e0b\""));
        assert!(svg.contains("id=\"layer-bridge\"") && svg.contains("#10b981"));
        assert!(svg.contains("id=\"layer-registration\""));

        // Must parse cleanly as strict XML 1.0
        let root = parse_xml(&svg).expect("exported SVG must be valid XML");
        assert_eq!(root.local(), "svg");
        assert!(root.find_all("path").len() >= 10);
    }

    #[test]
    fn dxf_export_contains_valid_ac1009_structure_and_cut_score_engrave_layers() {
        let mut doc = StencilDoc::new();
        doc.auto_bridge_all();
        let dxf = export_dxf(&doc);

        assert!(dxf.contains("$ACADVER\n1\nAC1009\n"));
        assert!(dxf.contains("$INSUNITS\n70\n4\n"));
        assert!(dxf.contains("0\nLAYER\n2\nCUT\n"));
        assert!(dxf.contains("0\nLAYER\n2\nSCORE\n"));
        assert!(dxf.contains("0\nLAYER\n2\nENGRAVE\n"));
        assert!(dxf.contains("0\nLAYER\n2\nBRIDGE\n"));
        assert!(dxf.contains("0\nSECTION\n2\nENTITIES\n"));
        assert!(dxf.contains("0\nPOLYLINE\n8\nCUT\n"));
        assert!(dxf.contains("0\nLINE\n8\nSCORE\n"));
        assert!(dxf.contains("8\nENGRAVE\n"));
        assert!(dxf.ends_with("0\nENDSEC\n0\nEOF\n"));
    }

    #[test]
    fn gcode_export_has_valid_g21_g90_g0_g1_m3_m5_toolpaths() {
        let mut doc = StencilDoc::new();
        doc.auto_bridge_all();
        let gc = export_gcode(&doc);

        assert!(gc.contains("G21 ; Millimeters"));
        assert!(gc.contains("G90 ; Absolute positioning"));
        assert!(gc.contains("M3 S350"));
        assert!(gc.contains("M3 S550"));
        assert!(gc.contains("M3 S1000"));
        assert!(gc.contains("M5\n"));
        assert!(gc.contains("G0 X"));
        assert!(gc.contains("G1 X"));
        assert!(gc.contains("F900"));
        assert!(gc.contains("F1500"));
        assert!(gc.contains("F2400"));
        assert!(gc.ends_with("M2\n"));
        let g1_count = gc.lines().filter(|l| l.starts_with("G1 ")).count();
        assert!(g1_count >= 60, "expected detailed G1 cut/score/engrave vectors, got {g1_count}");
    }

    #[test]
    fn pdf_1_to_1_print_template_export_valid_pdf14() {
        let mut doc = StencilDoc::new();
        doc.auto_bridge_all();
        let pdf = export_pdf(&doc);

        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.len() > 2000, "1:1 PDF template must contain rich vector toolpaths");
    }

    #[test]
    fn image_to_stencil_threshold_trace_vectorizes_png_and_detects_inner_island() {
        let mut doc = StencilDoc::new();
        let mut fs = MemoryFs::new();
        let demo_img = make_demo_trace_image();
        let png_bytes = encode_png(&demo_img);
        fs.insert_file("/home/ring_logo.png", &png_bytes);

        let count = doc
            .load_and_trace_image(&fs, "/home/ring_logo.png")
            .expect("load_and_trace_image must decode & vectorize PNG");
        assert!(count >= 2, "Ring PNG should produce outer + inner traced contours, got {count}");
        assert!(
            doc.report.floating_islands.len() >= 1,
            "Traced ring contour must automatically flag floating inner island"
        );

        // One-click Auto-Bridge fixes the traced stencil too!
        doc.auto_bridge_all();
        assert_eq!(doc.report.floating_islands.len(), 0);
    }

    #[test]
    fn sixteen_level_undo_redo_and_semantic_tree_36_plus_controls() {
        let mut doc = StencilDoc::new();
        let mut fs = MemoryFs::new();

        // 16-level Undo/Redo verification
        let base_count = doc.items.len();
        for _ in 0..16 {
            doc.add_quick_item(Tool::Circle);
        }
        assert_eq!(doc.items.len(), base_count + 16);
        for _ in 0..16 {
            assert!(doc.undo());
        }
        assert_eq!(doc.items.len(), base_count);
        for _ in 0..16 {
            assert!(doc.redo());
        }
        assert_eq!(doc.items.len(), base_count + 16);

        // Reset to starter and validate Semantic UI v3 across all 3 tabs
        doc.load_botanical_starter();
        let tree0 = build_semantic_tree(&doc);
        tree0.assert_valid_v3(WIN_W, WIN_H);
        let interactive_cnt = tree0
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_cnt >= 36,
            "Expected >= 36 labeled interactive semantic controls, got {interactive_cnt}"
        );

        // Drive end-to-end semantic workflow via OP_SEMANTIC_ACT
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RUN_ISLAND_CHECK, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.report.floating_islands.len(), 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_AUTO_BRIDGE_ALL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.report.floating_islands.len(), 0);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MIRROR_VINYL, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.mirrored_htv);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REG_MARKS, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.registration_marks);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_WEEDING_BOX, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.weeding_box);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNITS_TOGGLE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.units, UnitMode::Inch);

        // Switch layer, select tool, quick add, update text, switch tabs
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OP_LAYER_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.active_layer, OpLayer::Score);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_QUICK_ADD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TEXT_INPUT, SemanticAction::SetValue("R")), SemanticOutcome::Ok);

        // Export all 4 formats via semantic actions into MemoryFs
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OUTPUT_PATH, SemanticAction::SetValue("/home/agent_cut")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_DXF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GCODE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(fs.read_file("/home/agent_cut.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_cut.dxf", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_cut.gcode", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_cut.pdf", 2 * 1024 * 1024).is_ok());

        // Check Trace & Export tabs semantic trees too
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OPEN_IMAGE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.inspector_tab, InspectorTab::Trace);
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TRACE_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_EXPORT, SemanticAction::Select), SemanticOutcome::Ok);
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_TRACE, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_STENCIL, SemanticAction::Select), SemanticOutcome::Ok);
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn bridges_physically_notch_cut_toolpaths_leaving_uncut_tabs() {
        let mut doc = StencilDoc::new();
        let before_cut_len = doc.report.cut_length_mm;
        let before_open = doc
            .toolpaths_for_layer(OpLayer::Cut)
            .iter()
            .filter(|(_, closed)| !*closed)
            .count();
        assert_eq!(before_open, 0, "Before bridging, all Cut contours are closed loops");

        doc.auto_bridge_all();
        assert_eq!(doc.report.floating_islands.len(), 0);
        let after_cut_len = doc.report.cut_length_mm;
        let after_open = doc
            .toolpaths_for_layer(OpLayer::Cut)
            .iter()
            .filter(|(_, closed)| !*closed)
            .count();
        assert!(
            after_open >= 4,
            "Auto-Bridge must physically notch both inner & outer Cut loops into open tabbed paths, got {after_open}"
        );
        assert!(
            after_cut_len < before_cut_len - 12.0,
            "Notching out 4 bridge crossings (~20 mm) must reduce cut length ({before_cut_len:.1} -> {after_cut_len:.1})"
        );
    }

    #[test]
    fn write_verified_interop_artifacts_to_tmp() {
        let mut doc = StencilDoc::new();
        assert_eq!(doc.report.floating_islands.len(), 1);
        doc.auto_bridge_all();
        assert_eq!(doc.report.floating_islands.len(), 0);

        let dir = std::path::Path::new("/tmp/fmos_interop_v05/stencilstudio");
        std::fs::create_dir_all(dir).expect("create interop output dir");

        let svg = export_svg(&doc);
        let dxf = export_dxf(&doc);
        let gcode = export_gcode(&doc);
        let pdf = export_pdf(&doc);

        std::fs::write(dir.join("stencil.svg"), svg.as_bytes()).expect("write stencil.svg");
        std::fs::write(dir.join("stencil.dxf"), dxf.as_bytes()).expect("write stencil.dxf");
        std::fs::write(dir.join("stencil.gcode"), gcode.as_bytes()).expect("write stencil.gcode");
        std::fs::write(dir.join("stencil.pdf"), &pdf).expect("write stencil.pdf");

        assert!(dir.join("stencil.svg").metadata().unwrap().len() > 500);
        assert!(dir.join("stencil.dxf").metadata().unwrap().len() > 500);
        assert!(dir.join("stencil.gcode").metadata().unwrap().len() > 500);
        assert!(dir.join("stencil.pdf").metadata().unwrap().len() > 1500);
    }

    #[test]
    fn objects_scroll_browses_all_12_starter_items_and_validates_semantic_tree() {
        use crate::semantic::{
            item_id_for_row, visible_object_count, NID_OBJ_SCROLL_DOWN, NID_OBJ_SCROLL_UP,
        };
        let mut doc = StencilDoc::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.items.len(), 12);

        let mut seen = std::collections::HashSet::new();
        for _ in 0..8 {
            let vis = visible_object_count(&doc);
            for r in 0..vis {
                seen.insert(item_id_for_row(&doc, r).unwrap());
            }
            build_semantic_tree(&doc).assert_valid(WIN_W, WIN_H);
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_OBJ_SCROLL_DOWN, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
        }
        assert_eq!(seen.len(), doc.items.len(), "Scrolling must reach every object in the list");
        assert!(doc.obj_scroll > 0);
        for _ in 0..8 {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_OBJ_SCROLL_UP, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
        }
        assert_eq!(doc.obj_scroll, 0);
    }

    #[test]
    fn integer_rasterizer_draws_aa_lines_dashes_and_fills_within_clip() {
        use crate::geom::Pt;
        use crate::layout::MatView;
        use crate::raster::{draw_aa_segment, draw_polyline, fill_polygon_alpha, isqrt_u64};
        use gui_core::{Color, PixelFormat, Rect, SurfaceMut};

        assert_eq!(isqrt_u64(0), 0);
        assert_eq!(isqrt_u64(1), 1);
        assert_eq!(isqrt_u64(65536), 256);
        assert_eq!(isqrt_u64(1_000_000), 1000);

        let w = 128u32;
        let h = 128u32;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let clip = Rect::from_xywh(16, 16, 96, 96);
        let view = MatView { ox: 16.0, oy: 16.0, px_per_mm: 1.0 };

        {
            let mut surf = SurfaceMut::new(w, h, (w * 4) as usize, PixelFormat::Bgrx, &mut buf)
                .expect("surface");
            // Diagonal AA segment crossing clip boundary
            draw_aa_segment(&mut surf, clip, Pt::new(4.0, 4.0), Pt::new(120.0, 120.0), 2.0, Color::rgb(255, 0, 0), 255);
            // Dashed polyline
            draw_polyline(
                &mut surf,
                clip,
                view,
                &[Pt::new(8.0, 20.0), Pt::new(80.0, 20.0)],
                false,
                1.6,
                Color::rgb(0, 128, 255),
                245,
                true,
            );
            // Filled polygon inside clip
            let sq = [
                Pt::new(30.0, 40.0),
                Pt::new(60.0, 40.0),
                Pt::new(60.0, 70.0),
                Pt::new(30.0, 70.0),
            ];
            fill_polygon_alpha(&mut surf, clip, view, &sq, Color::rgb(16, 185, 129), 180);
        }

        // Verify strict clipping: pixels outside `clip` remain untouched (0)
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                let non_zero = buf[off] != 0 || buf[off + 1] != 0 || buf[off + 2] != 0;
                if !clip.contains_point(x as i32, y as i32) {
                    assert!(!non_zero, "rasterizer leaked outside clip at ({x}, {y})");
                }
            }
        }
        // Verify interior of filled square and diagonal line received ink
        let mid_off = ((70 * w + 60) * 4) as usize; // (60, 70) inside filled square (46..76, 56..86)
        assert!(buf[mid_off + 1] > 100, "filled polygon should blend emerald green at interior");
        let diag_off = ((32 * w + 32) * 4) as usize; // (32, 32) on diagonal line (BGRX -> red at +2)
        assert!(buf[diag_off + 2] > 200, "AA diagonal line should paint red on centerline");
    }

    #[test]
    fn mat_rev_stable_on_tab_switch_and_cached_toolpaths_match_fresh() {
        let mut doc = StencilDoc::new();
        let mut fs = MemoryFs::new();
        let rev0 = doc.mat_rev;

        // Switching inspector tabs must NOT bump `mat_rev` (cutting mat stays cached!)
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_TRACE, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.mat_rev, rev0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_STENCIL, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.mat_rev, rev0);

        // Mirroring HTV MUST bump `mat_rev` and keep cached toolpaths equal to fresh toolpaths
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MIRROR_VINYL, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.mat_rev > rev0);
        for layer in [OpLayer::Cut, OpLayer::Score, OpLayer::Engrave] {
            let cached = doc.cached_layer_toolpaths(layer);
            let fresh = doc.toolpaths_for_layer(layer);
            assert_eq!(cached.len(), fresh.len(), "cached toolpath count mismatch for {layer:?}");
        }
        assert_eq!(doc.cached_weeding_box(), doc.weeding_box_rect());

        // Rasterize full Botanical Badge mirrored cutting mat onto 560x506 surface (exercises every layer)
        use crate::layout::{mat_viewport, VIEWPORT_RECT};
        use crate::raster::{draw_aa_segment, draw_polyline, fill_polygon_alpha};
        use gui_core::{Color, PixelFormat, Rect, SurfaceMut};

        let (mat_rect, view) = mat_viewport(doc.mat_w_mm, doc.mat_h_mm);
        let vw = VIEWPORT_RECT.width() as u32;
        let vh = VIEWPORT_RECT.height() as u32;
        let local_mat = Rect::new(
            mat_rect.left - VIEWPORT_RECT.left,
            mat_rect.top - VIEWPORT_RECT.top,
            mat_rect.right - VIEWPORT_RECT.left,
            mat_rect.bottom - VIEWPORT_RECT.top,
        );
        let local_view = crate::layout::MatView {
            ox: view.ox - VIEWPORT_RECT.left as f32,
            oy: view.oy - VIEWPORT_RECT.top as f32,
            px_per_mm: view.px_per_mm,
        };
        let mut buf = vec![0u8; (vw * vh * 4) as usize];
        {
            let mut surf = SurfaceMut::new(vw, vh, (vw * 4) as usize, PixelFormat::Bgrx, &mut buf).unwrap();
            for (a, b) in doc.registration_mark_segments() {
                draw_aa_segment(&mut surf, local_mat, local_view.to_screen(a), local_view.to_screen(b), 1.6, Color::rgb(226, 232, 240), 215);
            }
            for (layer, width, dashed) in [
                (OpLayer::Engrave, 1.6, false),
                (OpLayer::Score, 1.6, true),
                (OpLayer::Cut, 2.0, false),
            ] {
                let (r, g, b) = layer.rgb_tuple();
                for (pts, closed) in doc.cached_layer_toolpaths(layer) {
                    draw_polyline(&mut surf, local_mat, local_view, pts, *closed, width, Color::rgb(r, g, b), 245, dashed);
                }
            }
            for isl in &doc.report.floating_islands {
                fill_polygon_alpha(&mut surf, local_mat, local_view, &isl.island_pts, Color::rgb(249, 115, 22), 55);
                draw_polyline(&mut surf, local_mat, local_view, &isl.island_pts, true, 3.4, Color::rgb(251, 146, 60), 245, false);
            }
        }
        let lit_pixels = buf.chunks_exact(4).filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0).count();
        assert!(lit_pixels > 5_000, "full Botanical Badge mat render should paint >5000 pixels, got {lit_pixels}");
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_logger_and_schema_contract() {
        use crate::semantic::{
            schema_json, COMMANDS, NID_APP_CTL, NID_BRIDGE_W_SLIDER, NID_CUTTING_MAT,
            NID_OBJECTS_LIST, NID_TRACE_THR_SLIDER,
        };
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
            SemanticLogger, SCHEMA_JSON_MAX,
        };

        let mut doc = StencilDoc::new();
        let mut fs = MemoryFs::new();

        // 1. Validate Semantic Control v3 invariants + roles + parent_id
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().label, "StencilStudio Control");
        assert_eq!(tree.find(NID_CUTTING_MAT).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_BRIDGE_W_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_OBJECTS_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(
            tree.find(crate::semantic::NID_OBJECT_ROW_BASE).unwrap().parent_id,
            NID_OBJECTS_LIST
        );

        // 2. NID_APP_CTL SetValue fallback + Command suite
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("auto_bridge")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.report.floating_islands.len(), 0);

        for cmd in [
            "tool rect",
            "add rect x=100 y=100 w=40 h=30",
            "add circle x=180 y=120 r=20",
            "add bridge x=150 y=150 w=30 h=6 angle=45",
            "select 0",
            "move dx=5 dy=-5",
            "rotate 30",
            "scale 1.2",
            "dup",
            "layer score",
            "layer.vis bridge off",
            "layer.vis bridge on",
            "islands",
            "bridge.width +3",
            "bridge.width =6",
            "mirror on",
            "mirror off",
            "reg_marks off",
            "weeding_box off",
            "snap off",
            "units in",
            "units mm",
            "mat 200",
            "mat 300",
            "text STENCIL",
            "objects.scroll down",
            "objects.scroll top",
            "tab trace",
            "trace threshold=160",
            "trace invert=on",
            "trace demo",
            "tab export",
            "path /home/v3_test",
            "export svg",
            "export dxf",
            "export gcode",
            "export pdf",
            "export all",
            "tab stencil",
            "bridge.clear",
            "delete",
            "undo",
            "redo",
            "new",
            "demo",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "expected Ok for command {:?}",
                cmd
            );
        }
        assert!(fs.read_file("/home/v3_test.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/v3_test.dxf", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/v3_test.gcode", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/v3_test.pdf", 2 * 1024 * 1024).is_ok());

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus", "tool plasma", "layer gold", "mat 9999", "export png"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        // 3. Scroll & Adjust on visual controls
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OBJECTS_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.obj_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OBJECTS_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.obj_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BRIDGE_W_SLIDER, SemanticAction::Adjust("=9")),
            SemanticOutcome::Ok
        );
        assert!((doc.bridge_width_mm - 9.0).abs() < 0.01);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TRACE_THR_SLIDER, SemanticAction::Adjust("+16")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CUTTING_MAT, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CUTTING_MAT, SemanticAction::Command("islands")),
            SemanticOutcome::Ok
        );

        // 4. Bounded Semantic Log v1 + dispatch_action_logged
        let mut logger = SemanticLogger::new("stencilstudio");
        let snap = build_semantic_tree(&doc);
        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("status")),
            &mut logger,
            2000,
            Some(&snap),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "StencilStudio Control");
        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);

        // 5. Schema JSON valid, <= 8 KiB, contains all verbs, matches checked-in artifact
        let fresh = StencilDoc::new();
        let json = schema_json(&fresh);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"stencilstudio\""));
        for c in COMMANDS {
            assert!(
                json.contains(&format!("\"verb\":\"{}\"", c.verb)),
                "schema_json missing verb {}",
                c.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json(&StencilDoc::new())");
    }
}
