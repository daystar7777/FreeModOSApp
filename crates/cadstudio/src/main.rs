//! CADStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! precision 2D CAD technical drafting workstation with AutoCAD DXF R12/R2000
//! read/write, precision SVG 1.1, and Scale Technical PDF 1.4 export.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod cad;
mod cadfont;
mod dxf;
mod engine;
mod export;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use crate::cad::{
        apply_ortho, distance_mm, entity_area_mm2, find_osnap, polygon_area_shoelace,
        polyline_length_mm, CadEntity, CadLayer, EntityKind, LineType, OsnapConfig, OsnapKind, Pt,
    };
    use crate::dxf::{parse_dxf, write_dxf};
    use crate::engine::{CadDoc, CadTool, InspectorTab};
    use crate::layout::{WIN_H, WIN_W};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADD_LAYER, NID_ADD_QUICK_ENTITY,
        NID_EXPORT_PDF, NID_EXPORT_SVG, NID_FILENAME, NID_GRID, NID_LAYER_LOCK_BASE,
        NID_LAYER_ROW_BASE, NID_LAYER_VIS_BASE, NID_LOAD_DXF, NID_ORTHO, NID_OSNAP, NID_REDO,
        NID_SAVE_DXF, NID_TAB_FILES, NID_TAB_LAYERS, NID_TEXT_INPUT, NID_TOOL_BASE, NID_UNDO,
        NID_ZOOM_FIT, NID_ZOOM_IN, NID_ZOOM_OUT,
    };
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{FsBackend, MemoryFs};

    #[test]
    fn osnap_endpoint_midpoint_center_and_grid_snapping() {
        let layers = CadDoc::default_layers();
        let entities = vec![
            CadEntity::new(
                1,
                "0",
                EntityKind::Line {
                    p1: Pt::new(10.0, 20.0),
                    p2: Pt::new(50.0, 20.0),
                },
            ),
            CadEntity::new(
                2,
                "0",
                EntityKind::Circle {
                    center: Pt::new(100.0, 80.0),
                    radius: 15.0,
                },
            ),
        ];
        let cfg = OsnapConfig::default();

        // Endpoint snap near (10, 20)
        let h_end = find_osnap(Pt::new(11.2, 19.3), 4.0, &entities, &layers, cfg).unwrap();
        assert_eq!(h_end.kind, OsnapKind::Endpoint);
        assert!(h_end.point.dist(Pt::new(10.0, 20.0)) < 1e-6);

        // Midpoint snap near (30, 20)
        let h_mid = find_osnap(Pt::new(30.8, 21.0), 4.0, &entities, &layers, cfg).unwrap();
        assert_eq!(h_mid.kind, OsnapKind::Midpoint);
        assert!(h_mid.point.dist(Pt::new(30.0, 20.0)) < 1e-6);

        // Center snap near (100, 80)
        let h_cen = find_osnap(Pt::new(98.5, 81.2), 4.0, &entities, &layers, cfg).unwrap();
        assert_eq!(h_cen.kind, OsnapKind::Center);
        assert!(h_cen.point.dist(Pt::new(100.0, 80.0)) < 1e-6);

        // Grid fallback far from geometry
        let h_grid = find_osnap(Pt::new(213.4, 157.8), 3.0, &entities, &layers, cfg).unwrap();
        assert_eq!(h_grid.kind, OsnapKind::Grid);
        assert!(h_grid.point.dist(Pt::new(210.0, 160.0)) < 1e-6);

        // Hidden layers must be ignored by OSNAP
        let mut hidden_layers = layers.clone();
        hidden_layers[0].visible = false;
        let h_hidden = find_osnap(Pt::new(10.5, 20.5), 4.0, &entities, &hidden_layers, cfg).unwrap();
        assert_eq!(h_hidden.kind, OsnapKind::Grid);
    }

    #[test]
    fn ortho_90_degree_lock_constrains_horizontal_and_vertical() {
        let anchor = Pt::new(50.0, 40.0);

        // Horizontal-dominant movement snaps to Y = anchor.y
        let h = apply_ortho(anchor, Pt::new(125.5, 58.0));
        assert!((h.x - 125.5).abs() < 1e-9);
        assert!((h.y - 40.0).abs() < 1e-9);

        // Vertical-dominant movement snaps to X = anchor.x
        let v = apply_ortho(anchor, Pt::new(62.0, 110.25));
        assert!((v.x - 50.0).abs() < 1e-9);
        assert!((v.y - 110.25).abs() < 1e-9);

        // Integrated inside CadDoc drafting with ortho enabled
        let mut doc = CadDoc::new();
        doc.osnap.enabled = false;
        doc.show_grid = false;
        doc.ortho = true;
        doc.tool = CadTool::Line;
        doc.handle_canvas_click(Pt::new(20.0, 30.0));
        doc.handle_canvas_click(Pt::new(80.0, 42.0));
        match doc.selected_entity().unwrap().kind {
            EntityKind::Line { p1, p2 } => {
                assert!((p1.y - 30.0).abs() < 1e-6);
                assert!((p2.y - 30.0).abs() < 1e-6);
                assert!((p2.x - 80.0).abs() < 1e-6);
            }
            _ => panic!("expected ortho-constrained LINE"),
        }
    }

    #[test]
    fn distance_perimeter_and_shoelace_polygon_area_accuracy() {
        // 3-4-5 right triangle scaled by 10 -> sides 30, 40, 50 mm; perimeter 120 mm; area 600 mm²
        let tri = [Pt::new(0.0, 0.0), Pt::new(30.0, 0.0), Pt::new(30.0, 40.0)];
        assert!((distance_mm(tri[0], tri[2]) - 50.0).abs() < 1e-9);
        assert!((polyline_length_mm(&tri, true) - 120.0).abs() < 1e-9);
        assert!((polygon_area_shoelace(&tri) - 600.0).abs() < 1e-9);

        // Chamfered mechanical bracket flange: 120x100 rectangle minus 4x (10x10/2 = 50) corners = 11,800 mm²
        let doc = CadDoc::new();
        let bracket = doc
            .entities
            .iter()
            .find(|e| matches!(&e.kind, EntityKind::LwPolyline { points, closed: true } if points.len() == 8))
            .expect("showcase chamfered bracket LWPOLYLINE");
        let area = entity_area_mm2(bracket).expect("closed bracket area");
        assert!((area - 11_800.0).abs() < 1e-3, "expected 11800 mm², got {area}");

        // Live Measure tool in CadDoc
        let mut mdoc = CadDoc::new();
        mdoc.osnap.enabled = false;
        mdoc.show_grid = false;
        mdoc.tool = CadTool::Measure;
        mdoc.handle_canvas_click(Pt::new(0.0, 0.0));
        mdoc.handle_canvas_click(Pt::new(40.0, 0.0));
        mdoc.handle_canvas_click(Pt::new(40.0, 25.0));
        mdoc.handle_canvas_click(Pt::new(0.0, 25.0));
        assert!((mdoc.measure.closed_area_mm2 - 1000.0).abs() < 1e-6);
        assert!((mdoc.measure.last_segment_mm - 40.0).abs() < 1e-6);
    }

    #[test]
    fn dxf_r2000_writer_and_parser_full_roundtrip_all_entities_and_layers() {
        let mut doc = CadDoc::new();
        // Mark one layer locked and one hidden to test DXF layer flags (70=4) & negative color (62<0)
        doc.layers[1].locked = true;   // WALLS locked
        doc.layers[3].visible = false; // CENTERLINES hidden

        let dxf_text = doc.serialize_dxf();
        assert!(dxf_text.contains("$ACADVER\n  1\nAC1015\n"));
        assert!(dxf_text.contains("$INSUNITS\n 70\n4\n"));
        assert!(dxf_text.contains("SECTION\n  2\nTABLES\n"));
        assert!(dxf_text.contains("TABLE\n  2\nLAYER\n"));
        assert!(dxf_text.contains("SECTION\n  2\nENTITIES\n"));
        assert!(dxf_text.contains("LWPOLYLINE\n"));
        assert!(dxf_text.contains("CIRCLE\n"));
        assert!(dxf_text.contains("ARC\n"));
        assert!(dxf_text.contains("LINE\n"));
        assert!(dxf_text.contains("DIMENSION\n"));
        assert!(dxf_text.contains("TEXT\n"));
        assert!(dxf_text.ends_with("  0\nEOF\n"));

        let parsed = parse_dxf(&dxf_text).expect("roundtrip parse_dxf");
        assert_eq!(parsed.version, "AC1015");
        assert_eq!(parsed.layers.len(), doc.layers.len());
        assert_eq!(parsed.entities.len(), doc.entities.len());

        // Check layer attributes preserved
        let walls = parsed.layers.iter().find(|l| l.name == "WALLS").unwrap();
        assert_eq!(walls.aci_color, 4);
        assert!(walls.visible);
        assert!(walls.locked, "DXF layer lock flag (70=4) must round-trip");

        let center = parsed.layers.iter().find(|l| l.name == "CENTERLINES").unwrap();
        assert_eq!(center.aci_color, 1);
        assert!(!center.visible, "DXF hidden layer (negative 62) must round-trip");
        assert_eq!(center.linetype, LineType::Center);

        // Verify all 7 entity kinds survived roundtrip
        let has_line = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::Line { .. }));
        let has_pl = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::LwPolyline { .. }));
        let has_rect = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::Rect { .. }));
        let has_circ = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::Circle { .. }));
        let has_arc = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::Arc { .. }));
        let has_dim = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::Dimension { .. }));
        let has_text = parsed.entities.iter().any(|e| matches!(e.kind, EntityKind::Text { .. }));
        assert!(has_line && has_pl && has_rect && has_circ && has_arc && has_dim && has_text);
    }

    #[test]
    fn dxf_parser_reads_external_r12_polyline_and_mtext_files() {
        let external_r12 = concat!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n0\nENDSEC\n",
            "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n",
            "0\nLAYER\n2\nSTRUCT\n70\n0\n62\n5\n6\nDASHED\n",
            "0\nENDTAB\n0\nENDSEC\n",
            "0\nSECTION\n2\nENTITIES\n",
            "0\nLINE\n8\nSTRUCT\n10\n0.0\n20\n0.0\n11\n100.0\n21\n50.0\n",
            "0\nPOLYLINE\n8\nSTRUCT\n70\n1\n",
            "0\nVERTEX\n10\n10.0\n20\n10.0\n",
            "0\nVERTEX\n10\n60.0\n20\n10.0\n",
            "0\nVERTEX\n10\n35.0\n20\n55.0\n",
            "0\nSEQEND\n",
            "0\nCIRCLE\n8\n0\n10\n50.0\n20\n50.0\n40\n12.5\n",
            "0\nARC\n8\n0\n10\n50.0\n20\n50.0\n40\n20.0\n50\n0.0\n51\n90.0\n",
            "0\nMTEXT\n8\nANNOT\n10\n5.0\n20\n80.0\n40\n5.0\n1\n{\\fArial;EXTERNAL R12\\PDRAWING}\n",
            "0\nENDSEC\n0\nEOF\n"
        );

        let parsed = parse_dxf(external_r12).expect("parse external R12 DXF");
        assert_eq!(parsed.version, "AC1009");
        assert_eq!(parsed.entities.len(), 5);
        assert!(parsed.layers.iter().any(|l| l.name == "STRUCT" && l.linetype == LineType::Dashed));
        assert!(parsed.layers.iter().any(|l| l.name == "ANNOT"));
        assert!(parsed.entities.iter().any(|e| matches!(
            &e.kind,
            EntityKind::LwPolyline { points, closed: true } if points.len() == 3
        )));
        assert!(parsed.entities.iter().any(|e| matches!(
            &e.kind,
            EntityKind::Text { content, .. } if content == "EXTERNAL R12 DRAWING"
        )));
    }

    #[test]
    fn layer_locking_and_24_level_undo_redo_stack() {
        let mut doc = CadDoc::new();
        let initial_len = doc.entities.len();

        // Lock layer "0" and verify adding/deleting on it is blocked
        doc.toggle_layer_locked(0);
        assert!(doc.layers[0].locked);
        doc.tool = CadTool::Circle;
        assert!(!doc.add_quick_entity_for_tool());
        assert_eq!(doc.entities.len(), initial_len);

        // Unlock layer "0" and add 26 entities to test bounded 24-level Undo/Redo
        doc.toggle_layer_locked(0);
        for _ in 0..26 {
            assert!(doc.add_quick_entity_for_tool());
        }
        assert_eq!(doc.entities.len(), initial_len + 26);

        let mut undone = 0;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, 24, "undo stack must hold exact 24 levels");
        assert_eq!(doc.entities.len(), initial_len + 2);

        let mut redone = 0;
        while doc.redo() {
            redone += 1;
        }
        assert_eq!(redone, 24, "redo stack must restore all 24 levels");
        assert_eq!(doc.entities.len(), initial_len + 26);
    }

    #[test]
    fn svg_11_and_scale_pdf_14_export_and_interop_artifacts() {
        let doc = CadDoc::new();
        let dxf = doc.serialize_dxf();
        let svg = doc.serialize_svg();
        let pdf = doc.serialize_pdf();

        // Validate SVG 1.1 structure
        assert!(svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\""));
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("version=\"1.1\""));
        assert!(svg.contains("mm\""));
        assert!(svg.contains("data-layer=\"WALLS\""));
        assert!(svg.contains("data-layer=\"DIMENSIONS\""));
        assert!(svg.contains("data-layer=\"CENTERLINES\""));
        assert!(svg.contains("stroke-dasharray=\"8,2.5,2,2.5\""));
        assert!(svg.contains("<circle"));
        assert!(svg.contains("<path d=\"M "));
        assert!(svg.contains("120.0 mm"));

        // Validate PDF 1.4 structure
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.len() > 2500, "Scale technical PDF should contain complete vector content");

        // Write verified sample artifacts to /tmp/fmos_interop_v05/cadstudio/
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v05/cadstudio");
        std::fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v05/cadstudio");
        std::fs::write(out_dir.join("drawing.dxf"), dxf.as_bytes()).expect("write drawing.dxf");
        std::fs::write(out_dir.join("drawing.svg"), svg.as_bytes()).expect("write drawing.svg");
        std::fs::write(out_dir.join("drawing.pdf"), &pdf).expect("write drawing.pdf");

        // Verify write_dxf helper directly on minimal synthetic set
        let min_dxf = write_dxf(
            &[CadLayer::new("0", 7, LineType::Continuous, 0.25)],
            &[CadEntity::new(1, "0", EntityKind::Line { p1: Pt::ZERO, p2: Pt::new(50.0, 0.0) })],
        );
        assert_eq!(parse_dxf(&min_dxf).unwrap().entities.len(), 1);
    }

    #[test]
    fn semantic_tree_exposes_38_plus_controls_and_full_agent_workflow() {
        let mut doc = CadDoc::new();
        let mut fs = MemoryFs::new();

        // Tab 0 (Layers & CAD): verify v3 invariants and >= 38 interactive controls
        let tree0 = build_semantic_tree(&doc);
        tree0.assert_valid_v3(WIN_W, WIN_H);
        let interactive_count = tree0
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 38,
            "expected >= 38 interactive semantic controls, got {interactive_count}"
        );

        // Tab 1 (Files): verify v3 invariants
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_FILES, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.inspector_tab, InspectorTab::Files);
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);

        // Switch back to Layers & CAD and exercise tools, drafting aids, layers, zoom, undo/redo, and file I/O
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_LAYERS, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OSNAP, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.osnap.enabled);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ORTHO, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.ortho);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.show_grid);

        // Select Circle tool and insert entity, then undo & redo
        let prev = doc.entities.len();
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tool, CadTool::Circle);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_QUICK_ENTITY, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.entities.len(), prev + 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.entities.len(), prev);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.entities.len(), prev + 1);

        // Layer visibility, lock, select, and add layer
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_VIS_BASE + 1, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.layers[1].visible);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_LOCK_BASE + 2, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.layers[2].locked);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_ROW_BASE + 1, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.active_layer, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_LAYER, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.layers.len(), 6);

        // Zoom In/Out/Fit
        let z0 = doc.camera.px_per_mm;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_IN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.camera.px_per_mm > z0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_OUT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_FIT, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Text label & filename SetValue + Save DXF / Load DXF / Export SVG / Export PDF
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEXT_INPUT, SemanticAction::SetValue("M8x1.25 THREAD")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.text_input, "M8x1.25 THREAD");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILENAME, SemanticAction::SetValue("/home/bracket.dxf")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE_DXF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(fs.read_file("/home/bracket.dxf", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/bracket.svg", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/bracket.pdf", 4 * 1024 * 1024).is_ok());

        // Reload saved DXF from MemoryFs via semantic action
        let saved_cnt = doc.entities.len();
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_DXF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.entities.len(), saved_cnt);

        // Re-validate v3 tree with 6 layers
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_v3_commands_canvas_slider_scroll_and_set_value_fallback() {
        use crate::semantic::{
            NID_APP_CTL, NID_FILES_LIST, NID_GRID_STEP, NID_LAYERS_LIST, NID_VIEWPORT,
        };
        use app_semantic::{Role, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE};

        let mut doc = CadDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL present");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let vp = tree.find(NID_VIEWPORT).expect("CAD canvas present");
        assert_eq!(vp.role, Role::Canvas);
        assert_ne!(vp.states & CAP_COMMAND, 0);
        assert_ne!(vp.states & CAP_SCROLL, 0);
        assert_ne!(vp.states & CAP_ADJUST, 0);

        let gs = tree.find(NID_GRID_STEP).expect("Grid step slider present");
        assert_eq!(gs.role, Role::Slider);
        assert_ne!(gs.states & CAP_ADJUST, 0);

        assert_eq!(tree.find(NID_LAYERS_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_LAYER_ROW_BASE).unwrap().parent_id, NID_LAYERS_LIST);

        // SetValue fallback on NID_APP_CTL maps to Command
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("doc.new")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entities.len(), 0);

        // Draft every CAD primitive via NID_APP_CTL and NID_VIEWPORT Command
        for cmd in [
            "tool line",
            "draw.line x1=10 y1=10 x2=90 y2=10",
            "draw.circle cx=50 cy=50 r=20",
            "draw.arc cx=50 cy=50 r=30 start=0 end=90",
            "draw.rect x=100 y=20 w=40 h=30",
            "draw.polyline pts=\"0,0;30,0;30,20\" closed=true",
            "draw.dim x1=10 y1=10 x2=90 y2=10 offset=12 label=\"80mm\"",
            "draw.text x=20 y=80 h=4 text=\"FLANGE A\"",
            "draw.quick",
            "entity.move dx=5 dy=-5",
            "text.set \"REV B\"",
            "measure.add x=0 y=0",
            "measure.add x=30 y=0",
            "measure.add x=30 y=40",
            "measure.clear",
            "draft.finish open",
            "layer.add name=HYDRAULICS",
            "layer.select HYDRAULICS",
            "layer.vis HYDRAULICS off",
            "layer.vis HYDRAULICS on",
            "layer.lock HYDRAULICS on",
            "layer.lock HYDRAULICS off",
            "osnap off",
            "osnap end off",
            "osnap mid off",
            "osnap cen off",
            "osnap on",
            "ortho on",
            "grid off",
            "grid step 5",
            "grid on",
            "zoom =150",
            "zoom fit",
            "pan dx=10 dy=-5",
            "undo",
            "redo",
            "file.path /home/v3_test.dxf",
            "dxf.save",
            "export.svg",
            "export.pdf",
            "tab files",
            "files.refresh",
            "dxf.load path=/home/v3_test.dxf",
            "tab layers",
            "doc.showcase",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "Command failed: {cmd}"
            );
        }

        // Direct Canvas Command, Scroll, Adjust, Focus
        let before_n = doc.entities.len();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_VIEWPORT,
                SemanticAction::Command("draw.circle cx=10 cy=10 r=5")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entities.len(), before_n + 1);
        let sel_id = doc.selected.unwrap();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command(&format!("entity.select {sel_id}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("entity.delete")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entities.len(), before_n);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Adjust("+25")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRID_STEP, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYERS_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_FILES, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILES_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "tool laser", "draw.circle cx=10", "zoom nope", "layer.select nope"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "Expected Unsupported for {bad}"
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        use crate::semantic::NID_APP_CTL;
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        };

        let mut doc = CadDoc::new();
        let mut fs = MemoryFs::new();
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle event must be logged on init"
        );

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("cadstudio");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("draw.circle cx=25 cy=25 r=8")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "CADStudio Pro Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        use crate::semantic::{schema_json, COMMANDS};
        use app_semantic::SCHEMA_JSON_MAX;

        let doc = CadDoc::new();
        let generated = schema_json(&doc);
        assert!(
            generated.len() <= SCHEMA_JSON_MAX,
            "cadstudio schema exceeded 8 KiB: {} bytes",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"cadstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                generated.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "checked-in semantic.schema.json must match semantic::schema_json(&CadDoc::new())"
        );
    }

    #[test]
    fn camera_pan_zoom_hit_testing_and_interactive_entity_drafting() {
        let mut doc = CadDoc::new();
        doc.osnap.enabled = false;
        doc.show_grid = false;

        // World <-> Screen camera roundtrip & zoom-at-anchor invariance
        let anchor = Pt::new(85.0, 110.0);
        let (sx0, sy0) = doc.camera.world_to_screen(84, 68, 584, 506, anchor);
        let back = doc.camera.screen_to_world(84, 68, 584, 506, sx0, sy0);
        assert!(anchor.dist(back) < 1e-6);

        doc.camera.zoom_at(1.5, anchor);
        let (sx1, sy1) = doc.camera.world_to_screen(84, 68, 584, 506, anchor);
        assert!((sx1 - sx0).abs() < 1e-5 && (sy1 - sy0).abs() < 1e-5);

        // Draft Circle, Arc, Rect, Polyline (auto-close), Dimension, Text
        let start_n = doc.entities.len();
        doc.tool = CadTool::Circle;
        doc.handle_canvas_click(Pt::new(100.0, 100.0));
        doc.handle_canvas_click(Pt::new(115.0, 100.0));
        assert_eq!(doc.entities.len(), start_n + 1);

        doc.tool = CadTool::Arc;
        doc.handle_canvas_click(Pt::new(100.0, 100.0));
        doc.handle_canvas_click(Pt::new(120.0, 100.0));
        doc.handle_canvas_click(Pt::new(100.0, 120.0));
        assert_eq!(doc.entities.len(), start_n + 2);

        doc.tool = CadTool::Rect;
        doc.handle_canvas_click(Pt::new(10.0, 10.0));
        doc.handle_canvas_click(Pt::new(50.0, 40.0));
        assert_eq!(doc.entities.len(), start_n + 3);

        doc.tool = CadTool::Polyline;
        doc.handle_canvas_click(Pt::new(200.0, 20.0));
        doc.handle_canvas_click(Pt::new(230.0, 20.0));
        doc.handle_canvas_click(Pt::new(215.0, 45.0));
        doc.handle_canvas_click(Pt::new(201.0, 21.0)); // near start -> auto-close
        assert_eq!(doc.entities.len(), start_n + 4);
        assert!(matches!(
            doc.selected_entity().unwrap().kind,
            EntityKind::LwPolyline { closed: true, .. }
        ));

        doc.tool = CadTool::Dimension;
        doc.handle_canvas_click(Pt::new(10.0, 10.0));
        doc.handle_canvas_click(Pt::new(50.0, 10.0));
        assert_eq!(doc.entities.len(), start_n + 5);

        doc.tool = CadTool::Text;
        doc.text_input = String::from("SECTION A-A");
        doc.handle_canvas_click(Pt::new(60.0, 60.0));
        assert_eq!(doc.entities.len(), start_n + 6);

        // Select via hit-testing on the drafted Rect edge
        doc.tool = CadTool::Select;
        doc.handle_canvas_click(Pt::new(30.0, 10.0));
        assert!(doc.selected.is_some());
    }

    #[test]
    fn showcase_labels_and_dimensions_zero_collision_and_in_bounds_75_to_101_zoom() {
        use crate::cad::compute_dimension_geom;
        use crate::cadfont::{compact_metrics, world_dim_px, world_text_px};
        use crate::layout::VIEWPORT_RECT;

        assert_eq!(CadTool::Polyline.short_label(), "Pline (P)");

        let mut doc = CadDoc::new();
        let vp = VIEWPORT_RECT;

        // Test 101% (Fit), 90%, 81% (one Zoom Out), and 75% zoom levels!
        for &scale in &[1.8313_f64, 1.62_f64, 1.465_f64, 1.35_f64] {
            doc.camera.px_per_mm = scale;
            let w2s = |p: Pt| {
                doc.camera.world_to_screen(vp.left, vp.top, vp.width(), vp.height(), p)
            };

            let (sheet_l, sheet_t) = w2s(Pt::new(5.0, 205.0));
            let (sheet_r, sheet_b) = w2s(Pt::new(292.0, 5.0));
            let (tb_l, _) = w2s(Pt::new(164.0, 37.0));
            let (tb_div, _) = w2s(Pt::new(236.0, 21.0));
            let (cnc_l, cnc_t) = w2s(Pt::new(168.0, 164.0));
            let (cnc_r, cnc_b) = w2s(Pt::new(204.0, 132.0));
            let (bench_l, _) = w2s(Pt::new(226.0, 90.0));
            let (bench_r, _) = w2s(Pt::new(260.0, 66.0));

            let mut boxes: Vec<(String, f64, f64, f64, f64)> = Vec::new();
            for ent in &doc.entities {
                match &ent.kind {
                    EntityKind::Text { pos, height, content, .. } => {
                        let (sx, sy) = w2s(*pos);
                        let px = world_text_px(*height, scale);
                        let (tw, th) = if px < 12 {
                            compact_metrics(content, px)
                        } else {
                            // Conservative upper bound for 12px Noto Sans Bold
                            ((content.chars().count() as i32) * 7, 10)
                        };
                        let x0 = sx;
                        let y0 = sy - (th as f64) - 1.0;
                        let x1 = sx + (tw as f64);
                        let y1 = sy - 1.0;

                        assert!(
                            x0 >= sheet_l && x1 <= sheet_r && y0 >= sheet_t && y1 <= sheet_b,
                            "scale={scale:.3}: text '{content}' ({x0:.1}..{x1:.1}) exceeds A4 sheet ({sheet_l:.1}..{sheet_r:.1})"
                        );
                        if content == "CADSTUDIO PRO - BRACKET & BAY" {
                            assert!(x0 >= tb_l + 2.0 && x1 <= sheet_r - 2.0, "scale={scale:.3}: title overflows block: {x1:.1} vs {sheet_r:.1}");
                        } else if content == "UNITS: MM  SCALE 1:1" {
                            assert!(x0 >= tb_l + 2.0 && x1 <= tb_div - 2.0, "scale={scale:.3}: UNITS collides divider: {x1:.1} vs {tb_div:.1}");
                        } else if content == "DWG-001  REV A" {
                            assert!(x0 >= tb_div + 2.0 && x1 <= sheet_r - 2.0, "scale={scale:.3}: DWG overflows block: {x1:.1} vs {sheet_r:.1}");
                        } else if content == "CNC MILL" {
                            assert!(x0 >= cnc_l + 1.0 && x1 <= cnc_r - 1.0 && y0 >= cnc_t && y1 <= cnc_b,
                                "scale={scale:.3}: CNC MILL overflows box ({x0:.1}..{x1:.1} vs {cnc_l:.1}..{cnc_r:.1})");
                        } else if content == "BENCH" {
                            assert!(x0 >= bench_l + 1.0 && x1 <= bench_r - 1.0,
                                "scale={scale:.3}: BENCH overflows box ({x0:.1}..{x1:.1} vs {bench_l:.1}..{bench_r:.1})");
                        } else if content == "ASSEMBLY BAY" {
                            assert!(x1 <= bench_l - 4.0,
                                "scale={scale:.3}: ASSEMBLY BAY collides BENCH ({x1:.1} vs {bench_l:.1})");
                        }
                        boxes.push((content.clone(), x0, y0, x1, y1));
                    }
                    EntityKind::Dimension { p1, p2, offset, label_override } => {
                        let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
                        let (mx, my) = w2s(dg.text_pos);
                        let dpx = world_dim_px(scale);
                        let (tw, th) = if dpx < 12 {
                            compact_metrics(&dg.label, dpx)
                        } else {
                            ((dg.label.chars().count() as i32) * 7, 10)
                        };
                        let x0 = mx - (tw as f64) * 0.5;
                        let y0 = my - (th as f64) * 0.5;
                        let x1 = x0 + (tw as f64);
                        let y1 = y0 + (th as f64);
                        assert!(
                            x0 >= sheet_l && x1 <= sheet_r && y0 >= sheet_t && y1 <= sheet_b,
                            "scale={scale:.3}: dim '{}' ({x0:.1}..{x1:.1}) exceeds A4 sheet ({sheet_l:.1}..{sheet_r:.1})",
                            dg.label
                        );
                        boxes.push((dg.label, x0, y0, x1, y1));
                    }
                    _ => {}
                }
            }

            // Pairwise zero-overlap check across ALL text & dimension labels!
            for i in 0..boxes.len() {
                for j in (i + 1)..boxes.len() {
                    let (ref n1, ax0, ay0, ax1, ay1) = boxes[i];
                    let (ref n2, bx0, by0, bx1, by1) = boxes[j];
                    let overlap = ax0 < bx1 && ax1 > bx0 && ay0 < by1 && ay1 > by0;
                    assert!(
                        !overlap,
                        "scale={scale:.3}: '{n1}' ({ax0:.1},{ay0:.1}..{ax1:.1},{ay1:.1}) overlaps '{n2}' ({bx0:.1},{by0:.1}..{bx1:.1},{by1:.1})"
                    );
                }
            }
        }
    }
}
