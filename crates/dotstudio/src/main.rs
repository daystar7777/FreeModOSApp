//! DotStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! pixel art & frame-by-frame sprite animation studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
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
        let doc = engine::DotDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{decode_image, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{DotDocument, MAX_UNDO};
    use crate::layout::{screen_to_canvas, WIN_H, WIN_W};
    use crate::model::{
        composite_frame, composite_frame_with_onion, export_palette_gpl, export_palette_hex,
        export_palette_jasc_pal, parse_palette_auto, parse_palette_gpl, parse_palette_hex,
        parse_palette_jasc_pal, DitherPattern, ShadeMode, Tool, LAYER_CHAR, LAYER_SHADOW,
        LAYER_WEAPON, TRANSPARENT,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADD_BLANK_FRAME, NID_CANVAS, NID_DEL_FRAME,
        NID_DUP_FRAME, NID_EXPORT_ATLAS, NID_EXPORT_GIF, NID_EXPORT_GPL, NID_EXPORT_HEX,
        NID_EXPORT_PAL, NID_EXPORT_SHEET, NID_LOAD, NID_NEXT_FRAME, NID_ONION_SKIN, NID_PATH_INPUT,
        NID_PLAY_PAUSE, NID_PREV_FRAME, NID_REDO, NID_SAVE, NID_SIZE_BASE, NID_SYM_X, NID_SYM_Y,
        NID_TILE_PREVIEW, NID_TOOL_BASE, NID_UNDO,
    };

    #[test]
    fn showcase_initializes_8_frames_3_layers_paused_on_frame_2_with_onion_skin() {
        let doc = DotDocument::new();
        assert_eq!((doc.width, doc.height), (32, 32));
        assert_eq!(doc.frames.len(), 8);
        assert_eq!(doc.current_frame, 1, "must open on Frame 2 (index 1)");
        assert!(doc.onion_skin, "must open with Onion Skin ON");
        assert!(!doc.playing, "must open paused for <5ms startup/semantic response");
        assert_eq!(doc.layers[LAYER_SHADOW].name, "Shadow");
        assert_eq!(doc.layers[LAYER_CHAR].name, "Character");
        assert_eq!(doc.layers[LAYER_WEAPON].name, "Weapon/FX");

        // Every frame must have non-empty art across all 3 layers
        for (fi, fr) in doc.frames.iter().enumerate() {
            assert!(
                fr.layers[LAYER_SHADOW].non_empty_count() >= 10,
                "frame {fi} Shadow layer too sparse"
            );
            assert!(
                fr.layers[LAYER_CHAR].non_empty_count() >= 80,
                "frame {fi} Character layer too sparse"
            );
            assert!(
                fr.layers[LAYER_WEAPON].non_empty_count() >= 15,
                "frame {fi} Weapon/FX layer too sparse"
            );
        }

        // Frame 0 (Idle) and Frame 4 (Walk stride) must differ substantially
        let c0 = composite_frame(32, 32, &doc.frames[0], &doc.layers, TRANSPARENT);
        let c4 = composite_frame(32, 32, &doc.frames[4], &doc.layers, TRANSPARENT);
        assert_ne!(c0.pixels, c4.pixels, "Idle and Walk frames must be visually distinct");
    }

    #[test]
    fn pixel_perfect_pencil_dither_shading_and_4way_symmetry_drawing() {
        let mut doc = DotDocument::new();
        doc.new_blank_project();
        let red = doc.palette[7].to_argb();
        doc.set_fg_argb(red);

        // 1) Pixel-Perfect Pencil prunes redundant L-corner (5,5)->(6,5)->(6,6)
        doc.tool = Tool::Pencil;
        doc.pixel_perfect = true;
        doc.begin_canvas_press(5, 5, false);
        doc.update_canvas_drag(6, 5);
        doc.update_canvas_drag(6, 6);
        doc.finish_canvas_drag();
        let layer = &doc.frames[0].layers[doc.active_layer];
        assert_eq!(layer.get(32, 32, 5, 5), red);
        assert_eq!(layer.get(32, 32, 6, 6), red);
        assert_eq!(
            layer.get(32, 32, 6, 5),
            TRANSPARENT,
            "pixel-perfect pencil must prune orthogonal L-corner double"
        );

        // 2) Horizontal + Vertical 4-way Symmetry
        doc.clear_active_layer();
        doc.sym_x = true;
        doc.sym_y = true;
        doc.begin_canvas_press(2, 3, false);
        doc.finish_canvas_drag();
        let layer = &doc.frames[0].layers[doc.active_layer];
        assert_eq!(layer.get(32, 32, 2, 3), red);
        assert_eq!(layer.get(32, 32, 29, 3), red);
        assert_eq!(layer.get(32, 32, 2, 28), red);
        assert_eq!(layer.get(32, 32, 29, 28), red);

        // 3) Bayer 2×2 / Checker Dither Brush
        doc.sym_x = false;
        doc.sym_y = false;
        doc.clear_active_layer();
        doc.tool = Tool::Dither;
        doc.dither_pattern = DitherPattern::Checker50;
        let cyan = doc.palette[11].to_argb();
        doc.set_fg_argb(cyan);
        doc.exec_canvas_command("dither 0 0 3 3").expect("dither rect");
        let layer = &doc.frames[0].layers[doc.active_layer];
        let mut checker_hits = 0usize;
        for y in 0..4 {
            for x in 0..4 {
                let px = layer.get(32, 32, x, y);
                if ((x + y) & 1) == 0 {
                    assert_eq!(px, cyan);
                    checker_hits += 1;
                } else {
                    assert_eq!(px, TRANSPARENT);
                }
            }
        }
        assert_eq!(checker_hits, 8, "Checker50 must paint exactly 50% of 4x4 block");

        // Verify Bayer 25% vs Bayer 75% density
        doc.clear_active_layer();
        doc.dither_pattern = DitherPattern::Bayer25;
        doc.exec_canvas_command("dither 0 0 3 3").expect("bayer25");
        assert_eq!(doc.frames[0].layers[doc.active_layer].non_empty_count(), 4);

        doc.clear_active_layer();
        doc.dither_pattern = DitherPattern::Bayer75;
        doc.exec_canvas_command("dither 0 0 3 3").expect("bayer75");
        assert_eq!(doc.frames[0].layers[doc.active_layer].non_empty_count(), 12);

        // 4) Shading Lighten & Darken
        doc.clear_active_layer();
        let mid = RgbaImage::pack(120, 120, 120, 255);
        doc.plot_pixel(10, 10, mid);
        doc.tool = Tool::Shading;
        doc.shade_mode = ShadeMode::Lighten;
        doc.begin_canvas_press(10, 10, false);
        doc.finish_canvas_drag();
        let lit = doc.frames[0].layers[doc.active_layer].get(32, 32, 10, 10);
        let (lr, lg, lb, la) = RgbaImage::unpack(lit);
        assert!(lr > 120 && lg > 120 && lb > 120 && la == 255);

        doc.shade_mode = ShadeMode::Darken;
        doc.begin_canvas_press(10, 10, false);
        doc.finish_canvas_drag();
        let dark = doc.frames[0].layers[doc.active_layer].get(32, 32, 10, 10);
        let (dr, dg, db, _) = RgbaImage::unpack(dark);
        assert!(dr < lr && dg < lg && db < lb);
    }

    #[test]
    fn shape_tools_flood_fill_eyedropper_tile_wrap_resize_and_24_undo() {
        let mut doc = DotDocument::new();
        doc.new_blank_project();
        let gold = doc.palette[8].to_argb();
        let azure = doc.palette[12].to_argb();
        doc.set_fg_argb(gold);

        // Rect outline + Flood Fill interior
        doc.tool = Tool::Rect;
        doc.fill_shapes = false;
        doc.begin_canvas_press(4, 4, false);
        doc.update_canvas_drag(11, 11);
        doc.finish_canvas_drag();
        assert_eq!(doc.frames[0].layers[doc.active_layer].get(32, 32, 4, 4), gold);
        assert_eq!(doc.frames[0].layers[doc.active_layer].get(32, 32, 7, 7), TRANSPARENT);

        doc.set_fg_argb(azure);
        let filled = doc.flood_fill(7, 7, azure);
        assert_eq!(filled, 36, "6x6 interior must flood-fill 36 pixels");
        assert_eq!(doc.frames[0].layers[doc.active_layer].get(32, 32, 7, 7), azure);

        // Eyedropper picks gold from border
        doc.tool = Tool::Eyedropper;
        assert!(doc.begin_canvas_press(4, 4, false));
        assert_eq!(doc.fg_color, gold);

        // Ellipse & Line & Eraser
        doc.tool = Tool::Ellipse;
        doc.fill_shapes = true;
        doc.begin_canvas_press(16, 16, false);
        doc.update_canvas_drag(24, 24);
        doc.finish_canvas_drag();
        assert_eq!(doc.frames[0].layers[doc.active_layer].get(32, 32, 20, 20), gold);

        doc.tool = Tool::Eraser;
        doc.begin_canvas_press(20, 20, false);
        doc.finish_canvas_drag();
        assert_eq!(doc.frames[0].layers[doc.active_layer].get(32, 32, 20, 20), TRANSPARENT);

        // 3×3 Tilemap modulo wrap coordinate mapping
        doc.tile_preview = true;
        doc.plot_pixel(-1, 32, azure);
        assert_eq!(doc.frames[0].layers[doc.active_layer].get(32, 32, 31, 0), azure);
        let g = crate::layout::canvas_geometry(32, 32, 10, true);
        assert!(g.tile_mode);
        let mapped = screen_to_canvas(
            g.draw_rect.left + g.tile_w_px + 2 * g.cell_px,
            g.draw_rect.top + g.tile_h_px + 3 * g.cell_px,
            32,
            32,
            10,
            true,
        );
        assert_eq!(mapped, Some((2, 3)));

        // Canvas size presets 16 -> 48 -> 64 -> 32
        doc.resize_canvas(48, 48);
        assert_eq!((doc.width, doc.height), (48, 48));
        doc.resize_canvas(64, 64);
        assert_eq!((doc.width, doc.height), (64, 64));
        doc.resize_canvas(16, 16);
        assert_eq!((doc.width, doc.height), (16, 16));

        // 24-level Undo/Redo cap
        for i in 0..30 {
            doc.push_undo();
            doc.plot_pixel(i % 16, 0, gold);
        }
        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO, "must retain exactly 24 undo levels");
        assert!(doc.redo());
    }

    #[test]
    fn onion_skin_and_3_layer_compositing_blend_rose_prev_and_cyan_next() {
        let mut doc = DotDocument::new();
        doc.new_blank_project();
        let white = RgbaImage::pack(255, 255, 255, 255);
        let red_semi = RgbaImage::pack(240, 40, 40, 128);

        // Frame 0: pixel at (4, 10) on Shadow layer
        doc.select_layer(LAYER_SHADOW);
        doc.plot_pixel(4, 10, white);

        // Frame 1: pixel at (16, 10) on Character + translucent red on Weapon/FX at (16, 10)
        doc.insert_blank_frame();
        doc.select_layer(LAYER_CHAR);
        doc.plot_pixel(16, 10, white);
        doc.select_layer(LAYER_WEAPON);
        doc.plot_pixel(16, 10, red_semi);

        // Frame 2: pixel at (26, 10) on Character
        doc.insert_blank_frame();
        doc.select_layer(LAYER_CHAR);
        doc.plot_pixel(26, 10, white);

        // Composite Frame 1 with Onion Skin ON
        let comp = composite_frame_with_onion(
            32,
            32,
            &doc.frames,
            1,
            &doc.layers,
            true,
            false,
        );
        // Prev ghost at (4, 10) must be rose/red
        let (pr, pg, pb, pa) = RgbaImage::unpack(comp.get(4, 10));
        assert!(pa > 30 && pr > pg * 2 && pr > pb, "expected rose prev ghost, got ({pr},{pg},{pb},{pa})");

        // Next ghost at (26, 10) must be cyan/blue
        let (nr, ng, nb, na) = RgbaImage::unpack(comp.get(26, 10));
        assert!(na > 30 && nb > nr * 2 && ng > nr * 2, "expected cyan next ghost, got ({nr},{ng},{nb},{na})");

        // Active frame 3-layer alpha blend at (16, 10): semi-red over white -> pinkish bright
        let (cr, cg, cb, ca) = RgbaImage::unpack(comp.get(16, 10));
        assert!(ca == 255 && cr > 230 && cg < 180 && cg > 110 && cb < 180);

        // Hiding Weapon/FX layer restores pure white at (16, 10)
        doc.toggle_layer_visible(LAYER_WEAPON);
        let hidden = composite_frame(32, 32, &doc.frames[1], &doc.layers, TRANSPARENT);
        assert_eq!(hidden.get(16, 10), white);
    }

    #[test]
    fn palette_gpl_jasc_pal_and_lospec_hex_roundtrip() {
        let doc = DotDocument::new();
        assert_eq!(doc.palette.len(), 16);

        // 1) GIMP .gpl round-trip
        let gpl = export_palette_gpl("Knight 16", &doc.palette);
        assert!(gpl.starts_with("GIMP Palette\n"));
        assert!(gpl.contains("Deep Ink"));
        let from_gpl = parse_palette_gpl(&gpl).expect("parse .gpl");
        assert_eq!(from_gpl.len(), 16);
        for (a, b) in doc.palette.iter().zip(from_gpl.iter()) {
            assert_eq!((a.r, a.g, a.b), (b.r, b.g, b.b));
            assert_eq!(a.name, b.name);
        }

        // 2) JASC .pal round-trip
        let pal = export_palette_jasc_pal(&doc.palette);
        assert!(pal.starts_with("JASC-PAL\n0100\n16\n"));
        let from_pal = parse_palette_jasc_pal(&pal).expect("parse .pal");
        assert_eq!(from_pal.len(), 16);
        for (a, b) in doc.palette.iter().zip(from_pal.iter()) {
            assert_eq!((a.r, a.g, a.b), (b.r, b.g, b.b));
        }

        // 3) Lospec .hex round-trip + auto-detection
        let hex = export_palette_hex(&doc.palette);
        assert_eq!(hex.lines().count(), 16);
        let from_hex = parse_palette_hex(&hex).expect("parse .hex");
        assert_eq!(from_hex.len(), 16);
        for (a, b) in doc.palette.iter().zip(from_hex.iter()) {
            assert_eq!((a.r, a.g, a.b), (b.r, b.g, b.b));
        }

        assert_eq!(parse_palette_auto(&gpl).unwrap().len(), 16);
        assert_eq!(parse_palette_auto(&pal).unwrap().len(), 16);
        assert_eq!(parse_palette_auto(&hex).unwrap().len(), 16);
    }

    #[test]
    fn animated_gif89a_export_produces_valid_8_frame_netscape_loop() {
        let doc = DotDocument::new();
        let gif = doc.render_gif_bytes();
        assert!(gif.starts_with(b"GIF89a"));
        assert_eq!(*gif.last().unwrap(), 0x3B);
        assert!(
            gif.windows(11).any(|w| w == b"NETSCAPE2.0"),
            "missing NETSCAPE2.0 looping extension"
        );
        let gce_count = gif.windows(3).filter(|w| *w == [0x21, 0xF9, 0x04]).count();
        assert_eq!(gce_count, 8, "expected 8 GIF frames, got {gce_count}");
    }

    #[test]
    fn png_spritesheet_and_json_atlas_match_horizontal_strip_geometry() {
        let doc = DotDocument::new();
        let (w, h, png) = doc.render_spritesheet_bytes().expect("render spritesheet");
        assert_eq!((w, h), (256, 32));
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = decode_image(&png).expect("decode PNG spritesheet");
        assert_eq!((decoded.width, decoded.height), (256, 32));
        let mut unique = BTreeSet::new();
        for &px in &decoded.pixels {
            unique.insert(px);
        }
        assert!(unique.len() >= 10, "spritesheet must contain rich palette colors");

        let atlas = doc.render_atlas_string();
        assert!(atlas.contains("\"sprite_0.png\""));
        assert!(atlas.contains("\"sprite_7.png\""));
        assert!(atlas.contains("\"x\": 224, \"y\": 0, \"w\": 32, \"h\": 32"));
        assert!(atlas.contains("\"size\": { \"w\": 256, \"h\": 32 }"));
        assert!(atlas.contains("\"name\": \"idle\""));
        assert!(atlas.contains("\"name\": \"walk\""));
        assert!(atlas.contains("\"name\": \"Weapon/FX\""));
    }

    #[test]
    fn lossless_dot_json_project_roundtrip_preserves_every_pixel_and_setting() {
        let mut doc = DotDocument::new();
        doc.set_fps(12);
        doc.sym_x = true;
        doc.tile_preview = true;
        doc.layers[LAYER_SHADOW].opacity = 200;
        doc.exec_canvas_command("px 1 1 #FF00FF").expect("draw marker pixel");

        let json = doc.serialize_project();
        assert!(json.contains("\"format\": \"dotstudio-v1\""));
        assert!(json.contains("\"fps\": 12"));

        let mut loaded = DotDocument::new();
        loaded.new_blank_project();
        loaded.load_project_str(&json).expect("load .dot.json");

        assert_eq!((loaded.width, loaded.height), (doc.width, doc.height));
        assert_eq!(loaded.fps, 12);
        assert!(loaded.sym_x);
        assert!(loaded.tile_preview);
        assert_eq!(loaded.layers, doc.layers);
        assert_eq!(loaded.palette, doc.palette);
        assert_eq!(loaded.frames, doc.frames, "every pixel of every layer/frame must round-trip losslessly");
    }

    #[test]
    fn semantic_ui_invariants_50plus_controls_and_direct_canvas_commands() {
        let mut doc = DotDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 50,
            "expected >= 50 labeled interactive controls, got {interactive_count}"
        );
        assert!(tree.len() <= app_semantic::MAX_NODES);

        // Toggle Symmetry, Tile Preview, Onion Skin, Play/Pause, Tool
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_X, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.sym_x);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SYM_Y, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.sym_y);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TILE_PREVIEW, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.tile_preview);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ONION_SKIN, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.onion_skin);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.playing);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(!doc.playing);

        // Direct pixel drawing commands on NID_CANVAS
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CANVAS,
                SemanticAction::SetValue("px 2 2 #00FF88; line 0 0 5 0")
            ),
            SemanticOutcome::Ok
        );
        let expected_green = RgbaImage::pack(0, 255, 136, 255);
        assert_eq!(
            doc.frames[doc.current_frame].layers[doc.active_layer].get(32, 32, 2, 2),
            expected_green
        );
        assert_eq!(
            doc.frames[doc.current_frame].layers[doc.active_layer].get(32, 32, 29, 29),
            expected_green,
            "direct canvas command must respect active 4-way symmetry"
        );

        // Undo / Redo, Frame ops, Tool switch, Size preset
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 7, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tool, Tool::Dither);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEXT_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PREV_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_BLANK_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.frames.len(), 9);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.frames.len(), 10);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_FRAME, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.frames.len(), 9);

        // Save, Export GIF/Sheet/Atlas/GPL/HEX/PAL, Load via MemoryFs
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/out/project.dot.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SHEET, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_ATLAS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GPL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_HEX, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PAL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);

        for fname in [
            "/home/out/project.dot.json",
            "/home/out/sprite.gif",
            "/home/out/spritesheet.png",
            "/home/out/atlas.json",
            "/home/out/palette.gpl",
            "/home/out/palette.hex",
            "/home/out/palette.pal",
        ] {
            assert!(fs.read_file(fname, 4 * 1024 * 1024).is_ok(), "missing {fname}");
        }

        // Canvas resize via semantic size preset
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SIZE_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!((doc.width, doc.height), (48, 48));

        // Even with many frames, semantic tree remains <= MAX_NODES and 100% valid
        for _ in 0..8 {
            doc.insert_blank_frame();
        }
        let final_tree = build_semantic_tree(&doc);
        final_tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(final_tree.len() <= app_semantic::MAX_NODES);
    }

    #[test]
    fn semantic_v3_tree_capabilities_parents_and_all_8_actions() {
        use crate::semantic::{
            NID_APP_CTL, NID_FPS_SLIDER, NID_FRAME_CELL_BASE, NID_LAYERS_LIST, NID_LAYER_LOCK_BASE,
            NID_LAYER_SEL_BASE, NID_LAYER_VIS_BASE, NID_TIMELINE_AREA, NID_ZOOM_SLIDER,
        };
        use app_semantic::{Role, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE};

        let mut doc = DotDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DotStudio Control");
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);

        let canvas = tree.find(NID_CANVAS).expect("NID_CANVAS");
        assert_eq!(canvas.role, Role::Canvas);
        assert_ne!(canvas.states & CAP_COMMAND, 0);
        assert_ne!(canvas.states & CAP_SCROLL, 0);

        let z_slider = tree.find(NID_ZOOM_SLIDER).expect("NID_ZOOM_SLIDER");
        assert_eq!(z_slider.role, Role::Slider);
        assert_ne!(z_slider.states & CAP_ADJUST, 0);

        let f_slider = tree.find(NID_FPS_SLIDER).expect("NID_FPS_SLIDER");
        assert_eq!(f_slider.role, Role::Slider);
        assert_ne!(f_slider.states & CAP_ADJUST, 0);

        let tl = tree.find(NID_TIMELINE_AREA).expect("NID_TIMELINE_AREA");
        assert_eq!(tl.role, Role::ScrollArea);
        assert_ne!(tl.states & CAP_SCROLL, 0);

        assert_eq!(tree.find(NID_LAYER_VIS_BASE).unwrap().parent_id, NID_LAYERS_LIST);
        assert_eq!(tree.find(NID_LAYER_LOCK_BASE).unwrap().parent_id, NID_LAYERS_LIST);
        assert_eq!(tree.find(NID_LAYER_SEL_BASE).unwrap().parent_id, NID_LAYERS_LIST);
        assert_eq!(tree.find(NID_FRAME_CELL_BASE).unwrap().parent_id, NID_TIMELINE_AREA);

        // Adjust on Zoom & FPS sliders
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_SLIDER, SemanticAction::Adjust("+3")), SemanticOutcome::Ok);
        assert_eq!(doc.zoom, 13);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_SLIDER, SemanticAction::SetValue("=8")), SemanticOutcome::Ok);
        assert_eq!(doc.zoom, 8);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FPS_SLIDER, SemanticAction::Adjust("+4")), SemanticOutcome::Ok);
        assert_eq!(doc.fps, 12);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FPS_SLIDER, SemanticAction::Adjust("min")), SemanticOutcome::Ok);
        assert_eq!(doc.fps, 1);

        // Scroll on Canvas and Timeline
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("in")), SemanticOutcome::Ok);
        assert_eq!(doc.zoom, 9);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")), SemanticOutcome::Ok);
        assert_eq!(doc.current_frame, 2);

        for _ in 0..8 {
            doc.insert_blank_frame();
        }
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_AREA, SemanticAction::Scroll("start")), SemanticOutcome::Ok);
        assert_eq!(doc.timeline_scroll, 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_AREA, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert_eq!(doc.timeline_scroll, 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_AREA, SemanticAction::Scroll("end")), SemanticOutcome::Ok);
        assert!(doc.timeline_scroll > 0);

        // Toggle layer lock, Select layer, Focus, SetValue fallback on NID_APP_CTL
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_LOCK_BASE + 1, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(doc.layers[1].locked);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_LOCK_BASE + 1, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.layers[1].locked);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LAYER_SEL_BASE, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.active_layer, 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Focus), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("tool ellipse")), SemanticOutcome::Ok);
        assert_eq!(doc.tool, Tool::Ellipse);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Command("px 3 3 #FFAA00")), SemanticOutcome::Ok);

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_v3_commands_cover_all_dotstudio_features() {
        use crate::semantic::NID_APP_CTL;

        let mut doc = DotDocument::new();
        let mut fs = MemoryFs::new();

        for cmd in [
            "tool dither",
            "tool_mode bay75",
            "color #12AB34",
            "swatch 7",
            "swatch 2 bg",
            "swap_colors",
            "palette.cycle",
            "palette.import 112233\\n445566\\n778899",
            "canvas.new",
            "draw px 4 4 #FF0055; line 0 0 6 0",
            "rect 2 2 8 8 #00CCFF",
            "zoom +2",
            "sym xy on",
            "tile on",
            "onion off",
            "grid off",
            "pixel_perfect off",
            "fill_shapes on",
            "layer.select weapon",
            "layer.visible 0 off",
            "layer.lock 0 on",
            "layer.lock 0 off",
            "layer.flip h",
            "layer.flip v",
            "layer.clear",
            "frame.add blank",
            "frame.add dup",
            "frame.select first",
            "frame.select next",
            "frame.select last",
            "frame.delete",
            "timeline.scroll start",
            "play on",
            "play off",
            "fps 16",
            "loop off",
            "undo",
            "redo",
            "path /home/cmd_out/test.dot.json",
            "save",
            "export gif",
            "export sheet",
            "export atlas",
            "export gpl",
            "export hex",
            "export pal",
            "load",
            "canvas.size 48",
            "canvas.demo",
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

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus_cmd", "tool laser", "canvas.size 999", "export bmp", "fps bogus", "layer.select 9"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_lifecycle() {
        use crate::semantic::NID_APP_CTL;
        use app_semantic::{assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind};

        let mut doc = DotDocument::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.sem_log.entries().first().map(|e| e.verb.as_str()), Some("app.start"));

        let tree = build_semantic_tree(&doc);
        let mut logger = core::mem::replace(&mut doc.sem_log, app_semantic::SemanticLogger::new("dotstudio"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("export gif")),
            &mut logger,
            500,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "DotStudio Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        use crate::semantic::{schema_json, COMMANDS};

        let doc = DotDocument::new();
        let json = schema_json(&doc);
        assert!(json.len() <= app_semantic::SCHEMA_JSON_MAX);
        assert!(json.contains("\"app_id\":\"dotstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= app_semantic::SCHEMA_JSON_MAX);
        assert_eq!(disk, json, "checked-in dotstudio/semantic.schema.json must match schema_json()");
    }

    #[test]
    fn write_v06_interop_artifacts_for_external_python_verification() {
        let doc = DotDocument::new();
        let dir = std::path::Path::new("/tmp/fmos_interop_v06/dotstudio");
        std::fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v06/dotstudio");

        let gif = doc.render_gif_bytes();
        let (_, _, sheet) = doc.render_spritesheet_bytes().expect("render spritesheet.png");
        let atlas = doc.render_atlas_string();
        let gpl = doc.render_gpl_string();
        let proj = doc.serialize_project();

        std::fs::write(dir.join("sprite.gif"), &gif).expect("write sprite.gif");
        std::fs::write(dir.join("spritesheet.png"), &sheet).expect("write spritesheet.png");
        std::fs::write(dir.join("atlas.json"), atlas.as_bytes()).expect("write atlas.json");
        std::fs::write(dir.join("palette.gpl"), gpl.as_bytes()).expect("write palette.gpl");
        std::fs::write(dir.join("project.dot.json"), proj.as_bytes()).expect("write project.dot.json");

        assert!(dir.join("sprite.gif").is_file());
        assert!(dir.join("spritesheet.png").is_file());
        assert!(dir.join("atlas.json").is_file());
        assert!(dir.join("palette.gpl").is_file());
        assert!(dir.join("project.dot.json").is_file());
    }
}
