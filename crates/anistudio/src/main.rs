//! AniStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 2D vector & frame-by-frame animation studio with Onion Skinning, Auto Tween,
//! Animated GIF89a, Animated SMIL SVG, PNG Spritesheet, and `.ani.json` support.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod raster;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::AniDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{AniDocument, Tool};
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        interpolate_shape, AnimShape, ColorRgba, Pt, ShapeKind, LAYER_BG, LAYER_CHAR, LAYER_FX,
    };
    use crate::raster::render_frame_rgba;
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_BLANK_FRAME,
        NID_APP_CTL, NID_AUTO_TWEEN, NID_DEL_FRAME, NID_DUP_FRAME, NID_EXPORT_GIF,
        NID_EXPORT_SHEET, NID_EXPORT_SVG, NID_FPS_24, NID_FPS_6, NID_FRAME_CELL_BASE,
        NID_LAYERS_LIST, NID_LAYER_SEL_BASE, NID_LOAD, NID_NEXT_FRAME, NID_ONION_SKIN,
        NID_PATH_INPUT, NID_PLAYHEAD_SLIDER, NID_PLAY_PAUSE, NID_PREV_FRAME, NID_SAVE, NID_STAGE,
        NID_STROKE_SLIDER, NID_SWATCH_BASE, NID_TIMELINE_SCROLL, NID_TOOL_BASE,
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };
    use studio_io::{decode_image, parse_xml, FsBackend, MemoryFs, RgbaImage};

    #[test]
    fn vector_frame_drawing_tools_and_24_level_undo_redo() {
        let mut doc = AniDocument::new();
        assert_eq!(doc.frames.len(), 12);
        assert!(doc.frames[0].layers[LAYER_BG].len() >= 6);
        assert!(doc.frames[0].layers[LAYER_CHAR].len() >= 8);
        assert!(doc.frames[0].layers[LAYER_FX].len() >= 5);

        // Start a clean blank frame to verify every drawing tool precisely
        doc.new_blank_project();
        assert_eq!(doc.frames.len(), 1);
        assert_eq!(doc.total_shapes_in_current_frame(), 0);

        // 1) Brush freehand smoothed polyline
        doc.tool = Tool::Brush;
        doc.set_swatch(0); // Coral
        doc.begin_stage_press(Pt::new(40.0, 50.0));
        doc.update_stage_drag(Pt::new(65.0, 42.0));
        doc.update_stage_drag(Pt::new(90.0, 62.0));
        doc.update_stage_drag(Pt::new(120.0, 48.0));
        assert!(doc.finish_stage_drag());
        assert_eq!(doc.frames[0].layers[LAYER_CHAR].len(), 1);
        match &doc.frames[0].layers[LAYER_CHAR][0].kind {
            ShapeKind::Brush { pts } => assert!(pts.len() >= 4, "brush stroke must be smoothed"),
            _ => panic!("expected Brush shape"),
        }

        // 2) Line, Rect, Ellipse, Star/Polygon
        doc.tool = Tool::Line;
        doc.begin_stage_press(Pt::new(30.0, 120.0));
        doc.update_stage_drag(Pt::new(140.0, 140.0));
        assert!(doc.finish_stage_drag());

        doc.tool = Tool::Rect;
        doc.set_swatch(3); // Cyan
        doc.begin_stage_press(Pt::new(160.0, 80.0));
        doc.update_stage_drag(Pt::new(240.0, 140.0));
        assert!(doc.finish_stage_drag());

        doc.tool = Tool::Ellipse;
        doc.set_swatch(1); // Amber
        doc.begin_stage_press(Pt::new(270.0, 90.0));
        doc.update_stage_drag(Pt::new(340.0, 150.0));
        assert!(doc.finish_stage_drag());

        doc.tool = Tool::StarPoly;
        doc.begin_stage_press(Pt::new(390.0, 120.0));
        doc.update_stage_drag(Pt::new(425.0, 120.0));
        assert!(doc.finish_stage_drag());
        assert_eq!(doc.frames[0].layers[LAYER_CHAR].len(), 5);

        // 3) Select & Move the Rect
        doc.tool = Tool::Select;
        doc.begin_stage_press(Pt::new(200.0, 110.0));
        assert!(doc.selected.is_some());
        assert!(doc.update_stage_drag(Pt::new(225.0, 130.0)));
        assert!(doc.finish_stage_drag());
        let moved_bb = doc.selected_shape().unwrap().bbox();
        assert!((moved_bb.min_x - 185.0).abs() < 1.0);
        assert!((moved_bb.min_y - 100.0).abs() < 1.0);

        // 4) Eraser removes the Star
        doc.tool = Tool::Eraser;
        doc.begin_stage_press(Pt::new(390.0, 120.0));
        assert!(doc.finish_stage_drag());
        assert_eq!(doc.frames[0].layers[LAYER_CHAR].len(), 4);

        // 5) Undo restores erased Star, Redo re-erases it
        assert!(doc.undo());
        assert_eq!(doc.frames[0].layers[LAYER_CHAR].len(), 5);
        assert!(doc.redo());
        assert_eq!(doc.frames[0].layers[LAYER_CHAR].len(), 4);

        // 6) Verify 24-level undo cap works cleanly
        for _ in 0..30 {
            doc.add_quick_shape();
        }
        let mut undo_count = 0usize;
        while doc.undo() {
            undo_count += 1;
        }
        assert_eq!(undo_count, 24, "must retain exactly 24 undo levels");
    }

    #[test]
    fn onion_skin_compositing_blends_prev_rose_and_next_cyan_ghosts() {
        let mut doc = AniDocument::new();
        doc.new_blank_project();
        doc.bg_color = ColorRgba::rgb(0, 0, 0);
        doc.fill_enabled = true;
        doc.tool = Tool::Rect;

        // Frame 0: white rect on left (x=40..100, y=100..160)
        doc.set_swatch(6);
        doc.begin_stage_press(Pt::new(40.0, 100.0));
        doc.update_stage_drag(Pt::new(100.0, 160.0));
        doc.finish_stage_drag();

        // Frame 1: white rect in center (x=200..260, y=100..160)
        doc.insert_blank_frame();
        doc.begin_stage_press(Pt::new(200.0, 100.0));
        doc.update_stage_drag(Pt::new(260.0, 160.0));
        doc.finish_stage_drag();

        // Frame 2: white rect on right (x=360..420, y=100..160)
        doc.insert_blank_frame();
        doc.begin_stage_press(Pt::new(360.0, 100.0));
        doc.update_stage_drag(Pt::new(420.0, 160.0));
        doc.finish_stage_drag();

        // Render Frame 1 WITHOUT onion skin
        let plain = render_frame_rgba(480, 300, doc.bg_color, &doc.frames, 1, &doc.layers, false, false)
            .expect("render plain");
        assert_eq!(RgbaImage::unpack(plain.get(70, 130)), (0, 0, 0, 255));
        assert_eq!(RgbaImage::unpack(plain.get(390, 130)), (0, 0, 0, 255));

        // Render Frame 1 WITH onion skin -> prev (70,130) must be rose/red, next (390,130) must be cyan/blue!
        let onion = render_frame_rgba(480, 300, doc.bg_color, &doc.frames, 1, &doc.layers, true, false)
            .expect("render onion");
        let (pr, pg, pb, _) = RgbaImage::unpack(onion.get(70, 130));
        assert!(pr > 60 && pr > pg * 2 && pr > pb, "prev ghost must be rose/red, got ({pr},{pg},{pb})");

        let (nr, ng, nb, _) = RgbaImage::unpack(onion.get(390, 130));
        assert!(nb > 60 && nb > nr * 2 && ng > nr, "next ghost must be cyan/blue, got ({nr},{ng},{nb})");

        // Current frame center pixel must remain bright white
        let (cr, cg, cb, _) = RgbaImage::unpack(onion.get(230, 130));
        assert!(cr > 230 && cg > 230 && cb > 230);
    }

    #[test]
    fn auto_tween_interpolates_position_size_and_color_smoothly() {
        // 1) Direct shape interpolation check
        let a = AnimShape {
            id: 1,
            track_id: 77,
            kind: ShapeKind::Ellipse { cx: 100.0, cy: 100.0, rx: 20.0, ry: 20.0 },
            fill: Some(ColorRgba::rgb(240, 40, 60)),
            stroke: Some(ColorRgba::rgb(255, 255, 255)),
            stroke_width: 2.0,
            opacity: 100,
        };
        let b = AnimShape {
            id: 2,
            track_id: 77,
            kind: ShapeKind::Ellipse { cx: 300.0, cy: 200.0, rx: 60.0, ry: 40.0 },
            fill: Some(ColorRgba::rgb(40, 180, 240)),
            stroke: Some(ColorRgba::rgb(255, 255, 255)),
            stroke_width: 6.0,
            opacity: 100,
        };
        let mid = interpolate_shape(&a, &b, 0.5, 3).expect("interpolate ellipse");
        match mid.kind {
            ShapeKind::Ellipse { cx, cy, rx, ry } => {
                assert!((cx - 200.0).abs() < 0.1);
                assert!((cy - 150.0).abs() < 0.1);
                assert!((rx - 40.0).abs() < 0.1);
                assert!((ry - 30.0).abs() < 0.1);
            }
            _ => panic!("expected Ellipse"),
        }
        let col = mid.fill.unwrap();
        assert_eq!((col.r, col.g, col.b), (140, 110, 150));
        assert!((mid.stroke_width - 4.0).abs() < 0.05);

        // 2) Document Auto Tween gap-fill workflow (Keyframe 0 -> 3 blanks -> Keyframe 4)
        let mut doc = AniDocument::new();
        doc.new_blank_project();
        doc.tool = Tool::Ellipse;
        doc.set_swatch(0); // Coral (#F43F5E)
        doc.begin_stage_press(Pt::new(60.0, 100.0));
        doc.update_stage_drag(Pt::new(100.0, 140.0));
        doc.finish_stage_drag();

        // Duplicate keyframe (preserves track_id!), move & recolor on KF2, then insert 3 blank frames between them
        doc.duplicate_frame();
        doc.tool = Tool::Select;
        doc.begin_stage_press(Pt::new(80.0, 120.0));
        doc.update_stage_drag(Pt::new(280.0, 180.0));
        doc.finish_stage_drag();
        doc.set_swatch(3); // Sky Cyan (#38BDF8)

        // Move back to frame 0 and insert 3 blank gap frames
        doc.select_frame(0);
        doc.insert_blank_frame();
        doc.insert_blank_frame();
        doc.insert_blank_frame();
        assert_eq!(doc.frames.len(), 5);
        assert!(doc.frames[2].is_empty());

        // Run Auto Tween -> fills frames 1, 2, 3!
        let filled = doc.auto_tween();
        assert_eq!(filled, 3);
        assert_eq!(doc.frames.len(), 5);
        let mid_sh = &doc.frames[2].layers[LAYER_CHAR][0];
        let mid_c = mid_sh.bbox().center();
        assert!((mid_c.x - 180.0).abs() < 2.0, "expected center x ~180, got {}", mid_c.x);
        assert!((mid_c.y - 150.0).abs() < 2.0, "expected center y ~150, got {}", mid_c.y);

        // 3) Adjacent keyframe Auto Tween expansion (inserts 3 smooth frames between F0 and F1)
        doc.select_frame(0);
        let inserted = doc.auto_tween();
        assert_eq!(inserted, 3);
        assert_eq!(doc.frames.len(), 8);
    }

    #[test]
    fn animated_gif89a_export_produces_valid_12_frame_loop() {
        let doc = AniDocument::new();
        let gif = doc.render_gif_bytes().expect("render animated GIF");
        assert!(gif.starts_with(b"GIF89a"), "must have GIF89a header");
        assert_eq!(*gif.last().unwrap(), 0x3B, "must end with GIF trailer 0x3B");
        assert!(
            gif.windows(11).any(|w| w == b"NETSCAPE2.0"),
            "looping GIF must contain NETSCAPE2.0 application extension"
        );
        // Count Graphic Control Extension blocks (0x21 0xF9 0x04) == 12 frames
        let gce_count = gif.windows(3).filter(|w| *w == [0x21, 0xF9, 0x04]).count();
        assert_eq!(gce_count, 12, "expected 12 animated GIF frames, got {gce_count}");
        assert!(gif.len() > 8000, "12-frame 480x300 GIF should have substantial image data");
    }

    #[test]
    fn animated_svg_export_is_valid_xml_with_smil_animate_and_layers() {
        let doc = AniDocument::new();
        let svg = doc.render_svg_string();
        assert!(svg.starts_with("<?xml version=\"1.0\""));
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("viewBox=\"0 0 480 300\""));
        assert!(svg.contains("<animate "));
        assert!(svg.contains("attributeName=\"display\""));
        assert!(svg.contains("calcMode=\"discrete\""));
        assert!(svg.contains("repeatCount=\"indefinite\""));

        // Parse strictly with studio_io XML DOM parser
        let root = parse_xml(&svg).expect("SVG must parse as valid XML");
        assert_eq!(root.local(), "svg");
        let anims = root.find_all("animate");
        assert_eq!(anims.len(), 12, "expected 12 SMIL <animate> elements");

        let groups = root.find_all("g");
        let frame_groups: Vec<_> = groups
            .iter()
            .filter(|g| g.attr("id").map(|id| id.starts_with("frame-")).unwrap_or(false))
            .collect();
        assert_eq!(frame_groups.len(), 12, "expected 12 <g id='frame-*'> groups");

        let layer_groups: Vec<_> = groups
            .iter()
            .filter(|g| g.attr("data-layer").is_some())
            .collect();
        assert_eq!(layer_groups.len(), 36, "expected 3 layers x 12 frames = 36 layer groups");

        // Verify vector primitives exist inside frames
        assert!(!root.find_all("ellipse").is_empty());
        assert!(!root.find_all("polygon").is_empty());
        assert!(!root.find_all("path").is_empty());
    }

    #[test]
    fn png_spritesheet_export_decodes_cleanly_as_4x3_grid() {
        let doc = AniDocument::new();
        let (w, h, cols, rows, png) = doc.render_spritesheet_png().expect("spritesheet PNG");
        assert_eq!((cols, rows), (4, 3));
        assert_eq!((w, h), (1920, 900));
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = decode_image(&png).expect("decode exported PNG spritesheet");
        assert_eq!(decoded.width, 1920);
        assert_eq!(decoded.height, 900);

        // Verify rich multi-color pixels across distinct cells
        let mut distinct = alloc::collections::BTreeSet::new();
        for &px in decoded.pixels.iter().step_by(37) {
            distinct.insert(px);
        }
        assert!(distinct.len() > 25, "spritesheet must contain rich artwork, got {} colors", distinct.len());
    }

    #[test]
    fn ani_json_project_roundtrip_preserves_frames_layers_shapes_and_settings() {
        let mut doc = AniDocument::new();
        doc.set_fps(24);
        doc.onion_skin = false;
        doc.loop_playback = true;
        doc.tool = Tool::Brush;
        doc.add_quick_shape();
        let orig_frames = doc.frames.len();
        let orig_shapes: usize = doc.frames.iter().map(|f| f.total_shapes()).sum();

        let json_str = doc.serialize_project_json();
        assert!(json_str.contains("\"format\": \"anistudio-v1\""));
        assert!(json_str.contains("\"fps\": 24"));

        let mut loaded = AniDocument::new();
        loaded.new_blank_project();
        loaded.load_project_json_str(&json_str).expect("parse .ani.json");

        assert_eq!(loaded.width, 480);
        assert_eq!(loaded.height, 300);
        assert_eq!(loaded.fps, 24);
        assert!(!loaded.onion_skin);
        assert!(loaded.loop_playback);
        assert_eq!(loaded.frames.len(), orig_frames);
        let loaded_shapes: usize = loaded.frames.iter().map(|f| f.total_shapes()).sum();
        assert_eq!(loaded_shapes, orig_shapes);
        assert_eq!(loaded.layers[0].name, "Background");
        assert_eq!(loaded.layers[1].name, "Character");
        assert_eq!(loaded.layers[2].name, "FX");
    }

    #[test]
    fn semantic_tree_invariants_and_full_agent_animation_workflow() {
        let mut doc = AniDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 35,
            "expected >= 35 labeled interactive controls, got {interactive_count}"
        );

        // Toggle Play/Pause, Onion Skin, FPS, Tool, Swatch
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.playing);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(!doc.playing);

        let prev_onion = doc.onion_skin;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ONION_SKIN, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_ne!(doc.onion_skin, prev_onion);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FPS_24, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.fps, 24);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FPS_6, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.fps, 6);

        // Select Star tool + Coral swatch + draw via stage Invoke
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 5, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tool, Tool::StarPoly);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SWATCH_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        let before_objs = doc.total_shapes_in_current_frame();
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.total_shapes_in_current_frame(), before_objs + 1);

        // Frame navigation, Insert Blank, Duplicate, Delete, Auto Tween
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEXT_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.current_frame, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PREV_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.current_frame, 0);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_BLANK_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.frames.len(), 13);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.frames.len(), 14);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.frames.len(), 13);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_AUTO_TWEEN, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Set path + Save + Load + Export GIF/SVG/Spritesheet via MemoryFs
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/demo_anim.ani.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SHEET, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert!(fs.read_file("/home/demo_anim.ani.json", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/demo_anim.gif", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/demo_anim.svg", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/demo_anim_sheet.png", 8 * 1024 * 1024).is_ok());

        // Final tree stays 100% valid
        build_semantic_tree(&doc).assert_valid(WIN_W, WIN_H);
    }

    #[test]
    fn write_interop_sample_artifacts_for_verification() {
        let doc = AniDocument::new();
        let dir = std::path::Path::new("/tmp/fmos_interop_v05/anistudio");
        std::fs::create_dir_all(dir).expect("create interop output directory");

        let gif = doc.render_gif_bytes().expect("render anim.gif");
        let svg = doc.render_svg_string();
        let (_, _, _, _, sheet) = doc.render_spritesheet_png().expect("render sheet.png");
        let proj = doc.serialize_project_json();

        std::fs::write(dir.join("anim.gif"), &gif).expect("write anim.gif");
        std::fs::write(dir.join("anim.svg"), svg.as_bytes()).expect("write anim.svg");
        std::fs::write(dir.join("sheet.png"), &sheet).expect("write sheet.png");
        std::fs::write(dir.join("anim.ani.json"), proj.as_bytes()).expect("write anim.ani.json");

        assert!(dir.join("anim.gif").exists());
        assert!(dir.join("anim.svg").exists());
        assert!(dir.join("sheet.png").exists());
        assert!(dir.join("anim.ani.json").exists());
    }

    #[test]
    fn semantic_v3_commands_canvas_sliders_scroll_and_set_value_fallback() {
        let mut doc = AniDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & CAP_COMMAND, 0);

        let stage = tree.find(NID_STAGE).expect("NID_STAGE");
        assert_eq!(stage.role, Role::Canvas);
        assert_ne!(stage.states & CAP_COMMAND, 0);
        assert_ne!(stage.states & CAP_SCROLL, 0);

        let stroke_s = tree.find(NID_STROKE_SLIDER).expect("NID_STROKE_SLIDER");
        assert_eq!(stroke_s.role, Role::Slider);
        assert_ne!(stroke_s.states & CAP_ADJUST, 0);

        let playhead_s = tree.find(NID_PLAYHEAD_SLIDER).expect("NID_PLAYHEAD_SLIDER");
        assert_eq!(playhead_s.role, Role::Slider);
        assert_ne!(playhead_s.states & CAP_ADJUST, 0);

        assert_eq!(
            tree.find(NID_LAYER_SEL_BASE).unwrap().parent_id,
            NID_LAYERS_LIST
        );
        assert_eq!(
            tree.find(NID_FRAME_CELL_BASE).unwrap().parent_id,
            NID_TIMELINE_SCROLL
        );

        // Slider Adjust & SetValue
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STROKE_SLIDER, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.stroke_width as i32, 7);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PLAYHEAD_SLIDER, SemanticAction::Adjust("=5")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 4);

        // ScrollArea Scroll/Adjust on Layers + Timeline + Stage
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LAYERS_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_layer, LAYER_FX);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Scroll("prev")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 3);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_STAGE,
                SemanticAction::Command("draw rect x=40 y=50 w=80 h=60")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.selected.is_some());

        // NID_APP_CTL Command + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("move dx=12 dy=-6")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("tool star")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::StarPoly);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("fps 24")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.fps, 24);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("onion off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.onion_skin);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("frame.add")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.frames.len(), 13);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tween")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("project.path /home/cmd_anim.ani.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export gif")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export svg")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export sheet")),
            SemanticOutcome::Ok
        );
        assert!(fs.read_file("/home/cmd_anim.ani.json", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/cmd_anim.gif", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/cmd_anim.svg", 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file("/home/cmd_anim_sheet.png", 8 * 1024 * 1024).is_ok());

        // help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("AniStudio Commands"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("AniStudio"));

        for bad in ["", "unknown_cmd", "tool laser", "fps 99", "export mp4", "layer.select 9"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut doc = AniDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty());
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("anistudio");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            21,
            Some(SemanticAction::SetValue("draw star x=100 y=80 w=50 h=50")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "AniStudio Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let doc = AniDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "anistudio schema_json exceeded 8 KiB: {}B",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"anistudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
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
            "checked-in anistudio/semantic.schema.json must match schema_json(&AniDocument::new())"
        );
    }
}
