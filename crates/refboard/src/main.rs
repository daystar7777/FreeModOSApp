//! RefBoard — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! infinite artist reference & moodboard canvas (PureRef style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod model;
mod persist;
mod semantic;
mod studies;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::RefBoardDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, encode_bmp, encode_png, encode_ppm, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{scale_step_down, scale_step_up, RefBoardDoc, MAX_UNDO};
    use crate::layout::{card_body_screen_rect, card_screen_rect, WIN_H, WIN_W};
    use crate::model::{
        parse_palette_gpl, parse_palette_hex, rgb_to_luma, sample_card_image_pixel, StudyPreset,
        Tool, BOARD_TITLE_DEFAULT, DEFAULT_BOARD_PATH, DEFAULT_GPL_EXPORT_PATH,
        DEFAULT_HEX_EXPORT_PATH, DEFAULT_PNG_EXPORT_PATH, PALETTE_SLOTS, ZOOM_STEPS,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_IMG, NID_ADD_NOTE,
        NID_ADD_STUDY, NID_ARRANGE_GRID, NID_ARRANGE_ROW, NID_CANVAS, NID_CARD_DELETE,
        NID_CARD_FLIP_H, NID_CARD_FLIP_V, NID_CARD_FRONT, NID_CARD_GRAY, NID_CARD_ITEM_BASE,
        NID_CARD_LIST, NID_CARD_LOCK, NID_CARD_SCALE_DOWN, NID_CARD_SCALE_RESET,
        NID_CARD_SCALE_UP, NID_CENTER_CANVAS, NID_EXPORT_GPL, NID_EXPORT_HEX, NID_EXPORT_PNG,
        NID_EXTRACT_PALETTE, NID_FOCUS_SEL, NID_GRAY_GLOBAL, NID_LOAD, NID_NOTE_INPUT,
        NID_PALETTE_SLOT_BASE, NID_PATH_INPUT, NID_PIN_COLOR, NID_REDO, NID_SAVE, NID_SORT_PALETTE,
        NID_TOOL_EYEDROPPER, NID_UNDO, NID_ZOOM_CYCLE, NID_ZOOM_IN, NID_ZOOM_PRESET_BASE,
    };

    #[test]
    fn showcase_initializes_5_curated_cards_and_extracted_8_color_palette() {
        let doc = RefBoardDoc::new();
        assert_eq!(doc.board_title, BOARD_TITLE_DEFAULT);
        assert_eq!(doc.cards.len(), 5, "must open with 5 curated cards");
        assert_eq!(doc.images.len(), 4, "4 procedural study images");
        assert_eq!(doc.zoom_pct, 100);
        assert!(!doc.global_grayscale);

        let titles: alloc::vec::Vec<&str> = doc.cards.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles[0], "Rim Lighting Sphere");
        assert_eq!(titles[1], "Sunset Sky Palette");
        assert_eq!(titles[2], "Mech Silhouette");
        assert_eq!(titles[3], "Material Roughness");
        assert_eq!(titles[4], "Critique Note");
        assert_eq!(
            doc.cards[4].note_text(),
            Some("Keep key light warm 4200K, rim cyan!")
        );

        // Verify all 4 procedural study images are visually rich & distinct
        for (idx, img) in doc.images.iter().enumerate() {
            assert!(img.width >= 150 && img.height >= 120);
            let unique_colors: BTreeSet<u32> = img.pixels.iter().copied().collect();
            assert!(
                unique_colors.len() >= 25,
                "study card {idx} should have vibrant shading ({} unique colors)",
                unique_colors.len()
            );
        }

        // Verify 8-color auto-extracted board palette spans dark to light cleanly
        assert_eq!(doc.palette.len(), PALETTE_SLOTS);
        let distinct_swatches: BTreeSet<u32> =
            doc.palette.iter().map(|s| s.to_rgb_u32()).collect();
        assert_eq!(
            distinct_swatches.len(),
            PALETTE_SLOTS,
            "8-color board palette must contain 8 distinct extracted tones"
        );
        for i in 0..(PALETTE_SLOTS - 1) {
            assert!(
                doc.palette[i].luma_u8() <= doc.palette[i + 1].luma_u8(),
                "extracted palette should be sorted cleanly by luminance"
            );
        }
    }

    #[test]
    fn card_move_scale_flip_grayscale_lock_zorder_and_delete() {
        let mut doc = RefBoardDoc::new();
        let first_id = doc.cards[0].id;
        doc.select_card_by_id(first_id);
        let (orig_x, orig_y) = (doc.cards[0].x, doc.cards[0].y);

        // Drag-move & Move
        assert!(doc.move_selected_by(35, -18));
        assert_eq!((doc.cards[0].x, doc.cards[0].y), (orig_x + 35, orig_y - 18));

        // Scale up & down
        assert!(doc.scale_selected_by(scale_step_up()));
        assert_eq!(doc.cards[0].scale_pct, 115);
        assert!(doc.scale_selected_by(scale_step_down()));
        assert_eq!(doc.cards[0].scale_pct, 100);

        // Flip H, Flip V, per-card Grayscale
        assert!(doc.toggle_flip_h());
        assert!(doc.cards[0].flip_h);
        assert!(doc.toggle_flip_v());
        assert!(doc.cards[0].flip_v);
        assert!(doc.toggle_card_grayscale());
        assert!(doc.cards[0].grayscale);

        // Pixel sampling honors flip H/V and grayscale conversion
        let img = &doc.images[doc.cards[0].image_id().unwrap()];
        let px_gray = sample_card_image_pixel(img, 40, 40, 184, 150, true, true, true);
        let (r, g, b, a) = RgbaImage::unpack(px_gray);
        assert_eq!(a, 255);
        assert_eq!(r, g);
        assert_eq!(g, b);

        // Bring to front raises z_order strictly above every other card
        let max_before = doc.cards.iter().map(|c| c.z_order).max().unwrap();
        assert!(doc.bring_selected_to_front());
        assert!(doc.cards[0].z_order > max_before);

        // Global board grayscale toggle
        doc.toggle_global_grayscale();
        assert!(doc.global_grayscale);
        doc.toggle_global_grayscale();
        assert!(!doc.global_grayscale);

        // Lock card blocks move/scale/flip/delete until unlocked
        assert!(doc.toggle_card_lock());
        assert!(doc.cards[0].locked);
        assert!(!doc.move_selected_by(10, 10));
        assert!(!doc.scale_selected_by(15));
        assert!(!doc.toggle_flip_h());
        assert!(!doc.delete_selected_card());
        assert_eq!(doc.cards.len(), 5);

        // Unlock & delete
        assert!(doc.toggle_card_lock());
        assert!(!doc.cards[0].locked);
        assert!(doc.delete_selected_card());
        assert_eq!(doc.cards.len(), 4);
    }

    #[test]
    fn pan_zoom_and_auto_arrange_pack_grid_row_strip_and_focus() {
        let mut doc = RefBoardDoc::new();
        let (c0x, c0y) = (doc.cam_x, doc.cam_y);
        doc.pan_by(80, -40);
        assert_eq!((doc.cam_x, doc.cam_y), (c0x + 80, c0y - 40));

        // Discrete zoom steps 50 / 75 / 100 / 125 / 150
        for &z in &ZOOM_STEPS {
            doc.set_zoom_pct(z);
            assert_eq!(doc.zoom_pct, z);
        }
        doc.set_zoom_pct(100);
        doc.zoom_step(1);
        assert_eq!(doc.zoom_pct, 125);
        doc.zoom_step(-2);
        assert_eq!(doc.zoom_pct, 75);

        // Pack Grid arranges all 5 cards with zero pairwise overlap
        doc.arrange_pack_grid();
        for i in 0..doc.cards.len() {
            for j in (i + 1)..doc.cards.len() {
                let a = &doc.cards[i];
                let b = &doc.cards[j];
                let overlap_x = a.x < b.x + b.world_w() && b.x < a.x + a.world_w();
                let overlap_y = a.y < b.y + b.world_total_h() && b.y < a.y + a.world_total_h();
                assert!(
                    !(overlap_x && overlap_y),
                    "Pack Grid produced overlap between '{}' and '{}'",
                    a.title,
                    b.title
                );
            }
        }

        // Row Strip places cards strictly left-to-right in monotonic X order
        doc.arrange_row_strip();
        for i in 0..(doc.cards.len() - 1) {
            let a = &doc.cards[i];
            let b = &doc.cards[i + 1];
            assert!(
                a.x + a.world_w() < b.x,
                "Row Strip must strictly order cards left-to-right"
            );
        }

        // Focus Selected centers camera directly on selected card center
        let target_id = doc.cards[2].id;
        doc.select_card_by_id(target_id);
        assert!(doc.focus_selected());
        let sel = doc.selected_card().unwrap();
        assert_eq!(doc.cam_x, sel.x + sel.world_w() / 2);
        assert_eq!(doc.cam_y, sel.y + sel.world_total_h() / 2);
        assert_eq!(doc.zoom_pct, 125);

        // Center Canvas resets zoom to 100%
        doc.center_canvas();
        assert_eq!(doc.zoom_pct, 100);
    }

    #[test]
    fn eyedropper_sampling_palette_pin_and_auto_extraction() {
        let mut doc = RefBoardDoc::new();
        doc.set_tool(Tool::Eyedropper);
        doc.select_swatch(3);

        // Click inside Sunset Sky Palette body to sample & pin into slot 3
        let sunset = &doc.cards[1];
        let body = card_body_screen_rect(sunset, doc.cam_x, doc.cam_y, doc.zoom_pct);
        let sx = body.left + body.width() / 2;
        let sy = body.top + body.height() / 2;
        let sampled = doc.sample_pixel_at_screen(sx, sy).expect("eyedropper hit sunset card");
        assert_eq!(doc.sampled_rgb, sampled);
        assert_eq!(
            (doc.palette[3].r, doc.palette[3].g, doc.palette[3].b),
            sampled,
            "eyedropper must pin sampled pixel into active palette slot"
        );

        // Global grayscale affects eyedropper sampled value (R == G == B == luma)
        doc.toggle_global_grayscale();
        let gray_sample = doc.sample_pixel_at_screen(sx, sy).unwrap();
        assert_eq!(gray_sample.0, gray_sample.1);
        assert_eq!(gray_sample.1, gray_sample.2);
        assert_eq!(gray_sample.0, rgb_to_luma(sampled.0, sampled.1, sampled.2));

        // Auto-extract restores 8 vivid distinct dominant colors across board
        doc.toggle_global_grayscale();
        doc.add_study_card(Some(StudyPreset::ColorWheelHarmony));
        doc.auto_extract_palette();
        let unique: BTreeSet<u32> = doc.palette.iter().map(|c| c.to_rgb_u32()).collect();
        assert_eq!(unique.len(), PALETTE_SLOTS);
    }

    #[test]
    fn real_image_import_png_bmp_ppm_and_exports_gpl_hex_refboard_json_roundtrip() {
        let mut fs = MemoryFs::new();
        let mut doc = RefBoardDoc::new();

        // Prepare real PNG, BMP, and PPM files in /home via studio-io
        let mut custom = RgbaImage::new(48, 36, RgbaImage::pack(220, 64, 92, 255)).unwrap();
        custom.set(12, 10, RgbaImage::pack(40, 230, 210, 255));
        fs.insert_file("/home/hero_ref.png", &encode_png(&custom));
        fs.insert_file("/home/sketch.bmp", &encode_bmp(&custom));
        fs.insert_file("/home/palette.ppm", &encode_ppm(&custom));

        // Import real PNG, BMP, and PPM images onto the board
        let png_id = doc.add_image_from_fs(&fs, Some("/home/hero_ref.png")).unwrap();
        let bmp_id = doc.add_image_from_fs(&fs, Some("/home/sketch.bmp")).unwrap();
        let ppm_id = doc.add_image_from_fs(&fs, Some("/home/palette.ppm")).unwrap();
        assert_eq!(doc.cards.len(), 8);
        assert!(doc.cards.iter().any(|c| c.id == png_id && c.title == "hero_ref.png"));
        assert!(doc.cards.iter().any(|c| c.id == bmp_id && c.title == "sketch.bmp"));
        assert!(doc.cards.iter().any(|c| c.id == ppm_id && c.title == "palette.ppm"));

        // Edit sticky note & transform a card before saving
        doc.set_active_note_text("Warm 4200K key, cyan rim, crisp mech silhouette!");
        doc.select_card_by_id(doc.cards[0].id);
        doc.toggle_flip_h();
        doc.scale_selected_by(30);
        doc.toggle_card_lock();

        // 1) Export flattened moodboard PNG and verify valid PNG decodes via studio-io
        let png_bytes_len = doc.export_moodboard_png(&mut fs).unwrap();
        assert!(png_bytes_len > 200);
        let raw_png = fs.read_file(DEFAULT_PNG_EXPORT_PATH, 4 * 1024 * 1024).unwrap();
        assert!(raw_png.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        let decoded_board = decode_image(&raw_png).expect("flattened moodboard PNG must decode cleanly");
        assert!(decoded_board.width >= 320 && decoded_board.height >= 200);

        // 2) Export GIMP .gpl and verify round-trip parse
        doc.export_palette_gpl_to_fs(&mut fs).unwrap();
        let gpl_raw = fs.read_file(DEFAULT_GPL_EXPORT_PATH, 64 * 1024).unwrap();
        let gpl_str = core::str::from_utf8(&gpl_raw).unwrap();
        assert!(gpl_str.starts_with("GIMP Palette\n"));
        let gpl_back = parse_palette_gpl(gpl_str).unwrap();
        assert_eq!(gpl_back.len(), PALETTE_SLOTS);
        for i in 0..PALETTE_SLOTS {
            assert_eq!(
                (gpl_back[i].r, gpl_back[i].g, gpl_back[i].b),
                (doc.palette[i].r, doc.palette[i].g, doc.palette[i].b)
            );
        }

        // 3) Export .hex and verify round-trip parse
        doc.export_palette_hex_to_fs(&mut fs).unwrap();
        let hex_raw = fs.read_file(DEFAULT_HEX_EXPORT_PATH, 64 * 1024).unwrap();
        let hex_str = core::str::from_utf8(&hex_raw).unwrap();
        let hex_back = parse_palette_hex(hex_str).unwrap();
        assert_eq!(hex_back.len(), PALETTE_SLOTS);
        for i in 0..PALETTE_SLOTS {
            assert_eq!(
                (hex_back[i].r, hex_back[i].g, hex_back[i].b),
                (doc.palette[i].r, doc.palette[i].g, doc.palette[i].b)
            );
        }

        // 4) Save & Load `.refboard.json` round-trip preserving layout, flags, notes, palette, and images
        doc.file_path = String::from(DEFAULT_BOARD_PATH);
        doc.save_board_json(&mut fs).unwrap();
        let mut reloaded = RefBoardDoc::new();
        reloaded.file_path = String::from(DEFAULT_BOARD_PATH);
        let count = reloaded.load_board_json(&fs).unwrap();
        assert_eq!(count, doc.cards.len());
        assert_eq!(reloaded.cards[0].flip_h, true);
        assert_eq!(reloaded.cards[0].scale_pct, 130);
        assert_eq!(reloaded.cards[0].locked, true);
        assert_eq!(
            reloaded.active_note_text(),
            "Warm 4200K key, cyan rim, crisp mech silhouette!"
        );
        for i in 0..PALETTE_SLOTS {
            assert_eq!(reloaded.palette[i].to_rgb_u32(), doc.palette[i].to_rgb_u32());
        }
        // Imported PNG card pixels reloaded cleanly from /home/hero_ref.png
        let loaded_png_card = reloaded
            .cards
            .iter()
            .find(|c| c.title == "hero_ref.png")
            .unwrap();
        let loaded_img = &reloaded.images[loaded_png_card.image_id().unwrap()];
        assert_eq!(loaded_img.get(12, 10), RgbaImage::pack(40, 230, 210, 255));
    }

    #[test]
    fn undo_redo_supports_24_levels_and_restores_exact_state() {
        let mut doc = RefBoardDoc::new();
        let first_id = doc.cards[0].id;
        doc.select_card_by_id(first_id);
        let start_x = doc.cards[0].x;

        // Perform 28 moves -> undo stack caps cleanly at 24
        for _ in 0..28 {
            assert!(doc.move_selected_by(10, 0));
        }
        assert_eq!(doc.undo_len(), MAX_UNDO);
        assert_eq!(doc.cards[0].x, start_x + 280);

        // Undo all 24 levels
        for _ in 0..MAX_UNDO {
            assert!(doc.undo());
        }
        assert_eq!(doc.undo_len(), 0);
        assert_eq!(doc.redo_len(), MAX_UNDO);
        assert_eq!(doc.cards[0].x, start_x + 40);

        // Redo 6 levels
        for _ in 0..6 {
            assert!(doc.redo());
        }
        assert_eq!(doc.cards[0].x, start_x + 100);
    }

    #[test]
    fn semantic_tree_invariants_and_full_act_routing() {
        let mut doc = RefBoardDoc::new();
        let mut fs = MemoryFs::new();
        let img = RgbaImage::new(32, 32, RgbaImage::pack(80, 140, 220, 255)).unwrap();
        fs.insert_file("/home/auto_ref.png", &encode_png(&img));

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(tree.find(NID_APP_CTL).unwrap().states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        assert_eq!(tree.find(NID_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_ZOOM_CYCLE).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_CARD_SCALE_RESET).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_CARD_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_CARD_ITEM_BASE).unwrap().parent_id, NID_CARD_LIST);

        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive_count),
            "expected 35..=80 interactive controls, got {interactive_count}"
        );
        assert!(tree.len() <= 96);

        // Exercise semantic actions across toolbar, inspector, note SetValue, palette & exports
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_NOTE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cards.len(), 6);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_NOTE_INPUT,
                SemanticAction::SetValue("Push rim cyan contrast!")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_note_text(), "Push rim cyan contrast!");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_STUDY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cards.len(), 7);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_IMG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cards.len(), 8);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_SCALE_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_SCALE_DOWN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_FLIP_H, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_FLIP_V, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_GRAY, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRAY_GLOBAL, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.global_grayscale);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRAY_GLOBAL, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ARRANGE_GRID, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ARRANGE_ROW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FOCUS_SEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CENTER_CANVAS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_PRESET_BASE + 4, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 150);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOOL_EYEDROPPER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::Eyedropper);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PALETTE_SLOT_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_swatch, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PIN_COLOR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXTRACT_PALETTE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SORT_PALETTE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Card list selection, front, lock, delete, undo, redo
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_ITEM_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_FRONT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_LOCK, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_LOCK, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_DELETE, SemanticAction::Invoke),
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

        // Canvas SetValue commands + Path SetValue + Save/Load/PNG/GPL/HEX exports
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("pan 20 10")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/myboard.refboard.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GPL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_HEX, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Validate semantic tree after all mutations
        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
        assert!(format!("{:?}", card_screen_rect(&doc.cards[0], doc.cam_x, doc.cam_y, doc.zoom_pct)).len() > 0);
    }

    #[test]
    fn showcase_initial_cards_are_visible_and_non_overlapping() {
        let doc = RefBoardDoc::new();
        for i in 0..doc.cards.len() {
            let r = card_screen_rect(&doc.cards[i], doc.cam_x, doc.cam_y, doc.zoom_pct);
            assert!(
                r.left >= crate::layout::CANVAS_RECT.left
                    && r.right <= crate::layout::CANVAS_RECT.right
                    && r.top >= crate::layout::CANVAS_RECT.top
                    && r.bottom <= crate::layout::CANVAS_RECT.bottom,
                "initial showcase card '{}' {:?} must sit cleanly inside canvas {:?}",
                doc.cards[i].title,
                r,
                crate::layout::CANVAS_RECT
            );
            for j in (i + 1)..doc.cards.len() {
                let r2 = card_screen_rect(&doc.cards[j], doc.cam_x, doc.cam_y, doc.zoom_pct);
                let ov_x = r.left < r2.right && r2.left < r.right;
                let ov_y = r.top < r2.bottom && r2.top < r.bottom;
                assert!(
                    !(ov_x && ov_y),
                    "initial showcase cards '{}' and '{}' must not overlap",
                    doc.cards[i].title,
                    doc.cards[j].title
                );
            }
        }
    }

    #[test]
    fn pointer_drag_move_resize_pan_and_locked_guard() {
        let mut doc = RefBoardDoc::new();
        let c0 = doc.cards[0].clone();
        let r0 = card_screen_rect(&c0, doc.cam_x, doc.cam_y, doc.zoom_pct);

        // Drag card body by (+30, +20)
        assert!(doc.begin_canvas_press(r0.left + 20, r0.top + 30, false));
        assert!(doc.update_canvas_drag(r0.left + 50, r0.top + 50));
        assert!(doc.finish_canvas_drag());
        assert_eq!(doc.cards[0].x, c0.x + 30);
        assert_eq!(doc.cards[0].y, c0.y + 20);
        assert_eq!(doc.undo_len(), 1, "entire drag should record a single undo step");

        // Drag resize corner handle scales card
        let grip = crate::layout::card_resize_handle_rect(
            &doc.cards[0],
            doc.cam_x,
            doc.cam_y,
            doc.zoom_pct,
        );
        assert!(doc.begin_canvas_press(grip.left + 3, grip.top + 3, false));
        assert!(doc.update_canvas_drag(grip.left + 43, grip.top + 23));
        assert!(doc.finish_canvas_drag());
        assert_eq!(doc.cards[0].scale_pct, 120);

        // Drag background pans infinite canvas
        let (cx0, cy0) = (doc.cam_x, doc.cam_y);
        assert!(doc.begin_canvas_press(10, 74, false));
        assert!(doc.update_canvas_drag(50, 94));
        assert!(doc.finish_canvas_drag());
        assert_eq!((doc.cam_x, doc.cam_y), (cx0 - 40, cy0 - 20));
    }

    #[test]
    fn sticky_note_keyboard_edit_and_json_escape_roundtrip() {
        let mut fs = MemoryFs::new();
        let mut doc = RefBoardDoc::new();
        doc.set_active_note_text("Line \"A\" \\ key=4200K");
        assert!(doc.push_note_char('!'));
        assert!(doc.pop_note_char());
        assert!(doc.push_note_char('?'));
        assert_eq!(doc.active_note_text(), "Line \"A\" \\ key=4200K?");

        doc.save_board_json(&mut fs).unwrap();
        let mut doc2 = RefBoardDoc::new();
        doc2.load_board_json(&fs).unwrap();
        assert_eq!(doc2.active_note_text(), "Line \"A\" \\ key=4200K?");
    }

    #[test]
    fn all_8_procedural_studies_and_grayscale_png_export_verify() {
        for preset in StudyPreset::ALL {
            let img = crate::studies::generate_study(preset);
            assert_eq!((img.width, img.height), preset.dimensions());
            let uniq: BTreeSet<u32> = img.pixels.iter().copied().collect();
            assert!(uniq.len() >= 10, "preset {:?} too flat", preset);
        }

        // Flattened PNG export under global grayscale produces true monochrome pixels
        let mut fs = MemoryFs::new();
        let mut doc = RefBoardDoc::new();
        doc.toggle_global_grayscale();
        doc.export_moodboard_png(&mut fs).unwrap();
        let bytes = fs.read_file(DEFAULT_PNG_EXPORT_PATH, 4 * 1024 * 1024).unwrap();
        let dec = decode_image(&bytes).unwrap();
        // Sample interior of the first study card area in exported PNG
        let mut checked = 0usize;
        for y in 44..140 {
            for x in 44..180 {
                let (r, g, b, _) = RgbaImage::unpack(dec.get(x, y));
                assert_eq!(r, g, "global grayscale PNG export must have R==G");
                assert_eq!(g, b, "global grayscale PNG export must have G==B");
                checked += 1;
            }
        }
        assert!(checked > 1000);
    }

    #[test]
    fn load_gpl_and_hex_palette_roundtrip_via_board_loader() {
        let mut fs = MemoryFs::new();
        let mut doc = RefBoardDoc::new();
        doc.export_palette_gpl_to_fs(&mut fs).unwrap();
        doc.export_palette_hex_to_fs(&mut fs).unwrap();
        let orig: alloc::vec::Vec<u32> = doc.palette.iter().map(|s| s.to_rgb_u32()).collect();

        // Overwrite slot 0, then reload from .gpl and .hex
        doc.sampled_rgb = (1, 2, 3);
        doc.pin_sampled_to_active_slot();
        assert_ne!(doc.palette[0].to_rgb_u32(), orig[0]);

        doc.file_path = String::from(DEFAULT_GPL_EXPORT_PATH);
        assert_eq!(doc.load_board_json(&fs).unwrap(), PALETTE_SLOTS);
        assert_eq!(doc.palette[0].to_rgb_u32(), orig[0]);

        doc.sampled_rgb = (4, 5, 6);
        doc.pin_sampled_to_active_slot();
        doc.file_path = String::from(DEFAULT_HEX_EXPORT_PATH);
        assert_eq!(doc.load_board_json(&fs).unwrap(), PALETTE_SLOTS);
        assert_eq!(doc.palette[0].to_rgb_u32(), orig[0]);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = RefBoardDoc::new();
        let mut fs = MemoryFs::new();
        let img = RgbaImage::new(32, 32, RgbaImage::pack(80, 140, 220, 255)).unwrap();
        fs.insert_file("/home/cmd_ref.png", &encode_png(&img));

        let tree = build_semantic_tree(&doc);
        assert_ne!(tree.find(NID_ZOOM_CYCLE).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(tree.find(NID_CARD_SCALE_RESET).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(tree.find(NID_CARD_LIST).unwrap().states & CAP_SCROLL, 0);
        assert_ne!(tree.find(NID_CANVAS).unwrap().states & CAP_SCROLL, 0);

        // 1. Sliders (Adjust + SetValue) & ScrollAreas (Scroll)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_CYCLE, SemanticAction::Adjust("+25")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 125);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_CYCLE, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 50);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_CYCLE, SemanticAction::SetValue("100%")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 100);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_SCALE_RESET, SemanticAction::Adjust("+30")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_card().unwrap().scale_pct, 130);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_SCALE_RESET, SemanticAction::Adjust("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_card().unwrap().scale_pct, 100);

        let before_cam = (doc.cam_x, doc.cam_y);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert!(doc.cam_x > before_cam.0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("dx=-10 dy=20")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Adjust("=125")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 125);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CARD_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );

        // 2. NID_APP_CTL Command + SetValue fallback across full feature surface
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("zoom =150")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 150);

        for cmd in [
            "add.image /home/cmd_ref.png",
            "add.note \"Check specular highlights\"",
            "add.study neon",
            "card.select next",
            "card.move dx=20 dy=-10",
            "card.move x=120 y=80",
            "card.scale +20",
            "card.flip_h",
            "card.flip_v",
            "card.gray",
            "card.front",
            "card.lock",
            "card.lock",
            "note \"Updated via v3 command\"",
            "tool eyedropper",
            "pick x=120 y=140",
            "tool select",
            "gray on",
            "gray off",
            "arrange grid",
            "arrange row",
            "focus",
            "center",
            "pan dx=30 dy=-15",
            "zoom reset",
            "palette.slot 4",
            "palette.pin",
            "palette.extract",
            "palette.sort",
            "card.delete",
            "path /home/v3_board.refboard.json",
            "save",
            "load",
            "export.png",
            "export.gpl",
            "export.hex",
            "undo",
            "redo",
            "reset",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command '{cmd}' must succeed"
            );
        }

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "tool laser", "arrange circle", "palette.slot 9", "zoom bogus", "add.study mars"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "command '{bad}' should return Unsupported"
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut doc = RefBoardDoc::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty(), "startup must emit app.start log");
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("refboard");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("arrange grid")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "RefBoard Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = RefBoardDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"refboard\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&RefBoardDoc::new())"
        );
    }
}
