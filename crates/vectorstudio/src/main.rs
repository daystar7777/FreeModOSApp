//! VectorStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Illustrator-compatible `.svg` Bezier vector illustration studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod geom;
mod layout;
mod raster;
mod semantic;
mod svg;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::Document::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{AlignKind, Document, InspectorTab, Tool};
    use crate::geom::{
        flatten_bezier_anchors, parse_css_color, shape_bbox, BezierAnchor, ColorRgba, FillStyle,
        LinearGradient, Pt, Shape, ShapeKind, ShapeStyle,
    };
    use crate::layout::{WIN_H, WIN_W};
    use crate::raster::render_to_image;
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADD_LAYER, NID_ALIGN_BASE, NID_ARTBOARD,
        NID_EXPORT_PDF, NID_EXPORT_PNG, NID_FILENAME, NID_GRAD_TOGGLE, NID_HANDLES,
        NID_LAYER_VIS_BASE, NID_ROT15, NID_SAVE_SVG, NID_SNAP, NID_TAB_FILES, NID_TAB_LAYERS,
        NID_TEXT_INPUT, NID_TOOL_BASE,
    };
    use crate::svg::{parse_svg, parse_svg_path_d, parse_svg_transform, write_svg};
    use app_semantic::SemanticAction;
    use studio_io::{decode_image, FsBackend, MemoryFs};

    #[test]
    fn svg_write_read_roundtrip_all_elements_gradients_layers_and_korean() {
        let mut doc = Document::new();
        // Add UTF-8 Korean text node + rotated rounded rect to starter artwork
        doc.add_text_shape(Pt::new(80.0, 340.0), "한글 Vector 디자인");
        let rect_id = doc.add_quick_shape(Tool::RoundRect);
        doc.select_shape(Some(rect_id));
        doc.rotate_selected(30.0);

        let svg_text = doc.serialize_svg();
        assert!(svg_text.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg_text.contains("viewBox=\"0 0 640 420\""));
        assert!(svg_text.contains("<defs>"));
        assert!(svg_text.contains("<linearGradient"));
        assert!(svg_text.contains("<stop offset=\"0%\""));
        assert!(svg_text.contains("<g id=\"layer-1\" data-name=\"Background\""));
        assert!(svg_text.contains("<g id=\"layer-2\" data-name=\"Vector Artwork\""));
        assert!(svg_text.contains("<g id=\"layer-3\" data-name=\"Typography\""));
        assert!(svg_text.contains("<path d=\"M "));
        assert!(svg_text.contains(" C "));
        assert!(svg_text.contains("한글 Vector 디자인"));

        let parsed = parse_svg(&svg_text).expect("roundtrip parse_svg failed");
        assert_eq!(parsed.width, 640);
        assert_eq!(parsed.height, 420);
        assert_eq!(parsed.layers.len(), 3);
        assert_eq!(parsed.layers[0].name, "Background");
        assert_eq!(parsed.layers[1].name, "Vector Artwork");
        assert_eq!(parsed.layers[2].name, "Typography");

        let total_in = doc.total_shapes();
        let total_out: usize = parsed.layers.iter().map(|l| l.shapes.len()).sum();
        assert_eq!(total_out, total_in, "every vector shape must roundtrip accurately");

        // Verify linear gradients survived roundtrip
        let grad_count = parsed
            .layers
            .iter()
            .flat_map(|l| l.shapes.iter())
            .filter(|s| matches!(s.style.fill, FillStyle::LinearGradient(_)))
            .count();
        assert!(grad_count >= 4, "expected >=4 linear gradients, got {grad_count}");

        // Verify Korean text survived roundtrip
        let found_korean = parsed.layers.iter().flat_map(|l| l.shapes.iter()).any(|s| {
            matches!(&s.kind, ShapeKind::Text { content, .. } if content == "한글 Vector 디자인")
        });
        assert!(found_korean, "Korean UTF-8 text must survive SVG roundtrip");
    }

    #[test]
    fn svg_parser_handles_external_css_styles_transforms_and_path_commands() {
        let external_svg = r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300" width="400px" height="300px">
  <defs>
    <linearGradient id="sky" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" style="stop-color:#38bdf8"/>
      <stop offset="100%" stop-color="rgb(37, 99, 235)"/>
    </linearGradient>
  </defs>
  <g id="hero" data-name="Hero Layer" transform="translate(20, 10)">
    <rect x="10" y="15" width="120" height="80" rx="12" style="fill:url(#sky);stroke:#fff;stroke-width:3;opacity:0.9"/>
    <circle cx="200" cy="100" r="35" fill="coral" stroke="navy" stroke-width="2"/>
    <path d="M 10 20 C 40 0 80 40 120 20 Q 150 60 180 20 h 20 v 30 l -40 10 z" fill="#10b981" stroke="#0f172a"/>
    <polyline points="10,200 50,180 90,210" fill="none" stroke="crimson" stroke-width="2"/>
    <polygon points="260,40 300,110 220,110" fill="gold" stroke="#333"/>
    <text x="30" y="260" font-size="20" fill="#111">한글 External SVG</text>
  </g>
</svg>"##;

        let parsed = parse_svg(external_svg).expect("parse external SVG");
        assert_eq!(parsed.width, 400);
        assert_eq!(parsed.height, 300);
        assert_eq!(parsed.layers.len(), 1);
        assert_eq!(parsed.layers[0].name, "Hero Layer");
        assert_eq!(parsed.layers[0].shapes.len(), 6);

        // Check translate(20, 10) applied to rect & gradient resolved
        let rect = &parsed.layers[0].shapes[0];
        match rect.kind {
            ShapeKind::Rect { x, y, w, h, rx } => {
                assert!((x - 30.0).abs() < 0.1);
                assert!((y - 25.0).abs() < 0.1);
                assert!((w - 120.0).abs() < 0.1);
                assert!((h - 80.0).abs() < 0.1);
                assert!((rx - 12.0).abs() < 0.1);
            }
            _ => panic!("expected Rect"),
        }
        assert!(matches!(rect.style.fill, FillStyle::LinearGradient(_)));
        assert_eq!(rect.style.stroke, Some(ColorRgba::rgb(255, 255, 255)));

        // Check path cubic + quadratic + h/v/l/z parsed into closed BezierPath
        match &parsed.layers[0].shapes[2].kind {
            ShapeKind::BezierPath { anchors, closed } => {
                assert!(*closed);
                assert!(anchors.len() >= 5);
                assert!(anchors[0].has_out_handle());
            }
            _ => panic!("expected BezierPath"),
        }

        // Check CSS color parser edge cases
        assert_eq!(parse_css_color("#0f8").unwrap(), Some(ColorRgba::rgb(0, 255, 136)));
        assert_eq!(parse_css_color("rgb(10, 20, 30)").unwrap(), Some(ColorRgba::rgb(10, 20, 30)));
        assert_eq!(parse_css_color("none").unwrap(), None);
        assert_eq!(parse_css_color("steelblue").unwrap(), Some(ColorRgba::from_hex(0x4682B4)));

        // Check transform composition
        let xf = parse_svg_transform("translate(10, 20) scale(2) rotate(90)");
        let pt = xf.apply(Pt::new(1.0, 0.0));
        assert!((pt.x - 10.0).abs() < 0.05);
        assert!((pt.y - 22.0).abs() < 0.05);

        // Check compact SVG path tokenizer (glued negatives & decimals)
        let sub = parse_svg_path_d("M10-20l5.5.5c1 2 3 4 5 6z");
        assert_eq!(sub.len(), 1);
        assert!(sub[0].1);
        assert_eq!(sub[0].0.len(), 3);
    }

    #[test]
    fn bezier_flattening_rasterization_png_and_vector_pdf_export() {
        let anchors = vec![
            BezierAnchor::with_handles(20.0, 100.0, 0.0, 0.0, 40.0, -80.0),
            BezierAnchor::with_handles(180.0, 100.0, -40.0, 80.0, 0.0, 0.0),
        ];
        let flat = flatten_bezier_anchors(&anchors, false, 0.5);
        assert!(flat.len() >= 8, "cubic Bezier must subdivide smoothly");
        assert!((flat.first().unwrap().x - 20.0).abs() < 0.01);
        assert!((flat.last().unwrap().x - 180.0).abs() < 0.01);

        let doc = Document::new();
        let img = render_to_image(
            doc.artboard_w as u32,
            doc.artboard_h as u32,
            doc.artboard_bg(),
            &doc.layers,
        )
        .expect("render_to_image");
        assert_eq!(img.width, 640);
        assert_eq!(img.height, 420);

        // Verify rendered image has rich multi-color artwork (not blank!)
        let mut distinct = alloc::collections::BTreeSet::new();
        for &px in img.pixels.iter().step_by(7) {
            distinct.insert(px);
        }
        assert!(distinct.len() > 80, "expected rich gradient artwork, got {} colors", distinct.len());

        // Verify PNG encode -> decode roundtrip
        let png = doc.render_png_bytes().expect("render_png_bytes");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = decode_image(&png).expect("decode exported PNG");
        assert_eq!(decoded.width, 640);
        assert_eq!(decoded.height, 420);

        // Verify Vector PDF 1.4 export
        let pdf = doc.render_pdf_bytes();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.len() > 1000, "PDF should contain full vector content");
    }

    #[test]
    fn alignment_z_order_duplicate_transform_pen_and_undo_redo() {
        let mut doc = Document::new();
        let initial_count = doc.total_shapes();

        // Add a rect and test alignment
        let rid = doc.add_quick_shape(Tool::Rect);
        assert_eq!(doc.total_shapes(), initial_count + 1);
        assert!(doc.align_selected(AlignKind::Left));
        assert!((shape_bbox(doc.selected_shape().unwrap()).min_x - 16.0).abs() < 0.2);
        assert!(doc.align_selected(AlignKind::Right));
        assert!((shape_bbox(doc.selected_shape().unwrap()).max_x - (640.0 - 16.0)).abs() < 0.2);
        assert!(doc.align_selected(AlignKind::CenterH));
        assert!((shape_bbox(doc.selected_shape().unwrap()).center().x - 320.0).abs() < 0.2);
        assert!(doc.align_selected(AlignKind::Top));
        assert!((shape_bbox(doc.selected_shape().unwrap()).min_y - 16.0).abs() < 0.2);
        assert!(doc.align_selected(AlignKind::Bottom));
        assert!((shape_bbox(doc.selected_shape().unwrap()).max_y - (420.0 - 16.0)).abs() < 0.2);
        assert!(doc.align_selected(AlignKind::CenterV));
        assert!((shape_bbox(doc.selected_shape().unwrap()).center().y - 210.0).abs() < 0.2);

        // Z-order: send back then bring front
        assert!(doc.send_to_back());
        assert_eq!(doc.layers[doc.active_layer].shapes[0].id, rid);
        assert!(doc.bring_to_front());
        assert_eq!(doc.layers[doc.active_layer].shapes.last().unwrap().id, rid);

        // Duplicate, rotate, scale, nudge
        assert!(doc.duplicate_selected());
        assert_eq!(doc.total_shapes(), initial_count + 2);
        let dup_id = doc.selected.unwrap();
        assert_ne!(dup_id, rid);
        assert!(doc.rotate_selected(15.0));
        assert!((doc.selected_shape().unwrap().style.rotation_deg - 15.0).abs() < 0.01);
        let before_w = shape_bbox(doc.selected_shape().unwrap()).width();
        assert!(doc.scale_selected(1.2));
        assert!(shape_bbox(doc.selected_shape().unwrap()).width() > before_w);
        let before_x = shape_bbox(doc.selected_shape().unwrap()).min_x;
        assert!(doc.nudge_selected(10.0, 0.0));
        assert!((shape_bbox(doc.selected_shape().unwrap()).min_x - (before_x + 10.0)).abs() < 0.1);

        // Undo & Redo
        assert!(doc.undo());
        assert!((shape_bbox(doc.selected_shape().unwrap()).min_x - before_x).abs() < 0.1);
        assert!(doc.redo());
        assert!((shape_bbox(doc.selected_shape().unwrap()).min_x - (before_x + 10.0)).abs() < 0.1);

        // Interactive Pen tool drafting + closing path
        doc.tool = Tool::Pen;
        doc.snap_grid = false;
        doc.begin_canvas_press(Pt::new(100.0, 100.0));
        doc.update_canvas_drag(Pt::new(125.0, 80.0));
        doc.finish_canvas_drag();
        doc.begin_canvas_press(Pt::new(200.0, 100.0));
        doc.finish_canvas_drag();
        doc.begin_canvas_press(Pt::new(150.0, 180.0));
        doc.finish_canvas_drag();
        assert_eq!(doc.pen_draft.len(), 3);
        // Click near first anchor closes & commits the Bezier path
        doc.begin_canvas_press(Pt::new(102.0, 101.0));
        assert!(doc.pen_draft.is_empty());
        assert!(matches!(
            doc.selected_shape().unwrap().kind,
            ShapeKind::BezierPath { closed: true, .. }
        ));
    }

    #[test]
    fn semantic_tree_invariants_and_full_agent_workflow() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();

        // Tab 0: Layers & Style
        let tree0 = build_semantic_tree(&doc);
        tree0.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree0.len() <= app_semantic::MAX_NODES);

        // Tab 1: Files
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_FILES, SemanticAction::Select),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.inspector_tab, InspectorTab::Files);
        let tree1 = build_semantic_tree(&doc);
        tree1.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree1.len() <= app_semantic::MAX_NODES);

        // Switch back to Layers & Style and drive full vector creation & export via OP_SEMANTIC_ACT
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_LAYERS, SemanticAction::Select),
            app_semantic::SemanticOutcome::Ok
        );
        // Switch to Pen tool & add Bezier curve via artboard Invoke
        let prev_shapes = doc.total_shapes();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 1, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::Pen);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ARTBOARD, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.total_shapes(), prev_shapes + 1);

        // Toggle gradient, snap, handles, layer visibility, add layer, align, rotate
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRAD_TOGGLE, SemanticAction::Toggle),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SNAP, SemanticAction::Toggle),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HANDLES, SemanticAction::Toggle),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYER_VIS_BASE, SemanticAction::Toggle),
            app_semantic::SemanticOutcome::Ok
        );
        assert!(!doc.layers[0].visible);
        // Restore visibility
        handle_semantic_act(&mut doc, &mut fs, NID_LAYER_VIS_BASE, SemanticAction::Toggle);
        assert!(doc.layers[0].visible);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_LAYER, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.layers.len(), 4);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ALIGN_BASE + 1, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ROT15, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );

        // Edit text content via SetValue (creates/updates Text node)
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_TEXT_INPUT,
                SemanticAction::SetValue("Agent Vector 한글")
            ),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_text_content(), "Agent Vector 한글");

        // Set filename & save SVG + export PNG + export PDF via MemoryFs
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_FILENAME,
                SemanticAction::SetValue("/home/agent_art.svg")
            ),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_SVG, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );

        assert!(fs.read_file("/home/agent_art.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_art.png", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_art.pdf", 4 * 1024 * 1024).is_ok());

        // Final tree must remain 100% valid v3
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn interop_dump_and_external_python_svg_readback() {
        let mut doc = Document::new();
        // Ensure a rich showcase with Korean text as well
        let _ = write_svg(doc.artboard_w, doc.artboard_h, doc.artboard_bg(), &doc.layers);
        let dir = std::path::Path::new("/tmp/fmos_interop_vectorstudio");

        if std::env::var("FMOS_DUMP_INTEROP").as_deref() == Ok("1") {
            std::fs::create_dir_all(dir).expect("create interop dir");
            let svg = doc.serialize_svg();
            let png = doc.render_png_bytes().expect("render sample.png");
            let pdf = doc.render_pdf_bytes();
            std::fs::write(dir.join("sample.svg"), svg.as_bytes()).expect("write sample.svg");
            std::fs::write(dir.join("sample.png"), &png).expect("write sample.png");
            std::fs::write(dir.join("sample.pdf"), &pdf).expect("write sample.pdf");
        }

        let ext_path = dir.join("external_from_python.svg");
        if ext_path.exists() {
            let xml = std::fs::read_to_string(&ext_path).expect("read external_from_python.svg");
            let parsed = parse_svg(&xml).expect("parse external_from_python.svg");
            assert_eq!(parsed.layers.len(), 2, "external SVG must produce 2 layers");
            assert_eq!(parsed.layers[0].name, "Python Shapes");
            assert_eq!(parsed.layers[1].name, "Korean Labels");
            let all_shapes: Vec<&Shape> = parsed
                .layers
                .iter()
                .flat_map(|l| l.shapes.iter())
                .collect();
            assert_eq!(
                all_shapes.len(),
                5,
                "expected 5 shapes from external_from_python.svg, got {}",
                all_shapes.len()
            );
            assert!(
                all_shapes.iter().any(|s| matches!(s.kind, ShapeKind::BezierPath { closed: true, .. })
                    && matches!(s.style.fill, FillStyle::LinearGradient(_))),
                "expected gradient-filled BezierPath from external_from_python.svg"
            );
            assert!(
                all_shapes.iter().any(|s| matches!(s.kind, ShapeKind::Ellipse { .. })),
                "expected Circle/Ellipse from external_from_python.svg"
            );
            assert!(
                all_shapes.iter().any(|s| matches!(s.kind, ShapeKind::Rect { .. })
                    && s.style.fill == FillStyle::Solid(ColorRgba::from_hex(0x2563EB))
                    && s.style.stroke == Some(ColorRgba::from_hex(0xFFFFFF))),
                "expected inline-styled #2563eb/#fff Rect from external_from_python.svg"
            );
            assert!(
                all_shapes.iter().any(|s| matches!(&s.kind, ShapeKind::BezierPath { anchors, closed: true } if anchors.len() == 3)),
                "expected 3-vertex polygon from external_from_python.svg"
            );
            assert!(
                all_shapes.iter().any(|s| matches!(&s.kind, ShapeKind::Text { content, .. } if content.contains("한글 Vector"))),
                "expected Korean '한글 Vector' text node from external_from_python.svg"
            );
            // Also verify loading into Document & re-exporting PNG succeeds cleanly
            doc.load_svg_str(&xml, "external_from_python.svg").expect("load external SVG");
            let re_png = doc.render_png_bytes().expect("render external SVG to PNG");
            assert!(re_png.starts_with(b"\x89PNG\r\n\x1a\n"));
        }

        // Keep unused import check clean even when env not set
        let _g = LinearGradient::new(ColorRgba::rgb(0, 0, 0), ColorRgba::rgb(255, 255, 255), 0.0);
        let _st = ShapeStyle::default();
    }

    #[test]
    fn bezier_handle_drag_and_hit_testing_and_svg_smooth_commands() {
        let mut doc = Document::new();
        doc.snap_grid = false;
        // Starter illustration selects the Bezier Ribbon wave by default!
        let wave_id = doc.selected.expect("Bezier Ribbon selected");
        let (orig_out_x, orig_out_y) = match &doc.selected_shape().unwrap().kind {
            ShapeKind::BezierPath { anchors, .. } => (anchors[0].out_pt().x, anchors[0].out_pt().y),
            _ => panic!("expected BezierPath"),
        };

        // Grab anchor 0's outgoing tangent handle and drag it!
        doc.begin_canvas_press(Pt::new(orig_out_x, orig_out_y));
        assert!(doc.update_canvas_drag(Pt::new(orig_out_x + 25.0, orig_out_y - 15.0)));
        doc.finish_canvas_drag();
        assert_eq!(doc.selected, Some(wave_id));
        match &doc.selected_shape().unwrap().kind {
            ShapeKind::BezierPath { anchors, .. } => {
                assert!((anchors[0].out_pt().x - (orig_out_x + 25.0)).abs() < 0.5);
                assert!((anchors[0].out_pt().y - (orig_out_y - 15.0)).abs() < 0.5);
            }
            _ => panic!("expected BezierPath"),
        }

        // Click on the Gold Star emblem to select it via hit-testing
        doc.begin_canvas_press(Pt::new(520.0, 214.0));
        doc.finish_canvas_drag();
        assert_eq!(doc.selected_shape().unwrap().name, "Gold Star");

        // Verify smooth SVG S/s and T/t path commands
        let smooth_paths = parse_svg_path_d("M 10 80 C 40 10 65 10 95 80 S 150 150 180 80 M 10 180 Q 50 120 90 180 T 170 180");
        assert_eq!(smooth_paths.len(), 2);
        assert_eq!(smooth_paths[0].0.len(), 3);
        assert_eq!(smooth_paths[1].0.len(), 3);
        assert!(smooth_paths[0].0[1].has_out_handle());
        assert!(smooth_paths[1].0[1].has_out_handle());
    }

    #[test]
    fn fixed_point_gradient_fill_and_stroke_accuracy_and_object_list_scroll() {
        use crate::raster::{fill_polygon, stroke_segment, PreparedGradient};
        use crate::semantic::{
            shape_id_for_row, NID_SHAPE_ROW_BASE, NID_SHAPE_SCROLL_DOWN, NID_SHAPE_SCROLL_UP,
        };
        use studio_io::RgbaImage;

        // 1. Verify PreparedGradient endpoints & smooth monotonic interpolation across a rect
        let bb = crate::geom::BBox::new(0.0, 0.0, 100.0, 40.0);
        let grad = LinearGradient::new(
            ColorRgba::rgb(0, 64, 255),
            ColorRgba::rgb(255, 192, 0),
            0.0,
        );
        let pg = PreparedGradient::new(grad, bb);
        let c_left = pg.eval_fp(pg.t_fp_at(0, 20));
        let c_mid = pg.eval_fp(pg.t_fp_at(50, 20));
        let c_right = pg.eval_fp(pg.t_fp_at(99, 20));
        assert!(c_left.r < 10 && c_left.b > 245, "left stop mismatch: {c_left:?}");
        assert!((c_mid.r as i32 - 128).abs() <= 4 && (c_mid.b as i32 - 128).abs() <= 4);
        assert!(c_right.r > 245 && c_right.b < 10, "right stop mismatch: {c_right:?}");

        // 2. Verify fill_polygon interior fast-path + gradient + stroke_segment AA
        let mut img = RgbaImage::new(120, 60, RgbaImage::pack(0, 0, 0, 255)).unwrap();
        let rect_poly = vec![
            Pt::new(10.0, 10.0),
            Pt::new(110.0, 10.0),
            Pt::new(110.0, 50.0),
            Pt::new(10.0, 50.0),
        ];
        fill_polygon(&mut img, &rect_poly, FillStyle::LinearGradient(grad), 100);
        let (r0, _, b0, _) = RgbaImage::unpack(img.get(12, 30));
        let (r1, _, b1, _) = RgbaImage::unpack(img.get(108, 30));
        assert!(r0 < 20 && b0 > 235, "gradient left pixel: ({r0}, {b0})");
        assert!(r1 > 235 && b1 < 20, "gradient right pixel: ({r1}, {b1})");

        // Stroke diagonal + zero-length dot with fixed-point capsule AA
        let mut simg = RgbaImage::new(64, 64, RgbaImage::pack(0, 0, 0, 255)).unwrap();
        stroke_segment(&mut simg, Pt::new(8.0, 8.0), Pt::new(56.0, 56.0), 4.0, ColorRgba::rgb(255, 255, 255), 100);
        let (cr, _, _, _) = RgbaImage::unpack(simg.get(32, 32));
        let (bg_r, _, _, _) = RgbaImage::unpack(simg.get(4, 58));
        assert_eq!(cr, 255, "stroke centerline must be full opacity");
        assert_eq!(bg_r, 0, "far outside stroke must remain untouched");

        // 3. Verify active-layer object scrolling reveals Sky Orb & Violet Orb (shapes 5 & 6)
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.active_layer, 1); // Vector Artwork (6 shapes)
        assert_eq!(doc.active_layer_shape_count(), 6);
        assert_eq!(doc.shape_scroll, 0);

        // Initial 4 rows: Vector Arrow, Gold Star, Warm Curve, Bezier Ribbon
        let t0 = build_semantic_tree(&doc);
        t0.assert_valid(WIN_W, WIN_H);
        assert_eq!(t0.find(NID_SHAPE_ROW_BASE).unwrap().label, "Vector Arrow");
        assert_eq!(t0.find(NID_SHAPE_ROW_BASE + 3).unwrap().label, "Bezier Ribbon");

        // Scroll down twice via semantic act to expose Sky Orb & Violet Orb
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHAPE_SCROLL_DOWN, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.shape_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHAPE_SCROLL_DOWN, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.shape_scroll, 2);

        let t2 = build_semantic_tree(&doc);
        t2.assert_valid(WIN_W, WIN_H);
        assert_eq!(t2.find(NID_SHAPE_ROW_BASE + 2).unwrap().label, "Sky Orb");
        assert_eq!(t2.find(NID_SHAPE_ROW_BASE + 3).unwrap().label, "Violet Orb");

        // Select Violet Orb via row 3!
        let violet_id = shape_id_for_row(&doc, 3).expect("Violet Orb id");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHAPE_ROW_BASE + 3, SemanticAction::Select),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.selected, Some(violet_id));
        assert_eq!(doc.selected_shape().unwrap().name, "Violet Orb");

        // Scroll back up via semantic act
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHAPE_SCROLL_UP, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        assert_eq!(doc.shape_scroll, 1);
    }
}
