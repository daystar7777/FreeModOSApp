//! ScreenCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! screen-demo clip & cursor-zoom animator studio (Screen Studio / ScreenToGif style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod compositor;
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
        let doc = engine::ScreenCraftDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, encode_png, FsBackend, MemoryFs, RgbaImage};

    use crate::compositor::{composite_frame, compute_zoom_crop};
    use crate::engine::ScreenCraftDoc;
    use crate::export::{
        DEFAULT_FRAME_PNG_PATH, DEFAULT_GIF_PATH, DEFAULT_MP4_SCRIPT_PATH, DEFAULT_PROJECT_PATH,
        DEFAULT_STRIP_PNG_PATH,
    };
    use crate::layout::{screen_to_canvas_point, STAGE_IMG_RECT, WIN_H, WIN_W};
    use crate::model::{
        effective_zoom_pct, format_zoom_x, smoothstep_1000, PresentationStyle, SpeedMode,
        Wallpaper, CAPTURE_H, CAPTURE_W, MAX_UNDO, OUT_H, OUT_W,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL,
        NID_CAPTURE_FRAME, NID_CLICK_RIPPLE, NID_DEL_FRAME, NID_DROP_SHADOW, NID_DUP_FRAME,
        NID_EXPORT_GIF, NID_EXPORT_MP4, NID_EXPORT_PNG, NID_EXPORT_STRIP, NID_FPS_BASE,
        NID_FRAME_CARD_BASE, NID_HUD_INPUT, NID_HUD_PRESET_BASE, NID_IMPORT_PATH, NID_IMPORT_PNG,
        NID_LOAD_PROJECT, NID_PADDING_BASE, NID_PLAY_PAUSE, NID_PROJECT_PATH, NID_RADIUS_BASE,
        NID_REDO, NID_SAVE_PROJECT, NID_SPEED_BASE, NID_STAGE, NID_TIMELINE_STRIP,
        NID_TITLE_CHROME, NID_TRIM_FULL, NID_TRIM_IN, NID_TRIM_OUT, NID_UNDO, NID_WALLPAPER_BASE,
        NID_ZOOM_AUTO, NID_ZOOM_BASE,
    };

    #[test]
    fn showcase_opens_paused_on_frame_4_with_10_frames_1_6x_zoom_ripple_and_ctrl_s_hud() {
        let doc = ScreenCraftDoc::new();
        assert_eq!(doc.title, "FreeModOS Demo Capture");
        assert_eq!(doc.frames.len(), 10, "showcase must have 10 frames");
        assert_eq!(doc.current_frame, 3, "must open on Frame 4 (index 3)");
        assert!(!doc.playing, "must open PAUSED");
        assert_eq!(doc.trim_in, 0);
        assert_eq!(doc.trim_out, 9);
        assert_eq!(doc.style.wallpaper, Wallpaper::MidnightMesh);
        assert_eq!(doc.style.padding, 32);
        assert_eq!(doc.style.corner_radius, 18);
        assert!(doc.style.drop_shadow);
        assert!(doc.style.title_chrome);

        let f4 = doc.active_frame();
        assert!(f4.click_ripple, "Frame 4 must show active click-ripple halo");
        assert_eq!(f4.key_hud, "Ctrl+S", "Frame 4 must show Ctrl+S Keystroke HUD");
        assert_eq!(f4.zoom_kf, None, "Frame 4 uses smooth interpolated zoom between F3 and F5");
        assert_eq!(doc.current_effective_zoom(), 160, "Frame 4 effective zoom must be 160% (1.6x)");
        assert_eq!(format_zoom_x(160), "1.6x");

        // All 10 frames must have full 320x192 non-uniform capture imagery
        for (i, fr) in doc.frames.iter().enumerate() {
            assert_eq!((fr.capture.width, fr.capture.height), (CAPTURE_W, CAPTURE_H));
            let unique_sample: BTreeSet<u32> = fr.capture.pixels.iter().step_by(37).copied().collect();
            assert!(unique_sample.len() >= 8, "frame {i} capture appears visually empty");
        }
    }

    #[test]
    fn smooth_integer_ease_interpolation_and_zoom_crop_clamping() {
        assert_eq!(smoothstep_1000(0), 0);
        assert_eq!(smoothstep_1000(500), 500);
        assert_eq!(smoothstep_1000(1000), 1000);
        assert!(smoothstep_1000(250) < 250, "smoothstep must ease in slowly below midpoint");
        assert!(smoothstep_1000(750) > 750, "smoothstep must ease out slowly above midpoint");

        let doc = ScreenCraftDoc::new();
        // Frame 0 = 100% key, Frame 2 = 140% key -> Frame 1 midpoint = 120%
        assert_eq!(effective_zoom_pct(&doc.frames, 0), 100);
        assert_eq!(effective_zoom_pct(&doc.frames, 1), 120);
        assert_eq!(effective_zoom_pct(&doc.frames, 2), 140);
        assert_eq!(effective_zoom_pct(&doc.frames, 3), 160);
        assert_eq!(effective_zoom_pct(&doc.frames, 4), 180);
        assert_eq!(effective_zoom_pct(&doc.frames, 5), 200);
        assert_eq!(effective_zoom_pct(&doc.frames, 6), 220);

        // Zoom crop stays strictly inside OUT_W x OUT_H even at extreme corner cursor coordinates
        for &(fx, fy, z) in &[
            (0, 0, 160u16),
            (OUT_W as i32 - 1, OUT_H as i32 - 1, 220u16),
            (192, 120, 140u16),
            (100, 50, 100u16),
        ] {
            let crop = compute_zoom_crop(fx, fy, z);
            assert!(crop.x >= 0 && crop.y >= 0);
            assert!(crop.x + crop.w <= OUT_W as i32);
            assert!(crop.y + crop.h <= OUT_H as i32);
            assert!(crop.w > 0 && crop.h > 0);
        }
    }

    #[test]
    fn compositor_renders_wallpapers_shadow_chrome_cursor_ripple_zoom_and_hud() {
        let mut doc = ScreenCraftDoc::new();
        let (img_default, crop_f4) = doc.render_current_frame();
        assert_eq!((img_default.width, img_default.height), (OUT_W, OUT_H));
        assert_eq!(crop_f4.zoom_pct, 160);

        // Toggle click ripple OFF -> rendered frame must visibly change
        doc.toggle_click_ripple();
        let (img_no_ripple, _) = doc.render_current_frame();
        assert_ne!(img_default.pixels, img_no_ripple.pixels, "click ripple must visibly render");

        // Clear Keystroke HUD -> bottom HUD pill region must visibly change
        doc.set_key_hud("");
        let (img_no_hud, _) = doc.render_current_frame();
        assert_ne!(img_no_ripple.pixels, img_no_hud.pixels, "Keystroke HUD pill must visibly render");

        // Switch wallpaper to SunsetCoral -> pixels must change
        doc.set_wallpaper(Wallpaper::SunsetCoral);
        let (img_sunset, _) = doc.render_current_frame();
        assert_ne!(img_no_hud.pixels, img_sunset.pixels, "wallpaper change must visibly render");

        // Wallpaper::None produces transparent alpha outside card when unzoomed with padding
        doc.set_zoom_kf(Some(100));
        doc.set_wallpaper(Wallpaper::None);
        doc.set_padding(32);
        doc.style.drop_shadow = false;
        let (img_none, _) = composite_frame(&doc.frames, doc.current_frame, doc.style);
        let (_, _, _, corner_alpha) = RgbaImage::unpack(img_none.get(0, 0));
        assert_eq!(corner_alpha, 0, "Wallpaper::None without shadow must leave transparent corner");

        // Changing padding & title chrome & drop shadow all change rendered pixels
        let style_a = PresentationStyle {
            wallpaper: Wallpaper::EmeraldGlass,
            padding: 48,
            corner_radius: 18,
            drop_shadow: true,
            title_chrome: true,
        };
        let style_b = PresentationStyle {
            title_chrome: false,
            drop_shadow: false,
            ..style_a
        };
        let (ia, _) = composite_frame(&doc.frames, 0, style_a);
        let (ib, _) = composite_frame(&doc.frames, 0, style_b);
        assert_ne!(ia.pixels, ib.pixels);
    }

    #[test]
    fn stage_click_maps_through_zoom_crop_and_moves_cursor() {
        let doc = ScreenCraftDoc::new();
        let (_, crop) = doc.render_current_frame();
        // Clicking center of STAGE_IMG_RECT maps to center of the active crop
        let mid_x = STAGE_IMG_RECT.left + STAGE_IMG_RECT.width() / 2;
        let mid_y = STAGE_IMG_RECT.top + STAGE_IMG_RECT.height() / 2;
        let mapped = screen_to_canvas_point(mid_x, mid_y, crop).expect("inside stage");
        assert!((mapped.0 - (crop.x + crop.w / 2)).abs() <= 2);
        assert!((mapped.1 - (crop.y + crop.h / 2)).abs() <= 2);

        // Outside stage returns None
        assert_eq!(screen_to_canvas_point(10, 10, crop), None);
    }

    #[test]
    fn trim_range_playback_and_frame_editing_work_cleanly() {
        let mut doc = ScreenCraftDoc::new();
        doc.select_frame(2);
        doc.set_trim_in_here();
        doc.select_frame(5);
        doc.set_trim_out_here();
        assert_eq!((doc.trim_in, doc.trim_out), (2, 5));
        assert_eq!(doc.trimmed_frame_count(), 4);

        // Playback loops strictly within trim_in..=trim_out
        doc.select_frame(0);
        doc.toggle_play();
        assert_eq!(doc.current_frame, 2, "play from outside trim jumps to trim_in");
        doc.step_playback();
        assert_eq!(doc.current_frame, 3);
        doc.step_playback();
        assert_eq!(doc.current_frame, 4);
        doc.step_playback();
        assert_eq!(doc.current_frame, 5);
        doc.step_playback();
        assert_eq!(doc.current_frame, 2, "loop wraps back to trim_in");

        // Capture, Duplicate, Delete, Move frame
        doc.toggle_play();
        let n0 = doc.frames.len();
        assert!(doc.capture_new_frame());
        assert_eq!(doc.frames.len(), n0 + 1);
        assert!(doc.duplicate_frame());
        assert_eq!(doc.frames.len(), n0 + 2);
        assert!(doc.delete_frame());
        assert_eq!(doc.frames.len(), n0 + 1);
    }

    #[test]
    fn undo_redo_respects_24_level_cap_and_restores_state() {
        let mut doc = ScreenCraftDoc::new();
        let orig_x = doc.active_frame().cursor_x;
        let orig_wp = doc.style.wallpaper;

        doc.set_wallpaper(Wallpaper::CyberIndigo);
        doc.set_cursor_pos(111, 99);
        assert_eq!(doc.style.wallpaper, Wallpaper::CyberIndigo);
        assert_eq!(doc.active_frame().cursor_x, 111);

        assert!(doc.undo());
        assert_eq!(doc.active_frame().cursor_x, orig_x);
        assert!(doc.undo());
        assert_eq!(doc.style.wallpaper, orig_wp);
        assert!(doc.redo());
        assert_eq!(doc.style.wallpaper, Wallpaper::CyberIndigo);

        // Push > MAX_UNDO edits and verify cap
        for i in 0..(MAX_UNDO + 10) {
            doc.set_cursor_pos(20 + (i as i32 * 3), 40 + (i as i32));
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO);
    }

    #[test]
    fn exports_gif_png_strip_mp4_script_import_png_and_scraft_json_roundtrip() {
        let mut fs = MemoryFs::new();
        let mut doc = ScreenCraftDoc::new();

        // Trim to 3 frames for fast test GIF/Strip verification
        doc.select_frame(2);
        doc.set_trim_in_here();
        doc.select_frame(4);
        doc.set_trim_out_here();
        doc.select_frame(3);
        doc.set_fps(15);
        doc.set_speed(SpeedMode::Double);

        // 1. Animated GIF89a
        let gif_len = doc.export_gif_to_fs(&mut fs).expect("GIF export");
        assert!(gif_len > 1000);
        let gif_bytes = fs.read_file(DEFAULT_GIF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(gif_bytes.starts_with(b"GIF89a"));
        assert_eq!(*gif_bytes.last().unwrap(), 0x3B);
        assert!(
            gif_bytes.windows(11).any(|w| w == b"NETSCAPE2.0"),
            "looping GIF must include NETSCAPE2.0 extension"
        );

        // 2. Current Frame PNG
        let png_len = doc.export_frame_png_to_fs(&mut fs).expect("PNG export");
        assert!(png_len > 500);
        let png_bytes = fs.read_file(DEFAULT_FRAME_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let dec_frame = decode_image(&png_bytes).expect("valid frame PNG");
        assert_eq!((dec_frame.width, dec_frame.height), (OUT_W, OUT_H));

        // 3. PNG Filmstrip (3 trimmed frames side-by-side)
        let strip_len = doc.export_strip_png_to_fs(&mut fs).expect("Strip export");
        assert!(strip_len > 500);
        let strip_bytes = fs.read_file(DEFAULT_STRIP_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let dec_strip = decode_image(&strip_bytes).expect("valid strip PNG");
        assert_eq!(dec_strip.width, 192 * 3);
        assert_eq!(dec_strip.height, 120);

        // 4. FFmpeg High-Quality MP4 Script
        let sh_len = doc.export_mp4_script_to_fs(&mut fs).expect("MP4 script export");
        assert!(sh_len > 120);
        let sh_bytes = fs.read_file(DEFAULT_MP4_SCRIPT_PATH, 64 * 1024).unwrap();
        let sh_text = core::str::from_utf8(&sh_bytes).unwrap();
        assert!(sh_text.starts_with("#!/usr/bin/env sh"));
        assert!(sh_text.contains("libx264"));
        assert!(sh_text.contains("screencraft_demo.gif"));
        assert!(sh_text.contains("fps=30")); // 15 FPS x 2x speed

        // 5. Import external PNG frame from /home
        let mut custom = RgbaImage::new(64, 48, RgbaImage::pack(220, 60, 120, 255)).unwrap();
        custom.set(10, 10, RgbaImage::pack(20, 240, 180, 255));
        let custom_png = encode_png(&custom);
        fs.insert_file("/home/capture.png", &custom_png);
        let before_n = doc.frames.len();
        let imported_path = doc.import_png_frame(&fs).expect("PNG import");
        assert_eq!(imported_path, "/home/capture.png");
        assert_eq!(doc.frames.len(), before_n + 1);
        doc.set_key_hud("Cmd+Shift+4");
        doc.set_zoom_kf(Some(180));
        doc.toggle_click_ripple();

        // 6. Save & Reload `.scraft.json` project round-trip (including imported base64 PNG!)
        doc.set_wallpaper(Wallpaper::EmeraldGlass);
        doc.set_padding(16);
        doc.set_corner_radius(10);
        let saved_len = doc.save_project_to_fs(&mut fs).expect("Save .scraft.json");
        assert!(saved_len > 400);
        assert!(fs.read_file(DEFAULT_PROJECT_PATH, 4 * 1024 * 1024).is_ok());

        let mut doc2 = ScreenCraftDoc::new();
        let loaded_n = doc2.load_project_from_fs(&fs).expect("Load .scraft.json");
        assert_eq!(loaded_n, doc.frames.len());
        assert_eq!(doc2.style, doc.style);
        assert_eq!(doc2.fps, 15);
        assert_eq!(doc2.speed, SpeedMode::Double);
        assert_eq!(doc2.trim_in, doc.trim_in);
        assert_eq!(doc2.trim_out, doc.trim_out);
        assert_eq!(doc2.current_frame, doc.current_frame);
        assert_eq!(doc2.active_frame().key_hud, "Cmd+Shift+4");
        assert_eq!(doc2.active_frame().zoom_kf, Some(180));
        assert!(doc2.active_frame().click_ripple);
        assert_eq!(doc2.active_frame().capture.pixels, doc.active_frame().capture.pixels);
    }

    #[test]
    fn semantic_tree_invariants_and_zero_coordinate_actions() {
        let mut fs = MemoryFs::new();
        let mut doc = ScreenCraftDoc::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_nodes = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(total_nodes, 73, "expected 73 semantic nodes on 10-frame showcase");
        assert_eq!(interactive_nodes, 72, "expected 72 interactive semantic controls");
        assert!(total_nodes <= 96, "total nodes {total_nodes} exceeds 96");
        assert!(
            (35..=80).contains(&interactive_nodes),
            "interactive nodes {interactive_nodes} must be in 35..=80"
        );

        // Verify direct SemanticAction mutations return Ok and visibly mutate state
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WALLPAPER_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.style.wallpaper, Wallpaper::SunsetCoral);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PADDING_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.style.padding, 48);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RADIUS_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.style.corner_radius, 10);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DROP_SHADOW, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.style.drop_shadow);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TITLE_CHROME, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.style.title_chrome);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().zoom_kf, Some(180));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_AUTO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().zoom_kf, None);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLICK_RIPPLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.active_frame().click_ripple);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HUD_PRESET_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().key_hud, "Ctrl+K");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HUD_INPUT, SemanticAction::SetValue("Alt+Space")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().key_hud, "Alt+Space");

        // Direct stage commands via SetValue
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("cursor 180 95")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.active_frame().cursor_x, doc.active_frame().cursor_y), (180, 95));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("ripple on")),
            SemanticOutcome::Ok
        );
        assert!(doc.active_frame().click_ripple);

        // Frame capture, dup, delete, trim, fps, speed, play, undo/redo, exports via semantic acts
        let n_before = doc.frames.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAPTURE_FRAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.frames.len(), n_before + 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUP_FRAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.frames.len(), n_before + 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEL_FRAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.frames.len(), n_before + 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FRAME_CARD_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TRIM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.trim_in, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TRIM_OUT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.trim_out, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TRIM_FULL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.trim_in, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FPS_BASE + 0, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.fps, 8);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SPEED_BASE + 0, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.speed, SpeedMode::Half);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.playing);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!doc.playing);

        // Save/Load/Exports/Import paths via semantic acts
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PROJECT_PATH, SemanticAction::SetValue("/home/test.scraft.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_PROJECT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_PROJECT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_STRIP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MP4, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_PATH, SemanticAction::SetValue("/home/in.png")),
            SemanticOutcome::Ok
        );
        let sample = RgbaImage::new(32, 20, RgbaImage::pack(80, 160, 240, 255)).unwrap();
        fs.insert_file("/home/in.png", &encode_png(&sample));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_PNG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Semantic tree after all mutations remains strictly valid & fingerprint updates
        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(tree.fingerprint(), tree_after.fingerprint());
        let _ = String::from("ok");
    }

    #[test]
    fn all_six_wallpapers_render_distinctly_and_fps_speed_delays_are_exact() {
        let doc = ScreenCraftDoc::new();
        let mut hashes: BTreeSet<u64> = BTreeSet::new();
        for wp in Wallpaper::ALL {
            let style = PresentationStyle {
                wallpaper: wp,
                padding: 32,
                corner_radius: 18,
                drop_shadow: true,
                title_chrome: true,
            };
            let (img, _) = composite_frame(&doc.frames, 0, style);
            // Sample border wallpaper pixels across all 4 corners
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &(x, y) in &[(4u32, 4u32), (370, 4), (4, 230), (370, 230), (192, 12)] {
                h ^= img.get(x, y) as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            hashes.insert(h);
        }
        assert_eq!(hashes.len(), 6, "all 6 wallpapers must render visually distinct backdrops");

        // FPS & Speed pure-integer interval checks
        assert_eq!(SpeedMode::Normal.frame_interval_ms(8), 125);
        assert_eq!(SpeedMode::Half.frame_interval_ms(8), 250);
        assert_eq!(SpeedMode::Double.frame_interval_ms(8), 62);
        assert_eq!(SpeedMode::Normal.gif_delay_cs(12), 8);
        assert_eq!(SpeedMode::Half.gif_delay_cs(12), 17);
        assert_eq!(SpeedMode::Double.gif_delay_cs(15), 3);
    }

    #[test]
    fn layout_hit_testing_and_non_overlapping_interactive_semantic_rects() {
        let doc = ScreenCraftDoc::new();
        let tree = build_semantic_tree(&doc);
        let interactive: alloc::vec::Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();

        // Every interactive node center hits a valid UiTarget, and no two sibling interactive rects overlap
        for (i, a) in interactive.iter().enumerate() {
            if a.id != NID_APP_CTL && a.id != NID_TIMELINE_STRIP {
                let cx = a.rect.left + a.rect.width() / 2;
                let cy = a.rect.top + a.rect.height() / 2;
                assert!(
                    crate::layout::hit_ui(cx, cy, doc.visible_timeline_count()).is_some(),
                    "interactive node {} ('{}') center ({cx},{cy}) did not hit any UiTarget",
                    a.id,
                    a.label
                );
            }
            for b in interactive.iter().skip(i + 1) {
                if a.parent_id == b.id || b.parent_id == a.id {
                    continue;
                }
                let overlap_x = a.rect.left < b.rect.right && b.rect.left < a.rect.right;
                let overlap_y = a.rect.top < b.rect.bottom && b.rect.top < a.rect.bottom;
                assert!(
                    !(overlap_x && overlap_y),
                    "interactive nodes {} ('{}') {:?} and {} ('{}') {:?} overlap!",
                    a.id,
                    a.label,
                    a.rect,
                    b.id,
                    b.label,
                    b.rect
                );
            }
        }
    }

    #[test]
    fn timeline_scroll_and_frame_reordering_past_10_frames() {
        let mut doc = ScreenCraftDoc::new();
        assert_eq!(doc.frames.len(), 10);
        doc.last_frame();
        assert_eq!(doc.current_frame, 9);
        assert!(doc.capture_new_frame());
        assert!(doc.capture_new_frame());
        assert_eq!(doc.frames.len(), 12);
        assert_eq!(doc.current_frame, 11);
        assert_eq!(doc.timeline_scroll, 2);
        assert_eq!(doc.visible_timeline_count(), 10);

        // Reorder frames left & right cleanly
        let moved_lbl = doc.active_frame().label.clone();
        assert!(doc.move_frame_left());
        assert_eq!(doc.current_frame, 10);
        assert_eq!(doc.active_frame().label, moved_lbl);
        assert!(doc.move_frame_right());
        assert_eq!(doc.current_frame, 11);
        assert_eq!(doc.active_frame().label, moved_lbl);

        // Semantic tree stays <= 96 nodes even with 12+ frames
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= 96);
    }

    #[test]
    fn malformed_scraft_json_and_missing_png_return_clean_errors() {
        let mut fs = MemoryFs::new();
        let mut doc = ScreenCraftDoc::new();

        fs.insert_file("/home/bad.scraft.json", b"{not valid json");
        doc.project_path = String::from("/home/bad.scraft.json");
        assert!(doc.load_project_from_fs(&fs).is_err());

        fs.insert_file("/home/wrong.scraft.json", b"{\"format\":\"other\",\"frames\":[]}");
        doc.project_path = String::from("/home/wrong.scraft.json");
        assert!(doc.load_project_from_fs(&fs).is_err());

        doc.import_path = String::from("/home/does_not_exist.png");
        assert!(doc.import_png_frame(&fs).is_err());
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i));
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut fs = MemoryFs::new();
        let mut doc = ScreenCraftDoc::new();

        // NID_APP_CTL SetValue fallback + Command
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("wallpaper emerald")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.style.wallpaper, Wallpaper::EmeraldGlass);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("capture label=Shot1")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().label, "Shot1");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cursor x=140 y=88")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.active_frame().cursor_x, doc.active_frame().cursor_y), (140, 88));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("zoom =200")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().zoom_kf, Some(200));

        // Stage Adjust & Scroll + Timeline ScrollArea Scroll
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Adjust("-20")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().zoom_kf, Some(180));
        let f_before = doc.current_frame;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Scroll("next")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, f_before + 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_STRIP, SemanticAction::Scroll("prev")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_frame, f_before);

        // Trim, FPS, speed, padding, radius, shadow, chrome, hud, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("trim in=2 out=6")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.trim_in, doc.trim_out), (1, 5));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("fps 15")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.fps, 15);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("speed 2x")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.speed, SpeedMode::Double);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("hud \"Ctrl+Shift+P\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_frame().key_hud, "Ctrl+Shift+P");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("capture"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut fs = MemoryFs::new();
        let mut doc = ScreenCraftDoc::new();
        let mut logger = SemanticLogger::new("screencraft");
        let tree = build_semantic_tree(&doc);

        let out = dispatch_action_logged(
            NID_APP_CTL,
            31,
            Some(SemanticAction::SetValue("fps 8")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.fps, 8);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ScreenCraft Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = ScreenCraftDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"screencraft\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&ScreenCraftDoc::new())"
        );
    }
}
