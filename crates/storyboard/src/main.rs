//! StoryBoard Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! storyboard, camera-blocking & animatic studio.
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
        let doc = engine::StoryboardDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{decode_png, FsBackend, MemoryFs};

    use crate::engine::{
        StoryboardDocument, DEFAULT_EDL_PATH, DEFAULT_GIF_PATH, DEFAULT_PDF_PATH,
        DEFAULT_PROJECT_PATH, DEFAULT_SHEET_PATH, MAX_UNDO,
    };
    use crate::export::export_pdf_storyboard;
    use crate::layout::{screen_to_canvas, CANVAS_RECT, WIN_H, WIN_W};
    use crate::model::{
        downsample_thumb_128x72, ds_to_frames24, format_runtime_ds, frames_to_tc24,
        rasterize_board_ink, render_board_image, AspectRatio, CameraMove, ShotType, StrokeKind,
        Tool, CANVAS_H, CANVAS_W, PAPER_ARGB, SWATCH_ACTION_RED, SWATCH_CHARCOAL,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ACTION_INPUT, NID_ADD_BOARD, NID_ASPECT_BASE,
        NID_BOARD_CARD_BASE, NID_BRUSH_BASE, NID_CAM_BASE, NID_CANVAS, NID_CLEAR_BOARD,
        NID_DEL_BOARD, NID_DIALOGUE_INPUT, NID_DUP_BOARD, NID_DUR_DEC, NID_DUR_INC, NID_DUR_VAL,
        NID_EXPORT_EDL, NID_EXPORT_GIF, NID_EXPORT_PDF, NID_EXPORT_SHEET, NID_GRID, NID_LOAD,
        NID_LOOP, NID_MOVE_LEFT, NID_MOVE_RIGHT, NID_NEW, NID_NEXT_BOARD, NID_ONION,
        NID_PATH_INPUT, NID_PLAY_PAUSE, NID_PREV_BOARD, NID_REDO, NID_RELOAD_DEMO, NID_SAVE,
        NID_SHOT_BASE, NID_STATUS, NID_SWATCH_BASE, NID_TOOL_BASE, NID_UNDO,
    };

    #[test]
    fn showcase_initializes_6_boards_paused_on_board_2_with_grid_and_camera_arrow() {
        let doc = StoryboardDocument::new();
        assert_eq!(doc.title, "Ep01 - Dawn Signal");
        assert_eq!(doc.boards.len(), 6);
        assert_eq!(doc.current_board, 1, "must open on Board #2 (index 1)");
        assert!(!doc.playing, "must open PAUSED");
        assert!(doc.rule_of_thirds, "Rule-of-Thirds overlay must be ON at startup");
        assert_eq!(doc.aspect, AspectRatio::Widescreen16x9);
        assert_eq!(doc.total_duration_ds(), 155);
        assert_eq!(format_runtime_ds(doc.total_duration_ds()), "00:15.5");

        let b2 = doc.current();
        assert_eq!(b2.shot_type, ShotType::Cu);
        assert_eq!(b2.camera_move, CameraMove::Dolly);
        assert!(b2.has_camera_arrow(), "Board #2 must include directional camera-move arrow");
        assert!(!b2.action.is_empty());
        assert!(!b2.dialogue.is_empty());

        // Every board must have rich distinct artwork and non-empty notes
        for (i, b) in doc.boards.iter().enumerate() {
            assert!(b.strokes.len() >= 12, "Board #{i} has too few vector strokes");
            assert!(!b.action.is_empty(), "Board #{i} missing action note");
            assert!(!b.dialogue.is_empty(), "Board #{i} missing dialogue note");
            let ink = rasterize_board_ink(b, None);
            let drawn = ink.pixels.iter().filter(|&&px| px != 0).count();
            assert!(drawn >= 1500, "Board #{i} rendered artwork too sparse ({drawn} px)");
        }

        // Board #1 and Board #2 must be visually distinct
        let img1 = render_board_image(&doc.boards[0], None, doc.aspect, false, false, false, None);
        let img2 = render_board_image(&doc.boards[1], None, doc.aspect, false, false, false, None);
        assert_ne!(img1.pixels, img2.pixels);

        // Live mini-render thumbnail downsamples cleanly to 128x72
        let thumb = downsample_thumb_128x72(&img2);
        assert_eq!((thumb.width, thumb.height), (128, 72));
    }

    #[test]
    fn all_seven_drawing_tools_aspect_masks_and_onion_skin_render_cleanly() {
        let mut doc = StoryboardDocument::new();
        doc.new_blank_project();

        // 1. Pencil polyline
        doc.set_tool(Tool::Pencil);
        doc.set_swatch(SWATCH_CHARCOAL as usize);
        doc.set_thickness_idx(1); // 4px
        doc.begin_canvas_press(20, 20);
        doc.update_canvas_drag(80, 40);
        doc.update_canvas_drag(120, 90);
        doc.finish_canvas_drag();

        // 2. Marker translucent wash
        doc.set_tool(Tool::Marker);
        doc.set_swatch(2);
        doc.set_thickness_idx(2); // 8px
        doc.begin_canvas_press(40, 140);
        doc.update_canvas_drag(180, 140);
        doc.finish_canvas_drag();

        // 3. Line
        doc.set_tool(Tool::Line);
        doc.begin_canvas_press(10, 108);
        doc.update_canvas_drag(370, 108);
        doc.finish_canvas_drag();

        // 4. Rect
        doc.set_tool(Tool::Rect);
        doc.begin_canvas_press(200, 30);
        doc.update_canvas_drag(320, 120);
        doc.finish_canvas_drag();

        // 5. Ellipse
        doc.set_tool(Tool::Ellipse);
        doc.begin_canvas_press(150, 60);
        doc.update_canvas_drag(240, 160);
        doc.finish_canvas_drag();

        // 6. Camera Arrow
        doc.set_tool(Tool::CameraArrow);
        doc.set_swatch(SWATCH_ACTION_RED as usize);
        doc.begin_canvas_press(60, 180);
        doc.update_canvas_drag(260, 180);
        doc.finish_canvas_drag();

        assert_eq!(doc.current().strokes.len(), 6);
        assert!(doc.current().has_camera_arrow());
        let before_erase = rasterize_board_ink(doc.current(), None);
        let px_before = before_erase.pixels.iter().filter(|&&p| p != 0).count();
        assert!(px_before > 3000);

        // 7. Eraser removes ink pixels along its path
        doc.set_tool(Tool::Eraser);
        doc.set_thickness_idx(2);
        doc.begin_canvas_press(60, 180);
        doc.update_canvas_drag(260, 180);
        doc.finish_canvas_drag();
        assert_eq!(doc.current().strokes.len(), 7);
        assert_eq!(doc.current().strokes[6].kind, StrokeKind::Erase);
        let after_erase = rasterize_board_ink(doc.current(), None);
        let px_after = after_erase.pixels.iter().filter(|&&p| p != 0).count();
        assert!(px_after < px_before, "Eraser must reduce inked pixel count");

        // Aspect ratio masks: 2.39:1 letterbox darkens top bar, 9:16 pillarbox darkens left bar
        let img_16x9 = render_board_image(doc.current(), None, AspectRatio::Widescreen16x9, false, false, false, None);
        let img_239 = render_board_image(doc.current(), None, AspectRatio::Cinema239, false, false, false, None);
        let img_9x16 = render_board_image(doc.current(), None, AspectRatio::Vertical9x16, false, false, false, None);
        assert_eq!(img_16x9.get(5, 5), PAPER_ARGB);
        assert_ne!(img_239.get(5, 5), PAPER_ARGB, "2.39:1 top letterbox must matte (5,5)");
        assert_ne!(img_9x16.get(5, 100), PAPER_ARGB, "9:16 left pillarbox must matte (5,100)");

        // Onion skin renders previous board ghost onto a blank next board
        doc.add_board();
        let no_onion = render_board_image(doc.current(), doc.prev_board_ref(), AspectRatio::Widescreen16x9, false, false, false, None);
        let with_onion = render_board_image(doc.current(), doc.prev_board_ref(), AspectRatio::Widescreen16x9, false, true, false, None);
        assert_ne!(no_onion.pixels, with_onion.pixels, "Onion skin must blend previous board ghost");

        // Screen-to-canvas mapping maps corners accurately
        assert_eq!(screen_to_canvas(CANVAS_RECT.left, CANVAS_RECT.top), Some((0, 0)));
        assert_eq!(
            screen_to_canvas(CANVAS_RECT.right - 1, CANVAS_RECT.bottom - 1),
            Some((CANVAS_W as i16 - 1, CANVAS_H as i16 - 1))
        );
        assert_eq!(screen_to_canvas(0, 0), None);
    }

    #[test]
    fn board_add_duplicate_reorder_delete_and_animatic_playback() {
        let mut doc = StoryboardDocument::new();
        assert_eq!(doc.boards.len(), 6);
        assert_eq!(doc.current_board, 1);

        // Add blank board after #2 -> becomes #3 (index 2)
        doc.add_board();
        assert_eq!(doc.boards.len(), 7);
        assert_eq!(doc.current_board, 2);
        assert!(doc.current().strokes.is_empty());

        // Duplicate Board #2 -> copy has same strokes & shot type
        doc.select_board(1);
        let orig_strokes = doc.current().strokes.len();
        doc.duplicate_board();
        assert_eq!(doc.boards.len(), 8);
        assert_eq!(doc.current_board, 2);
        assert_eq!(doc.current().strokes.len(), orig_strokes);

        // Reorder left & right
        doc.set_action_text("MARKER_BOARD");
        assert!(doc.move_board_left());
        assert_eq!(doc.current_board, 1);
        assert_eq!(doc.boards[1].action, "MARKER_BOARD");
        assert!(doc.move_board_right());
        assert_eq!(doc.current_board, 2);
        assert_eq!(doc.boards[2].action, "MARKER_BOARD");

        // Delete back down
        assert!(doc.delete_board());
        assert_eq!(doc.boards.len(), 7);

        // Cannot delete last remaining board
        doc.new_blank_project();
        assert_eq!(doc.boards.len(), 1);
        assert!(!doc.delete_board());
        assert_eq!(doc.boards.len(), 1);

        // Animatic playback steps cleanly & loops
        doc.reload_showcase();
        doc.select_board(4);
        doc.toggle_play();
        assert!(doc.playing);
        assert!(doc.step_playback());
        assert_eq!(doc.current_board, 5);
        assert!(doc.step_playback());
        assert_eq!(doc.current_board, 0, "must loop back to Board #1 when loop_playback is ON");

        // Non-looping stops at end
        doc.loop_playback = false;
        doc.select_board(5);
        assert!(doc.step_playback());
        assert!(!doc.playing);
    }

    #[test]
    fn undo_redo_24_level_stack_restores_strokes_metadata_and_boards() {
        let mut doc = StoryboardDocument::new();
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        // Metadata + stroke + board mutations
        doc.set_shot_type(ShotType::Ecu);
        doc.set_camera_move(CameraMove::ZoomIn);
        doc.set_duration_ds(45);
        doc.set_dialogue_text("MIRA: Confirming lock.");
        assert_eq!(doc.current().shot_type, ShotType::Ecu);
        assert_eq!(doc.current().duration_ds, 45);

        assert!(doc.undo());
        assert_ne!(doc.current().dialogue, "MIRA: Confirming lock.");
        assert!(doc.undo());
        assert_eq!(doc.current().duration_ds, 25);
        assert!(doc.redo());
        assert_eq!(doc.current().duration_ds, 45);

        // Push 30 sequential strokes and verify 24-level cap
        let base_strokes = doc.current().strokes.len();
        for i in 0..30i16 {
            doc.apply_canvas_command(&alloc::format!("line {} 20 {} 80", i * 5, i * 5 + 10))
                .unwrap();
        }
        assert_eq!(doc.current().strokes.len(), base_strokes + 30);

        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO, "Undo stack must retain exactly 24 levels");

        let mut redone = 0usize;
        while doc.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO);
        assert_eq!(doc.current().strokes.len(), base_strokes + 30);
    }

    #[test]
    fn industry_exports_pdf_gif_edl_png_sheet_and_sboard_json_roundtrip() {
        let mut doc = StoryboardDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Printable Multi-Panel PDF 1.4 (/home/storyboard.pdf)
        let pdf_len = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert!(pdf_len > 2000);
        let pdf_bytes = fs.read_file(DEFAULT_PDF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        let pdf_str = String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_str.contains("/Count 1"), "6 boards fit on 1 A4 page (2x3)");

        // 7 boards should cleanly paginate onto 2 A4 pages
        let mut seven = doc.boards.clone();
        seven.push(doc.boards[0].clone());
        let pdf2 = export_pdf_storyboard(&doc.title, doc.aspect, &seven);
        let pdf2_str = String::from_utf8_lossy(&pdf2);
        assert!(pdf2_str.contains("/Count 2"), "7 boards must span 2 A4 pages (2x3)");

        // 2. Animated Animatic GIF89a (/home/animatic.gif)
        let gif_len = doc.export_gif_to_fs(&mut fs).unwrap();
        assert!(gif_len > 1000);
        let gif_bytes = fs.read_file(DEFAULT_GIF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(gif_bytes.starts_with(b"GIF89a"));
        assert_eq!(*gif_bytes.last().unwrap(), 0x3B);
        assert!(
            gif_bytes.windows(11).any(|w| w == b"NETSCAPE2.0"),
            "GIF89a must include NETSCAPE2.0 loop extension"
        );
        // Verify Board #1 exact delay (3.0s = 300cs = 0x012C LE) in GCE block
        assert!(
            gif_bytes
                .windows(6)
                .any(|w| w == [0x21, 0xF9, 0x04, 0x04, 0x2C, 0x01]),
            "GIF89a must encode Board #1 duration 3.0s (300cs)"
        );

        // 3. Standard CMX 3600 EDL (/home/storyboard.edl)
        assert_eq!(ds_to_frames24(30), 72); // 3.0s = 72f
        assert_eq!(ds_to_frames24(25), 60); // 2.5s = 60f
        assert_eq!(frames_to_tc24(86400), "01:00:00:00");
        assert_eq!(frames_to_tc24(86400 + 72), "01:00:03:00");
        assert_eq!(frames_to_tc24(86400 + 72 + 60), "01:00:05:12");

        let edl_len = doc.export_edl_to_fs(&mut fs).unwrap();
        assert!(edl_len > 400);
        let edl_bytes = fs.read_file(DEFAULT_EDL_PATH, 1024 * 1024).unwrap();
        let edl = core::str::from_utf8(&edl_bytes).unwrap();
        assert!(edl.starts_with("TITLE: Ep01 - Dawn Signal\n"));
        assert!(edl.contains("FCM: NON-DROP FRAME"));
        assert!(edl.contains("001  AX       V     C        00:00:00:00 00:00:03:00 01:00:00:00 01:00:03:00"));
        assert!(edl.contains("002  AX       V     C        00:00:00:00 00:00:02:12 01:00:03:00 01:00:05:12"));
        assert!(edl.contains("006  AX       V     C"));
        assert!(edl.contains("* FROM CLIP NAME: SHOT_02_CU_DOLLY.PNG"));

        // 4. PNG Contact Sheet (/home/storyboard_sheet.png)
        let png_len = doc.export_sheet_to_fs(&mut fs).unwrap();
        assert!(png_len > 2000);
        let png_bytes = fs.read_file(DEFAULT_SHEET_PATH, 4 * 1024 * 1024).unwrap();
        let decoded = decode_png(&png_bytes).expect("contact sheet must be valid PNG");
        assert_eq!(decoded.width, 16 * 2 + 3 * 256 + 2 * 12); // 824px
        assert_eq!(decoded.height, 34 + 16 + 2 * 168 + 12 + 16); // 414px

        // 5. Lossless .sboard.json save & load round-trip
        doc.set_aspect(AspectRatio::Cinema239);
        doc.set_action_text("Quote \"test\" & backslash \\ ok");
        doc.apply_canvas_command("arrow 12 24 190 110").unwrap();
        let expected_boards = doc.boards.clone();
        let saved_len = doc.save_project_to_fs(&mut fs).unwrap();
        assert!(saved_len > 1000);
        assert!(fs.read_file(DEFAULT_PROJECT_PATH, 1024 * 1024).is_ok());

        // Wipe doc and reload from MemoryFs
        doc.new_blank_project();
        assert_eq!(doc.boards.len(), 1);
        let loaded_n = doc.load_project_from_fs(&fs).unwrap();
        assert_eq!(loaded_n, 6);
        assert_eq!(doc.aspect, AspectRatio::Cinema239);
        assert_eq!(doc.current_board, 1);
        assert_eq!(doc.boards, expected_boards);
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_routing() {
        let mut doc = StoryboardDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_nodes = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            total_nodes <= 96,
            "semantic tree exceeds 96 nodes: {total_nodes}"
        );
        assert!(
            (35..=80).contains(&interactive_nodes),
            "interactive nodes {interactive_nodes} must be in 35..=80"
        );

        // Verify unique non-zero IDs
        let ids: BTreeSet<u32> = tree.nodes().iter().map(|n| n.id).collect();
        assert_eq!(ids.len(), total_nodes);
        assert!(!ids.contains(&0));

        // Verify semantic actions mutate visible state & return Ok
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.rule_of_thirds);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ONION, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.onion_skin);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASPECT_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.aspect, AspectRatio::Cinema239);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOOL_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::CameraArrow);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BRUSH_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.brush_thickness(), 8);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SWATCH_BASE + 4, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.color_idx, SWATCH_ACTION_RED);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHOT_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().shot_type, ShotType::Ecu);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAM_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().camera_move, CameraMove::TiltUp);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().duration_ds, 30);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_DEC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().duration_ds, 25);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_VAL, SemanticAction::SetValue("4.2s")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().duration_ds, 42);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ACTION_INPUT, SemanticAction::SetValue("Tight handheld whip pan.")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().action, "Tight handheld whip pan.");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DIALOGUE_INPUT, SemanticAction::SetValue("MIRA: Eyes on the spire.")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().dialogue, "MIRA: Eyes on the spire.");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/test_ep01.sboard.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.file_path, "/home/test_ep01.sboard.json");

        let before_strokes = doc.current().strokes.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("arrow 30 160 280 50")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().strokes.len(), before_strokes + 1);

        // File exports & save/load via semantic buttons
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_EDL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SHEET, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Board management & playback controls via semantic buttons
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_BOARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.boards.len(), 7);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_BOARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.boards.len(), 8);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_LEFT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_BOARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.boards.len(), 7);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PREV_BOARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEXT_BOARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_BOARD_CARD_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.playing);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOOP, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_BOARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Status node is read-only & unknown ID returns NotFound
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_STATUS, SemanticAction::Invoke), SemanticOutcome::Unsupported);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke), SemanticOutcome::NotFound);

        // Tree remains valid after all mutations
        let after_tree = build_semantic_tree(&doc);
        after_tree.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn layout_hit_testing_duration_parser_and_malformed_json_safety() {
        use crate::export::deserialize_project_json;
        use crate::layout::{self, UiTarget};

        // Duration string parser (pure integer)
        assert_eq!(StoryboardDocument::parse_duration_str("2.5s"), Some(25));
        assert_eq!(StoryboardDocument::parse_duration_str("0.5"), Some(5));
        assert_eq!(StoryboardDocument::parse_duration_str("10"), Some(100));
        assert_eq!(StoryboardDocument::parse_duration_str("35ds"), Some(35));
        assert_eq!(StoryboardDocument::parse_duration_str("99s"), Some(100)); // clamped
        assert_eq!(StoryboardDocument::parse_duration_str("0.1s"), Some(5)); // clamped
        assert_eq!(StoryboardDocument::parse_duration_str("abc"), None);

        // Hit-testing every panel cleanly without overlap
        let c_mid = |r: gui_core::Rect| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let (x, y) = c_mid(layout::export_pdf_rect());
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::ExportPdf));
        let (x, y) = c_mid(layout::export_edl_rect());
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::ExportEdl));
        let (x, y) = c_mid(layout::tool_rect(5));
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::Tool(5)));
        let (x, y) = c_mid(layout::swatch_rect(4));
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::Swatch(4)));
        let (x, y) = c_mid(layout::shot_type_rect(2));
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::ShotType(2)));
        let (x, y) = c_mid(layout::camera_move_rect(5));
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::CameraMove(5)));
        let (x, y) = c_mid(layout::action_input_rect());
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::ActionInput));
        let (x, y) = c_mid(layout::dialogue_input_rect());
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::DialogueInput));
        let (x, y) = c_mid(layout::board_card_rect(1));
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::BoardCard(1)));
        let (x, y) = c_mid(CANVAS_RECT);
        assert_eq!(layout::hit_ui(x, y, 6), Some(UiTarget::Canvas));

        // Corrupt / malformed JSON fails gracefully without panicking
        assert!(deserialize_project_json("").is_err());
        assert!(deserialize_project_json("{}").is_err());
        assert!(deserialize_project_json("{\"boards\":[]}").is_err());
        assert!(deserialize_project_json("{\"boards\":[\"").is_err());
    }

    #[test]
    fn strip_pagination_and_semantic_node_cap_with_12_boards() {
        let mut doc = StoryboardDocument::new();
        for _ in 0..6 {
            doc.add_board();
        }
        assert_eq!(doc.boards.len(), 12);
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.len(), 72);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(interactive, 71);
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_logger_and_schema_contract() {
        use crate::semantic::{schema_json, COMMANDS, NID_APP_CTL, NID_BOARD_STRIP};
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
            SemanticLogger, SCHEMA_JSON_MAX,
        };

        let mut doc = StoryboardDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Validate Semantic Control v3 invariants + roles + parent_id
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().label, "StoryBoard Pro Control");
        assert_eq!(tree.find(NID_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_DUR_VAL).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_BOARD_STRIP).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_BOARD_CARD_BASE).unwrap().parent_id, NID_BOARD_STRIP);

        // 2. NID_APP_CTL SetValue fallback + full Command suite
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("title Ep02 - Eclipse")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.title, "Ep02 - Eclipse");

        for cmd in [
            "tool arrow",
            "brush 8",
            "brush dec",
            "ink red",
            "draw arrow 20 120 300 60",
            "draw rect 40 40 160 120",
            "grid off",
            "grid on",
            "onion on",
            "aspect 2.39:1",
            "shot ecu",
            "camera zoom_in",
            "duration 3.5s",
            "duration +5",
            "action Tracking crane pushes toward beacon.",
            "dialogue MIRA: Signal locked.",
            "board add",
            "board dup",
            "board left",
            "board right",
            "board select 0",
            "board del",
            "strip.scroll right",
            "strip.scroll home",
            "play on",
            "play off",
            "loop off",
            "loop on",
            "path /home/v3_board.sboard.json",
            "save",
            "export pdf",
            "export gif",
            "export edl",
            "export sheet",
            "export all",
            "clear",
            "undo",
            "redo",
            "new",
            "load",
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
        assert!(fs.read_file("/home/v3_board.sboard.json", 2 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_PDF_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_GIF_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_EDL_PATH, 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_SHEET_PATH, 4 * 1024 * 1024).is_ok());

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus", "tool laser", "aspect 4:3", "shot overhead", "export mp4"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        // 3. Scroll & Adjust on visual controls
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_VAL, SemanticAction::Adjust("+10")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().duration_ds, 35);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_VAL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current().duration_ds, 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD_STRIP, SemanticAction::Scroll("end")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.current_board, doc.boards.len() - 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("prev")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Command("line 10 10 120 80")),
            SemanticOutcome::Ok
        );

        // 4. Bounded Semantic Log v1 + dispatch_action_logged
        let mut logger = SemanticLogger::new("storyboard");
        let snap = build_semantic_tree(&doc);
        let out = dispatch_action_logged(
            NID_APP_CTL,
            33,
            Some(SemanticAction::SetValue("status")),
            &mut logger,
            3000,
            Some(&snap),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "StoryBoard Pro Control");
        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);

        // 5. Schema JSON valid, <= 8 KiB, contains all verbs, matches checked-in artifact
        let fresh = StoryboardDocument::new();
        let json = schema_json(&fresh);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"storyboard\""));
        for c in COMMANDS {
            assert!(
                json.contains(&format!("\"verb\":\"{}\"", c.verb)),
                "schema_json missing verb {}",
                c.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&StoryboardDocument::new())"
        );
    }
}
