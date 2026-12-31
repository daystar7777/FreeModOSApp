//! FigStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! UI/UX interface design & interactive prototyping studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod render;
mod semantic;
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
    use crate::engine::{AlignKind, Document, InspectorTab, StudioMode};
    use crate::export::{export_html, export_project_json, export_svg, import_project_json};
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        generate_css_for_node, node_world_rect, AutoLayoutMode, ComponentKind, FramePreset,
        NodeKind,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ALIGN_BASE,
        NID_APP_CTL, NID_AUTO_HORIZ, NID_AUTO_VERT, NID_CANVAS, NID_COMPONENT_BASE,
        NID_EXPORT_HTML, NID_EXPORT_PNG, NID_EXPORT_SVG, NID_FILE_PATH, NID_GAP_SLIDER,
        NID_GAP_UP, NID_LAYERS_LIST, NID_NODE_TEXT, NID_PAD_SLIDER, NID_PAD_UP, NID_PRESET_BASE,
        NID_PREVIEW_TOGGLE, NID_PROTO_BACK, NID_PROTO_CYCLE_LINK, NID_RAD_SLIDER, NID_SAVE_JSON,
        NID_TAB_DESIGN, NID_TAB_INSPECT, NID_TAB_PROTO, NID_TOKEN_BASE, NID_TOOL_BASE,
        NID_ZOOM_FIT,
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, parse_xml, FsBackend, MemoryFs};

    #[test]
    fn auto_layout_vertical_horizontal_gap_and_padding_coordinates() {
        let mut doc = Document::new();
        // Verify starter Home Screen (id=1) uses Vertical Auto-Layout with pad_x=18, pad_y=20, gap=14
        let nav = doc.nodes.iter().find(|n| n.id == 10).unwrap();
        let hero = doc.nodes.iter().find(|n| n.id == 14).unwrap();
        let kpi = doc.nodes.iter().find(|n| n.id == 15).unwrap();
        assert_eq!(nav.x, 18);
        assert_eq!(nav.y, 20);
        assert_eq!(nav.w, 390 - 36); // stretched to inner width
        assert_eq!(hero.y, nav.y + nav.h + 14);
        assert_eq!(kpi.y, hero.y + hero.h + 14);

        // Nested Horizontal Auto-Layout inside KPI Metrics Row (id=15, gap=12, pad=0)
        let kpi1 = doc.nodes.iter().find(|n| n.id == 16).unwrap();
        let kpi2 = doc.nodes.iter().find(|n| n.id == 17).unwrap();
        assert_eq!(kpi1.x, 0);
        assert_eq!(kpi2.x, kpi1.w + 12);
        assert_eq!(kpi1.y, 0);
        assert_eq!(kpi2.y, 0);

        // Increase gap by +4 on Home Screen and verify child Y coordinates shift immediately!
        doc.select_node(Some(1));
        doc.adjust_gap(4); // gap becomes 18
        let nav2 = doc.nodes.iter().find(|n| n.id == 10).unwrap();
        let hero2 = doc.nodes.iter().find(|n| n.id == 14).unwrap();
        assert_eq!(hero2.y, nav2.y + nav2.h + 18);

        // Increase padding by +4 and verify both X and Y shift!
        doc.adjust_padding(4); // pad becomes 22
        let nav3 = doc.nodes.iter().find(|n| n.id == 10).unwrap();
        assert_eq!(nav3.x, 22);
        assert_eq!(nav3.y, 24);
        assert_eq!(nav3.w, 390 - 44);

        // Switch Home Screen to Horizontal Auto-Layout and verify X progression!
        doc.set_auto_layout(AutoLayoutMode::Horizontal);
        let nav4 = doc.nodes.iter().find(|n| n.id == 10).unwrap();
        let hero4 = doc.nodes.iter().find(|n| n.id == 14).unwrap();
        assert!(hero4.x > nav4.x, "Horizontal Auto-Layout must advance child X coordinates");

        // Undo restores Vertical Auto-Layout cleanly
        assert!(doc.undo());
        assert_eq!(
            doc.nodes.iter().find(|n| n.id == 1).unwrap().auto_layout,
            AutoLayoutMode::Vertical
        );
    }

    #[test]
    fn interactive_prototype_hotspot_navigation_and_back_stack() {
        let mut doc = Document::new();
        assert_eq!(doc.mode, StudioMode::Design);
        assert_eq!(doc.top_frames().len(), 3);

        // Enter Prototype Preview Mode -> starts at Home Screen (id=1)
        doc.toggle_preview_mode();
        assert_eq!(doc.mode, StudioMode::Prototype);
        assert_eq!(doc.preview_frame_id, 1);
        assert!(doc.preview_history.is_empty());

        // Click the "Open Analytics Detail ->" CTA button (id=19) by canvas coordinates!
        let cta_wr = node_world_rect(&doc.nodes, 19).unwrap();
        doc.begin_canvas_press(cta_wr.cx() as f32, cta_wr.cy() as f32);
        assert_eq!(doc.preview_frame_id, 2, "must navigate to Detail Screen");
        assert_eq!(doc.preview_history, vec![1]);

        // From Detail Screen, click "Configure Settings ->" button (id=37) -> Settings Screen (id=3)
        let set_wr = node_world_rect(&doc.nodes, 37).unwrap();
        doc.begin_canvas_press(set_wr.cx() as f32, set_wr.cy() as f32);
        assert_eq!(doc.preview_frame_id, 3, "must navigate to Settings Screen");
        assert_eq!(doc.preview_history, vec![1, 2]);

        // Click "< Back" button on Settings Screen (id=41) -> pops back to Detail Screen (id=2)!
        let back_wr = node_world_rect(&doc.nodes, 41).unwrap();
        doc.begin_canvas_press(back_wr.cx() as f32, back_wr.cy() as f32);
        assert_eq!(doc.preview_frame_id, 2, "Back hotspot must return to Detail Screen");
        assert_eq!(doc.preview_history, vec![1]);

        // Back again via preview_go_back -> returns to Home Screen (id=1)
        assert!(doc.preview_go_back());
        assert_eq!(doc.preview_frame_id, 1);
        assert!(doc.preview_history.is_empty());
    }

    #[test]
    fn live_css_inspector_generates_flex_and_styled_element_rules() {
        let doc = Document::new();
        // Auto-Layout Frame CSS (Home Screen id=1)
        let home = doc.nodes.iter().find(|n| n.id == 1).unwrap();
        let home_css = generate_css_for_node(&doc.nodes, home);
        assert!(home_css.contains("display: flex;"));
        assert!(home_css.contains("flex-direction: column;"));
        assert!(home_css.contains("gap: 14px;"));
        assert!(home_css.contains("padding: 20px 18px;"));
        assert!(home_css.contains("border-radius: 24px;"));
        assert!(home_css.contains("background: #F8FAFC;"));

        // Linked CTA Button CSS (id=19)
        let cta = doc.nodes.iter().find(|n| n.id == 19).unwrap();
        let cta_css = generate_css_for_node(&doc.nodes, cta);
        assert!(cta_css.contains("background: #2563EB;"));
        assert!(cta_css.contains("border-radius: 12px;"));
        assert!(cta_css.contains("box-shadow:"));
        assert!(cta_css.contains("prototype-link: -> Detail Screen"));
    }

    #[test]
    fn standalone_html_css_export_contains_styled_screens_and_clickable_links() {
        let doc = Document::new();
        let html = export_html(&doc.title, &doc.nodes);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("--token-primary: #2563EB;"));
        assert!(html.contains("data-screen-id=\"1\""));
        assert!(html.contains("data-screen-id=\"2\""));
        assert!(html.contains("data-screen-id=\"3\""));
        assert!(html.contains("display:flex;flex-direction:column;gap:14px;"));
        assert!(html.contains("data-link-target=\"2\""));
        assert!(html.contains("data-link-target=\"3\""));
        assert!(html.contains("data-link-back=\"true\""));
        assert!(html.contains("function figShowScreen"));
        assert!(html.contains("function figGoBack"));
        assert!(html.contains("Open Analytics Detail -&gt;"));
    }

    #[test]
    fn svg_1_1_export_is_valid_xml_with_frames_and_flow_connectors() {
        let doc = Document::new();
        let svg = export_svg(&doc.title, &doc.nodes, true);
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("version=\"1.1\""));
        assert!(svg.contains("id=\"frame-1\""));
        assert!(svg.contains("id=\"frame-2\""));
        assert!(svg.contains("id=\"frame-3\""));
        assert!(svg.contains("id=\"prototype-flows\""));
        assert!(svg.contains("marker-end=\"url(#flow-arrow)\""));

        // Parse with studio_io::parse_xml to guarantee strict XML 1.0 well-formedness!
        let root = parse_xml(&svg).expect("exported SVG must be well-formed XML");
        assert_eq!(root.local(), "svg");
        assert_eq!(root.find_all("g").len(), 4); // 3 screens + 1 prototype-flows group
        assert!(root.find_all("rect").len() >= 15);
        assert!(root.find_all("path").len() >= 4);
    }

    #[test]
    fn png_export_renders_rich_multicolor_screens_and_decodes_cleanly() {
        let doc = Document::new();
        let png = doc.render_png().expect("render_png must succeed");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let img = decode_image(&png).expect("exported PNG must decode cleanly");
        assert!(img.width >= 600 && img.height >= 400);

        let mut colors = alloc::collections::BTreeSet::new();
        for &px in img.pixels.iter().step_by(11) {
            colors.insert(px);
        }
        assert!(
            colors.len() > 40,
            "PNG preview should contain rich UI palette & anti-aliased shadows, got {} colors",
            colors.len()
        );
    }

    #[test]
    fn fig_json_roundtrip_preserves_tokens_nodes_autolayout_links_and_korean() {
        let mut doc = Document::new();
        // Add a Korean label and custom component to test full UTF-8 + nested round-trip
        let txt_id = doc.add_element(NodeKind::Text);
        doc.select_node(Some(txt_id));
        doc.set_selected_text("한글 UI 디자인 프로토타입");
        doc.insert_component(ComponentKind::InputGroup);

        let json = export_project_json(&doc.title, doc.canvas_dark, doc.active_frame_id, &doc.nodes);
        assert!(json.contains("\"format\": \"figstudio-project\""));
        assert!(json.contains("\"tokens\": ["));
        assert!(json.contains("한글 UI 디자인 프로토타입"));

        let parsed = import_project_json(&json).expect("import_project_json must succeed");
        assert_eq!(parsed.title, doc.title);
        assert_eq!(parsed.canvas_dark, doc.canvas_dark);
        assert_eq!(parsed.nodes.len(), doc.nodes.len());

        // Verify Auto-Layout, links, and Korean text survived identically
        let home_out = parsed.nodes.iter().find(|n| n.id == 1).unwrap();
        assert_eq!(home_out.auto_layout, AutoLayoutMode::Vertical);
        assert_eq!(home_out.gap, 14);
        assert_eq!(home_out.pad_x, 18);

        let cta_out = parsed.nodes.iter().find(|n| n.id == 19).unwrap();
        assert_eq!(cta_out.link_target, Some(2));

        let ko_out = parsed.nodes.iter().find(|n| n.id == txt_id).unwrap();
        assert_eq!(ko_out.text, "한글 UI 디자인 프로토타입");
    }

    #[test]
    fn components_frame_presets_alignment_and_24_level_undo_redo() {
        let mut doc = Document::new();
        let base_count = doc.nodes.len();

        // Insert all 4 reusable components
        for comp in ComponentKind::ALL {
            doc.insert_component(comp);
        }
        assert!(doc.nodes.len() > base_count + 7);

        // Add Desktop 1440, Tablet 768, Card Component presets
        let d_id = doc.add_frame_preset(FramePreset::Desktop1440);
        let d_node = doc.nodes.iter().find(|n| n.id == d_id).unwrap();
        assert_eq!((d_node.w, d_node.h), (1440, 900));

        // Add a button inside Desktop frame and test alignment
        let b_id = doc.add_element(NodeKind::Button);
        doc.select_node(Some(b_id));
        assert!(doc.align_selected(AlignKind::Right));
        let b_right = doc.nodes.iter().find(|n| n.id == b_id).unwrap();
        assert_eq!(b_right.x, 1440 - 18 - b_right.w);

        // Verify 24-level Undo / Redo capacity
        for i in 0..26 {
            doc.select_node(Some(b_id));
            doc.nudge_selected(4, 0);
            let _ = i;
        }
        let mut undo_steps = 0;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, 24, "must retain 24-level undo history");
        assert!(doc.redo());
    }

    #[test]
    fn semantic_tree_40_plus_controls_and_full_agent_workflow() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();

        // Validate Design, Prototype, and Inspect tabs all pass strict v3 invariants
        for tab_nid in [NID_TAB_DESIGN, NID_TAB_PROTO, NID_TAB_INSPECT] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, tab_nid, SemanticAction::Select),
                SemanticOutcome::Ok
            );
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            let interactive_cnt = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                interactive_cnt >= 45,
                "expected 40+ interactive controls on tab {tab_nid}, got {interactive_cnt}"
            );
        }

        // Switch back to Design tab & drive full design -> prototype -> export workflow via semantic actions
        handle_semantic_act(&mut doc, &mut fs, NID_TAB_DESIGN, SemanticAction::Select);
        assert_eq!(doc.inspector_tab, InspectorTab::Design);

        // Add Frame preset, insert Button, insert NavBar component, apply token, toggle Auto-Layout
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COMPONENT_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOKEN_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUTO_HORIZ, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GAP_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAD_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUTO_VERT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NODE_TEXT, SemanticAction::SetValue("Agent CTA")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ALIGN_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Wire prototype link, enter Preview Mode, navigate back
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PROTO_CYCLE_LINK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREVIEW_TOGGLE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, StudioMode::Prototype);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PROTO_BACK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        // Exit preview back to Design
        handle_semantic_act(&mut doc, &mut fs, NID_PREVIEW_TOGGLE, SemanticAction::Invoke);
        assert_eq!(doc.mode, StudioMode::Design);

        // Save .fig.json + export .html, .svg, .png via MemoryFs
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_FILE_PATH,
                SemanticAction::SetValue("/home/agent_ui.fig.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_HTML, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        assert!(fs.read_file("/home/agent_ui.fig.json", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_ui.html", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_ui.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/agent_ui.png", 4 * 1024 * 1024).is_ok());

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();

        let t0 = build_semantic_tree(&doc);
        t0.assert_valid_v3(WIN_W, WIN_H);
        let ctl = t0.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        let canvas = t0.find(NID_CANVAS).expect("NID_CANVAS missing");
        assert_eq!(canvas.role, Role::Canvas);
        assert_ne!(canvas.states & (CAP_COMMAND | CAP_SCROLL), 0);
        let layers = t0.find(NID_LAYERS_LIST).expect("NID_LAYERS_LIST missing");
        assert_eq!(layers.role, Role::ScrollArea);
        assert_ne!(layers.states & CAP_SCROLL, 0);
        let zoom_slider = t0.find(NID_ZOOM_FIT).expect("NID_ZOOM_FIT missing");
        assert_eq!(zoom_slider.role, Role::Slider);
        assert_ne!(zoom_slider.states & CAP_ADJUST, 0);

        // Scroll layers list & canvas
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYERS_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.layer_scroll >= 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYERS_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.layer_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("dx=24 dy=-16")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.pan_x as i32, doc.pan_y as i32), (24, -16));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Adjust("=80")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.zoom * 100.0) as i32, 80);

        // Sliders: Zoom, Gap, Padding, Radius
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_FIT, SemanticAction::Adjust("+20")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.zoom * 100.0) as i32, 100);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GAP_SLIDER, SemanticAction::SetValue("=20")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAD_SLIDER, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RAD_SLIDER, SemanticAction::Adjust("=16")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_node().unwrap().radius, 16);

        // NID_APP_CTL Command + SetValue fallback across features
        for cmd in [
            "add.frame tablet",
            "add.node button text=\"Launch Now\" token=success",
            "add.component navbar",
            "text \"Updated CTA\"",
            "token accent",
            "resize w=240 h=52",
            "move dx=12 dy=8",
            "align center_h",
            "autolayout horizontal",
            "gap +4",
            "padding =16",
            "radius +4",
            "shadow toggle",
            "bold on",
            "duplicate",
            "undo",
            "redo",
            "theme light",
            "flows off",
            "zoom fit",
            "screen 0",
            "layer.scroll down",
            "layer.select 0",
            "tab prototype",
            "select 19",
            "link 2",
            "preview on",
            "preview trigger",
            "preview back",
            "preview off",
            "tab inspect",
            "path /home/cmd_test.fig.json",
            "save",
            "export html",
            "export svg",
            "export png",
            "load /home/cmd_test.fig.json",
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
                SemanticAction::SetValue("add.node badge text=LIVE")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_text(), "LIVE");

        // Command routed directly via NID_CANVAS
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Command("theme dark")),
            SemanticOutcome::Ok
        );
        assert!(doc.canvas_dark);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_verb", "tab bogus", "add.frame spaceship", "export bmp", "zoom bogus"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        assert!(fs.read_file("/home/cmd_test.fig.json", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/cmd_test.html", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/cmd_test.svg", 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/cmd_test.png", 4 * 1024 * 1024).is_ok());

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("figstudio");

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("add.node button text=LoggedBtn")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "FigStudio Control");
        assert_eq!(doc.selected_text(), "LoggedBtn");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let doc = Document::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "figstudio schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"figstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "figstudio schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in figstudio/semantic.schema.json must match schema_json(&Document::new())"
        );
    }

    #[test]
    fn write_sample_interop_artifacts_v05() {
        let doc = Document::new();
        let dir = std::path::Path::new("/tmp/fmos_interop_v05/figstudio");
        std::fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v05/figstudio");

        let html = doc.serialize_html();
        let svg = doc.serialize_svg();
        let png = doc.render_png().expect("render preview.png");
        let json = doc.serialize_json();

        std::fs::write(dir.join("prototype.html"), html.as_bytes()).expect("write prototype.html");
        std::fs::write(dir.join("design.svg"), svg.as_bytes()).expect("write design.svg");
        std::fs::write(dir.join("preview.png"), &png).expect("write preview.png");
        std::fs::write(dir.join("project.fig.json"), json.as_bytes()).expect("write project.fig.json");

        assert!(dir.join("prototype.html").metadata().unwrap().len() > 2000);
        assert!(dir.join("design.svg").metadata().unwrap().len() > 2000);
        assert!(dir.join("preview.png").metadata().unwrap().len() > 2000);
        assert!(dir.join("project.fig.json").metadata().unwrap().len() > 2000);
    }

    #[test]
    fn compact_bitmap_text_fits_all_starter_nodes_at_fit_zoom_without_overflow() {
        use crate::layout::viewport_xform;
        use crate::render::{
            draw_compact_text, fit_compact_ellipsis, isqrt_u64, measure_compact_text,
            stroke_segment, CompactFontSize,
        };
        use crate::model::ColorRgba;
        use studio_io::RgbaImage;

        // Pure-integer isqrt accuracy check
        assert_eq!(isqrt_u64(0), 0);
        assert_eq!(isqrt_u64(1), 1);
        assert_eq!(isqrt_u64(16), 4);
        assert_eq!(isqrt_u64(256), 16);
        assert_eq!(isqrt_u64(1_000_000), 1000);

        // Pure-integer stroke_segment renders visible pixels along diagonal
        let mut img = RgbaImage::new(64, 64, 0xFF00_0000).unwrap();
        stroke_segment(&mut img, 4.0, 4.0, 58.0, 58.0, 2.5, ColorRgba::from_hex(0x06B6D4));
        let lit = img.pixels.iter().filter(|&&px| px != 0xFF00_0000).count();
        assert!(lit > 80, "integer stroke_segment should rasterize anti-aliased pixels, got {lit}");

        // Every starter prototype node fits strictly inside its inner rect at Fit zoom (~0.37x)
        let doc = Document::new();
        let xf = viewport_xform(&doc);
        assert!(xf.scale < 0.72, "Fit zoom should use compact font scale, got {}", xf.scale);

        for n in &doc.nodes {
            if n.text.is_empty() || !n.visible {
                continue;
            }
            let wr = node_world_rect(&doc.nodes, n.id).unwrap();
            let sw = libm::roundf((wr.w as f32) * xf.scale).max(4.0) as i32;
            let sh = libm::roundf((wr.h as f32) * xf.scale).max(4.0) as i32;
            let pad_x = match n.kind {
                NodeKind::Avatar => 1,
                NodeKind::Badge => 2,
                NodeKind::Text => 1,
                NodeKind::Button => (4.0 * xf.scale).max(2.0) as i32,
                _ => (10.0 * xf.scale).max(4.0) as i32,
            };
            let avail_w = (sw - pad_x * 2).max(0);
            let scaled_fs = (n.font_size as f32) * xf.scale;
            let size = if scaled_fs < 7.5 {
                CompactFontSize::Compact4x6
            } else {
                CompactFontSize::Medium5x7
            };
            let full_w = measure_compact_text(size, &n.text);
            assert!(
                full_w <= avail_w,
                "Node #{} ('{}', text='{}') width {}px exceeds Fit zoom avail_w {}px (sw={})",
                n.id, n.name, n.text, full_w, avail_w, sw
            );
            assert!(
                sh >= size.height(),
                "Node #{} ('{}') height {}px < glyph height {}px",
                n.id, n.name, sh, size.height()
            );
        }

        // Ellipsis truncation never exceeds max_w and never draws outside bounds
        let truncated = fit_compact_ellipsis(
            CompactFontSize::Compact4x6,
            "Very Long Unconstrained Label That Must Ellipsize Cleanly",
            48,
        );
        assert!(truncated.ends_with("..."), "expected ellipsis, got '{truncated}'");
        assert!(measure_compact_text(CompactFontSize::Compact4x6, &truncated) <= 48);

        let mut txt_img = RgbaImage::new(80, 20, 0xFF00_0000).unwrap();
        draw_compact_text(
            &mut txt_img,
            CompactFontSize::Compact4x6,
            10,
            6,
            48,
            &truncated,
            ColorRgba::WHITE,
            100,
        );
        for y in 0..20usize {
            for x in 0..80usize {
                if txt_img.pixels[y * 80 + x] != 0xFF00_0000 {
                    assert!(
                        (10..58).contains(&x) && (6..12).contains(&y),
                        "pixel ({x},{y}) painted outside strict compact text bounds"
                    );
                }
            }
        }
    }

    #[test]
    fn design_css_mini_preview_has_three_line_breathing_room_and_no_overlap() {
        use crate::layout::{
            design_css_mini_rect, file_path_design_rect, gap_down_rect, node_text_input_rect,
            quick_save_json_rect, rad_down_rect, INSPECTOR_RECT,
        };

        let mr = design_css_mini_rect();
        assert!(mr.height() >= 54, "mini CSS preview needs >= 54px for 3 lines + descender padding");
        assert!(mr.bottom <= INSPECTOR_RECT.bottom - 4);
        assert!(gap_down_rect().bottom + 4 <= rad_down_rect().top);
        assert!(rad_down_rect().bottom + 18 <= node_text_input_rect().top);
        assert!(node_text_input_rect().bottom + 18 <= file_path_design_rect().top);
        assert!(file_path_design_rect().bottom + 6 <= quick_save_json_rect().top);
        assert!(quick_save_json_rect().bottom + 6 <= mr.top);
        // Line 3 drawn at mr.top + 3 + 2 * 15 with R12 descender extending +16px must stay well inside mr.bottom - 2
        let line3_descender_bottom = (mr.top + 3 + 2 * 15) + 16;
        assert!(line3_descender_bottom <= mr.bottom - 6);
    }
}
