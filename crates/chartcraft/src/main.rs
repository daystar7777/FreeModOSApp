//! ChartCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! bidirectional diagram & Mermaid studio (Excalidraw / Mermaid / Draw.io style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod mermaid;
mod model;
mod presets;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::ChartDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::engine::ChartDocument;
    use crate::layout::{WIN_H, WIN_W};
    use crate::mermaid::{parse_mermaid, serialize_mermaid};
    use crate::model::{
        DiagramMode, LayoutDir, NodeShape, CANVAS_WORLD_H, CANVAS_WORLD_W, GRID_STEP, MAX_UNDO,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_NODE,
        NID_APPLY_MMD, NID_CANVAS, NID_COLOR_BASE, NID_CONNECT_MODE, NID_CONNECT_TARGET,
        NID_CYCLE_TARGET, NID_DASHED_EDGE, NID_DEL_EDGE, NID_DEL_NODE, NID_DEMO_MMD, NID_DUP_NODE,
        NID_EDGE_LABEL, NID_EDGE_PANEL, NID_EXPORT_MMD, NID_EXPORT_PDF, NID_EXPORT_PNG,
        NID_EXPORT_SVG, NID_GRID_TOGGLE, NID_LAYOUT_LR, NID_LAYOUT_TD, NID_LOAD, NID_LOAD_MMD,
        NID_MERMAID_CODE, NID_MERMAID_SCROLL, NID_NEW_DIAGRAM, NID_NEXT_EDGE, NID_NEXT_NODE,
        NID_NODE_LABEL, NID_NODE_PANEL, NID_NODE_SLIDER, NID_NUDGE_RIGHT, NID_ORTHO,
        NID_PATH_INPUT, NID_PRESET_BASE, NID_PREV_EDGE, NID_PREV_NODE, NID_REDO, NID_RELOAD_PRESET,
        NID_REVERSE_EDGE, NID_SAVE, NID_SHAPE_BASE, NID_SNAP, NID_STATUS, NID_SYNC_MMD, NID_UNDO,
    };

    #[test]
    fn default_showcase_opens_on_7_node_ai_agent_architecture_all_5_shapes() {
        let doc = ChartDocument::new();
        assert_eq!(doc.mode, DiagramMode::Flowchart);
        assert_eq!(doc.title, "FreeModOS AI Agent Architecture");
        assert_eq!(doc.layout_dir, LayoutDir::Lr);
        assert!(doc.orthogonal);
        assert!(doc.snap_to_grid);
        assert_eq!(doc.nodes.len(), 7);
        assert_eq!(doc.edges.len(), 7);

        let shapes: BTreeSet<usize> = doc.nodes.iter().map(|n| n.shape.index()).collect();
        assert_eq!(shapes.len(), 5, "default preset must showcase all 5 shapes");

        // All nodes must be strictly inside canvas world bounds and pairwise non-overlapping
        for (i, a) in doc.nodes.iter().enumerate() {
            assert!(
                a.x >= 0
                    && a.y >= 28
                    && a.x + a.w <= CANVAS_WORLD_W
                    && a.y + a.h <= CANVAS_WORLD_H,
                "node {} out of canvas bounds: {:?}",
                a.code_id,
                a.rect()
            );
            for b in doc.nodes.iter().skip(i + 1) {
                assert!(
                    a.rect().intersect(b.rect()).is_empty(),
                    "preset nodes {} and {} overlap: {:?} vs {:?}",
                    a.code_id,
                    b.code_id,
                    a.rect(),
                    b.rect()
                );
            }
        }
        assert!(doc.mermaid_text.starts_with("flowchart LR\n"));
        assert!(doc.mermaid_text.contains("User Intent"));
        assert!(doc.mermaid_text.contains("Policy Check"));
        assert!(doc.mermaid_text.contains("Memory Vault"));
    }

    #[test]
    fn all_4_diagram_presets_load_cleanly_with_valid_mermaid_and_bounds() {
        let mut doc = ChartDocument::new();
        for mode in DiagramMode::ALL {
            doc.load_preset(mode);
            assert_eq!(doc.mode, mode);
            assert_eq!(doc.title, mode.preset_title());
            assert!(doc.nodes.len() >= 5, "preset {:?} too few nodes", mode);
            assert!(doc.edges.len() >= 5, "preset {:?} too few edges", mode);

            // Non-overlapping in-bounds preset geometry
            for (i, a) in doc.nodes.iter().enumerate() {
                assert!(a.x >= 0 && a.y >= 28 && a.x + a.w <= CANVAS_WORLD_W && a.y + a.h <= CANVAS_WORLD_H);
                for b in doc.nodes.iter().skip(i + 1) {
                    assert!(
                        a.rect().intersect(b.rect()).is_empty(),
                        "preset {:?} nodes {} & {} overlap",
                        mode,
                        a.code_id,
                        b.code_id
                    );
                }
            }

            let mmd = serialize_mermaid(doc.mode, doc.layout_dir, &doc.nodes, &doc.edges);
            match mode {
                DiagramMode::Flowchart | DiagramMode::Architecture => {
                    assert!(mmd.starts_with("flowchart LR\n"));
                }
                DiagramMode::Sequence => {
                    assert!(mmd.starts_with("sequenceDiagram\n"));
                    assert!(mmd.contains("participant CLI as Dev CLI"));
                    assert!(mmd.contains("->>"));
                    assert!(mmd.contains("-->>"));
                }
                DiagramMode::Erd => {
                    assert!(mmd.starts_with("erDiagram\n"));
                    assert!(mmd.contains("||--o{"));
                    assert!(mmd.contains("DEVELOPERS"));
                }
            }
            // Round-trip parse every preset's Mermaid!
            let parsed = parse_mermaid(&mmd).expect("preset Mermaid must parse back cleanly");
            assert_eq!(parsed.nodes.len(), doc.nodes.len(), "node count mismatch for {:?}", mode);
            assert_eq!(parsed.edges.len(), doc.edges.len(), "edge count mismatch for {:?}", mode);
        }
    }

    #[test]
    fn mermaid_parse_and_serialize_roundtrip_all_5_shapes_and_edge_labels() {
        let src = "\
%% Bidirectional shape & arrow test
flowchart TD
    A([Start Pill]) -->|HTTPS| B{API Gate}
    B -- Auth --> C(Token Svc)
    B -.->|SQL| D[(SQLite DB)]
    C --> E[Worker Box]
    D -->|Rows| E
";
        let parsed = parse_mermaid(src).expect("parse flowchart TD");
        assert_eq!(parsed.mode, DiagramMode::Flowchart);
        assert_eq!(parsed.layout_dir, LayoutDir::Td);
        assert_eq!(parsed.nodes.len(), 5);
        assert_eq!(parsed.edges.len(), 5);

        let shape_of = |cid: &str| {
            parsed
                .nodes
                .iter()
                .find(|n| n.code_id == cid)
                .map(|n| (n.shape, n.label.as_str()))
                .unwrap()
        };
        assert_eq!(shape_of("A"), (NodeShape::Stadium, "Start Pill"));
        assert_eq!(shape_of("B"), (NodeShape::Diamond, "API Gate"));
        assert_eq!(shape_of("C"), (NodeShape::Rounded, "Token Svc"));
        assert_eq!(shape_of("D"), (NodeShape::Cylinder, "SQLite DB"));
        assert_eq!(shape_of("E"), (NodeShape::Rect, "Worker Box"));

        assert_eq!(parsed.edges[0].label, "HTTPS");
        assert!(!parsed.edges[0].dashed);
        assert_eq!(parsed.edges[1].label, "Auth");
        assert_eq!(parsed.edges[2].label, "SQL");
        assert!(parsed.edges[2].dashed);

        // Chained single-line Mermaid expression
        let chained = "A[User] -->|HTTPS| B{Store} -->|SQL| C[(SQLite)]";
        let p2 = parse_mermaid(chained).expect("parse chained");
        assert_eq!(p2.nodes.len(), 3);
        assert_eq!(p2.edges.len(), 2);
        assert_eq!(p2.nodes[0].shape, NodeShape::Rect);
        assert_eq!(p2.nodes[1].shape, NodeShape::Diamond);
        assert_eq!(p2.nodes[2].shape, NodeShape::Cylinder);

        // Serialize back and re-parse -> identical logical graph!
        let mmd_out = serialize_mermaid(parsed.mode, parsed.layout_dir, &parsed.nodes, &parsed.edges);
        assert!(mmd_out.contains("flowchart TD"));
        assert!(mmd_out.contains("A([Start Pill]) -->|HTTPS| B{API Gate}"));
        assert!(mmd_out.contains("B -.->|SQL| D[(SQLite DB)]"));
        let reparsed = parse_mermaid(&mmd_out).expect("re-parse serialized mermaid");
        assert_eq!(reparsed.nodes.len(), parsed.nodes.len());
        assert_eq!(reparsed.edges.len(), parsed.edges.len());
        for i in 0..parsed.nodes.len() {
            assert_eq!(reparsed.nodes[i].shape, parsed.nodes[i].shape);
            assert_eq!(reparsed.nodes[i].label, parsed.nodes[i].label);
        }
    }

    #[test]
    fn auto_layout_lr_and_td_keep_all_nodes_in_bounds_and_ordered() {
        let mut doc = ChartDocument::new();
        doc.apply_auto_layout(LayoutDir::Td);
        assert_eq!(doc.layout_dir, LayoutDir::Td);
        assert!(doc.mermaid_text.starts_with("flowchart TD\n"));
        for n in &doc.nodes {
            assert!(n.x >= 8 && n.x + n.w <= CANVAS_WORLD_W - 8);
            assert!(n.y >= 30 && n.y + n.h <= CANVAS_WORLD_H - 8);
        }
        // Layer 0 (U) should be above Layer 3 (O)
        let u_y = doc.nodes.iter().find(|n| n.code_id == "U").unwrap().y;
        let o_y = doc.nodes.iter().find(|n| n.code_id == "O").unwrap().y;
        assert!(u_y < o_y, "TD layout must place root above leaf ({u_y} vs {o_y})");

        doc.apply_auto_layout(LayoutDir::Lr);
        assert_eq!(doc.layout_dir, LayoutDir::Lr);
        assert!(doc.mermaid_text.starts_with("flowchart LR\n"));
        let u_x = doc.nodes.iter().find(|n| n.code_id == "U").unwrap().x;
        let o_x = doc.nodes.iter().find(|n| n.code_id == "O").unwrap().x;
        assert!(u_x < o_x, "LR layout must place root left of leaf ({u_x} vs {o_x})");
    }

    #[test]
    fn drag_snap_connect_delete_and_24_level_undo_redo() {
        let mut doc = ChartDocument::new();
        let orig_n2 = doc.node_by_id(2).unwrap().clone();

        // Click & drag Node 2 with 16px Snap-to-Grid ON
        assert!(doc.begin_canvas_press(orig_n2.x + 12, orig_n2.y + 12));
        assert_eq!(doc.selected_node, Some(2));
        assert!(doc.update_canvas_drag(orig_n2.x + 12 + 37, orig_n2.y + 12 + 29));
        assert!(doc.finish_canvas_drag());

        let moved = doc.node_by_id(2).unwrap();
        assert_eq!(moved.x % GRID_STEP, 0, "dragged x must snap to 16px grid");
        assert_eq!(moved.y % GRID_STEP, 0, "dragged y must snap to 16px grid");
        assert_ne!((moved.x, moved.y), (orig_n2.x, orig_n2.y));

        // Undo restores exact pre-drag position!
        assert!(doc.undo());
        let restored = doc.node_by_id(2).unwrap();
        assert_eq!((restored.x, restored.y), (orig_n2.x, orig_n2.y));
        assert!(doc.redo());
        assert_ne!((doc.node_by_id(2).unwrap().x, doc.node_by_id(2).unwrap().y), (orig_n2.x, orig_n2.y));

        // Add node, connect, edit edge label, delete node, undo
        let new_id = doc.add_node(Some(NodeShape::Cylinder), Some("Audit Cache")).unwrap();
        assert_eq!(doc.nodes.len(), 8);
        let eid = doc.connect_nodes(2, new_id, "Trace").unwrap();
        assert_eq!(doc.edges.len(), 8);
        assert_eq!(doc.selected_edge, Some(eid));
        assert!(doc.set_selected_edge_label("Telemetry"));
        assert_eq!(doc.selected_edge_ref().unwrap().label, "Telemetry");
        assert!(doc.mermaid_text.contains("Telemetry"));

        assert!(doc.delete_selected_node());
        assert_eq!(doc.nodes.len(), 7);
        assert_eq!(doc.edges.len(), 7, "deleting node must remove incident edges");

        assert!(doc.undo());
        assert_eq!(doc.nodes.len(), 8);
        assert_eq!(doc.edges.len(), 8);

        // Verify 24-level undo cap
        for i in 0..30 {
            doc.set_selected_node_color(i);
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO);
        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert!(doc.redo());
    }

    #[test]
    fn industry_exports_svg_png_pdf_mmd_and_chart_json_via_memory_fs() {
        let mut doc = ChartDocument::new();
        let mut fs = MemoryFs::new();

        let svg_path = doc.export_svg_to_fs(&mut fs).expect("export SVG");
        let png_path = doc.export_png_to_fs(&mut fs).expect("export PNG");
        let pdf_path = doc.export_pdf_to_fs(&mut fs).expect("export PDF");
        let mmd_path = doc.export_mmd_to_fs(&mut fs).expect("export .mmd");
        let proj_path = doc.save_project_to_fs(&mut fs).expect("save .chart.json");

        assert_eq!(svg_path, "/home/diagram.svg");
        assert_eq!(png_path, "/home/diagram.png");
        assert_eq!(pdf_path, "/home/diagram.pdf");
        assert_eq!(mmd_path, "/home/diagram.mmd");
        assert_eq!(proj_path, "/home/diagram.chart.json");

        // Validate SVG 1.1 structure (shapes, marker arrow, labels)
        let svg_bytes = fs.read_file(&svg_path, 4 * 1024 * 1024).unwrap();
        let svg = core::str::from_utf8(&svg_bytes).unwrap();
        assert!(svg.starts_with("<?xml version=\"1.0\""));
        assert!(svg.contains("<svg "));
        assert!(svg.contains("<marker id=\"arrow\""));
        assert!(svg.contains("<polygon "));
        assert!(svg.contains("<ellipse "));
        assert!(svg.contains("User Intent"));
        assert!(svg.contains("Memory Vault"));
        assert!(svg.trim_end().ends_with("</svg>"));

        // Validate PNG decode via studio_io::decode_image
        let png_bytes = fs.read_file(&png_path, 4 * 1024 * 1024).unwrap();
        assert!(png_bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        let decoded = decode_image(&png_bytes).expect("PNG must decode cleanly");
        assert_eq!((decoded.width, decoded.height), (1280, 688));

        // Validate PDF 1.4 header, xref, EOF
        let pdf_bytes = fs.read_file(&pdf_path, 4 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));

        // Validate .mmd reload round-trip
        let mut reloaded_mmd = ChartDocument::new();
        reloaded_mmd.new_minimal_diagram();
        reloaded_mmd.load_mmd_from_fs(&fs).expect("load .mmd from fs");
        assert_eq!(reloaded_mmd.nodes.len(), 7);
        assert_eq!(reloaded_mmd.edges.len(), 7);

        // Validate .chart.json exact lossless round-trip
        doc.orthogonal = false;
        doc.snap_to_grid = false;
        doc.set_selected_node_label("Planner \"v2\"");
        doc.save_project_to_fs(&mut fs).expect("resave .chart.json");

        let mut loaded = ChartDocument::new();
        loaded.load_preset(DiagramMode::Erd);
        loaded.load_project_from_fs(&fs).expect("load .chart.json");
        assert_eq!(loaded.mode, doc.mode);
        assert_eq!(loaded.title, doc.title);
        assert_eq!(loaded.orthogonal, false);
        assert_eq!(loaded.snap_to_grid, false);
        assert_eq!(loaded.nodes, doc.nodes);
        assert_eq!(loaded.edges, doc.edges);
    }

    #[test]
    fn semantic_tree_invariants_non_overlapping_and_full_act_dispatch() {
        let mut doc = ChartDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= app_semantic::MAX_NODES);

        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive_count),
            "expected 35..=80 interactive controls, got {interactive_count}"
        );

        // Strict pairwise non-overlapping Rect invariant across ALL semantic nodes!
        let nodes = tree.nodes();
        for (i, a) in nodes.iter().enumerate() {
            for b in nodes.iter().skip(i + 1) {
                assert!(
                    a.rect.intersect(b.rect).is_empty(),
                    "semantic nodes {} ('{}', {:?}) and {} ('{}', {:?}) overlap!",
                    a.id,
                    a.label,
                    a.rect,
                    b.id,
                    b.label,
                    b.rect
                );
            }
        }

        // Exercise interactive semantic actions across toolbar, canvas, Mermaid, and inspector
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.mode, DiagramMode::Sequence);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.mode, DiagramMode::Erd);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.mode, DiagramMode::Architecture);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.mode, DiagramMode::Flowchart);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYOUT_TD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.layout_dir, LayoutDir::Td);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYOUT_LR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.layout_dir, LayoutDir::Lr);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ORTHO, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.orthogonal);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SNAP, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.snap_to_grid);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_NODE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.nodes.len(), 8);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NODE_LABEL, SemanticAction::SetValue("MCP Router")), SemanticOutcome::Ok);
        assert_eq!(doc.selected_node_ref().unwrap().label, "MCP Router");
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SHAPE_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_node_ref().unwrap().shape, NodeShape::Diamond);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_COLOR_BASE + 4, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_node_ref().unwrap().color_idx, 4);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NUDGE_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_NODE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.nodes.len(), 9);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_NODE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.nodes.len(), 8);

        // Edge controls & Connect Target
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_TARGET, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CONNECT_TARGET, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.edges.len(), 8);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EDGE_LABEL, SemanticAction::SetValue("gRPC")), SemanticOutcome::Ok);
        assert_eq!(doc.selected_edge_ref().unwrap().label, "gRPC");
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REVERSE_EDGE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DASHED_EDGE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.selected_edge_ref().unwrap().dashed);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PREV_EDGE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEXT_EDGE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_EDGE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.edges.len(), 7);

        // Bidirectional Mermaid via semantic textbox SetValue
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_MERMAID_CODE,
                SemanticAction::SetValue("flowchart LR\nA[User] -->|HTTPS| B{Store}\nB --> C[(SQLite)]")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.nodes.len(), 3);
        assert_eq!(doc.edges.len(), 2);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APPLY_MMD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYNC_MMD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEMO_MMD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_PRESET, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Direct canvas command + navigation + toggles + Undo/Redo
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("add Stadium EndGate")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PREV_NODE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEXT_NODE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CONNECT_MODE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_GRID_TOGGLE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        // File I/O via semantic actions
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/out/arch.chart.json")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MMD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEW_DIAGRAM, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_MMD, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Unsupported / NotFound checks
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STATUS, SemanticAction::Invoke), SemanticOutcome::Unsupported);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke), SemanticOutcome::NotFound);

        let after_tree = build_semantic_tree(&doc);
        after_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(after_tree.len(), tree.len());
    }

    #[test]
    fn sequence_erd_parser_cyclic_layout_and_canvas_connect_mode() {
        // Sequence with actor + comments + dashed reply
        let seq_src = "\
%% OAuth test
sequenceDiagram
    actor U as Developer
    participant S as Auth Server
    U->>S: Login
    S-->>U: Token
";
        let parsed_seq = parse_mermaid(seq_src).expect("parse sequenceDiagram");
        assert_eq!(parsed_seq.mode, DiagramMode::Sequence);
        assert_eq!(parsed_seq.nodes.len(), 2);
        assert_eq!(parsed_seq.nodes[0].shape, NodeShape::Stadium);
        assert_eq!(parsed_seq.edges.len(), 2);
        assert!(!parsed_seq.edges[0].dashed);
        assert!(parsed_seq.edges[1].dashed);

        // ERD with entity block + relationship
        let erd_src = "\
erDiagram
    USERS {
        int id PK
        string email
    }
    USERS ||--o{ ORDERS : places
";
        let parsed_erd = parse_mermaid(erd_src).expect("parse erDiagram");
        assert_eq!(parsed_erd.mode, DiagramMode::Erd);
        assert_eq!(parsed_erd.nodes.len(), 2);
        assert_eq!(parsed_erd.edges.len(), 1);
        assert_eq!(parsed_erd.edges[0].label, "places");
        assert_eq!(parsed_erd.edges[0].erd_rel, "||--o{");

        // Cyclic graph auto-layout (must terminate cleanly and keep all nodes in bounds)
        let mut doc = ChartDocument::new();
        doc.mermaid_text = alloc::string::String::from(
            "flowchart LR\nA[Alpha] --> B[Beta]\nB --> C[Gamma]\nC --> A\n",
        );
        doc.apply_mermaid_text().expect("apply cyclic flowchart");
        assert_eq!(doc.nodes.len(), 3);
        assert_eq!(doc.edges.len(), 3);
        for n in &doc.nodes {
            assert!(n.x >= 8 && n.x + n.w <= CANVAS_WORLD_W - 8);
            assert!(n.y >= 30 && n.y + n.h <= CANVAS_WORLD_H - 8);
        }

        // Interactive Connect Mode on canvas: select node 1, turn on connect mode, click node 3
        let n1 = doc.node_by_id(1).unwrap().clone();
        let n3 = doc.node_by_id(3).unwrap().clone();
        assert!(doc.begin_canvas_press(n1.x + 10, n1.y + 10));
        doc.finish_canvas_drag();
        assert_eq!(doc.selected_node, Some(1));
        doc.toggle_connect_mode();
        assert!(doc.connect_mode);
        let prev_edges = doc.edges.len();
        assert!(doc.begin_canvas_press(n3.x + 10, n3.y + 10));
        assert!(!doc.connect_mode);
        assert_eq!(doc.edges.len(), prev_edges + 1);
        assert_eq!(doc.selected_edge_ref().unwrap().from, 1);
        assert_eq!(doc.selected_edge_ref().unwrap().to, 3);
    }

    #[test]
    fn edge_routing_parallel_offset_and_ui_hit_testing() {
        use crate::layout::{hit_ui, preset_rect, apply_mmd_rect, node_label_rect, UiTarget};
        use crate::model::compute_edge_route;

        let doc = ChartDocument::new();
        let a = doc.node_by_id(1).unwrap();
        let b = doc.node_by_id(2).unwrap();

        // Parallel reverse edges in both Orthogonal and Direct modes must not overlap
        let r_fwd_o = compute_edge_route(a, b, true, true, -1);
        let r_rev_o = compute_edge_route(b, a, true, true, 1);
        assert_ne!(r_fwd_o.points[0].1, r_rev_o.points[0].1);

        let r_fwd_d = compute_edge_route(a, b, false, true, -1);
        let r_rev_d = compute_edge_route(b, a, false, true, 1);
        assert_ne!(r_fwd_d.points[0], r_rev_d.points[1]);

        // Hit-test key regions across the 880x580 window
        let pr = preset_rect(2);
        assert_eq!(hit_ui(pr.left + 4, pr.top + 4), Some(UiTarget::Preset(2)));
        let am = apply_mmd_rect();
        assert_eq!(hit_ui(am.left + 4, am.top + 4), Some(UiTarget::ApplyMmd));
        let nl = node_label_rect();
        assert_eq!(hit_ui(nl.left + 4, nl.top + 4), Some(UiTarget::NodeLabelInput));
        assert_eq!(hit_ui(120, 200), Some(UiTarget::Canvas));
    }

    #[test]
    fn semantic_v3_commands_all_8_actions_canvas_slider_scroll_and_exports() {
        let mut doc = ChartDocument::new();
        let mut fs = MemoryFs::new();

        // Startup lifecycle event recorded
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle event must be logged"
        );

        // Verify NID_APP_CTL, Role::Canvas, Role::Slider, Role::ScrollArea, parent_id hierarchy
        let tree0 = build_semantic_tree(&doc);
        tree0.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree0.find(NID_APP_CTL).unwrap().label, "ChartCraft Control");
        assert_eq!(tree0.find(NID_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree0.find(NID_NODE_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree0.find(NID_MERMAID_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(tree0.find(NID_MERMAID_CODE).unwrap().parent_id, NID_MERMAID_SCROLL);
        assert_eq!(tree0.find(NID_NODE_LABEL).unwrap().parent_id, NID_NODE_PANEL);
        assert_eq!(tree0.find(NID_EDGE_LABEL).unwrap().parent_id, NID_EDGE_PANEL);

        // Command & SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("7N 7E"));

        // Slider Adjust & SetValue on NID_NODE_SLIDER
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NODE_SLIDER, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_1based_index(), doc.nodes.len());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NODE_SLIDER, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_1based_index(), doc.nodes.len() - 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NODE_SLIDER, SemanticAction::SetValue("1")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_1based_index(), 1);

        // Scroll on NID_MERMAID_SCROLL and NID_CANVAS
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MERMAID_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.mermaid_scroll >= 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MERMAID_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mermaid_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );

        // Full declarative command surface
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("preset sequence")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, DiagramMode::Sequence);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("preset flowchart")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("layout td")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.layout_dir, LayoutDir::Td);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ortho off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.orthogonal);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("snap off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.snap_to_grid);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("grid off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_grid);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("connect.mode on")),
            SemanticOutcome::Ok
        );
        assert!(doc.connect_mode);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("connect.mode off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.connect_mode);

        // Node & Edge commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.add shape=cylinder label=\"Audit Store\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_ref().unwrap().label, "Audit Store");
        assert_eq!(doc.selected_node_ref().unwrap().shape, NodeShape::Cylinder);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.label \"Event Vault\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_ref().unwrap().label, "Event Vault");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.shape diamond")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_ref().unwrap().shape, NodeShape::Diamond);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.color 2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node_ref().unwrap().color_idx, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.move x=200 y=120")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.move dx=1 dy=0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.dup")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.del")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("node.select next")),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edge.connect from=U to=O label=FastPath")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_edge_ref().unwrap().label, "FastPath");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edge.label Direct")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edge.dashed on")),
            SemanticOutcome::Ok
        );
        assert!(doc.selected_edge_ref().unwrap().dashed);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edge.reverse")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edge.select prev")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edge.del")),
            SemanticOutcome::Ok
        );

        // Mermaid, Undo/Redo, Save/Load, Exports
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("mermaid.set flowchart LR\\nA([Start]) -->|Go| B[(Vault)]")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(doc.edges.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mermaid.sync")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mermaid.scroll bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mermaid.demo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("path /home/v3/diag.chart.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export svg")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export png")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export pdf")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export mmd")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("new")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("load")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("load.mmd")),
            SemanticOutcome::Ok
        );

        // Malformed commands cleanly return Unsupported
        for bad in ["", "unknown_verb", "preset bogus", "layout diag", "node.shape star", "node.color 99", "export bmp"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = ChartDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = core::mem::replace(
            &mut doc.sem_log,
            app_semantic::SemanticLogger::new("chartcraft"),
        );

        let out = dispatch_action_logged(
            NID_APP_CTL,
            91,
            Some(SemanticAction::SetValue("node.add shape=stadium label=Gateway")),
            &mut logger,
            400,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.selected_node_ref().unwrap().label, "Gateway");
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "ChartCraft Control");

        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_artifact() {
        let doc = ChartDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "chartcraft schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"chartcraft\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&ChartDocument::new())"
        );
    }
}
